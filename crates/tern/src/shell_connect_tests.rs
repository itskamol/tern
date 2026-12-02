//! Connecting to a Saved connection that has a Pane goes to the Pane its row's state comes
//! from, by every way a Saved connection is connected to. The window holds a Tab opened on
//! `web-01` and split with `db-01`, and a Tab on `api-01` in front; `cache-01` has no Pane.
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

use std::path::Path;

use gpui::{KeyDownEvent, Keystroke, point, px};
use tern_ssh::{ConnectSpec, HostEntry};

use super::testing::TestShell;
use super::{Launch, Status};
use crate::connections::{self, Connection};
use crate::saved_connections::{Origin, SavedConnections};
use crate::split::Direction;
use crate::tab_set::Paned as _;
use crate::tabs_store::{SavedKind, SavedTab, SavedTabs};

const WEB: &str = "web-01";
const DB: &str = "db-01";
const API: &str = "api-01";
const CACHE: &str = "cache-01";

/// A Host nothing answers at: a Session opened on it fails at once.
fn host(name: &str) -> Connection {
    Connection {
        name: name.into(),
        host: "127.0.0.1".into(),
        port: 1,
        user: "deploy".into(),
        ..Connection::default()
    }
}

fn entry(shell: &TestShell, name: &str) -> HostEntry {
    shell.read(|s, cx| {
        s.hosts(cx)
            .iter()
            .find(|h| h.alias == name)
            .cloned()
            .unwrap()
    })
}

/// Tab 0: `web-01` split with `db-01`, the keyboard in `web-01`. Tab 1: `api-01`, in front.
/// Every Session is Idle.
fn window(dir: &Path) -> TestShell {
    let names = [WEB, DB, API, CACHE];
    connections::save(dir, &names.map(host)).unwrap();
    SavedTabs {
        tabs: [WEB, API]
            .map(|name| SavedTab {
                kind: SavedKind::Ssh { alias: name.into() },
                title: None,
            })
            .to_vec(),
        active: 0,
    }
    .save(dir)
    .unwrap();
    let mut shell = TestShell::open(dir);
    let spec = ConnectSpec::from_host_entry(&entry(&shell, DB)).unwrap();
    shell.update(|s, window, cx| {
        let web = s.focused_pane().unwrap();
        s.split_with(web, Direction::Right, Launch::SshIdle(spec), DB, window, cx);
        s.focus_pane(web, window, cx);
        s.show_tab(1, window, cx);
    });
    assert_eq!(front(&shell), (1, API.to_owned()), "the window starts here");
    shell
}

/// The Tab in front and the Host of its Focused pane.
fn front(shell: &TestShell) -> (usize, String) {
    shell.read(|s, _| {
        let host = s.tabs.active_tab().unwrap().front().host();
        (s.tabs.active(), host.to_owned())
    })
}

/// How many Panes each Tab has.
fn panes(shell: &TestShell) -> Vec<usize> {
    shell.read(|s, _| s.tabs.iter().map(|t| t.panes().len()).collect())
}

/// The state of the Session of the Pane on `name` in Tab `tab`.
fn status(shell: &TestShell, tab: usize, name: &str) -> Status {
    shell.read(|s, cx| {
        let pane = s
            .tabs
            .get(tab)
            .unwrap()
            .panes()
            .iter()
            .find(|p| p.host() == name);
        pane.unwrap().session().unwrap().read(cx).status()
    })
}

/// The window after Host `name` was connected to: Tab 0 in front, its Focused pane on `name`,
/// no Tab or Pane opened, the Session of that Pane dialled and the other not.
fn assert_went_to_its_pane(shell: &TestShell, name: &str, other: &str) {
    assert_eq!(
        front(shell),
        (0, name.to_owned()),
        "the Pane has the keyboard"
    );
    assert_eq!(panes(shell), [2, 1], "no Tab and no Pane is opened");
    assert_ne!(
        status(shell, 0, name),
        Status::Idle,
        "its Session is dialled"
    );
    assert_eq!(
        status(shell, 0, other),
        Status::Idle,
        "the other is left alone"
    );
}

