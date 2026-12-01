//! How the vault opens: the run's automatic Keychain attempt (who may start it, who waits for it, what
//! happens to the vault it opens), then the PIN or the passphrase the person types. No gpui
//! logic here (only the `Waiter` type), so the rules are tested with fake stores; the real
//! Keychain is never reached from a test.

use std::path::Path;

use tern_vault::{SecretString, Vault, VaultError};

use gpui::App;

use crate::keeper_recover::{PinRecovery, Recovery};
use crate::keeper_store::CredentialStore;
use crate::keeper_unlock::{Answer, Why};
use crate::vault_pin::Outcome;

/// Which secret the person is asked for to open the vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Pin,
    Passphrase,
}

/// What opening the vault needs now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opening {
    /// It is open already.
    Open,
    /// Ask the person.
    Ask(Ask),
}

/// A need for the vault, and the work that waits on it ([`Keeper::need_vault`]).
#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
pub enum Pending<T> {
    /// The Keychain is being read; the work is held and handed to `then` when it answers.
    Waiting,
    /// Go on now: the work comes back with what to do.
    Now(Opening, T),
}

/// A secret the person typed to open the vault.
pub enum Typed {
    Pin(String),
    Passphrase(SecretString),
}

/// What a typed secret came to, once the keeper took it in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tried {
    Opened,
    /// Not opened; ask for `ask` next, after saying `message` (a wrong PIN, or the PIN is off).
    Again {
        ask: Ask,
        message: String,
    },
    /// Not opened, and nothing else to ask for: a wrong passphrase, an unreadable vault.
    Failed(String),
}

/// Opens the vault at `path` with what was typed; scrypt runs, so call it off the UI thread.
/// A PIN is recovered through `store`, as the Keychain's passphrase is.
pub(crate) fn open_typed(typed: Typed, path: &Path, store: &dyn CredentialStore) -> Outcome {
    match typed {
        Typed::Passphrase(passphrase) => match Vault::unlock(path, passphrase) {
            Ok(vault) => Outcome::Opened(vault),
            Err(VaultError::WrongPassphrase) => Outcome::WrongPassphrase,
            Err(e) => Outcome::Failed(format!("Vault unavailable: {e}")),
        },
        Typed::Pin(entered) => PinRecovery { entered }.recover(store, path),
    }
}

impl From<Answer> for Opening {
    /// What the first question of an unlock attempt comes to for a caller that has not moved to
    /// [`Answer`] yet. Nothing is typed then, so there is nothing to say: a Keychain that
    /// refused is not mentioned, and the passphrase is asked as it always was.
    fn from(answer: Answer) -> Self {
        match answer {
            Answer::Opened => Self::Open,
            Answer::AskPin { .. } => Self::Ask(Ask::Pin),
            Answer::AskPassphrase { .. } | Answer::CannotOpen(_) => Self::Ask(Ask::Passphrase),
        }
    }
}

impl From<Answer> for Tried {
    /// What a caller that has not moved to the unlock attempt yet sees of an answer.
    fn from(answer: Answer) -> Self {
        let message = answer.message().unwrap_or_default();
        match answer {
            Answer::Opened => Self::Opened,
            Answer::AskPin { .. }
            | Answer::AskPassphrase {
                why: Some(Why::PinUsedUp | Why::PinOff),
            } => Self::Again {
                ask: answer.ask().unwrap_or(Ask::Passphrase),
                message,
            },
            Answer::AskPassphrase { .. } | Answer::CannotOpen(_) => Self::Failed(message),
        }
    }
}

/// What the credential store answered when asked for the passphrase.
pub(crate) enum Load {
    Found(SecretString),
    /// There is no item.
    Missing,
    /// The store refused or failed, as when the person denies the macOS dialog.
    Refused,
}

/// What one Keychain attempt came to.
pub(crate) struct Read {
    pub(crate) vault: Option<Vault>,
    pub(crate) refused: bool,
}

impl From<Outcome> for Read {
    /// What the automatic attempt keeps of a recovery: the vault it opened, or that the store
    /// refused. Anything else says nothing, so the person is asked as usual.
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Opened(vault) => Self {
                vault: Some(vault),
                refused: false,
            },
            Outcome::Refused => Self {
                vault: None,
                refused: true,
            },
            _ => Self {
                vault: None,
                refused: false,
            },
        }
    }
}

/// Keeps a vault the Keychain opened only if nothing else opened one meanwhile: the open vault
/// may hold edits the Keychain's copy lacks. The unused copy is dropped, which wipes it.
pub(crate) fn adopt(open: &mut Option<Vault>, found: Option<Vault>) -> bool {
    match (open.is_none(), found) {
        (true, Some(vault)) => {
            *open = Some(vault);
            true
        }
        _ => false,
    }
}

