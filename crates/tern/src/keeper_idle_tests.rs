#![allow(clippy::unwrap_used)]
//! The keeper's idle lock with no window: a test app with the keeper, the Activity log and the
//! Agent coordinator, and time moved by the app's own clock (`advance_clock`), the one the
//! keeper reads.
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{App, TestApp};

use tern_ssh::SecretString;
use tern_vault::Vault;

use super::*;
use crate::activity_log::ActivityLog;
use crate::agents::attention::{AgentAttention, AttentionCue};
use crate::agents::coordinator::AgentCoordinator;
use crate::decision_center::DecisionCenter;
use crate::keeper_store::MemoryStore;
use crate::saved_connections::SavedConnections;

#[derive(Debug)]
struct Silent;

impl AgentAttention for Silent {
    fn is_app_active(&self) -> bool {
        true
    }
    fn alert_background(&self, _: &AttentionCue) {}
}

/// An app with no window: the keeper over a temp folder, the Activity log, and the Agent
/// coordinator that stays resident.
fn windowless_app() -> (TestApp, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = TestApp::new();
    app.update(|cx| {
        Keeper::install_at_with_store(
            dir.path().join("vault.age"),
            false,
            Arc::new(MemoryStore::default()),
            cx,
        );
        ActivityLog::install(cx);
        SavedConnections::install(Some(dir.path().to_path_buf()), cx);
        let decisions = DecisionCenter::install(cx);
        AgentCoordinator::install_for_test(
            dir.path().to_path_buf(),
            None,
            decisions,
            Arc::new(Silent),
            false,
            cx,
        );
    });
    (app, dir)
}

fn minutes(n: u64) -> Duration {
    Duration::from_secs(n * 60)
}

fn now(cx: &App) -> Instant {
    cx.background_executor().now()
}

fn is_open(app: &mut TestApp) -> bool {
    app.update(|cx| Keeper::len(cx).is_some())
}

/// The vault is open and the person last pressed a key now.
fn open_vault(app: &mut TestApp, idle_minutes: u32) {
    app.update(|cx| {
        Keeper::set_lock_rule(
            LockRule {
                minutes: idle_minutes,
                on_sleep: true,
            },
            cx,
        );
        Keeper::adopt(Vault::new(SecretString::from("p".to_owned())), cx);
        Keeper::person_was_active(now(cx), cx);
    });
    app.run_until_parked();
}

#[test]
fn with_no_window_an_open_vault_locks_once_the_idle_time_has_passed() {
    let (mut app, _dir) = windowless_app();
    open_vault(&mut app, 5);
    assert!(is_open(&mut app));

    app.advance_clock(minutes(5));
    app.run_until_parked();

    assert!(!is_open(&mut app));
}

/// A keeper over a saved vault that is locked, with the Keychain opt-in on and the passphrase in
/// the (in-memory) Keychain: what a need finds when the automatic read is possible. The person
/// last pressed a key now.
fn locked_with_keychain(idle_minutes: u32) -> (TestApp, tempfile::TempDir, Arc<MemoryStore>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault.age");
    Vault::new(SecretString::from("p".to_owned()))
        .save(&path)
        .unwrap();
    let store = Arc::new(MemoryStore::holding("p"));
    let mut app = TestApp::new();
    app.update(|cx| {
        Keeper::install_at_with_store(
            path,
            true,
            Arc::clone(&store) as Arc<dyn CredentialStore>,
            cx,
        );
        ActivityLog::install(cx);
        Keeper::set_lock_rule(
            LockRule {
                minutes: idle_minutes,
                on_sleep: true,
            },
            cx,
        );
        Keeper::person_was_active(now(cx), cx);
    });
    (app, dir, store)
}

/// Runs an unlock attempt to its end and returns what it answered.
fn answer(app: &mut TestApp, attempt: impl FnOnce(&mut App) -> gpui::Task<Answer>) -> Answer {
    let said = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot = std::rc::Rc::clone(&said);
    app.update(|cx| {
        let task = attempt(cx);
        cx.spawn(async move |_| *slot.borrow_mut() = Some(task.await))
            .detach();
    });
    app.run_until_parked();
    said.borrow_mut().take().unwrap()
}

