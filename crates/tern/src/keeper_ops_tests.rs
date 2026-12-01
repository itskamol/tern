#![allow(clippy::unwrap_used)]
//! The keeper's three operations that change the vault, from outside: each is one call, and
//! afterwards the change and its stored copy agree, or the call says they do not. A keeper over
//! a saved vault (passphrase `p`, one login) and an in-memory credential store, so the real
//! Keychain is never reached.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use tern_ssh::SecretString;
use tern_vault::{Vault, VaultError};

use super::ops::Rekeyed;
use super::tests::{login, vault_with};
use super::*;
use crate::keeper_store::MemoryStore;

/// An open keeper over a saved vault, with the Keychain opt-in `keychain` and `store`.
fn open(keychain: bool, store: &Arc<MemoryStore>) -> (gpui::TestApp, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault.age");
    vault_with("saved").save(&path).unwrap();
    let mut app = gpui::TestApp::new();
    let store = Arc::clone(store) as Arc<dyn CredentialStore>;
    app.update(|cx| {
        Keeper::install_at_with_store(path, keychain, store, cx);
        Keeper::put(vault_with("saved"), cx);
    });
    (app, dir)
}

/// Runs `task` to its end and returns what it said.
fn finish<T: 'static>(app: &mut gpui::TestApp, task: gpui::Task<T>) -> T {
    let said = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&said);
    app.update(|cx| {
        cx.spawn(async move |_| *slot.borrow_mut() = Some(task.await))
            .detach();
    });
    app.run_until_parked();
    said.borrow_mut().take().unwrap()
}

/// The vault file as it is on disk, opened with `passphrase`.
fn on_disk(dir: &tempfile::TempDir, passphrase: &str) -> Result<Vault, VaultError> {
    Vault::unlock(
        &dir.path().join("vault.age"),
        SecretString::from(passphrase.to_owned()),
    )
}

fn secret(text: &str) -> SecretString {
    SecretString::from(text.to_owned())
}

#[test]
fn an_edit_is_written_to_the_vault_file_in_the_same_call() {
    let (mut app, dir) = open(false, &Arc::new(MemoryStore::default()));
    let task = app
        .update(|cx| Keeper::change(cx, |v| v.set(login("added"), secret("pw"))))
        .unwrap();
    assert_eq!(finish(&mut app, task), Ok(()));
    assert!(on_disk(&dir, "p").unwrap().get(&login("added")).is_some());

    let task = app
        .update(|cx| {
            Keeper::change(cx, |v| {
                v.remove(&login("saved"));
            })
        })
        .unwrap();
    assert_eq!(finish(&mut app, task), Ok(()));
    let saved = on_disk(&dir, "p").unwrap();
    assert!(saved.get(&login("saved")).is_none() && saved.get(&login("added")).is_some());
}

#[test]
fn an_edit_of_a_locked_vault_changes_nothing() {
    let (mut app, dir) = open(false, &Arc::new(MemoryStore::default()));
    app.update(Keeper::lock);
    assert!(
        app.update(|cx| Keeper::change(cx, |v| {
            v.remove(&login("saved"));
        }))
        .is_none()
    );
    assert!(on_disk(&dir, "p").unwrap().get(&login("saved")).is_some());
}

#[test]
fn an_edit_whose_write_fails_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("not-a-folder");
    std::fs::write(&blocker, b"").unwrap();
    let mut app = gpui::TestApp::new();
    let store = Arc::new(MemoryStore::default()) as Arc<dyn CredentialStore>;
    app.update(|cx| {
        Keeper::install_at_with_store(blocker.join("vault.age"), false, store, cx);
        Keeper::put(vault_with("saved"), cx);
    });
    let task = app
        .update(|cx| Keeper::change(cx, |v| v.set(login("added"), secret("pw"))))
        .unwrap();
    assert!(finish(&mut app, task).is_err());
}

/// Locks the vault and tries to open it with `typed`: whether the stored copy opens it.
fn reopen(app: &mut gpui::TestApp, typed: Typed) -> Tried {
    app.update(Keeper::lock);
    let task = app.update(|cx| Keeper::try_unlock(typed, cx));
    finish(app, task)
}

