//! The address and the mark an open Session's status line is drawn from when its Saved connection
//! is edited: the address stays what the Session dialled; the mark follows the Saved connection.
#![allow(clippy::unwrap_used)]

use super::{Shell, testing::TestShell};
use crate::connections::{self, Connection};
use crate::saved_connections::Origin;
use crate::tabs_store::{SavedKind, SavedTab, SavedTabs};

/// `web`, dialled at port 2222 and tagged `prod`, is the one saved Host.
fn original() -> Connection {
    Connection {
        name: "web".into(),
        host: "192.0.2.1".into(),
        user: "deploy".into(),
        port: 2222,
        tags: vec!["prod".into()],
        ..Connection::default()
    }
}

/// A window with one Tab, on `web`.
fn window_on_web() -> (TestShell, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    connections::save(dir.path(), &[original()]).unwrap();
    SavedTabs {
        tabs: vec![SavedTab {
            kind: SavedKind::Ssh {
                alias: "web".into(),
            },
            title: None,
        }],
        active: 0,
    }
    .save(dir.path())
    .unwrap();
    (TestShell::open(dir.path()), dir)
}

/// What the status line is drawn from for the active Tab: the address and whether the mark shows.
fn drawn_from(shell: &mut TestShell) -> (String, bool) {
    let session = shell.active_session();
    shell.update(|s, window, cx| {
        let list = s.chrome_list(window, cx);
        (session.read(cx).label(), s.active_host_is_prod(&list))
    })
}

fn edit_web(shell: &mut TestShell, edited: Connection) {
    shell.update(|_, _, cx| {
        Shell::update_saved(cx, |saved, cx| {
            saved.save(Some(0), edited, Origin::Local, cx)
        })
        .unwrap();
    });
}

#[test]
fn editing_a_saved_address_keeps_the_address_the_open_session_dialled() {
    let (mut shell, _dir) = window_on_web();
    assert_eq!(
        drawn_from(&mut shell),
        ("deploy@192.0.2.1:2222".into(), true)
    );

    edit_web(
        &mut shell,
        Connection {
            host: "192.0.2.2".into(),
            user: "admin".into(),
            port: 22,
            ..original()
        },
    );
    assert_eq!(
        drawn_from(&mut shell),
        ("deploy@192.0.2.1:2222".into(), true)
    );
}

#[test]
fn the_mark_follows_the_saved_connection_by_name_while_the_address_stays_what_was_dialled() {
    let (mut shell, _dir) = window_on_web();
    edit_web(
        &mut shell,
        Connection {
            tags: Vec::new(),
            ..original()
        },
    );
    // A limit `docs/ui.md` records: the Session keeps its address, and the mark is the Saved
    // connection's now, so the strip shows a prod address with no mark until the Session closes.
    assert_eq!(
        drawn_from(&mut shell),
        ("deploy@192.0.2.1:2222".into(), false)
    );
}
