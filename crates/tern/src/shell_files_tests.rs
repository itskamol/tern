//! The Files tab follows the Pane's Host: it opens beside the Focused pane's Host, and it finds
//! a Host's live Session by the Host's name among all Panes through `HostLive`.
#![allow(clippy::unwrap_used, clippy::panic, clippy::disallowed_methods)]

use std::path::Path;

use tern_ssh::ConnectSpec;

use super::super::testing::TestShell;
use super::super::{Content, Launch};
use super::{Address, live_session_for};
use crate::connections::{self, Connection};
use crate::files_tab::Target;
use crate::indicator::Dot;
use crate::split::{Direction, Floor, PaneId};
use crate::tab_set::{Paned, TabSet, TabStore};
use crate::tabs_store::{SavedKind, SavedTab, SavedTabs};

const FIRST: &str = "web-01";
const SECOND: &str = "db-01";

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

fn seed(dir: &Path, names: &[&str]) {
    let hosts: Vec<_> = names.iter().map(|n| host(n)).collect();
    connections::save(dir, &hosts).unwrap();
    SavedTabs {
        tabs: vec![SavedTab {
            kind: SavedKind::Ssh {
                alias: names[0].to_owned(),
            },
            title: None,
        }],
        active: 0,
    }
    .save(dir)
    .unwrap();
}

fn spec_of(shell: &TestShell, name: &str) -> ConnectSpec {
    shell.read(|s, cx| {
        let host = s.hosts(cx).iter().find(|h| h.alias == name).cloned();
        ConnectSpec::from_host_entry(&host.unwrap()).unwrap()
    })
}

fn split_across_two_hosts(dir: &Path) -> TestShell {
    seed(dir, &[FIRST, SECOND]);
    let mut shell = TestShell::open(dir);
    let spec = spec_of(&shell, SECOND);
    shell.update(|s, window, cx| {
        let pane = s.focused_pane().unwrap();
        s.split_with(
            pane,
            Direction::Right,
            Launch::SshIdle(spec),
            SECOND,
            window,
            cx,
        );
    });
    assert_eq!(
        shell.read(|s, _| s.tabs.active_tab().unwrap().front().host().to_owned()),
        SECOND,
        "the second Pane has the keyboard"
    );
    shell
}

fn right_target(shell: &TestShell) -> Target {
    shell.read(|s, cx| {
        let Content::Files(view) = &s.tabs.active_tab().unwrap().front().content else {
            panic!("expected the Files tab in front");
        };
        view.read(cx).panels[1].target.clone()
    })
}

#[test]
fn opened_from_a_split_tab_the_files_tab_opens_beside_the_focused_panes_host() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = split_across_two_hosts(dir.path());

    shell.update(|s, window, cx| s.open_files_tab(None, window, cx));

    assert_eq!(right_target(&shell), Target::Host(SECOND.into()));
}

struct Nowhere;

impl TabStore for Nowhere {
    fn save(&self, _: &SavedTabs) {}
}

/// Stand-in Pane with a Host name, a Session state, a handle id, the address it dialled, and
/// whether it is a Session.
#[derive(Debug)]
struct StandIn {
    id: PaneId,
    host: &'static str,
    state: Dot,
    session: bool,
    handle: Option<u32>,
    dialled: Address,
}

fn address(user: &str, host: &str, port: u16) -> Address {
    Address {
        user: user.into(),
        host: host.into(),
        port,
    }
}

/// The address every stand-in dials unless a test says otherwise.
fn here() -> Address {
    address("deploy", "127.0.0.1", 22)
}

impl StandIn {
    fn session(id: PaneId, host: &'static str, state: Dot, handle: Option<u32>) -> Self {
        Self {
            id,
            host,
            state,
            session: true,
            handle,
            dialled: here(),
        }
    }

    fn files(id: PaneId, handle: Option<u32>) -> Self {
        Self {
            id,
            host: "Files",
            state: Dot::Connected,
            session: false,
            handle,
            dialled: here(),
        }
    }
}

impl Paned for StandIn {
    fn pane_id(&self) -> PaneId {
        self.id
    }

    fn is_session(&self) -> bool {
        self.session
    }

    fn host(&self) -> &str {
        self.host
    }
}

fn tab_set() -> TabSet<StandIn> {
    TabSet::new(Box::new(Nowhere), false)
}

