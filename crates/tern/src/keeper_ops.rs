//! The keeper's operations that change the vault together with a copy of it kept elsewhere
//! (the PIN's sealed passphrase, the Keychain item): one call each, so a caller cannot do one
//! half. A failure to store a copy is reported, never swallowed.

use std::sync::Arc;

use gpui::{App, AppContext, Task};
use tern_ssh::SecretString;
use tern_vault::{Vault, VaultError};

use super::{Keeper, carry_out, ordered};
use crate::vault_pin;

/// What changing the passphrase did to the copies of it kept besides the vault file.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Rekeyed {
    /// A PIN was set; its sealed copy held the old passphrase and is gone: set it again.
    pub pin_removed: bool,
    /// Copies that still hold the old passphrase, one message each. The vault file is under the
    /// new passphrase either way.
    pub stale: Vec<String>,
}

impl Keeper {
    /// Seals the open vault's passphrase to `pin` and stores it, off the UI thread, then turns
    /// the PIN on. The PIN is on exactly when the task says `Ok`.
    ///
    /// # Errors
    /// A message for the person when the vault is locked or the PIN is not 4 to 8 digits. The
    /// task says why when the store refuses.
    pub fn set_pin(pin: String, cx: &mut App) -> Result<Task<Result<(), String>>, String> {
        if let Some(problem) = tern_vault::pin::problem(&pin) {
            return Err(problem.into());
        }
        let k = cx.global::<Self>();
        let Some(vault) = k.open.as_ref() else {
            return Err("Unlock the vault first: its passphrase is what the PIN seals.".into());
        };
        let passphrase = vault.passphrase().clone();
        let store = Arc::clone(&k.store);
        let dir = k.dir().ok_or("There is no settings folder.")?.to_owned();
        let work =
            cx.background_spawn(async move { vault_pin::set(&dir, &passphrase, &pin, &*store) });
        Ok(carry_out(
            work,
            |sealed, cx| {
                if sealed.is_ok() {
                    cx.global_mut::<Self>().pin = true;
                }
                sealed
            },
            || Err("tern quit before the PIN was stored".into()),
            cx,
        ))
    }

    /// Re-seals the vault file under `new` off the UI thread, in order with other writes, then
    /// updates what holds the old passphrase: the PIN's sealed copy is deleted and the Keychain
    /// item, if the opt-in is on, is written. The vault is kept open under `new` even when a copy
    /// could not be updated; [`Rekeyed::stale`] names those. A lock that comes in while the
    /// change runs keeps the vault shut: the file and the copies are under `new` all the same.
    /// `None` when there is no vault file.
    pub fn change_passphrase(
        current: SecretString,
        new: SecretString,
        cx: &mut App,
    ) -> Option<Task<Result<Rekeyed, VaultError>>> {
        let k = cx.global_mut::<Self>();
        let path = k.path.clone()?;
        let since = k.locks;
        k.ticket += 1;
        let ticket = k.ticket;
        let written = Arc::clone(&k.written);
        let work = cx.background_spawn(async move {
            ordered(&written, ticket, || {
                Vault::change_passphrase(&path, current, new)
            })
            .unwrap_or(Err(VaultError::WrongPassphrase))
        });
        Some(carry_out(
            work,
            move |sealed, cx| sealed.map(|vault| Self::rekeyed(vault, since, cx)),
            || Err(VaultError::Io(std::io::ErrorKind::Interrupted.into())),
            cx,
        ))
    }

    /// Makes a new vault under `passphrase`, writes it off the UI thread and keeps it open, as
    /// [`Keeper::put`] does. The task says whether it was written. `None` when there is no
    /// settings folder. A lock that comes in while it is written keeps the vault shut: it is on
    /// disk all the same.
    pub fn create(passphrase: SecretString, cx: &mut App) -> Option<Task<Result<(), VaultError>>> {
        let k = cx.global::<Self>();
        let path = k.path.clone()?;
        let since = k.locks;
        let work = cx.background_spawn(async move {
            let vault = Vault::new(passphrase);
            vault.save(&path).map(|()| vault)
        });
        Some(carry_out(
            work,
            move |made, cx| {
                if let Err(e) = Self::put_unless_locked(made?, since, cx) {
                    tracing::warn!(error = %e, "vault_keychain_store_failed");
                }
                Ok(())
            },
            || Err(VaultError::Io(std::io::ErrorKind::Interrupted.into())),
            cx,
        ))
    }

    /// `since` is the lock count when the change began.
    fn rekeyed(vault: Vault, since: u64, cx: &mut App) -> Rekeyed {
        let k = cx.global_mut::<Self>();
        k.keychain_current = false;
        let mut done = Rekeyed::default();
        if k.pin {
            k.pin = false;
            done.pin_removed = true;
            if let Some(dir) = k.dir()
                && let Err(e) = vault_pin::clear(dir, &*k.store)
            {
                tracing::warn!(error = %e, "vault_pin_clear_failed");
                done.stale.push(format!(
                    "the PIN's sealed passphrase could not be deleted ({e})"
                ));
            }
        }
        let left_shut = k.locks != since && k.open.is_none();
        let stored = Self::put_unless_locked(vault, since, cx);
        if left_shut {
            // An unlock that began after that lock may have read the file before it was sealed
            // again: what it opened is under the old passphrase, and kept, it would seal the
            // file under it again at the next write. This counts as a lock for it.
            cx.global_mut::<Self>().locks += 1;
        }
        match stored {
            Err(e) => done
                .stale
                .push(format!("the Keychain still holds the old passphrase ({e})")),
            // Not written, and not failed: a read of the item was refused this run, or is still
            // running, and a write would raise a second dialog.
            Ok(()) if cx.global::<Self>().keychain && !cx.global::<Self>().keychain_current => {
                done.stale.push(
                    "the Keychain still holds the old passphrase (it is not written over \
                     while access to it is refused or being asked)"
                        .into(),
                );
            }
            Ok(()) => {}
        }
        done
    }
}
