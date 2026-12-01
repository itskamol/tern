#![allow(clippy::unwrap_used)]
//! Opening and locking the keeper's vault (`need_vault`, `try_unlock`, and the lock the OS
//! signals ask for), against a keeper over a temp vault file.
use tern_ssh::SecretString;
use tern_vault::Vault;

use super::tests::{has, keeper, login, vault_with};
use super::*;

/// What the OS notification does, minus the OS: a cause on the channel reaches the UI
/// thread and the keeper ends up locked. Real sleep and screen lock cannot be driven in CI.
#[test]
fn a_sleep_signal_locks_the_open_vault() {
    use crate::lock_on_sleep::{self, Cause};
    let (mut app, _dir) = keeper(Some(vault_with("a")));
    let (tx, rx) = async_channel::unbounded();
    app.update(|cx| {
        lock_on_sleep::listen(rx, cx, |_, cx| {
            lock_on_sleep::lock(true, cx);
        })
    });
    assert!(has(&mut app, "a"));
    tx.send_blocking(Cause::Sleep).unwrap();
    app.run_until_parked();
    assert!(!has(&mut app, "a"));
    assert_eq!(app.update(|cx| Keeper::len(cx)), None);
    // A second signal (sleep and the screen lock arrive together) finds nothing to lock.
    app.update(|cx| {
        assert!(!lock_on_sleep::lock(true, cx));
    });
}

#[test]
fn with_the_setting_off_a_signal_leaves_the_vault_open() {
    use crate::lock_on_sleep;
    let (mut app, _dir) = keeper(Some(vault_with("a")));
    app.update(|cx| assert!(!lock_on_sleep::lock(false, cx)));
    assert!(has(&mut app, "a"));
}

/// The lock lands right after a store was asked for, before the background write ran:
/// `persist` took its own copy, so the secret still reaches the disk.
#[test]
fn locking_during_a_store_does_not_lose_the_write() {
    use crate::lock_on_sleep;
    let (mut app, dir) = keeper(Some(vault_with("a")));
    // Above any ticket the other tests use, so the shared write counter lets this one through.
    app.update(|cx| cx.global_mut::<Keeper>().ticket = 500_000);
    let task = app
        .update(|cx| {
            let task = Keeper::store(login("b"), SecretString::from("pw".to_owned()), cx);
            assert!(lock_on_sleep::lock(true, cx));
            task
        })
        .unwrap();
    assert!(!has(&mut app, "b"));
    let saved = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot = saved.clone();
    app.update(|cx| {
        cx.spawn(async move |_| *slot.borrow_mut() = Some(task.await))
            .detach();
    });
    app.run_until_parked();
    assert_eq!(*saved.borrow(), Some(Ok(())));
    let reopened = Vault::unlock(
        &dir.path().join("vault.age"),
        SecretString::from("p".to_owned()),
    );
    let reopened = reopened.unwrap();
    assert!(reopened.get(&login("a")).is_some() && reopened.get(&login("b")).is_some());
}

/// The Mac sleeps while a Keychain read is still running (its system dialog may be on screen
/// for minutes): the read must not open the vault once it returns, as the lock asked for it to
/// stay shut. What waited for it still runs, and finds the vault locked.
#[test]
fn a_keychain_read_running_when_the_mac_sleeps_does_not_reopen_the_vault() {
    use crate::keeper_gate::{Need, Read};
    use crate::lock_on_sleep;
    let (mut app, dir) = keeper(None);
    vault_with("a").save(&dir.path().join("vault.age")).unwrap();
    let ran = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = ran.clone();
    app.update(|cx| {
        let k = cx.global_mut::<Keeper>();
        let need = k.gate.need(
            true,
            true,
            Box::new(move |cx: &mut gpui::App, _| {
                seen.set(Keeper::locked(cx));
            }),
        );
        assert_eq!(need, Need::Start);
        let since = cx.global::<Keeper>().locks;
        lock_on_sleep::lock(true, cx);
        Keeper::keychain_done(
            Read {
                vault: Some(vault_with("a")),
                refused: false,
            },
            since,
            cx,
        );
    });
    assert!(!has(&mut app, "a"));
    assert!(ran.get(), "the waiter ran and saw the vault locked");
}

