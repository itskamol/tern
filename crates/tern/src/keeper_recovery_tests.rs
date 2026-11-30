#![allow(clippy::unwrap_used)]
//! The keeper's recovery of the vault passphrase, from outside: every answer of an unlock
//! attempt, in the order tern asks, against an in-memory credential store so the real Keychain
//! is never reached.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use tern_ssh::SecretString;

use super::tests::{login, vault_with};
use super::*;
use crate::keeper_store::MemoryStore;
use crate::vault_pin::WIPED;

/// A keeper over a saved vault (passphrase `p`, one login) and `store`, locked.
fn locked(keychain: bool, store: &Arc<MemoryStore>) -> (gpui::TestApp, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault.age");
    vault_with("saved").save(&path).unwrap();
    let mut app = gpui::TestApp::new();
    let store = Arc::clone(store) as Arc<dyn CredentialStore>;
    app.update(|cx| Keeper::install_at_with_store(path, keychain, store, cx));
    (app, dir)
}

/// One need for the vault, run until the Keychain read (if any) answers: what it came to.
fn need(app: &mut gpui::TestApp) -> Opening {
    let said = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&said);
    let now = app.update(|cx| {
        Keeper::need_vault(cx, (), move |opening, (), _| {
            *slot.borrow_mut() = Some(opening);
        })
    });
    app.run_until_parked();
    match now {
        Pending::Now(opening, ()) => opening,
        Pending::Waiting => said.borrow_mut().take().unwrap(),
    }
}

fn typed(app: &mut gpui::TestApp, typed: Typed) -> Tried {
    let said = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&said);
    app.update(|cx| {
        let task = Keeper::try_unlock(typed, cx);
        cx.spawn(async move |_| *slot.borrow_mut() = Some(task.await))
            .detach();
    });
    app.run_until_parked();
    said.borrow_mut().take().unwrap()
}

fn pin(digits: &str) -> Typed {
    Typed::Pin(digits.to_owned())
}

fn passphrase(text: &str) -> Typed {
    Typed::Passphrase(SecretString::from(text.to_owned()))
}

/// Sets PIN `1234` from an open vault, then locks it, as a person who set one and came back.
fn with_pin_set(app: &mut gpui::TestApp) {
    app.update(|cx| {
        Keeper::put(vault_with("saved"), cx);
        let task = Keeper::set_pin("1234".into(), cx).unwrap();
        cx.spawn(async move |cx| {
            task.await.unwrap();
            cx.update(Keeper::pin_stored);
        })
        .detach();
    });
    app.run_until_parked();
    app.update(Keeper::lock);
}

#[test]
fn a_stored_passphrase_opens_the_vault_at_the_first_need_and_is_not_read_again() {
    let store = Arc::new(MemoryStore::holding("p"));
    let (mut app, _dir) = locked(true, &store);
    assert_eq!(need(&mut app), Opening::Open);
    assert!(has_saved(&mut app));
    assert_eq!(store.reads(), 1);
    app.update(Keeper::lock);
    // The one automatic attempt of this run is spent: the person is asked from now on.
    assert_eq!(need(&mut app), Opening::Ask(Ask::Passphrase));
    assert_eq!(store.reads(), 1);
}

#[test]
fn a_stale_or_missing_passphrase_says_nothing_and_asks_the_person() {
    for store in [
        MemoryStore::holding("changed elsewhere"),
        MemoryStore::default(),
    ] {
        let store = Arc::new(store);
        let (mut app, _dir) = locked(true, &store);
        assert_eq!(need(&mut app), Opening::Ask(Ask::Passphrase));
        assert!(!has_saved(&mut app));
    }
}

#[test]
fn a_refused_keychain_asks_the_person_and_is_not_written_over() {
    let store = Arc::new(MemoryStore::holding("old"));
    store.refuse_reads();
    let (mut app, _dir) = locked(true, &store);
    assert_eq!(need(&mut app), Opening::Ask(Ask::Passphrase));
    // The person types the passphrase; opening it must not replace the item they refused to hand over.
    assert_eq!(typed(&mut app, passphrase("p")), Tried::Opened);
    assert_eq!(store.held().as_deref(), Some("old"));
}

