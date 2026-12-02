//! What the main window's chrome lists, opened on a folder the test passes in.
#![allow(clippy::unwrap_used)]

use crate::chrome_list::tests::wait_for_the_vault;
use crate::chrome_list::{RowFill, SyncPill};
use crate::connections::{self, Connection};
use crate::host_description::HostDescription;
use crate::indicator::Dot;
use crate::shell::hostlist::Recent;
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

/// The sidebar's rows, each with its Host and why it is filled.
fn rows(shell: &mut TestShell) -> Vec<(HostDescription, RowFill)> {
    let list = shell.update(|s, window, cx| s.chrome_list(window, cx));
    list.sidebar
        .rows()
        .map(|row| (list.host(row).clone(), row.fill))
        .collect()
}

#[test]
fn the_sidebar_lists_each_saved_connection_lit_by_its_own_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Connection {
        group: Some("ops".into()),
        ..saved("cache")
    };
    connections::save(dir.path(), &[saved("web"), saved("db"), cache.clone()]).unwrap();
    let mut recent = Recent::default();
    recent.touch("cache", 1);
    recent.save(dir.path()).unwrap();
    SavedTabs {
        tabs: vec![tab("web"), tab("db")],
        active: 1,
    }
    .save(dir.path())
    .unwrap();
    let mut shell = TestShell::open(dir.path());
    let list = shell.update(|s, window, cx| s.chrome_list(window, cx));
    assert_eq!(
        rows(&mut shell),
        [
            (
                HostDescription::saved(&saved("web"), Some(Dot::Idle)),
                RowFill::None
            ),
            (
                HostDescription::saved(&saved("db"), Some(Dot::Idle)),
                RowFill::Keyboard,
            ),
            (HostDescription::saved(&cache, None), RowFill::None),
        ]
    );
    let group = &list.sidebar.groups[0];
    assert_eq!((group.name.as_str(), group.rows.len()), ("ops", 1));
    assert_eq!(list.host(&group.rows[0]).name, "cache");
    assert_eq!(list.start_page, None, "a Tab is open, recent Hosts or not");
}

#[test]
fn a_split_tab_across_two_hosts_lights_each_row_by_its_own_pane() {
    let dir = tempfile::tempdir().unwrap();
    connections::save(dir.path(), &[saved("web"), saved("db")]).unwrap();
    SavedTabs {
        tabs: vec![tab("web")],
        active: 0,
    }
    .save(dir.path())
    .unwrap();
    let mut shell = TestShell::open(dir.path());
    let web = shell.active_session();
    shell.update(|_, _, cx| web.update(cx, |s, cx| s.connecting_for_test(cx)));
    shell.update(|s, window, cx| {
        let pane = s.focused_pane().unwrap();
        let spec = crate::shell::testing::spec("deploy@10.0.0.1");
        s.split_with(
            pane,
            crate::split::Direction::Right,
            crate::session::Launch::SshIdle(spec),
            "db",
            window,
            cx,
        );
    });
    assert_eq!(
        rows(&mut shell),
        [
            (
                HostDescription::saved(&saved("web"), Some(Dot::Connecting)),
                RowFill::None
            ),
            (
                HostDescription::saved(&saved("db"), Some(Dot::Idle)),
                RowFill::Keyboard,
            ),
        ],
        "each row its own Pane's dot, the fill on the Host with the keyboard"
    );
}

#[test]
fn the_files_tab_lights_no_saved_connection_named_files() {
    let dir = tempfile::tempdir().unwrap();
    connections::save(dir.path(), &[saved("Files")]).unwrap();
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, window, cx| s.open_files_tab(None, window, cx));
    assert_eq!(
        rows(&mut shell),
        [(HostDescription::saved(&saved("Files"), None), RowFill::None)]
    );
}

#[test]
fn the_window_chrome_list_reflects_the_sync_module_state() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    let set_sync = |shell: &mut TestShell, busy: bool, last: SyncOutcome| {
        let state = SyncState {
            last,
            waiting_for_vault: false,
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

    set_sync(&mut shell, true, SyncOutcome::None);
    assert_eq!(
        shell.update(|s, w, cx| s.chrome_list(w, cx)).sync_pill,
        SyncPill {
            dot: Some(Dot::Connecting),
            tip: "Sync".into(),
        }
    );

    set_sync(&mut shell, false, SyncOutcome::WaitingForChoice);
    assert_eq!(
        shell.update(|s, w, cx| s.chrome_list(w, cx)).sync_pill,
        SyncPill {
            dot: Some(Dot::WaitingForInput),
            tip: "Sync, Waiting for your choice".into(),
        }
    );

    set_sync(&mut shell, false, SyncOutcome::Failed("unreachable".into()));
    assert_eq!(
        shell.update(|s, w, cx| s.chrome_list(w, cx)).sync_pill,
        SyncPill {
            dot: Some(Dot::Closed),
            tip: "Sync, Last sync failed: unreachable".into(),
        }
    );

    // The wait for the vault is reached as a person reaches it, not set: it keeps the failure's
    // marker and says the wait.
    wait_for_the_vault(&mut shell);
    assert_eq!(
        shell.update(|s, w, cx| s.chrome_list(w, cx)).sync_pill,
        SyncPill {
            dot: Some(Dot::Closed),
            tip: "Sync, Automatic sync is waiting for the vault to be unlocked".into(),
        }
    );
}