#[test]
fn once_the_idle_time_has_passed_a_need_does_not_read_the_keychain() {
    let (mut app, _dir, store) = locked_with_keychain(5);
    idle_for(&mut app, minutes(5));

    // A need for the vault with nobody at a tern window: the person is asked, nothing is read.
    assert_ne!(
        answer(&mut app, |cx| Keeper::attempt(None, cx)),
        Answer::Opened
    );
    assert_eq!(store.reads(), 0);
    assert!(!is_open(&mut app));

    // The run's one automatic read was not spent: with the person back at a window it is made.
    app.update(|cx| Keeper::person_was_active(now(cx), cx));
    assert_eq!(
        answer(&mut app, |cx| Keeper::attempt(None, cx)),
        Answer::Opened
    );
    assert_eq!(store.reads(), 1);
    assert!(is_open(&mut app));
}

#[test]
fn a_moment_before_the_idle_time_a_need_still_reads_the_keychain() {
    let (mut app, _dir, store) = locked_with_keychain(5);
    idle_for(&mut app, minutes(5) - Duration::from_nanos(1));
    assert_eq!(
        answer(&mut app, |cx| Keeper::attempt(None, cx)),
        Answer::Opened
    );
    assert_eq!(store.reads(), 1);
}

#[test]
fn with_the_idle_lock_off_a_need_reads_the_keychain_however_long_it_was_quiet() {
    let (mut app, _dir, store) = locked_with_keychain(0);
    idle_for(&mut app, minutes(600));
    assert_eq!(
        answer(&mut app, |cx| Keeper::attempt(None, cx)),
        Answer::Opened
    );
    assert_eq!(store.reads(), 1);
}

/// The vault just opened has its whole idle time: open a moment before it ends, locked at it.
fn has_a_whole_idle_time(app: &mut TestApp, idle: Duration) {
    assert!(is_open(app));
    idle_for(app, idle - Duration::from_nanos(1));
    assert!(is_open(app));
    idle_for(app, Duration::from_nanos(1));
    assert!(!is_open(app));
}

#[test]
fn a_click_on_the_keychain_button_is_the_persons_input() {
    let (mut app, _dir, store) = locked_with_keychain(5);
    idle_for(&mut app, minutes(6));
    assert_eq!(answer(&mut app, Keeper::attempt_by_click), Answer::Opened);
    assert_eq!(store.reads(), 1);
    has_a_whole_idle_time(&mut app, minutes(5));
}

#[test]
fn a_typed_passphrase_is_the_persons_input() {
    let (mut app, _dir, store) = locked_with_keychain(5);
    idle_for(&mut app, minutes(6));
    let typed = Typed::Passphrase(SecretString::from("p".to_owned()));
    assert_eq!(
        answer(&mut app, |cx| Keeper::attempt(Some(typed), cx)),
        Answer::Opened
    );
    assert_eq!(
        store.reads(),
        0,
        "what was typed opened it, not the Keychain"
    );
    has_a_whole_idle_time(&mut app, minutes(5));
}

#[test]
fn a_vault_handed_to_the_keeper_after_the_idle_time_is_locked_at_once() {
    // Nothing but the person's input to a window counts: a vault that turns up open while they
    // have been away for the idle time does not stay open.
    let (mut app, _dir) = windowless_app();
    set_rule(&mut app, 5);
    app.update(|cx| Keeper::person_was_active(now(cx), cx));
    idle_for(&mut app, minutes(6));
    app.update(|cx| Keeper::adopt(Vault::new(SecretString::from("p".to_owned())), cx));
    app.run_until_parked();
    assert!(!is_open(&mut app));
}

fn activity_texts(app: &TestApp) -> Vec<String> {
    app.read(|cx| {
        ActivityLog::global(cx)
            .read(cx)
            .entries()
            .map(|e| e.text.clone())
            .collect()
    })
}

fn set_rule(app: &mut TestApp, idle_minutes: u32) {
    app.update(|cx| {
        Keeper::set_lock_rule(
            LockRule {
                minutes: idle_minutes,
                on_sleep: true,
            },
            cx,
        );
    });
    app.run_until_parked();
}

fn timer_running(app: &mut TestApp) -> bool {
    app.update(|cx| Keeper::idle_check_running(cx))
}

fn idle_for(app: &mut TestApp, by: Duration) {
    app.advance_clock(by);
    app.run_until_parked();
}

#[test]
fn the_vault_locks_at_the_idle_time_and_not_a_moment_before() {
    let (mut app, _dir) = windowless_app();
    open_vault(&mut app, 5);

    idle_for(&mut app, minutes(5) - Duration::from_nanos(1));
    assert!(is_open(&mut app));

    idle_for(&mut app, Duration::from_nanos(1));
    assert!(!is_open(&mut app));
}

