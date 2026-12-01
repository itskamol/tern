//! The sidebar footer's Sync pill: its marker and hover tip / VoiceOver label for every
//! sync outcome (running or still), and its wiring and motion in the main window.
#![allow(clippy::unwrap_used)]

use crate::chrome_list::SyncPill;
use crate::indicator::Dot;
use crate::shell::testing::TestShell;
use crate::sync_module::{SyncModule, SyncOutcome};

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
            SyncOutcome::WaitingForVault,
            None,
            "Sync, Automatic sync is waiting for the vault to be unlocked",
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
        let pill = SyncPill::of(false, &outcome);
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
            SyncOutcome::WaitingForVault,
            "Sync, Automatic sync is waiting for the vault to be unlocked",
        ),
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
        let pill = SyncPill::of(true, &outcome);
        assert_eq!(pill.dot, Some(Dot::Connecting), "{outcome:?}");
        assert_eq!(pill.tip, expected_tip, "{outcome:?}");
    }
}

fn set_sync(shell: &mut TestShell, busy: bool, outcome: SyncOutcome) {
    shell.update(|_, _, cx| {
        SyncModule::global(cx).update(cx, |m, cx| m.set_state_for_test(busy, outcome, cx));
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
        SyncOutcome::UpToDate,
        SyncOutcome::WaitingForChoice,
        SyncOutcome::WaitingForVault,
        SyncOutcome::Failed("unreachable".into()),
    ] {
        set_sync(&mut shell, false, outcome.clone());
        shell.frames_asked();
        assert_eq!(
            shell.frames_asked(),
            0,
            "nothing ticks while idle ({outcome:?})"
        );
    }

    set_sync(&mut shell, true, SyncOutcome::None);
    shell.frames_asked();
    assert!(shell.frames_asked() > 0, "breathes while a sync runs");

    shell.update(|_, _, cx| cx.set_reduce_motion(true));
    shell.frames_asked();
    assert_eq!(shell.frames_asked(), 0, "still under Reduce motion");
}