#[test]
fn connecting_a_host_that_is_a_pane_in_another_hosts_tab_goes_to_that_pane() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());
    let db = entry(&shell, DB);

    // The row's click handler calls this.
    shell.update(|s, window, cx| s.connect_host(&db, window, cx));

    assert_went_to_its_pane(&shell, DB, WEB);
}

#[test]
fn a_return_in_the_sidebar_search_goes_to_the_pane_of_the_row_it_stands_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());
    let key = |name: &str| KeyDownEvent {
        keystroke: Keystroke::parse(name).unwrap(),
        is_held: false,
        prefer_character_input: false,
    };

    shell.update(|s, window, cx| {
        s.on_search_key(&key("down"), window, cx);
        s.on_search_key(&key("enter"), window, cx);
    });

    assert_went_to_its_pane(&shell, DB, WEB);
}

#[test]
fn connect_in_a_rows_menu_goes_to_the_pane_of_its_host() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());
    let db = entry(&shell, DB);
    shell.update(|s, _, cx| s.open_host_menu(&db, 1, point(px(10.), px(10.)), cx));

    let chosen = shell.update(|s, window, cx| s.choose_menu_item("Connect", window, cx));

    assert!(chosen, "the row's menu has Connect");
    assert_went_to_its_pane(&shell, DB, WEB);
}

#[test]
fn picking_a_host_in_the_host_picker_goes_to_the_pane_of_its_host() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());
    let db = entry(&shell, DB);
    shell.update(|s, window, cx| s.toggle_picker(window, cx));

    shell.update(|s, window, cx| s.pick_host(&db, window, cx));

    assert_went_to_its_pane(&shell, DB, WEB);
}

#[test]
fn a_return_in_the_host_picker_goes_to_the_pane_of_its_host() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());
    shell.update(|s, window, cx| s.toggle_picker(window, cx));
    shell.draw();

    shell.dispatch_keystroke("down");
    shell.dispatch_keystroke("enter");

    assert_went_to_its_pane(&shell, DB, WEB);
}

#[test]
fn the_name_of_a_saved_connection_on_the_command_line_goes_to_its_pane() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());

    shell.update(|s, window, cx| s.connect_target(DB, window, cx));

    assert_went_to_its_pane(&shell, DB, WEB);
}

/// The Session of the Pane on `name` in Tab `tab`: what it is, and the port it dials.
fn session_of(shell: &TestShell, tab: usize, name: &str) -> (gpui::EntityId, u16) {
    shell.read(|s, cx| {
        let pane = s
            .tabs
            .get(tab)
            .unwrap()
            .panes()
            .iter()
            .find(|p| p.host() == name);
        let session = pane.unwrap().session().unwrap();
        (session.entity_id(), session.read(cx).spec().port)
    })
}

/// `name`'s Saved connection edited to dial `port`.
fn edit_port(shell: &mut TestShell, name: &str, port: u16) {
    shell.update(|_, _, cx| {
        let saved = SavedConnections::global(cx);
        saved.update(cx, |saved, cx| {
            let ix = saved.list().iter().position(|c| c.name == name).unwrap();
            let edited = Connection {
                port,
                ..saved.list()[ix].clone()
            };
            saved.save(Some(ix), edited, Origin::Local, cx).unwrap();
        });
    });
}

#[test]
fn a_session_that_is_not_live_is_not_dialled_at_an_address_its_saved_connection_no_longer_has() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());
    let (before, old_port) = session_of(&shell, 0, DB);
    edit_port(&mut shell, DB, 2);
    let db = entry(&shell, DB);

    shell.update(|s, window, cx| s.connect_host(&db, window, cx));

    let (after, port) = session_of(&shell, 0, DB);
    assert_eq!(old_port, 1);
    assert_eq!(port, 2, "dialled at the address the row shows");
    assert_ne!(
        after, before,
        "a new Session, not the old one dialled again"
    );
    assert_went_to_its_pane(&shell, DB, WEB);
}

