//! The Start page through the main window, opened on a folder the test passes in with Saved
//! connections and a recent list: what it lists, and what a click on each row does.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use gpui::{px, size};

use super::super::Shell;
use super::super::hostlist::Recent;
use super::super::testing::TestShell;
use crate::commands::ShortcutId;
use crate::connections::{self, Connection};
use crate::host_description::HostDescription;
use crate::keymap::Keymap;
use crate::start_page::StartPage;
use crate::tabs_store::{SavedKind, SavedTab, SavedTabs};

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

/// `web` and `db` are saved; `db` was opened first, then a Host since removed, then `web`.
fn seed(dir: &Path) {
    connections::save(dir, &[host("web"), host("db")]).unwrap();
    let mut recent = Recent::default();
    recent.touch("db", 1);
    recent.touch("removed", 2);
    recent.touch("web", 3);
    recent.save(dir).unwrap();
}

fn page(shell: &mut TestShell) -> Option<StartPage> {
    shell.update(|s, window, cx| s.chrome_list(window, cx).start_page)
}

fn recent(page: &StartPage) -> Vec<String> {
    page.recent.iter().map(HostDescription::label).collect()
}

#[test]
fn with_no_tab_the_start_page_lists_the_saved_recent_hosts_newest_first_and_the_commands() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path());
    let mut shell = TestShell::open(dir.path());
    let page = page(&mut shell).unwrap();
    assert_eq!(
        recent(&page),
        ["web, deploy@127.0.0.1:1", "db, deploy@127.0.0.1:1"]
    );
    assert_eq!(
        page.commands.iter().map(|c| c.name).collect::<Vec<_>>(),
        [
            "New tab (pick a host)",
            "New connection",
            "Files tab",
            "Open settings"
        ]
    );
}

#[test]
fn with_a_tab_open_there_is_no_start_page() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path());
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
    assert_eq!(page(&mut shell), None);
}

#[test]
fn a_window_too_short_for_one_recent_row_lists_none_and_keeps_every_command() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path());
    let mut shell = TestShell::open(dir.path());
    shell.resize(size(px(900.), px(250.)));
    let height = shell.update(|_, window, _| window.viewport_size().height);
    assert_eq!(height, px(250.));
    let page = page(&mut shell).unwrap();
    assert_eq!(recent(&page), Vec::<String>::new());
    assert_eq!(page.commands.len(), 4);
}

#[test]
fn the_page_shows_a_chord_rebound_in_the_keymap_file() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path());
    let mut keymap = Keymap::default();
    keymap.set(ShortcutId::HostPicker, "ctrl-alt-p");
    keymap.save(dir.path()).unwrap();
    let mut shell = TestShell::open(dir.path());
    let shown = if cfg!(target_os = "macos") {
        "⌃⌥P"
    } else {
        "Ctrl+Alt+P"
    };
    assert_eq!(page(&mut shell).unwrap().commands[0].chord, shown);
}

/// The window on `seed`'s folder after the command of the row `id` ran, with the folder it
/// keeps its files in, which lives as long as the window.
fn after_command(id: ShortcutId) -> (TestShell, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path());
    let mut shell = TestShell::open(dir.path());
    shell.draw();
    shell.update(|_, window, cx| Shell::run_start_command(id, window, cx));
    (shell, dir)
}

#[test]
fn the_new_tab_row_s_command_opens_the_host_picker() {
    let (shell, _dir) = after_command(ShortcutId::HostPicker);
    assert!(shell.read(|s, _| s.picker.is_some()));
}

#[test]
fn the_new_connection_row_s_command_opens_the_connection_form() {
    let (shell, _dir) = after_command(ShortcutId::NewConnection);
    assert!(shell.read(|s, _| s.form.is_some()));
}

#[test]
fn the_files_tab_row_s_command_opens_the_files_tab() {
    let (shell, _dir) = after_command(ShortcutId::BrowseFiles);
    assert!(shell.read(|s, _| s.tabs.active_tab().is_some_and(|t| !t.is_session())));
}

#[test]
fn the_open_settings_row_s_command_opens_settings() {
    let (shell, _dir) = after_command(ShortcutId::Settings);
    assert!(shell.read(|s, _| s.in_settings()));
}

#[test]
fn connecting_a_recent_host_opens_a_tab_on_it_and_makes_it_the_newest() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path());
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, window, cx| s.connect_recent("db", window, cx));
    assert_eq!(
        shell.read(|s, _| s
            .tabs
            .iter()
            .map(|t| t.front().host.clone())
            .collect::<Vec<_>>()),
        ["db"]
    );
    assert_eq!(shell.read(|s, _| s.recent_aliases())[0], "db");
}