fn pin_set(app: &mut gpui::TestApp) -> bool {
    app.update(|cx| Keeper::pin_set(cx))
}

#[test]
fn setting_a_pin_stores_its_copy_and_turns_it_on_in_one_call() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, _dir) = open(false, &store);
    let task = app.update(|cx| Keeper::set_pin("1234".into(), cx)).unwrap();
    assert_eq!(finish(&mut app, task), Ok(()));
    assert!(pin_set(&mut app) && store.holds_pin_blob());
    // What was stored opens the vault: the two agree.
    assert_eq!(reopen(&mut app, Typed::Pin("1234".into())), Tried::Opened);
}

#[test]
fn a_pin_the_store_refuses_is_not_turned_on_and_the_call_says_so() {
    let store = Arc::new(MemoryStore::default());
    store.refuse_writes();
    let (mut app, _dir) = open(false, &store);
    let task = app.update(|cx| Keeper::set_pin("1234".into(), cx)).unwrap();
    assert_eq!(finish(&mut app, task), Err("the store refused".into()));
    assert!(!pin_set(&mut app) && !store.holds_pin_blob());
}

#[test]
fn a_pin_is_refused_at_once_when_it_is_not_digits_or_the_vault_is_locked() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, _dir) = open(false, &store);
    assert!(app.update(|cx| Keeper::set_pin("12".into(), cx)).is_err());
    app.update(Keeper::lock);
    assert!(app.update(|cx| Keeper::set_pin("1234".into(), cx)).is_err());
    assert!(!pin_set(&mut app) && !store.holds_pin_blob());
}

/// A person who set a PIN and the Keychain opt-in, then changed the passphrase to `q`.
fn changed_to_q(
    store: &Arc<MemoryStore>,
    keychain: bool,
) -> (
    gpui::TestApp,
    tempfile::TempDir,
    Result<Rekeyed, VaultError>,
) {
    let (mut app, dir) = open(keychain, store);
    let task = app.update(|cx| Keeper::set_pin("1234".into(), cx)).unwrap();
    finish(&mut app, task).unwrap();
    let task = app
        .update(|cx| Keeper::change_passphrase(secret("p"), secret("q"), cx))
        .unwrap();
    let said = finish(&mut app, task);
    (app, dir, said)
}

#[test]
fn changing_the_passphrase_updates_the_keychain_item_and_removes_the_pin_in_one_call() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, dir, said) = changed_to_q(&store, true);
    assert_eq!(
        said.unwrap(),
        Rekeyed {
            pin_removed: true,
            stale: Vec::new()
        }
    );
    assert!(on_disk(&dir, "p").is_err() && on_disk(&dir, "q").is_ok());
    assert_eq!(store.held().as_deref(), Some("q"));
    assert!(!pin_set(&mut app) && !store.holds_pin_blob());
    // The vault stays open under the new passphrase, and the Keychain opens it.
    assert_eq!(app.update(|cx| Keeper::len(cx)), Some(1));
    assert_eq!(
        reopen(&mut app, Typed::Passphrase(secret("q"))),
        Tried::Opened
    );
}

#[test]
fn changing_the_passphrase_leaves_the_keychain_alone_while_the_opt_in_is_off() {
    let store = Arc::new(MemoryStore::default());
    let (_app, _dir, said) = changed_to_q(&store, false);
    assert!(said.unwrap().stale.is_empty());
    assert_eq!(store.held(), None);
}

#[test]
fn a_wrong_current_passphrase_changes_nothing() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, dir) = open(true, &store);
    let task = app.update(|cx| Keeper::set_pin("1234".into(), cx)).unwrap();
    finish(&mut app, task).unwrap();
    let task = app
        .update(|cx| Keeper::change_passphrase(secret("nope"), secret("q"), cx))
        .unwrap();
    assert!(matches!(
        finish(&mut app, task),
        Err(VaultError::WrongPassphrase)
    ));
    assert!(on_disk(&dir, "p").is_ok());
    assert_eq!(store.held().as_deref(), Some("p"));
    assert!(pin_set(&mut app) && store.holds_pin_blob());
}