/// Runs `try_unlock` to the end and returns what it said.
fn try_unlock(app: &mut gpui::TestApp, typed: Typed) -> Tried {
    let said = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot = said.clone();
    app.update(|cx| {
        let task = Keeper::try_unlock(typed, cx);
        cx.spawn(async move |_| *slot.borrow_mut() = Some(task.await))
            .detach();
    });
    app.run_until_parked();
    said.borrow_mut().take().unwrap()
}

fn passphrase(p: &str) -> Typed {
    Typed::Passphrase(SecretString::from(p.to_owned()))
}

#[test]
fn a_need_asks_for_the_pin_while_one_is_set_else_the_passphrase() {
    let (mut app, dir) = keeper(None);
    vault_with("a").save(&dir.path().join("vault.age")).unwrap();
    let need = |app: &mut gpui::TestApp| app.update(|cx| Keeper::need_vault(cx, 7, |_, _, _| {}));
    assert_eq!(
        need(&mut app),
        Pending::Now(Opening::Ask(Ask::Passphrase), 7)
    );
    app.update(|cx| cx.global_mut::<Keeper>().pin = true);
    assert_eq!(need(&mut app), Pending::Now(Opening::Ask(Ask::Pin), 7));
    // A wiped PIN is forgotten: the next need goes straight to the passphrase.
    app.update(|cx| Keeper::unlock_done(vault_pin::Outcome::Wiped, 0, cx));
    assert_eq!(
        need(&mut app),
        Pending::Now(Opening::Ask(Ask::Passphrase), 7)
    );
    app.update(|cx| Keeper::adopt(vault_with("a"), cx));
    assert_eq!(need(&mut app), Pending::Now(Opening::Open, 7));
}

#[test]
fn a_typed_passphrase_opens_the_vault_for_every_tab() {
    let (mut app, dir) = keeper(None);
    vault_with("a").save(&dir.path().join("vault.age")).unwrap();
    assert_eq!(
        try_unlock(&mut app, passphrase("wrong")),
        Tried::Failed("Wrong vault passphrase.".into())
    );
    assert!(!has(&mut app, "a"));
    assert_eq!(try_unlock(&mut app, passphrase("p")), Tried::Opened);
    assert!(has(&mut app, "a"));
}

/// Another tab opened the vault and saved to it while this unlock ran: the open one stays.
#[test]
fn an_unlock_never_replaces_a_vault_opened_meanwhile() {
    let (mut app, dir) = keeper(None);
    vault_with("a").save(&dir.path().join("vault.age")).unwrap();
    app.update(|cx| Keeper::adopt(vault_with("typed-elsewhere"), cx));
    assert_eq!(try_unlock(&mut app, passphrase("p")), Tried::Opened);
    assert!(has(&mut app, "typed-elsewhere") && !has(&mut app, "a"));
}

#[test]
fn an_unlock_that_outlives_a_lock_leaves_the_vault_shut() {
    let (mut app, dir) = keeper(None);
    vault_with("a").save(&dir.path().join("vault.age")).unwrap();
    let said = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot = said.clone();
    app.update(|cx| {
        let task = Keeper::try_unlock(passphrase("p"), cx);
        Keeper::lock(cx);
        cx.spawn(async move |_| *slot.borrow_mut() = Some(task.await))
            .detach();
    });
    app.run_until_parked();
    assert!(matches!(said.borrow().as_ref(), Some(Tried::Failed(_))));
    assert!(!has(&mut app, "a"));
}

