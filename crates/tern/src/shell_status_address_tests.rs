//! The address shown by an open Session when its Saved connection changes.
#![allow(clippy::unwrap_used)]

use super::{Shell, testing::TestShell};
use crate::connections::{self, Connection};
use crate::saved_connections::Origin;
use crate::tabs_store::{SavedKind, SavedTab, SavedTabs};

#[test]
fn editing_a_saved_address_preserves_the_open_sessions_label() {
    let dir = tempfile::tempdir().unwrap();
    let original = Connection {
        name: "web".into(),
        host: "192.0.2.1".into(),
        user: "deploy".into(),
        port: 2222,
        ..Connection::default()
    };
    connections::save(dir.path(), std::slice::from_ref(&original)).unwrap();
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

    let mut shell = TestShell::open(dir.path());
    let label = |shell: &TestShell| {
        let session = shell.active_session();
        shell.read(|_, cx| session.read(cx).label())
    };
    assert_eq!(label(&shell), "deploy@192.0.2.1:2222");

    shell.update(|_, _, cx| {
        Shell::update_saved(cx, |saved, cx| {
            saved.save(
                Some(0),
                Connection {
                    host: "192.0.2.2".into(),
                    user: "admin".into(),
                    port: 22,
                    ..original
                },
                Origin::Local,
                cx,
            )
        })
        .unwrap();
    });
    assert_eq!(label(&shell), "deploy@192.0.2.1:2222");
}