#[test]
fn with_the_idle_lock_off_the_vault_never_locks_and_no_timer_runs() {
    let (mut app, _dir) = windowless_app();
    open_vault(&mut app, 0);
    assert!(!timer_running(&mut app));

    idle_for(&mut app, Duration::from_secs(10 * 365 * 24 * 3600));

    assert!(is_open(&mut app));
    assert!(!timer_running(&mut app));
}

#[test]
fn no_timer_runs_while_the_vault_is_locked() {
    let (mut app, _dir) = windowless_app();
    set_rule(&mut app, 5);
    assert!(!timer_running(&mut app), "a rule alone starts nothing");

    open_vault(&mut app, 5);
    assert!(timer_running(&mut app));

    app.update(|cx| assert!(Keeper::lock(cx)));
    assert!(!timer_running(&mut app), "the lock ends the timer");
}

fn timers_set(app: &mut TestApp) -> u32 {
    app.update(|cx| Keeper::idle_timers_set(cx))
}

#[test]
fn a_key_press_sets_no_timer() {
    let (mut app, _dir) = windowless_app();
    // An open vault under an idle time: the one case in which a timer is set at all.
    open_vault(&mut app, 5);
    let before = timers_set(&mut app);
    for _ in 0..3 {
        app.update(|cx| Keeper::person_was_active(now(cx), cx));
    }
    assert_eq!(timers_set(&mut app), before);
    assert!(
        timer_running(&mut app),
        "the one set when the vault opened still runs"
    );
}

#[test]
fn telling_the_keeper_the_rule_it_has_sets_no_timer() {
    let (mut app, _dir) = windowless_app();
    open_vault(&mut app, 5);
    let before = timers_set(&mut app);
    set_rule(&mut app, 5);
    assert_eq!(timers_set(&mut app), before);
    set_rule(&mut app, 6);
    assert_eq!(
        timers_set(&mut app),
        before + 1,
        "a new idle time sets a new one"
    );
}

#[test]
fn a_shorter_idle_time_applies_at_once() {
    let (mut app, _dir) = windowless_app();
    open_vault(&mut app, 30);
    idle_for(&mut app, minutes(6));
    assert!(is_open(&mut app));

    set_rule(&mut app, 5);

    assert!(!is_open(&mut app), "six minutes idle is past the new five");
}

#[test]
fn a_longer_idle_time_applies_at_once() {
    let (mut app, _dir) = windowless_app();
    open_vault(&mut app, 5);
    idle_for(&mut app, minutes(4));

    set_rule(&mut app, 30);
    idle_for(&mut app, minutes(25));
    assert!(is_open(&mut app), "29 minutes idle, and the limit is 30");

    idle_for(&mut app, minutes(1));
    assert!(!is_open(&mut app));
}

#[test]
fn input_to_a_window_pushes_the_lock_back() {
    let (mut app, _dir) = windowless_app();
    open_vault(&mut app, 5);
    idle_for(&mut app, minutes(4));
    app.update(|cx| Keeper::person_was_active(now(cx), cx));

    idle_for(&mut app, minutes(4));
    assert!(is_open(&mut app), "four minutes since the last key");

    idle_for(&mut app, minutes(1));
    assert!(!is_open(&mut app), "five minutes since the last key");
}

#[test]
fn the_lock_is_said_once_in_the_activity_list_with_no_window() {
    let (mut app, _dir) = windowless_app();
    open_vault(&mut app, 5);

    idle_for(&mut app, minutes(5));
    idle_for(&mut app, minutes(60));

    assert_eq!(
        activity_texts(&app),
        ["Vault locked after 5 minutes idle"],
        "once, and nothing more while it stays locked"
    );

    // Opened again and left alone: a second lock, a second message.
    open_vault(&mut app, 5);
    idle_for(&mut app, minutes(5));
    assert_eq!(
        activity_texts(&app),
        [
            "Vault locked after 5 minutes idle",
            "Vault locked after 5 minutes idle"
        ]
    );
}

#[test]
fn a_lock_the_person_made_says_nothing_about_idleness() {
    let (mut app, _dir) = windowless_app();
    open_vault(&mut app, 5);
    app.update(|cx| assert!(Keeper::lock(cx)));

    idle_for(&mut app, minutes(60));

    assert_eq!(activity_texts(&app), Vec::<String>::new());
}

#[test]
fn turning_the_idle_lock_off_ends_the_timer_at_once() {
    let (mut app, _dir) = windowless_app();
    open_vault(&mut app, 5);
    assert!(timer_running(&mut app));

    set_rule(&mut app, 0);

    assert!(!timer_running(&mut app));
    idle_for(&mut app, minutes(600));
    assert!(is_open(&mut app));
}
