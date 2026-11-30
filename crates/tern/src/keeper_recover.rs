//! The one seam where the vault's passphrase is recovered without being typed: the copy sealed to
//! a PIN, or the item in the Keychain. The keeper hands a [`Recovery`] the credential store and
//! the vault file and takes an [`Outcome`] back; it never asks which adapter answered, so a
//! further way to recover it (ADR 0001) is one more implementation here, not a branch elsewhere.

use std::path::Path;

use tern_vault::Vault;

use crate::keeper_gate::Load;
use crate::keeper_store::CredentialStore;
use crate::vault_pin::{self, Outcome};

/// A way to open the vault by recovering its passphrase.
pub(crate) trait Recovery {
    /// Opens the vault at `vault`. Scrypt runs and the store may put up a system dialog, so call
    /// it off the UI thread.
    fn recover(&self, store: &dyn CredentialStore, vault: &Path) -> Outcome;
}

/// The passphrase sealed to the PIN the person typed; the attempt count lives beside the vault.
pub(crate) struct PinRecovery {
    pub(crate) entered: String,
}

impl Recovery for PinRecovery {
    fn recover(&self, store: &dyn CredentialStore, vault: &Path) -> Outcome {
        match vault.parent() {
            Some(dir) => vault_pin::unlock(dir, vault, &self.entered, store),
            None => Outcome::Gone,
        }
    }
}

/// The passphrase the person put in the Keychain. A missing item, or one the vault no longer
/// takes, is [`Outcome::Gone`]; a refusal is [`Outcome::Refused`].
pub(crate) struct KeychainRecovery;

impl Recovery for KeychainRecovery {
    fn recover(&self, store: &dyn CredentialStore, vault: &Path) -> Outcome {
        match store.read_passphrase() {
            Load::Found(passphrase) => match Vault::unlock(vault, passphrase) {
                Ok(vault) => Outcome::Opened(vault),
                Err(_) => Outcome::Gone,
            },
            Load::Missing => Outcome::Gone,
            Load::Refused => Outcome::Refused,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use tern_vault::{ExposeSecret, SecretString};

    use super::*;
    use crate::keeper_store::MemoryStore;

    fn vault_file(pass: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.age");
        Vault::new(SecretString::from(pass.to_owned()))
            .save(&path)
            .unwrap();
        (dir, path)
    }

    fn keychain(store: &MemoryStore, path: &Path) -> Outcome {
        KeychainRecovery.recover(store, path)
    }

    #[test]
    fn the_keychain_opens_the_vault_with_the_stored_passphrase() {
        let (_dir, path) = vault_file("right");
        let outcome = keychain(&MemoryStore::holding("right"), &path);
        assert!(
            matches!(&outcome, Outcome::Opened(v) if v.passphrase().expose_secret() == "right")
        );
    }

    #[test]
    fn a_missing_item_or_a_stale_passphrase_is_gone_and_a_refusal_is_told_apart() {
        let (_dir, path) = vault_file("right");
        assert!(matches!(
            keychain(&MemoryStore::default(), &path),
            Outcome::Gone
        ));
        assert!(matches!(
            keychain(&MemoryStore::holding("changed elsewhere"), &path),
            Outcome::Gone
        ));
        let refusing = MemoryStore::holding("right");
        refusing.refuse_reads();
        assert!(matches!(keychain(&refusing, &path), Outcome::Refused));
        let no_file = path.with_file_name("none.age");
        assert!(matches!(
            keychain(&MemoryStore::holding("right"), &no_file),
            Outcome::Gone
        ));
    }

    #[test]
    fn the_pin_adapter_opens_only_what_was_sealed_to_that_pin() {
        let (dir, path) = vault_file("right");
        let store = MemoryStore::default();
        vault_pin::set(
            dir.path(),
            &SecretString::from("right".to_owned()),
            "4821",
            &store,
        )
        .unwrap();
        let pin = |entered: &str| PinRecovery {
            entered: entered.to_owned(),
        };
        assert!(matches!(
            pin("4821").recover(&store, &path),
            Outcome::Opened(_)
        ));
        assert!(matches!(
            pin("0000").recover(&store, &path),
            Outcome::Wrong { left: 4 }
        ));
        // Nothing is read from the Keychain item: the PIN adapter never touches it.
        assert_eq!(store.reads(), 0);
    }
}
