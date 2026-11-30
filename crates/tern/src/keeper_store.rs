//! Platform credential-store seam for [`crate::keeper::Keeper`] (ADR 0001).
//!
//! Unifies passphrase and PIN-blob persistence behind [`CredentialStore`] so production uses the
//! OS credential store (macOS Keychain, Windows Credential Manager, Linux Secret Service) while
//! tests inject an in-memory adapter without touching OS dialogs.

use tern_vault::SecretString;

use crate::keeper_gate::Load;

/// The one credential store: the vault passphrase and the PIN-sealed blob. Everything that
/// reads or writes either goes through this trait; tests fake it with [`MemoryStore`].
pub trait CredentialStore: Send + Sync + 'static {
    /// Reads the stored vault passphrase, distinguishing missing from refused.
    fn read_passphrase(&self) -> Load;
    /// Stores or replaces the vault passphrase.
    ///
    /// # Errors
    /// Returns a human-readable message if the store refuses the write.
    fn store_passphrase(&self, passphrase: &SecretString) -> Result<(), String>;
    /// Deletes the stored vault passphrase; missing items count as deleted.
    ///
    /// # Errors
    /// Returns a human-readable message if the store refuses the delete.
    fn delete_passphrase(&self) -> Result<(), String>;
    /// Stores the PIN-sealed passphrase blob.
    ///
    /// # Errors
    /// Returns a human-readable message if the store refuses the write.
    fn store_pin_blob(&self, blob: &[u8]) -> Result<(), String>;
    /// Loads the PIN-sealed passphrase blob, returning `None` if absent or refused.
    fn load_pin_blob(&self) -> Option<Vec<u8>>;
    /// Deletes the PIN-sealed passphrase blob; missing items count as deleted.
    ///
    /// # Errors
    /// Returns a human-readable message if the store refuses the delete.
    fn delete_pin_blob(&self) -> Result<(), String>;
}

/// Production [`CredentialStore`] backed by the OS credential store.
#[derive(Debug, Default)]
pub struct OsCredentialStore;

impl CredentialStore for OsCredentialStore {
    fn read_passphrase(&self) -> Load {
        keychain::read()
    }

    fn store_passphrase(&self, passphrase: &SecretString) -> Result<(), String> {
        keychain::store(passphrase)
    }

    fn delete_passphrase(&self) -> Result<(), String> {
        keychain::delete()
    }

    fn store_pin_blob(&self, blob: &[u8]) -> Result<(), String> {
        keychain::store_pin_blob(blob)
    }

    fn load_pin_blob(&self) -> Option<Vec<u8>> {
        keychain::load_pin_blob()
    }

    fn delete_pin_blob(&self) -> Result<(), String> {
        keychain::delete_pin_blob()
    }
}

/// In-memory [`CredentialStore`] for tests: nothing reaches the OS, a read can be made to
/// refuse, and the reads are counted.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct MemoryStore {
    passphrase: std::sync::Mutex<Option<SecretString>>,
    pin_blob: std::sync::Mutex<Option<Vec<u8>>>,
    refuse_read: std::sync::atomic::AtomicBool,
    refuse_write: std::sync::atomic::AtomicBool,
    reads: std::sync::atomic::AtomicUsize,
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
impl MemoryStore {
    /// A store holding `passphrase`, as after the Keychain opt-in was turned on.
    pub(crate) fn holding(passphrase: &str) -> Self {
        let store = Self::default();
        store
            .store_passphrase(&SecretString::from(passphrase.to_owned()))
            .unwrap();
        store
    }

