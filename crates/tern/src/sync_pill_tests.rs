//! The sidebar footer's Sync pill: its marker and hover tip / VoiceOver label for every
//! sync outcome (running or still), and its wiring and motion in the main window.
#![allow(clippy::unwrap_used)]

use crate::chrome_list::SyncPill;
use crate::indicator::Dot;
use crate::shell::testing::TestShell;
use crate::sync_module::{SyncModule, SyncOutcome, SyncState};

fn last(outcome: SyncOutcome) -> SyncState {
    SyncState {
        last: outcome,
        waiting_for_vault: false,
    }
}

fn waiting(outcome: SyncOutcome) -> SyncState {
    SyncState {
        last: outcome,
        waiting_for_vault: true,
    }
}

#[test]
fn idle_sync_pill_shows_a_marker_only_when_waiting_for_a_choice_or_failed() {
    let cases = [
        (SyncOutcome::None, None, "Sync"),
        (SyncOutcome::UpToDate, None, "Sync, Up to date"),
        (
            SyncOutcome::Uploaded,
            None,
            "Sync, Uploaded this Mac's changes",
        ),
        (
            SyncOutcome::Downloaded,
            None,
            "Sync, Downloaded the remote's changes",
        ),
        (
            SyncOutcome::Merged,
            None,
            "Sync, Merged this Mac with the remote",
        ),
        (
            SyncOutcome::WaitingForChoice,
            Some(Dot::WaitingForInput),
            "Sync, Waiting for your choice",
        ),
        (
            SyncOutcome::Failed("unreachable".into()),
            Some(Dot::Closed),
            "Sync, Last sync failed: unreachable",
        ),
    ];

    for (outcome, expected_dot, expected_tip) in cases {
        let pill = SyncPill::of(false, &last(outcome.clone()));
        assert_eq!(pill.dot, expected_dot, "{outcome:?}");
        assert_eq!(pill.tip, expected_tip, "{outcome:?}");
    }
}

#[test]
fn a_running_sync_wins_the_marker_over_every_outcome_while_keeping_the_last_sync_tip() {
    let cases = [
        (SyncOutcome::None, "Sync"),
        (SyncOutcome::UpToDate, "Sync, Up to date"),
        (SyncOutcome::Uploaded, "Sync, Uploaded this Mac's changes"),
        (
            SyncOutcome::Downloaded,
            "Sync, Downloaded the remote's changes",
        ),
        (SyncOutcome::Merged, "Sync, Merged this Mac with the remote"),
        (
            SyncOutcome::WaitingForChoice,
            "Sync, Waiting for your choice",
        ),
        (
            SyncOutcome::Failed("unreachable".into()),
            "Sync, Last sync failed: unreachable",
        ),
    ];

    for (outcome, expected_tip) in cases {
        let pill = SyncPill::of(true, &last(outcome.clone()));
        assert_eq!(pill.dot, Some(Dot::Connecting), "{outcome:?}");
        assert_eq!(pill.tip, expected_tip, "{outcome:?}");
    }
}

#[test]
fn a_wait_for_the_vault_is_said_in_the_tip_and_keeps_the_last_outcomes_marker() {
    let tip = "Sync, Automatic sync is waiting for the vault to be unlocked";
    let cases = [
        (SyncOutcome::None, None),
        (SyncOutcome::UpToDate, None),
        (SyncOutcome::Failed("unreachable".into()), Some(Dot::Closed)),
    ];
    for (outcome, expected_dot) in cases {
        let pill = SyncPill::of(false, &waiting(outcome.clone()));
        assert_eq!(pill.dot, expected_dot, "{outcome:?}");
        assert_eq!(pill.tip, tip, "{outcome:?}");
    }
}

fn set_sync(shell: &mut TestShell, busy: bool, state: SyncState) {
    shell.update(|_, _, cx| {
        SyncModule::global(cx).update(cx, |m, cx| m.set_state_for_test(busy, state, cx));
    });
}

#[test]
fn the_sync_pill_breathes_only_while_a_sync_runs_and_stops_under_reduce_motion() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    // The first frame of a window asks for one more on its own account.
    shell.frames_asked();
    assert_eq!(shell.frames_asked(), 0, "idle on open");

    for outcome in [
        last(SyncOutcome::UpToDate),
        last(SyncOutcome::WaitingForChoice),
        waiting(SyncOutcome::None),
        last(SyncOutcome::Failed("unreachable".into())),
    ] {
        set_sync(&mut shell, false, outcome.clone());
        shell.frames_asked();
        assert_eq!(
            shell.frames_asked(),
            0,
            "nothing ticks while idle ({outcome:?})"
        );
    }

    set_sync(&mut shell, true, SyncState::default());
    shell.frames_asked();
    assert!(shell.frames_asked() > 0, "breathes while a sync runs");

    shell.update(|_, _, cx| cx.set_reduce_motion(true));
    shell.frames_asked();
    assert_eq!(shell.frames_asked(), 0, "still under Reduce motion");
}