#[test]
fn a_session_that_is_not_live_is_not_dialled_through_a_jump_host_its_saved_connection_no_longer_has()
 {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());
    let (before, _) = session_of(&shell, 0, DB);
    shell.update(|_, _, cx| {
        let saved = SavedConnections::global(cx);
        saved.update(cx, |saved, cx| {
            let ix = saved.list().iter().position(|c| c.name == DB).unwrap();
            let edited = Connection {
                proxy_jump: "jump@127.0.0.1:1".into(),
                ..saved.list()[ix].clone()
            };
            saved.save(Some(ix), edited, Origin::Local, cx).unwrap();
        });
    });
    let db = entry(&shell, DB);

    shell.update(|s, window, cx| s.connect_host(&db, window, cx));

    let (after, port) = session_of(&shell, 0, DB);
    assert_ne!(
        after, before,
        "a new Session, not the old one dialled again"
    );
    assert_eq!(port, 1, "the same host and port, reached another way");
    let hops = shell.read(|s, cx| {
        let pane = s
            .tabs
            .get(0)
            .unwrap()
            .panes()
            .iter()
            .find(|p| p.host() == DB);
        let spec = pane.unwrap().session().unwrap().read(cx).spec().clone();
        spec.proxy_jump
            .iter()
            .map(|h| h.host.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        hops,
        ["127.0.0.1"],
        "dialled through the jump host the row shows"
    );
    assert_went_to_its_pane(&shell, DB, WEB);
}

#[test]
fn a_session_that_is_not_live_at_its_saved_connections_address_is_dialled_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());
    let (before, _) = session_of(&shell, 0, DB);
    edit_port(&mut shell, WEB, 2);
    let db = entry(&shell, DB);

    shell.update(|s, window, cx| s.connect_host(&db, window, cx));

    assert_eq!(session_of(&shell, 0, DB).0, before, "the same Session");
    assert_went_to_its_pane(&shell, DB, WEB);
}

#[test]
fn a_host_with_no_pane_opens_a_new_tab() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());
    let cache = entry(&shell, CACHE);

    shell.update(|s, window, cx| s.connect_host(&cache, window, cx));

    assert_eq!(front(&shell), (2, CACHE.to_owned()));
    assert_eq!(panes(&shell), [2, 1, 1]);
}

#[test]
fn a_host_connected_to_twice_is_not_opened_a_second_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());
    let cache = entry(&shell, CACHE);

    shell.update(|s, window, cx| s.connect_host(&cache, window, cx));
    shell.update(|s, window, cx| s.connect_host(&cache, window, cx));

    assert_eq!(
        panes(&shell),
        [2, 1, 1],
        "the second click goes to the first Tab"
    );
}

#[test]
fn open_in_new_tab_opens_a_new_session_in_a_new_tab_also_for_a_host_that_has_a_pane() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());
    let db = entry(&shell, DB);
    shell.update(|s, _, cx| s.open_host_menu(&db, 1, point(px(10.), px(10.)), cx));

    let chosen = shell.update(|s, window, cx| s.choose_menu_item("Open in new tab", window, cx));

    assert!(chosen, "the row's menu has Open in new tab");
    assert_eq!(front(&shell), (2, DB.to_owned()));
    assert_eq!(panes(&shell), [2, 1, 1]);
}

#[test]
fn an_address_that_is_no_saved_connections_name_opens_a_new_tab_every_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());
    let typed = "deploy@127.0.0.1:1";

    for _ in 0..2 {
        shell.update(|s, window, cx| s.connect_target(typed, window, cx));
    }

    assert_eq!(
        front(&shell),
        (3, typed.to_owned()),
        "named by what was typed"
    );
    assert_eq!(
        panes(&shell),
        [2, 1, 1, 1],
        "two new Tabs, though web-01 has the same address and a Pane"
    );
    assert_eq!(
        status(&shell, 0, WEB),
        Status::Idle,
        "web-01's Session is not dialled for it"
    );
}

/// An address no Saved connection's name or address matches.
const TYPED: &str = "root@127.0.0.2:1";

/// The user, host and port the Session of the front Tab's Focused pane dials.
fn dialled(shell: &TestShell) -> (String, String, u16) {
    shell.read(|s, cx| {
        let session = s
            .tabs
            .active_tab()
            .unwrap()
            .front()
            .session()
            .unwrap()
            .read(cx);
        let spec = session.spec();
        (spec.user.clone(), spec.host.clone(), spec.port)
    })
}