/// A need that arrives while the Keychain read runs must keep its work (a server's password
/// prompt, whose reply closes the login if dropped) and get it back when the read answers,
/// also when the read did not open the vault and the person is asked next.
#[test]
fn work_waiting_on_a_keychain_read_is_handed_back_when_it_answers() {
    use crate::keeper_gate::{Need, Read};
    let (mut app, dir) = keeper(None);
    vault_with("a").save(&dir.path().join("vault.age")).unwrap();
    let got = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = got.clone();
    app.update(|cx| {
        // A read is already running, as the first need of the run started it.
        let k = cx.global_mut::<Keeper>();
        k.keychain = true;
        assert_eq!(
            k.gate.need(true, true, Box::new(|_: &mut gpui::App, _| {})),
            Need::Start
        );
        let need = Keeper::need_vault(cx, "prompt", move |opening, work, cx| {
            sink.borrow_mut().push((opening, work, Keeper::locked(cx)));
        });
        assert_eq!(need, Pending::Waiting);
        assert!(
            got.borrow().is_empty(),
            "held, not run, while the read runs"
        );
        let since = cx.global::<Keeper>().locks;
        Keeper::keychain_done(
            Read {
                vault: None,
                refused: true,
            },
            since,
            cx,
        );
    });
    assert_eq!(
        *got.borrow(),
        [(Opening::Ask(Ask::Passphrase), "prompt", true)]
    );
}

/// Regression test for the production crash `cannot update tern::shell::Shell while it is already
/// being updated`: `Shell` subscribes to `Keeper` transitions via `weak_shell.update(...)`, and
/// `Shell` itself calls `Keeper::lock` (Lock now, the Mac sleeping or its screen locking) and
/// `Keeper::adopt` (save connection) from inside an active `Entity<Shell>::update`, and a vault
/// handed back there (`Keeper::put`) announces itself the same way.
#[test]
fn transitions_triggered_inside_a_subscribed_entity_update_do_not_reenter_the_entity() {
    struct Subscribed {
        seen: Vec<(VaultTransition, bool)>,
    }

    let (mut app, _dir) = keeper(Some(vault_with("a")));
    let entity = app.update(|cx| {
        cx.new(|cx| {
            let weak = cx.weak_entity();
            Keeper::subscribe(cx, move |transition, cx| {
                let _ = weak.update(cx, |s: &mut Subscribed, cx| {
                    s.seen.push((transition, Keeper::len(cx).is_some()));
                });
            });
            Subscribed { seen: Vec::new() }
        })
    });

    // As `Shell::lock_vault` (Lock now) and `Shell::lock_vault_for` (the Mac sleeps) do.
    app.update(|cx| {
        entity.update(cx, |_, cx| {
            assert!(Keeper::lock(cx));
        });
    });
    assert_eq!(
        app.update(|cx| entity.read(cx).seen.clone()),
        vec![(VaultTransition::Locked, false)]
    );

    // As a vault handed back inside the update does (`Keeper::put`).
    app.update(|cx| {
        entity.update(cx, |_, cx| {
            Keeper::put(vault_with("b"), cx);
        });
    });
    assert_eq!(
        app.update(|cx| entity.read(cx).seen.clone()),
        vec![
            (VaultTransition::Locked, false),
            (VaultTransition::Unlocked, true),
        ]
    );

    // Rapid Lock -> Adopt -> Lock inside one update preserves transition order and lets
    // subscribers see the actual current vault state when deferred callbacks flush.
    app.update(|cx| {
        entity.update(cx, |_, cx| {
            assert!(Keeper::lock(cx));
            Keeper::adopt(vault_with("c"), cx);
            assert!(Keeper::lock(cx));
        });
    });
    assert_eq!(
        app.update(|cx| entity.read(cx).seen.clone()),
        vec![
            (VaultTransition::Locked, false),
            (VaultTransition::Unlocked, true),
            (VaultTransition::Locked, false),
            (VaultTransition::Unlocked, false),
            (VaultTransition::Locked, false),
        ]
    );
}

