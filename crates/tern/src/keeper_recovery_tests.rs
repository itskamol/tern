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
use crate::keeper_unlock::Why;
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
    Opening::from(attempt(app, None))
}

/// One unlock attempt to its end: `typed` is what the person typed, or nothing yet.
fn attempt(app: &mut gpui::TestApp, typed: Option<Typed>) -> Answer {
    let said = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&said);
    app.update(|cx| {
        let task = Keeper::attempt(typed, cx);
        cx.spawn(async move |_| *slot.borrow_mut() = Some(task.await))
            .detach();
    });
    app.run_until_parked();
    said.borrow_mut().take().unwrap()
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
        cx.spawn(async move |_| task.await.unwrap()).detach();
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

fn ask_pin(left: u32, wrong: bool) -> Answer {
    Answer::AskPin { left, wrong }
}

fn ask_passphrase(why: Option<Why>) -> Answer {
    Answer::AskPassphrase { why }
}

#[test]
fn the_attempt_opens_with_what_is_stored_or_what_is_typed() {
    let store = Arc::new(MemoryStore::holding("p"));
    let (mut app, _dir) = locked(true, &store);
    assert_eq!(attempt(&mut app, None), Answer::Opened);
    assert!(has_saved(&mut app));
    // Open already: nothing is asked and the Keychain is not read again.
    assert_eq!(attempt(&mut app, None), Answer::Opened);
    assert_eq!(store.reads(), 1);

    let store = Arc::new(MemoryStore::default());
    let (mut app, _dir) = locked(false, &store);
    assert_eq!(attempt(&mut app, Some(passphrase("p"))), Answer::Opened);
    assert!(has_saved(&mut app));
    let (mut app, _dir) = locked(false, &store);
    with_pin_set(&mut app);
    assert_eq!(attempt(&mut app, Some(pin("1234"))), Answer::Opened);
    assert_eq!(store.reads(), 0, "a typed secret never reads the Keychain");
}

#[test]
fn the_pin_is_asked_first_with_the_tries_left_and_whether_the_last_was_wrong() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, _dir) = locked(false, &store);
    assert_eq!(attempt(&mut app, None), ask_passphrase(None));
    with_pin_set(&mut app);
    assert_eq!(attempt(&mut app, None), ask_pin(5, false));
    assert_eq!(attempt(&mut app, Some(pin("0000"))), ask_pin(4, true));
    assert_eq!(attempt(&mut app, Some(pin("0000"))), ask_pin(3, true));
    // Asked again later, the count is the one kept beside the vault, not a fresh five.
    assert_eq!(attempt(&mut app, None), ask_pin(3, false));
    assert_eq!(attempt(&mut app, Some(pin("1234"))), Answer::Opened);
}

#[test]
fn a_used_up_or_gone_pin_asks_for_the_passphrase_with_the_reason() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, _dir) = locked(false, &store);
    with_pin_set(&mut app);
    for left in [4, 3, 2, 1] {
        assert_eq!(attempt(&mut app, Some(pin("0000"))), ask_pin(left, true));
    }
    let used_up = attempt(&mut app, Some(pin("0000")));
    assert_eq!(used_up, ask_passphrase(Some(Why::PinUsedUp)));
    assert_eq!(used_up.message().as_deref(), Some(WIPED));
    assert_eq!(attempt(&mut app, None), ask_passphrase(None));

    // The sealed copy went missing behind our back: the PIN is off.
    let store = Arc::new(MemoryStore::default());
    let (mut app, _dir) = locked(false, &store);
    with_pin_set(&mut app);
    store.delete_pin_blob().unwrap();
    let gone = attempt(&mut app, Some(pin("1234")));
    assert_eq!(gone, ask_passphrase(Some(Why::PinOff)));
    assert_eq!(
        gone.message().as_deref(),
        Some("PIN unlock is off; use your passphrase.")
    );
}

#[test]
fn a_wrong_passphrase_asks_for_the_passphrase_again() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, _dir) = locked(false, &store);
    let wrong = attempt(&mut app, Some(passphrase("nope")));
    assert_eq!(wrong, ask_passphrase(Some(Why::WrongPassphrase)));
    assert_eq!(wrong.message().as_deref(), Some("Wrong vault passphrase."));
    assert!(!has_saved(&mut app));
}