#[test]
fn with_a_pin_set_the_pin_is_asked_first_and_a_stale_keychain_does_not_change_that() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, _dir) = locked(true, &store);
    with_pin_set(&mut app);
    // The passphrase was changed elsewhere since the item was written.
    let stale = SecretString::from("changed elsewhere".to_owned());
    store.store_passphrase(&stale).unwrap();
    assert_eq!(need(&mut app), Opening::Ask(Ask::Pin));
    assert_eq!(store.reads(), 1, "the Keychain was tried first, as today");
}

#[test]
fn a_right_pin_opens_the_vault_and_a_wrong_one_asks_for_the_pin_again() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, _dir) = locked(false, &store);
    with_pin_set(&mut app);
    assert_eq!(
        typed(&mut app, pin("0000")),
        Tried::Again {
            ask: Ask::Pin,
            message: "Wrong PIN, 4 tries left.".into()
        }
    );
    assert!(!has_saved(&mut app));
    assert_eq!(typed(&mut app, pin("1234")), Tried::Opened);
    assert!(has_saved(&mut app));
}

#[test]
fn the_fifth_wrong_pin_wipes_it_and_the_passphrase_is_asked_from_then_on() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, _dir) = locked(false, &store);
    with_pin_set(&mut app);
    for _ in 0..4 {
        assert!(matches!(
            typed(&mut app, pin("0000")),
            Tried::Again { ask: Ask::Pin, .. }
        ));
    }
    assert_eq!(
        typed(&mut app, pin("0000")),
        Tried::Again {
            ask: Ask::Passphrase,
            message: WIPED.into()
        }
    );
    assert!(!store.holds_pin_blob());
    assert_eq!(need(&mut app), Opening::Ask(Ask::Passphrase));
    assert!(matches!(
        typed(&mut app, pin("1234")),
        Tried::Again {
            ask: Ask::Passphrase,
            ..
        }
    ));
}

#[test]
fn a_typed_passphrase_opens_the_vault_or_says_why_not() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, _dir) = locked(false, &store);
    assert_eq!(
        typed(&mut app, passphrase("nope")),
        Tried::Failed("Wrong vault passphrase.".into())
    );
    assert!(!has_saved(&mut app));
    assert_eq!(typed(&mut app, passphrase("p")), Tried::Opened);
    assert!(has_saved(&mut app));
}

/// ADR 0003: an Agent's request reads what is open and never starts a Keychain read. Only a
/// need (a login) or the person's own unlock action does; nothing here is either.
#[test]
fn nothing_but_a_need_or_a_persons_unlock_reads_the_keychain() {
    let store = Arc::new(MemoryStore::holding("p"));
    let (mut app, _dir) = locked(true, &store);
    app.update(|cx| {
        assert!(Keeper::locked(cx) && Keeper::exists(cx));
        assert!(Keeper::lookup(&login("saved"), cx).is_none());
        assert!(Keeper::keys(cx).is_none() && Keeper::len(cx).is_none());
        assert!(Keeper::snapshot(cx).is_none());
    });
    assert!(matches!(
        typed(&mut app, passphrase("nope")),
        Tried::Failed(_)
    ));
    assert!(matches!(typed(&mut app, pin("1234")), Tried::Again { .. }));
    app.run_until_parked();
    assert_eq!(store.reads(), 0);
    assert!(!app.update(|cx| Keeper::keychain_attempted(cx)));
    // The person's own action does read it, once.
    assert!(app.update(|cx| Keeper::unlock_with_keychain(cx, |_, _| {})));
    app.run_until_parked();
    assert_eq!(store.reads(), 1);
    assert!(has_saved(&mut app));
}

fn has_saved(app: &mut gpui::TestApp) -> bool {
    super::tests::has(app, "saved")
}