/// Whether `put` writes the passphrase to the Keychain: not over an item the store just refused,
/// and not while a read is still in flight, either of which would raise a second dialog.
pub(crate) fn store_due(keychain: bool, current: bool, refused: bool, in_flight: bool) -> bool {
    keychain && !current && !refused && !in_flight
}

/// A refused store (including a cancelled OS prompt) can explain a manual unlock failure.
pub(crate) type Waiter = Box<dyn FnOnce(&mut App, bool)>;

/// What a need for the vault does about the Keychain.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Need {
    /// Ask the Keychain now; the need waits for it.
    Start,
    /// An attempt is running; the need waits for it.
    Wait,
    /// The Keychain is not to be asked.
    Skip,
}

/// The shared Keychain read, attempted automatically once and retried on a person's click.
pub(crate) struct Gate<W> {
    tried: bool,
    in_flight: bool,
    /// Some read this run was refused by the store. What one read came to is told by that read
    /// (the `refused` it hands its waiters), not by this.
    pub(crate) refused: bool,
    waiting: Vec<W>,
}

impl<W> Default for Gate<W> {
    fn default() -> Self {
        Self {
            tried: false,
            in_flight: false,
            refused: false,
            waiting: Vec::new(),
        }
    }
}

impl<W> Gate<W> {
    /// A need for the locked vault arrives; `waiter` is kept unless the answer is `Skip`.
    /// A Keychain read is running now.
    pub(crate) fn busy(&self) -> bool {
        self.in_flight
    }

    #[cfg(test)]
    pub(crate) fn tried(&self) -> bool {
        self.tried
    }

    pub(crate) fn need(&mut self, enabled: bool, locked: bool, waiter: W) -> Need {
        if self.in_flight {
            self.waiting.push(waiter);
            Need::Wait
        } else if enabled && !self.tried && locked {
            self.tried = true;
            self.in_flight = true;
            self.waiting.push(waiter);
            Need::Start
        } else {
            Need::Skip
        }
    }

    /// A person can retry a completed read; simultaneous requests still share the in-flight read.
    pub(crate) fn allow_explicit_retry(&mut self) {
        if !self.in_flight {
            self.tried = false;
        }
    }