#[test]
fn a_refused_keychain_is_said_and_tern_s_own_question_comes_next() {
    let store = Arc::new(MemoryStore::holding("p"));
    store.refuse_reads();
    let (mut app, _dir) = locked(true, &store);
    let refused = attempt(&mut app, None);
    assert_eq!(refused, ask_passphrase(Some(Why::KeychainRefused)));
    assert!(
        refused
            .message()
            .is_some_and(|m| m.ends_with("access was cancelled or unavailable."))
    );
    // With a PIN set, the PIN is what tern asks, as it always did.
    let store = Arc::new(MemoryStore::default());
    let (mut app, _dir) = locked(true, &store);
    with_pin_set(&mut app);
    store.refuse_reads();
    assert_eq!(attempt(&mut app, None), ask_pin(5, false));
}

/// One person's click on the Keychain button, to its end.
fn click(app: &mut gpui::TestApp) -> Answer {
    let said = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&said);
    app.update(|cx| {
        let task = Keeper::attempt_by_click(cx);
        cx.spawn(async move |_| *slot.borrow_mut() = Some(task.await))
            .detach();
    });
    app.run_until_parked();
    said.borrow_mut().take().unwrap()
}

#[test]
fn a_click_says_what_its_own_read_came_to_not_what_an_earlier_one_did() {
    let store = Arc::new(MemoryStore::holding("p"));
    store.refuse_reads();
    let (mut app, _dir) = locked(true, &store);
    assert_eq!(click(&mut app), ask_passphrase(Some(Why::ClickRefused)));
    // Allowed this time, but the item is gone: that is not a refusal.
    store.allow_reads();
    store.delete_passphrase().unwrap();
    let said = click(&mut app);
    assert_eq!(said, ask_passphrase(Some(Why::ClickFoundNothing)));
    assert!(said.retry_by_click());
    // A stale item says the same, and an item that opens the vault opens it.
    store
        .store_passphrase(&SecretString::from("changed".to_owned()))
        .unwrap();
    assert_eq!(
        click(&mut app),
        ask_passphrase(Some(Why::ClickFoundNothing))
    );
    store
        .store_passphrase(&SecretString::from("p".to_owned()))
        .unwrap();
    assert_eq!(click(&mut app), Answer::Opened);
    assert!(has_saved(&mut app));
    assert_eq!(store.reads(), 4);
}

#[test]
fn a_click_with_a_pin_set_names_the_keychain_and_does_not_ask_the_pin() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, _dir) = locked(true, &store);
    with_pin_set(&mut app);
    store.refuse_reads();
    assert_eq!(click(&mut app), ask_passphrase(Some(Why::ClickRefused)));
    // Nothing that is not a click moves the answer: the attempt asks the PIN, as it always did.
    assert_eq!(attempt(&mut app, None), ask_pin(5, false));
}

#[test]
fn a_vault_that_cannot_be_read_or_was_locked_meanwhile_cannot_be_opened() {
    let store = Arc::new(MemoryStore::default());
    let (mut app, dir) = locked(false, &store);
    let unreadable = std::fs::write(dir.path().join("vault.age"), b"not a vault");
    unreadable.unwrap();
    let said = attempt(&mut app, Some(passphrase("p")));
    assert!(
        matches!(&said, Answer::CannotOpen(why) if why.starts_with("Vault unavailable")),
        "{said:?}"
    );

    let (mut app, _dir) = locked(false, &store);
    let said = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&said);
    app.update(|cx| {
        let task = Keeper::attempt(Some(passphrase("p")), cx);
        Keeper::lock(cx);
        cx.spawn(async move |_| *slot.borrow_mut() = Some(task.await))
            .detach();
    });
    app.run_until_parked();
    assert_eq!(
        said.borrow_mut().take(),
        Some(Answer::CannotOpen(
            "The vault was locked meanwhile; try again.".into()
        ))
    );
    assert!(!has_saved(&mut app));
}

#[test]
fn messages_say_how_many_tries_are_left_and_nothing_when_nothing_went_wrong() {
    assert_eq!(
        ask_pin(4, true).message().as_deref(),
        Some("Wrong PIN, 4 tries left.")
    );
    assert_eq!(
        ask_pin(1, true).message().as_deref(),
        Some("Wrong PIN, 1 try left.")
    );
    assert_eq!(ask_pin(5, false).message(), None);
    assert_eq!(ask_passphrase(None).message(), None);
    assert_eq!(Answer::Opened.message(), None);
}

fn has_saved(app: &mut gpui::TestApp) -> bool {
    super::tests::has(app, "saved")
}