fn find_live(tabs: &TabSet<StandIn>, host: &str) -> Option<u32> {
    find_live_at(tabs, host, &here())
}

fn find_live_at(tabs: &TabSet<StandIn>, host: &str, at: &Address) -> Option<u32> {
    live_session_for(
        tabs,
        host,
        at,
        |p| Some(p.state),
        |p| Some((p.dialled.clone(), p.handle?)),
    )
}

#[test]
fn a_live_session_that_dialled_another_address_than_the_saved_connection_has_now_is_not_used() {
    let mut tabs = tab_set();
    tabs.open(StandIn::session(1, FIRST, Dot::Connected, Some(1)));

    // The Saved connection's user, host or port was edited and its name kept.
    for edited in [
        address("root", "127.0.0.1", 22),
        address("deploy", "10.0.0.9", 22),
        address("deploy", "127.0.0.1", 2222),
    ] {
        assert_eq!(find_live_at(&tabs, FIRST, &edited), None, "{edited:?}");
    }
    assert_eq!(find_live_at(&tabs, FIRST, &here()), Some(1));
}

#[test]
fn a_host_whose_live_session_is_in_an_unfocused_pane_is_found() {
    let mut tabs = tab_set();
    tabs.open(StandIn::session(1, FIRST, Dot::Connected, Some(1)));
    tabs.split(
        1,
        Direction::Right,
        StandIn::session(2, SECOND, Dot::Connected, Some(2)),
        Floor::cells(100.0, 20.0),
    )
    .unwrap();
    // Focus stays on the first Pane so the second Pane is not focused.
    tabs.focus_pane(1);
    assert_eq!(tabs.active_tab().unwrap().front().host(), FIRST);

    assert_eq!(find_live(&tabs, SECOND), Some(2));
}

#[test]
fn two_saved_connections_on_one_address_never_share_a_session() {
    let mut tabs = tab_set();
    // Both "prod-a" and "prod-b" point to the same address; only "prod-a" has a live Session.
    tabs.open(StandIn::session(1, "prod-a", Dot::Connected, Some(1)));
    tabs.open(StandIn::session(2, "prod-b", Dot::Idle, None));

    assert_eq!(find_live(&tabs, "prod-a"), Some(1));
    assert_eq!(find_live(&tabs, "prod-b"), None);
}

#[test]
fn the_files_tabs_own_pane_is_never_taken_for_a_session() {
    let mut tabs = tab_set();
    tabs.open(StandIn::files(1000, Some(99)));
    assert_eq!(find_live(&tabs, "Files"), None);

    // Even alongside a real Session on a Saved connection named "Files", only the Session counts.
    tabs.open(StandIn::session(1, "Files", Dot::Connected, Some(2)));
    assert_eq!(find_live(&tabs, "Files"), Some(2));
}

#[test]
fn a_closed_session_in_an_earlier_tab_does_not_hide_a_live_session_in_a_later_tab() {
    let mut tabs = tab_set();
    tabs.open(StandIn::session(1, FIRST, Dot::Closed, None));
    tabs.open(StandIn::session(2, SECOND, Dot::Connected, Some(1)));
    tabs.open(StandIn::session(3, FIRST, Dot::Connected, Some(2)));

    assert_eq!(find_live(&tabs, FIRST), Some(2));
    assert_eq!(find_live(&tabs, "cache-01"), None);
}

#[test]
fn opened_from_a_pane_with_no_saved_connection_the_files_tab_reads_its_name_as_an_address() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path(), &[FIRST]);
    let mut shell = TestShell::open(dir.path());
    let address = "deploy@127.0.0.1:2222";
    let spec = spec_of(&shell, FIRST);
    shell.update(|s, window, cx| {
        let pane = s.focused_pane().unwrap();
        s.split_with(
            pane,
            Direction::Right,
            Launch::SshIdle(spec),
            address,
            window,
            cx,
        );
    });

    shell.update(|s, window, cx| s.open_files_tab(None, window, cx));

    assert_eq!(right_target(&shell), Target::Host(address.into()));
    let access = shell.read(|s, cx| s.host_access(address, cx)).unwrap();
    assert_eq!(
        (access.spec.user, access.spec.host, access.spec.port),
        ("deploy".into(), "127.0.0.1".into(), 2222)
    );
}