    /// The attempt resolved; hands back everything that waited, in order.
    pub(crate) fn finish(&mut self, refused: bool) -> Vec<W> {
        self.in_flight = false;
        self.refused |= refused;
        std::mem::take(&mut self.waiting)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::path::PathBuf;

    use tern_vault::Key;

    use super::*;
    use crate::keeper_recover::KeychainRecovery;
    use crate::keeper_store::MemoryStore;

    #[test]
    fn explicit_click_retries_a_spent_attempt_but_never_starts_two_reads() {
        let mut gate = Gate::default();
        assert_eq!(gate.need(true, true, 1), Need::Start);
        assert_eq!(gate.finish(true), [1]);
        assert_eq!(gate.need(true, true, 2), Need::Skip);
        gate.allow_explicit_retry();
        assert_eq!(gate.need(true, true, 3), Need::Start);
        gate.allow_explicit_retry();
        assert_eq!(gate.need(true, true, 4), Need::Wait);
        assert_eq!(gate.finish(false), [3, 4]);
        assert_eq!(gate.need(true, true, 5), Need::Skip);
    }

    /// What one automatic Keychain attempt came to, as the keeper reads it.
    fn attempt(store: &MemoryStore, path: &Path) -> Read {
        KeychainRecovery.recover(store, path).into()
    }

    fn right() -> MemoryStore {
        MemoryStore::holding("right")
    }
    fn stale() -> MemoryStore {
        MemoryStore::holding("changed elsewhere")
    }
    fn missing() -> MemoryStore {
        MemoryStore::default()
    }
    fn refused() -> MemoryStore {
        let store = right();
        store.refuse_reads();
        store
    }

    /// One need as `Keeper::keychain_then` makes it: the gate decides, and only `Start` reads.
    /// Returns what the need did and, when it started the read, what the read came to.
    fn need(
        gate: &mut Gate<u32>,
        store: &MemoryStore,
        path: &Path,
        id: u32,
    ) -> (Need, Option<Read>) {
        let n = gate.need(true, true, id);
        let read = (n == Need::Start).then(|| attempt(store, path));
        (n, read)
    }

    fn vault_file(pass: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.age");
        Vault::new(SecretString::from(pass.to_owned()))
            .save(&path)
            .unwrap();
        (dir, path)
    }

    #[test]
    fn the_first_need_reads_once_and_a_failed_attempt_is_not_repeated() {
        let (_dir, path) = vault_file("right");
        let store = stale();
        let mut gate = Gate::default();
        let (n, read) = need(&mut gate, &store, &path, 1);
        assert_eq!(n, Need::Start);
        assert!(read.unwrap().vault.is_none());
        gate.finish(false);
        for id in 2..5 {
            assert_eq!(need(&mut gate, &store, &path, id).0, Need::Skip);
        }
        assert_eq!(store.reads(), 1, "no second dialog this run");
    }

    #[test]
    fn a_refusal_or_missing_item_counts_as_the_attempt() {
        let (_dir, path) = vault_file("right");
        for answer in [missing, refused] {
            let store = answer();
            let mut gate = Gate::default();
            assert_eq!(need(&mut gate, &store, &path, 1).0, Need::Start);
            gate.finish(false);
            assert_eq!(need(&mut gate, &store, &path, 2).0, Need::Skip);
            assert_eq!(store.reads(), 1);
        }
    }

    #[test]
    fn a_need_during_the_attempt_waits_for_it_and_is_woken_in_order() {
        let (_dir, path) = vault_file("right");
        let store = right();
        let mut gate = Gate::default();
        let (first, read) = need(&mut gate, &store, &path, 1);
        assert_eq!(first, Need::Start);
        // Still in flight: a second session, the form and the page join instead of prompting.
        assert_eq!(need(&mut gate, &store, &path, 2).0, Need::Wait);
        assert_eq!(need(&mut gate, &store, &path, 3).0, Need::Wait);
        assert!(read.unwrap().vault.is_some());
        assert_eq!(gate.finish(false), vec![1, 2, 3]);
        assert_eq!(store.reads(), 1);
        assert_eq!(need(&mut gate, &store, &path, 4).0, Need::Skip);
    }

    #[test]
    fn the_keychain_is_not_asked_when_off_or_when_the_vault_is_already_open() {
        let mut gate = Gate::default();
        assert_eq!(gate.need(false, true, 1), Need::Skip);
        assert_eq!(gate.need(true, false, 2), Need::Skip);
        assert!(
            !gate.tried,
            "a need that did not ask keeps the run's one try"
        );
        assert!(gate.waiting.is_empty());
    }

    #[test]
    fn the_stored_passphrase_opens_the_vault_without_a_prompt() {
        let (_dir, path) = vault_file("right");
        assert!(attempt(&right(), &path).vault.is_some());
    }

    #[test]
    fn a_stale_passphrase_leaves_the_vault_locked() {
        let (_dir, path) = vault_file("right");
        let read = attempt(&stale(), &path);
        assert!(read.vault.is_none() && !read.refused);
        assert!(
            attempt(&right(), &path.with_file_name("none.age"))
                .vault
                .is_none()
        );
    }

    #[test]
    fn a_vault_opened_meanwhile_is_not_replaced_by_the_keychains_copy() {
        let (_dir, path) = vault_file("right");
        let key = Key::SshKey { name: "k".into() };
        let mut open = Some(Vault::unlock(&path, SecretString::from("right".to_owned())).unwrap());
        open.as_mut()
            .unwrap()
            .set(key.clone(), SecretString::from("edited".to_owned()));
        let stale_copy = attempt(&right(), &path).vault;
        assert!(!adopt(&mut open, stale_copy));
        assert!(open.unwrap().get(&key).is_some(), "the edit survives");
        let mut locked = None;
        let fresh = attempt(&right(), &path).vault;
        assert!(adopt(&mut locked, fresh) && locked.is_some());
    }

    #[test]
    fn a_refused_keychain_is_not_written_over_for_the_rest_of_the_run() {
        let mut gate: Gate<u32> = Gate::default();
        assert!(store_due(true, false, gate.refused, false));
        gate.need(true, true, 1);
        gate.finish(false);
        assert!(
            store_due(true, false, gate.refused, false),
            "no item: store as before"
        );
        let mut gate: Gate<u32> = Gate::default();
        gate.need(true, true, 1);
        gate.finish(true);
        assert!(!store_due(true, false, gate.refused, false));
        assert!(!store_due(false, false, false, false));
        assert!(!store_due(true, true, false, false));
        let (_dir, path) = vault_file("right");
        assert!(attempt(&refused(), &path).refused);
    }

    #[test]
    fn a_refusal_stays_noted_for_the_run_after_a_later_read_that_was_not_refused() {
        let mut gate: Gate<u32> = Gate::default();
        gate.need(true, true, 1);
        gate.finish(true);
        gate.finish(false);
        assert!(gate.refused, "the item is still not to be written over");
    }

    #[test]
    fn nothing_is_stored_while_a_read_is_in_flight() {
        assert!(!store_due(true, false, false, true));
        assert!(store_due(true, false, false, false));
    }
}