#[test]
fn a_keychain_that_refuses_the_new_passphrase_is_reported_and_the_vault_stays_in_step() {
    let store = Arc::new(MemoryStore::holding("p"));
    let (mut app, dir) = open(true, &store);
    store.refuse_writes();
    let task = app
        .update(|cx| Keeper::change_passphrase(secret("p"), secret("q"), cx))
        .unwrap();
    let done = finish(&mut app, task).unwrap();
    assert_eq!(done.stale.len(), 1);
    assert!(done.stale[0].contains("Keychain"));
    // The item still holds the old passphrase, but the vault the keeper holds is the new one:
    // the next write seals it under `q`, not `p`.
    assert_eq!(store.held().as_deref(), Some("p"));
    let task = app
        .update(|cx| Keeper::change(cx, |v| v.set(login("added"), secret("pw"))))
        .unwrap();
    finish(&mut app, task).unwrap();
    assert!(on_disk(&dir, "q").unwrap().get(&login("added")).is_some());
}

#[test]
fn a_keychain_that_was_refused_this_run_is_reported_stale_when_the_passphrase_changes() {
    let store = Arc::new(MemoryStore::holding("p"));
    let (mut app, dir) = open(true, &store);
    // The person refused the Keychain this run, then opened the vault by typing.
    store.refuse_reads();
    app.update(Keeper::lock);
    app.update(|cx| Keeper::unlock_with_keychain(cx, |_, _| {}));
    app.run_until_parked();
    let task = app.update(|cx| Keeper::try_unlock(Typed::Passphrase(secret("p")), cx));
    assert_eq!(finish(&mut app, task), Tried::Opened);

    let task = app
        .update(|cx| Keeper::change_passphrase(secret("p"), secret("q"), cx))
        .unwrap();
    let done = finish(&mut app, task).unwrap();
    // The item the person refused to hand over is not written over, and the call says so.
    assert_eq!(store.held().as_deref(), Some("p"));
    assert_eq!(done.stale.len(), 1, "{done:?}");
    assert!(done.stale[0].contains("Keychain"));
    assert!(on_disk(&dir, "q").is_ok());
}

/// Every transition the keeper announces from now on.
fn watch_transitions(app: &mut gpui::TestApp) -> Rc<RefCell<Vec<VaultTransition>>> {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&seen);
    app.update(|cx| Keeper::subscribe(cx, move |t, _| log.borrow_mut().push(t)));
    seen
}

#[test]
fn a_passphrase_change_that_finishes_after_a_lock_leaves_the_vault_locked() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, dir) = open(true, &store);
    let task = app.update(|cx| Keeper::set_pin("1234".into(), cx)).unwrap();
    finish(&mut app, task).unwrap();
    let seen = watch_transitions(&mut app);
    // The lock lands while the change runs.
    let task = app.update(|cx| {
        let task = Keeper::change_passphrase(secret("p"), secret("q"), cx).unwrap();
        Keeper::lock(cx);
        task
    });
    let done = finish(&mut app, task).unwrap();
    // The vault stays locked, announced as locked once and never as unlocked after it.
    assert_eq!(app.update(|cx| Keeper::len(cx)), None);
    assert!(app.update(|cx| Keeper::locked(cx)));
    assert_eq!(*seen.borrow(), vec![VaultTransition::Locked]);
    // Everything else the change does still happens: the new passphrase is on disk, the
    // Keychain item holds it, the PIN's sealed copy is gone.
    assert_eq!(
        done,
        Rekeyed {
            pin_removed: true,
            stale: Vec::new()
        }
    );
    assert!(on_disk(&dir, "p").is_err() && on_disk(&dir, "q").is_ok());
    assert_eq!(store.held().as_deref(), Some("q"));
    assert!(!pin_set(&mut app) && !store.holds_pin_blob());
    // And what the Keychain holds opens it.
    app.update(|cx| Keeper::unlock_with_keychain(cx, |_, _| {}));
    app.run_until_parked();
    assert_eq!(app.update(|cx| Keeper::len(cx)), Some(1));
}

