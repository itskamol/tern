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

    app.update(|cx| Keeper::person_was_active(now(cx), cx));
    assert!(!timer_running(&mut app), "a key press starts none");
}

#[test]
fn a_key_press_starts_no_timer_of_its_own() {
    let (mut app, _dir) = windowless_app();
    open_vault(&mut app, 0);
    app.update(|cx| Keeper::person_was_active(now(cx), cx));
    assert!(!timer_running(&mut app));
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
