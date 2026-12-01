//! The Files tab follows the Pane's Host: it opens beside the Focused pane's Host, and it finds
//! a Host's live Session by the Host's name among all Panes through `HostLive`.
#![allow(clippy::unwrap_used, clippy::panic, clippy::disallowed_methods)]

use std::path::Path;

use tern_ssh::ConnectSpec;

use super::super::testing::TestShell;
use super::super::{Content, Launch};
use crate::connections::{self, Connection};
use crate::files_tab::Target;
use crate::split::Direction;
use crate::tab_set::Paned as _;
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