#[test]
fn an_unlock_that_read_the_file_before_a_dropped_passphrase_change_is_not_kept() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, dir) = open(true, &store);
    // What an unlock reads from the file while the old passphrase still opens it.
    let read_before_the_change = on_disk(&dir, "p").unwrap();
    // The change begins and a lock lands; that unlock began after the lock.
    let (change, unlock_began) = app.update(|cx| {
        let change = Keeper::change_passphrase(secret("p"), secret("q"), cx).unwrap();
        Keeper::lock(cx);
        (change, cx.global::<Keeper>().locks)
    });
    // The change ends first and leaves the vault locked; then the unlock ends.
    finish(&mut app, change).unwrap();
    assert!(on_disk(&dir, "q").is_ok());
    let answer = app.update(|cx| {
        Keeper::unlock_done(
            vault_pin::Outcome::Opened(read_before_the_change),
            unlock_began,
            cx,
        )
    });
    // Kept, it would seal the file under the old passphrase again at the next write.
    assert_eq!(app.update(|cx| Keeper::len(cx)), None);
    assert_ne!(answer, Answer::Opened);
}

#[test]
fn a_passphrase_change_replaces_a_vault_opened_again_while_it_ran() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, dir) = open(false, &store);
    let task = app.update(|cx| {
        let task = Keeper::change_passphrase(secret("p"), secret("q"), cx).unwrap();
        // Locked, then opened again by the person under the old passphrase, before the file
        // was re-sealed: the vault the keeper holds must carry the new passphrase from here on.
        Keeper::lock(cx);
        Keeper::put(vault_with("saved"), cx);
        task
    });
    finish(&mut app, task).unwrap();
    assert_eq!(app.update(|cx| Keeper::len(cx)), Some(1));
    let task = app
        .update(|cx| Keeper::change(cx, |v| v.set(login("added"), secret("pw"))))
        .unwrap();
    finish(&mut app, task).unwrap();
    assert!(on_disk(&dir, "q").unwrap().get(&login("added")).is_some());
}

/// A keeper over a settings folder with no vault in it yet.
fn no_vault_yet() -> (gpui::TestApp, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = gpui::TestApp::new();
    let store = Arc::new(MemoryStore::default()) as Arc<dyn CredentialStore>;
    let path = dir.path().join("vault.age");
    app.update(|cx| Keeper::install_at_with_store(path, false, store, cx));
    (app, dir)
}

#[test]
fn a_new_vault_is_written_and_kept_open() {
    let (mut app, dir) = no_vault_yet();
    let seen = watch_transitions(&mut app);
    let task = app.update(|cx| Keeper::create(secret("n"), cx)).unwrap();
    finish(&mut app, task).unwrap();
    assert!(on_disk(&dir, "n").is_ok());
    assert_eq!(app.update(|cx| Keeper::len(cx)), Some(0));
    assert_eq!(*seen.borrow(), vec![VaultTransition::Unlocked]);
}

#[test]
fn a_new_vault_whose_write_ends_after_a_lock_is_saved_and_stays_locked() {
    let (mut app, dir) = no_vault_yet();
    let seen = watch_transitions(&mut app);
    let task = app.update(|cx| {
        let task = Keeper::create(secret("n"), cx).unwrap();
        Keeper::lock(cx);
        task
    });
    finish(&mut app, task).unwrap();
    assert!(on_disk(&dir, "n").is_ok());
    assert_eq!(app.update(|cx| Keeper::len(cx)), None);
    assert!(app.update(|cx| Keeper::locked(cx)));
    assert!(seen.borrow().is_empty());
}

/// A caller that does not wait for the task still gets all of the call.
#[test]
fn a_task_dropped_at_once_still_finishes_the_call() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, dir) = open(true, &store);
    app.update(|cx| {
        drop(Keeper::change(cx, |v| v.set(login("added"), secret("pw"))));
        drop(Keeper::set_pin("1234".into(), cx).unwrap());
    });
    app.run_until_parked();
    assert!(on_disk(&dir, "p").unwrap().get(&login("added")).is_some());
    assert!(pin_set(&mut app) && store.holds_pin_blob());

    app.update(|cx| {
        drop(Keeper::change_passphrase(secret("p"), secret("q"), cx).unwrap());
    });
    app.run_until_parked();
    assert!(on_disk(&dir, "q").is_ok());
    assert_eq!(store.held().as_deref(), Some("q"));
    assert!(!pin_set(&mut app) && !store.holds_pin_blob());
    assert_eq!(app.update(|cx| Keeper::len(cx)), Some(2));
}
