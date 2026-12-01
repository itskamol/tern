//! What the main window's chrome lists, opened on a folder the test passes in.
#![allow(clippy::unwrap_used)]

use crate::chrome_list::{Fill, SyncPill};
use crate::connections::{self, Connection};
use crate::host_description::HostDescription;
use crate::indicator::Dot;
use crate::shell::testing::TestShell;
use crate::sync_module::{SyncModule, SyncOutcome, SyncState};
use crate::tabs_store::{SavedKind, SavedTab, SavedTabs};

fn saved(name: &str) -> Connection {
    Connection {
        name: name.into(),
        host: "10.0.0.1".into(),
        port: 22,
        user: "deploy".into(),
        ..Connection::default()
    }
}

fn tab(name: &str) -> SavedTab {
    SavedTab {
        kind: SavedKind::Ssh { alias: name.into() },
        title: None,
    }
}

#[test]
fn the_sidebar_lists_each_saved_connection_lit_by_its_own_sessions() {
    let dir = tempfile::tempdir().unwrap();
    connections::save(dir.path(), &[saved("web"), saved("db"), saved("cache")]).unwrap();
    SavedTabs {
        tabs: vec![tab("web"), tab("db")],
        active: 1,
    }
    .save(dir.path())
    .unwrap();
    let mut shell = TestShell::open(dir.path());
    let list = shell.update(|s, window, cx| s.chrome_list(window, cx));
    let actual: Vec<(HostDescription, Fill)> = list
        .sidebar
        .rows()
        .map(|row| (row.host.clone(), row.fill))
        .collect();
    assert_eq!(
        actual,
        [
            (
                HostDescription::saved(&saved("web"), Some(Dot::Idle)),
                Fill::None
            ),
            (
                HostDescription::saved(&saved("db"), Some(Dot::Idle)),
                Fill::Keyboard,
            ),
            (HostDescription::saved(&saved("cache"), None), Fill::None),
        ]
    );
}

#[test]
fn the_window_chrome_list_reflects_the_sync_module_state() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    let set_sync = |shell: &mut TestShell, busy: bool, last: SyncOutcome, waiting: bool| {
        let state = SyncState {
            last,
            waiting_for_vault: waiting,
        };
        shell.update(|_, _, cx| {
            SyncModule::global(cx).update(cx, |m, cx| m.set_state_for_test(busy, state, cx));
        });
    };

    assert_eq!(
        shell.update(|s, w, cx| s.chrome_list(w, cx)).sync_pill,
        SyncPill {
            dot: None,
            tip: "Sync".into(),
        }
    );

    set_sync(&mut shell, true, SyncOutcome::None, false);
    assert_eq!(
        shell.update(|s, w, cx| s.chrome_list(w, cx)).sync_pill,
        SyncPill {
            dot: Some(Dot::Connecting),
            tip: "Sync".into(),
        }
    );

    set_sync(&mut shell, false, SyncOutcome::WaitingForChoice, false);
    assert_eq!(
        shell.update(|s, w, cx| s.chrome_list(w, cx)).sync_pill,
        SyncPill {
            dot: Some(Dot::WaitingForInput),
            tip: "Sync, Waiting for your choice".into(),
        }
    );

    set_sync(
        &mut shell,
        false,
        SyncOutcome::Failed("unreachable".into()),
        false,
    );
    assert_eq!(
        shell.update(|s, w, cx| s.chrome_list(w, cx)).sync_pill,
        SyncPill {
            dot: Some(Dot::Closed),
            tip: "Sync, Last sync failed: unreachable".into(),
        }
    );

    set_sync(&mut shell, false, SyncOutcome::None, true);
    assert_eq!(
        shell.update(|s, w, cx| s.chrome_list(w, cx)).sync_pill,
        SyncPill {
            dot: None,
            tip: "Sync, Automatic sync is waiting for the vault to be unlocked".into(),
        }
    );
}