    /// The next reads answer [`Load::Refused`], as when the person denies the dialog.
    pub(crate) fn refuse_reads(&self) {
        self.refuse_read
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// The next reads answer again, as when the person allows the access the second time.
    pub(crate) fn allow_reads(&self) {
        self.refuse_read
            .store(false, std::sync::atomic::Ordering::SeqCst);
    }

    /// The next stores answer an error, as when the Keychain is full or locked.
    pub(crate) fn refuse_writes(&self) {
        self.refuse_write
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    fn written(&self) -> Result<(), String> {
        if self.refuse_write.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("the store refused".into());
        }
        Ok(())
    }

    /// The passphrase held, looked at without counting as a read.
    pub(crate) fn held(&self) -> Option<String> {
        use tern_vault::ExposeSecret;
        let held = self.passphrase.lock().unwrap();
        held.as_ref().map(|p| p.expose_secret().to_owned())
    }

    /// The PIN-sealed blob is held.
    pub(crate) fn holds_pin_blob(&self) -> bool {
        self.pin_blob.lock().unwrap().is_some()
    }

    /// How many times the passphrase was read.
    pub(crate) fn reads(&self) -> usize {
        self.reads.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
impl CredentialStore for MemoryStore {
    fn read_passphrase(&self) -> Load {
        self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.refuse_read.load(std::sync::atomic::Ordering::SeqCst) {
            return Load::Refused;
        }
        match self.passphrase.lock().unwrap().clone() {
            Some(p) => Load::Found(p),
            None => Load::Missing,
        }
    }

    fn store_passphrase(&self, passphrase: &SecretString) -> Result<(), String> {
        self.written()?;
        *self.passphrase.lock().unwrap() = Some(passphrase.clone());
        Ok(())
    }

    fn delete_passphrase(&self) -> Result<(), String> {
        *self.passphrase.lock().unwrap() = None;
        Ok(())
    }

    fn store_pin_blob(&self, blob: &[u8]) -> Result<(), String> {
        self.written()?;
        *self.pin_blob.lock().unwrap() = Some(blob.to_vec());
        Ok(())
    }

    fn load_pin_blob(&self) -> Option<Vec<u8>> {
        self.pin_blob.lock().unwrap().clone()
    }

    fn delete_pin_blob(&self) -> Result<(), String> {
        *self.pin_blob.lock().unwrap() = None;
        Ok(())
    }
}

pub(crate) mod keychain {
    //! The vault passphrase in the platform credential store, for the opt-in Keychain unlock
    //! setting: the login Keychain on macOS, Credential Manager on Windows, the Secret Service
    //! (GNOME Keyring, KWallet) on Linux.
    //!
    //! One generic-password item, service `tern vault` (`tern vault (debug)` in debug builds, so a
    //! development run never touches the real item). The passphrase goes nowhere else and is never
    //! logged: errors carry the store's status text only.

    use crate::keeper_gate::Load;
    use tern_vault::{ExposeSecret, SecretString};

    const ACCOUNT: &str = "passphrase";

    /// The native store, behind three calls. `None` from `get` means "no such item".
    #[cfg(target_os = "macos")]
    mod backend {
        use security_framework::passwords::{
            delete_generic_password, get_generic_password, set_generic_password,
        };

        /// `errSecItemNotFound`.
        const NOT_FOUND: i32 = -25300;

        pub fn set(service: &str, account: &str, secret: &[u8]) -> Result<(), String> {
            set_generic_password(service, account, secret).map_err(|e| e.to_string())
        }

        pub fn get(service: &str, account: &str) -> Result<Option<Vec<u8>>, String> {
            match get_generic_password(service, account) {
                Ok(bytes) => Ok(Some(bytes)),
                Err(e) if e.code() == NOT_FOUND => Ok(None),
                Err(e) => Err(e.to_string()),
            }
        }

        pub fn delete(service: &str, account: &str) -> Result<(), String> {
            match delete_generic_password(service, account) {
                Ok(()) => Ok(()),
                Err(e) if e.code() == NOT_FOUND => Ok(()),
                Err(e) => Err(e.to_string()),
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    mod backend {
        fn entry(service: &str, account: &str) -> Result<keyring::Entry, String> {
            keyring::Entry::new(service, account).map_err(|e| e.to_string())
        }

        pub fn set(service: &str, account: &str, secret: &[u8]) -> Result<(), String> {
            entry(service, account)?
                .set_secret(secret)
                .map_err(|e| e.to_string())
        }

        pub fn get(service: &str, account: &str) -> Result<Option<Vec<u8>>, String> {
            match entry(service, account)?.get_secret() {
                Ok(bytes) => Ok(Some(bytes)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(e) => Err(e.to_string()),
            }
        }

        pub fn delete(service: &str, account: &str) -> Result<(), String> {
            match entry(service, account)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(e.to_string()),
            }
        }
    }

    /// What the store is called on this OS, for messages.
    pub const STORE_NAME: &str = if cfg!(target_os = "macos") {
        "Keychain"
    } else if cfg!(target_os = "windows") {
        "Credential Manager"
    } else {
        "Secret Service"
    };

    fn set(service: &str, secret: &[u8]) -> Result<(), String> {
        backend::set(service, ACCOUNT, secret).map_err(|e| format!("{STORE_NAME}: {e}"))
    }

    /// The item's bytes; `None` when there is none or the store refuses (logged under `event`).
    fn get(service: &str, event: &'static str) -> Option<Vec<u8>> {
        match backend::get(service, ACCOUNT) {
            Ok(found) => found,
            Err(e) => {
                tracing::warn!(error = %e, event);
                None
            }
        }
    }

    /// Removes an item; one that is already gone counts as removed.
    fn remove(service: &str) -> Result<(), String> {
        backend::delete(service, ACCOUNT).map_err(|e| format!("{STORE_NAME}: {e}"))
    }

    pub fn service() -> &'static str {
        if cfg!(debug_assertions) {
            "tern vault (debug)"
        } else {
            "tern vault"
        }
    }

    /// Stores or replaces the passphrase.
    pub fn store(passphrase: &SecretString) -> Result<(), String> {
        set(service(), passphrase.expose_secret().as_bytes())
    }

    /// The stored passphrase, told apart from an item that is not there and a store that refuses.
    pub(crate) fn read() -> Load {
        match backend::get(service(), ACCOUNT) {
            Ok(Some(bytes)) => String::from_utf8(bytes)
                .map(|p| Load::Found(SecretString::from(p)))
                .unwrap_or(Load::Missing),
            Ok(None) => Load::Missing,
            Err(e) => {
                tracing::warn!(error = %e, event = "vault_keychain_read_failed");
                Load::Refused
            }
        }
    }

    /// Removes the item; an item that is already gone counts as removed.
    pub fn delete() -> Result<(), String> {
        remove(service())
    }

    // ---- the vault PIN ------------------------------------------------------------------------

    /// The vault passphrase sealed to the PIN (see `vault_pin`), in its own item: service
    /// `tern vault pin` (`tern vault pin (debug)` in debug builds). The PIN opens nothing without
    /// this item, and the item is useless without the PIN.
    pub fn pin_service() -> &'static str {
        if cfg!(debug_assertions) {
            "tern vault pin (debug)"
        } else {
            "tern vault pin"
        }
    }

    pub fn store_pin_blob(blob: &[u8]) -> Result<(), String> {
        set(pin_service(), blob)
    }

    pub fn load_pin_blob() -> Option<Vec<u8>> {
        get(pin_service(), "vault_pin_keychain_read_failed")
    }

    /// Removes the PIN item; one that is already gone counts as removed.
    pub fn delete_pin_blob() -> Result<(), String> {
        remove(pin_service())
    }
}