#[test]
fn keychain_refusal_delivers_ask_without_recall_and_explicit_retry_reads_again() {
    use crate::keeper_gate::Load;
    use std::sync::{Arc, Mutex};

    struct ScriptedStore {
        refuse: Mutex<bool>,
        reads: Mutex<usize>,
        passphrase: SecretString,
    }

    impl CredentialStore for ScriptedStore {
        fn read_passphrase(&self) -> Load {
            *self.reads.lock().unwrap() += 1;
            if *self.refuse.lock().unwrap() {
                Load::Refused
            } else {
                Load::Found(self.passphrase.clone())
            }
        }
        fn store_passphrase(&self, _: &SecretString) -> Result<(), String> {
            Ok(())
        }
        fn delete_passphrase(&self) -> Result<(), String> {
            Ok(())
        }
        fn store_pin_blob(&self, _: &[u8]) -> Result<(), String> {
            Ok(())
        }
        fn load_pin_blob(&self) -> Option<Vec<u8>> {
            None
        }
        fn delete_pin_blob(&self) -> Result<(), String> {
            Ok(())
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault.age");
    vault_with("alpha").save(&path).unwrap();
    let store = Arc::new(ScriptedStore {
        refuse: Mutex::new(true),
        reads: Mutex::new(0),
        passphrase: SecretString::from("p".to_owned()),
    });

    let mut app = gpui::TestApp::new();
    let got = std::rc::Rc::new(std::cell::RefCell::new(None));
    let sink = got.clone();
    app.update(|cx| {
        Keeper::install_at_with_store(path.clone(), true, Arc::clone(&store) as _, cx);
        let need = Keeper::need_vault(cx, "login", move |opening, work, _| {
            *sink.borrow_mut() = Some((opening, work));
        });
        assert_eq!(need, Pending::Waiting);
    });
    app.run_until_parked();
    assert_eq!(
        *got.borrow(),
        Some((Opening::Ask(Ask::Passphrase), "login"))
    );
    assert_eq!(*store.reads.lock().unwrap(), 1);

    // Explicit retry hits the credential store again and opens the vault when allowed.
    *store.refuse.lock().unwrap() = false;
    let retried = std::rc::Rc::new(std::cell::Cell::new(false));
    let retried_flag = retried.clone();
    app.update(|cx| {
        assert!(Keeper::unlock_with_keychain(cx, move |cx, refused| {
            assert!(!refused);
            retried_flag.set(Keeper::len(cx).is_some());
        }));
    });
    app.run_until_parked();
    assert!(retried.get());
    assert_eq!(*store.reads.lock().unwrap(), 2);
}

#[test]
fn separate_keeper_instances_keep_independent_write_tickets() {
    let (mut app_a, dir_a) = keeper(Some(vault_with("a")));
    let (mut app_b, dir_b) = keeper(Some(vault_with("b")));

    // Bump instance A's ticket high; instance B starts at 0 and must still write its own file.
    app_a.update(|cx| cx.global_mut::<Keeper>().ticket = 10_000);
    let _task_a = app_a
        .update(|cx| Keeper::store(login("a2"), SecretString::from("pw".to_owned()), cx))
        .unwrap();
    let _task_b = app_b
        .update(|cx| Keeper::store(login("b2"), SecretString::from("pw".to_owned()), cx))
        .unwrap();
    app_a.run_until_parked();
    app_b.run_until_parked();

    let va = Vault::unlock(
        &dir_a.path().join("vault.age"),
        SecretString::from("p".to_owned()),
    )
    .unwrap();
    let vb = Vault::unlock(
        &dir_b.path().join("vault.age"),
        SecretString::from("p".to_owned()),
    )
    .unwrap();
    assert!(va.get(&login("a2")).is_some());
    assert!(vb.get(&login("b2")).is_some());
}