#[test]
fn typing_a_name_with_a_hyphen_into_the_host_picker_leaves_the_hyphen_in_the_query() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());
    shell.update(|s, window, cx| s.toggle_picker(window, cx));
    shell.draw();

    shell.type_text(WEB);

    assert_eq!(shell.read(|s, _| s.picker_query()), WEB);
}

#[test]
fn a_return_on_typed_text_that_matches_no_row_opens_the_address_in_a_new_tab() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());
    shell.update(|s, window, cx| s.toggle_picker(window, cx));
    shell.draw();

    shell.type_text(TYPED);
    shell.dispatch_keystroke("enter");

    assert_eq!(
        front(&shell),
        (2, TYPED.to_owned()),
        "a third Tab, named as typed"
    );
    assert_eq!(dialled(&shell), ("root".into(), "127.0.0.2".into(), 1));
}

/// The `known_hosts` file the Session of Tab `tab`'s Focused pane would look a server up in.
fn known_hosts(shell: &TestShell, tab: usize) -> Option<std::path::PathBuf> {
    shell.read(|s, cx| {
        let session = s.tabs.get(tab).unwrap().front().session().unwrap();
        session.read(cx).spec().known_hosts.clone()
    })
}

#[test]
fn a_session_the_window_restores_or_dials_looks_servers_up_in_the_windows_own_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = window(dir.path());
    let cache = entry(&shell, CACHE);

    shell.update(|s, window, cx| s.connect_host(&cache, window, cx));
    shell.update(|s, window, cx| s.connect_target(TYPED, window, cx));

    let own = Some(dir.path().join("known_hosts"));
    assert_eq!(known_hosts(&shell, 0), own, "a Tab restored at start");
    assert_eq!(known_hosts(&shell, 2), own, "a Saved connection connected");
    assert_eq!(known_hosts(&shell, 3), own, "an address typed");
}

#[test]
fn a_session_logged_for_every_session_is_written_where_the_window_was_told() {
    let dir = tempfile::tempdir().unwrap();
    crate::settings::Settings {
        log_sessions: true,
        ..Default::default()
    }
    .save(dir.path())
    .unwrap();
    let mut shell = window(dir.path());
    let cache = entry(&shell, CACHE);

    shell.update(|s, window, cx| s.connect_host(&cache, window, cx));

    let logs: Vec<String> = std::fs::read_dir(dir.path().join("sessions"))
        .unwrap()
        .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(logs.len(), 1, "one Session was dialled: {logs:?}");
    assert!(logs[0].starts_with(CACHE), "named for its Host: {logs:?}");
}

#[test]
fn the_windows_own_known_hosts_file_comes_before_one_a_spec_names() {
    let dir = tempfile::tempdir().unwrap();
    let shell = window(dir.path());
    let named = ConnectSpec {
        known_hosts: Some("/elsewhere/known_hosts".into()),
        ..crate::shell::testing::spec("deploy@127.0.0.1:1")
    };

    let dialled = shell.read(|s, _| s.dialled(named).known_hosts);

    assert_eq!(dialled, Some(dir.path().join("known_hosts")));
}

/// A reader no real one agrees with: every name is the same address.
fn marker_address(_: &str) -> tern_ssh::Result<ConnectSpec> {
    ConnectSpec::parse_without_config("marker@192.0.2.1:2200")
}

#[test]
fn a_tab_restored_at_start_under_a_name_that_is_no_saved_connection_is_read_as_the_window_reads_names()
 {
    let dir = tempfile::tempdir().unwrap();
    connections::save(dir.path(), &[host(WEB)]).unwrap();
    SavedTabs {
        tabs: vec![SavedTab {
            kind: SavedKind::Ssh {
                alias: "gone-01".into(),
            },
            title: None,
        }],
        active: 0,
    }
    .save(dir.path())
    .unwrap();

    let shell = TestShell::open_reading(dir.path(), marker_address);

    assert_eq!(
        shell.read(|s, _| s.tabs.active_tab().unwrap().front().host().to_owned()),
        "gone-01"
    );
    assert_eq!(
        shell.read(|s, cx| s
            .tabs
            .active_tab()
            .unwrap()
            .session()
            .unwrap()
            .read(cx)
            .host()
            .to_owned()),
        "192.0.2.1",
        "read by the window's own reader"
    );
}
