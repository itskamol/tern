//! What the main window's chrome lists, opened on a folder the test passes in.
#![allow(clippy::unwrap_used)]

use crate::chrome_list::Fill;
use crate::connections::{self, Connection};
use crate::host_description::HostDescription;
use crate::indicator::Dot;
use crate::shell::testing::TestShell;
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
