//! A Tab's menu, a Pane's terminal theme and the host picker opened for a split follow the
//! Focused pane's Host, not the Host the Tab was opened on. Most tests work in a Tab opened on
//! `web-01` and split with `db-01` (`split_across_two_hosts`), the two Hosts having different
//! terminal themes. The picker's tests and the Files tab's menu test start from one Tab on
//! `web-01`; the main area's background behind a Files tab starts from a Host named `Files`.
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

use std::path::Path;

use gpui::{point, px};
use tern_ssh::ConnectSpec;

use super::testing::TestShell;
use super::{Launch, ThemeTarget};
use crate::connections::{self, Connection};
use crate::settings::Settings;
use crate::split::Direction;
use crate::tab_set::Paned as _;
use crate::tabs_store::{SavedKind, SavedTab, SavedTabs};
use crate::theme::themes;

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

/// A folder with the Hosts `names`, each with its own terminal theme, and one Tab on the first.
fn seed(dir: &Path, names: &[&str]) {
    let hosts: Vec<_> = names.iter().map(|n| host(n)).collect();
    connections::save(dir, &hosts).unwrap();
    let mut settings = Settings::default();
    for (name, scheme) in names.iter().zip(themes::all()) {
        settings
            .host_themes
            .insert((*name).to_owned(), scheme.name.clone());
    }
    settings.save(dir).unwrap();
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

fn spec_of(shell: &mut TestShell, name: &str) -> ConnectSpec {
    shell.read(|s, cx| {
        let host = s.hosts(cx).iter().find(|h| h.alias == name).cloned();
        ConnectSpec::from_host_entry(&host.unwrap()).unwrap()
    })
}

/// The window on a Tab opened on `web-01`, split with `db-01`, the keyboard in `db-01`'s Pane.
fn split_across_two_hosts(dir: &Path) -> TestShell {
    seed(dir, &[FIRST, SECOND]);
    let mut shell = TestShell::open(dir);
    let spec = spec_of(&mut shell, SECOND);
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
        focused_host(&shell),
        SECOND,
        "the new Pane has the keyboard"
    );
    shell
}

fn focused_host(shell: &TestShell) -> String {
    shell.read(|s, _| s.tabs.active_tab().unwrap().front().host().to_owned())
}

fn tab_hosts(shell: &TestShell) -> Vec<String> {
    shell.read(|s, _| s.tabs.iter().map(|t| t.front().host().to_owned()).collect())
}

fn open_tab_menu(shell: &mut TestShell) {
    shell.update(|s, _, cx| s.open_tab_menu(0, point(px(10.), px(10.)), cx));
}

#[test]
fn new_tab_to_this_host_opens_the_focused_panes_host() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = split_across_two_hosts(dir.path());
    open_tab_menu(&mut shell);

    let chosen = shell.update(|s, w, cx| s.choose_menu_item("New tab to this host", w, cx));

    assert!(chosen, "the Tab's menu has the row");
    assert_eq!(tab_hosts(&shell), [SECOND, SECOND]);
}

#[test]
fn theme_in_a_tabs_menu_acts_on_the_focused_panes_host() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = split_across_two_hosts(dir.path());
    open_tab_menu(&mut shell);

    let chosen = shell.update(|s, w, cx| s.choose_menu_item("Theme…", w, cx));

    assert!(chosen, "the Tab's menu has the row");
    let target = shell.read(|s, cx| s.theme_picker().unwrap().read(cx).revert_state().0);
    assert!(
        matches!(&target, ThemeTarget::Host(host) if host == SECOND),
        "the picker is for {target:?}"
    );
}

/// What each Pane of the front Tab paints with, in reading order.
fn pane_backgrounds(shell: &TestShell) -> Vec<gpui::Hsla> {
    shell.read(|s, cx| {
        let tab = s.tabs.active_tab().unwrap();
        tab.in_reading_order()
            .iter()
            .map(|p| {
                let view = p.session().unwrap().read(cx).view.clone();
                view.read(cx).terminal().read(cx).theme().background
            })
            .collect()
    })
}

fn theme_of(shell: &TestShell, host: &str) -> gpui::Hsla {
    shell.read(|s, _| s.terminal_theme(host).background)
}

#[test]
fn applying_themes_again_gives_each_pane_its_own_hosts_theme() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = split_across_two_hosts(dir.path());
    let (before, second) = (theme_of(&shell, FIRST), theme_of(&shell, SECOND));
    let other = themes::all()[2].name.clone();
    shell.update(|s, _, _| {
        s.settings.host_themes.insert(FIRST.to_owned(), other);
    });
    let first = theme_of(&shell, FIRST);
    assert_ne!(first, before, "web-01's theme was changed");
    assert_ne!(first, second, "the two Hosts have different themes");

    shell.update(|s, _, cx| s.restyle_tabs(cx));

    assert_eq!(pane_backgrounds(&shell), [first, second]);
}

#[test]
fn the_main_areas_background_follows_the_focused_panes_host() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = split_across_two_hosts(dir.path());
    let (first, second) = (theme_of(&shell, FIRST), theme_of(&shell, SECOND));
    assert_ne!(first, second, "the two Hosts have different themes");
    assert_eq!(shell.read(|s, _| s.panel_background()), second);

    shell.update(|s, window, cx| {
        let other = s
            .tabs
            .active_tab()
            .unwrap()
            .panes()
            .iter()
            .map(|p| p.pane_id())
            .find(|id| *id != s.focused_pane().unwrap())
            .unwrap();
        s.focus_pane(other, window, cx);
    });

    assert_eq!(focused_host(&shell), FIRST);
    assert_eq!(shell.read(|s, _| s.panel_background()), first);
}

