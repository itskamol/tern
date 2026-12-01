//! The sidebar footer's Sync pill: its marker and hover tip / VoiceOver label for every
//! sync outcome (running or still), and its wiring and motion in the main window.
#![allow(clippy::unwrap_used)]

use crate::chrome_list::SyncPill;
use crate::indicator::Dot;
use crate::sync_module::SyncOutcome;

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