#[test]
fn behind_a_files_tab_the_main_area_has_the_default_background() {
    let dir = tempfile::tempdir().unwrap();
    // A Saved connection named like the Files tab, with a theme of its own.
    seed(dir.path(), &["Files"]);
    let mut shell = TestShell::open(dir.path());
    let lent = theme_of(&shell, "Files");
    let default = shell.read(|s, _| s.theme.terminal_background);
    assert_ne!(
        lent, default,
        "the Saved connection's theme is not the default"
    );

    shell.update(|s, window, cx| s.open_files_tab(None, window, cx));

    assert!(shell.read(|s, _| !s.tabs.active_tab().unwrap().is_session()));
    assert_eq!(shell.read(|s, _| s.panel_background()), default);
}

#[test]
fn picking_a_host_in_the_picker_opened_for_a_split_opens_it_in_the_new_pane() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path(), &[FIRST, SECOND]);
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, window, cx| s.pick_host_for_split(Direction::Right, window, cx));
    assert!(shell.read(|s, _| s.picker.is_some()), "the picker is open");

    // What a click on the Host's row calls.
    shell.update(|s, window, cx| s.pick_host_named(SECOND, window, cx));

    assert!(
        shell.read(|s, _| !s.picker.is_some()),
        "the pick closes the picker"
    );
    assert_eq!(
        tab_hosts(&shell),
        [SECOND],
        "one Tab, whose Focused pane is the pick"
    );
    assert_eq!(
        shell.read(|s, _| s.tabs.active_tab().unwrap().panes().len()),
        2,
        "the pick is a Pane beside the first"
    );
}

#[test]
fn a_return_in_the_host_picker_opened_for_a_split_opens_the_host_in_the_new_pane() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path(), &[FIRST, SECOND]);
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, window, cx| s.pick_host_for_split(Direction::Down, window, cx));
    shell.draw();

    shell.dispatch_keystroke("enter");

    assert!(
        shell.read(|s, _| s.picker.is_none()),
        "the pick closes the picker"
    );
    assert_eq!(tab_hosts(&shell).len(), 1, "no new Tab");
    assert_eq!(
        shell.read(|s, _| s.tabs.active_tab().unwrap().panes().len()),
        2,
        "the pick is a Pane beside the first"
    );
}

#[test]
fn a_return_on_typed_text_in_the_picker_opened_for_a_split_opens_the_address_beside() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path(), &[FIRST, SECOND]);
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, window, cx| s.pick_host_for_split(Direction::Right, window, cx));
    shell.draw();

    shell.type_text("root@127.0.0.2:1");
    shell.dispatch_keystroke("enter");

    assert_eq!(tab_hosts(&shell), ["root@127.0.0.2:1"], "no new Tab");
    assert_eq!(
        shell.read(|s, _| s.tabs.active_tab().unwrap().panes().len()),
        2,
        "the address is a Pane beside the first"
    );
}

#[test]
fn a_files_tabs_menu_renames_it_or_closes_it() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path(), &[FIRST]);
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, window, cx| s.open_files_tab(None, window, cx));
    shell.update(|s, _, cx| s.open_tab_menu(1, point(px(10.), px(10.)), cx));
    assert_eq!(shell.read(|s, _| s.menu_labels()), ["Rename…", "Close tab"]);

    let chosen = shell.update(|s, w, cx| s.choose_menu_item("Rename…", w, cx));

    assert!(chosen);
    let files_tab = shell.read(|s, _| s.tabs.get(1).unwrap().id);
    assert_eq!(
        shell.read(|s, _| s.renaming.as_ref().map(|r| r.id)),
        Some(files_tab)
    );
}

#[test]
fn a_chord_is_named_in_the_active_tabs_menu_only() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path(), &[FIRST]);
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, window, cx| s.open_files_tab(None, window, cx));
    let chipped = |shell: &mut TestShell, ix: usize| {
        shell.update(|s, w, cx| {
            s.close_menu(cx);
            s.show_tab(1 - ix, w, cx);
            s.show_tab(ix, w, cx);
            s.open_tab_menu(ix, point(px(10.), px(10.)), cx)
        });
        shell.read(|s, _| s.menu_chipped_labels())
    };
    let other = |shell: &mut TestShell, ix: usize| {
        shell.update(|s, w, cx| {
            s.close_menu(cx);
            s.show_tab(ix, w, cx);
            s.open_tab_menu(1 - ix, point(px(10.), px(10.)), cx)
        });
        shell.read(|s, _| s.menu_chipped_labels())
    };

    assert_eq!(
        chipped(&mut shell, 1),
        ["Rename…"],
        "the Files tab in front"
    );
    assert!(other(&mut shell, 1).is_empty(), "the session Tab behind it");
    assert_eq!(
        chipped(&mut shell, 0),
        [
            "Rename…",
            "Broadcast input to…",
            "Start logging…",
            "Open Files tab",
            "Port forwards…",
            "Theme…"
        ],
        "the session Tab in front"
    );
    assert!(other(&mut shell, 0).is_empty(), "the Files tab behind it");
}
