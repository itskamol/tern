//! Window-level tests for the five commands added to the menu bar and Settings → Shortcuts:
//! Port forwards, Broadcast input, Session logging, Rename tab and Theme.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use super::testing::TestShell;
use super::{
    OpenPortForwards, OpenThemePicker, RenameTab, ThemeTarget, ToggleBroadcast,
    ToggleSessionLogging,
};
use crate::connections::{self, Connection};
use crate::keymap::ShortcutId;
use crate::main_area::Overlay;
use crate::tabs_store::{SavedKind, SavedTab, SavedTabs};

fn connection(name: &str) -> Connection {
    Connection {
        name: name.into(),
        host: "10.0.0.1".into(),
        port: 22,
        user: "deploy".into(),
        ..Connection::default()
    }
}

fn seed_two_tabs(dir: &Path) {
    connections::save(dir, &[connection("alpha"), connection("beta")]).unwrap();
    SavedTabs {
        tabs: vec![
            SavedTab {
                kind: SavedKind::Ssh {
                    alias: "alpha".into(),
                },
                title: None,
            },
            SavedTab {
                kind: SavedKind::Ssh {
                    alias: "beta".into(),
                },
                title: None,
            },
        ],
        active: 1,
    }
    .save(dir)
    .unwrap();
}

fn dispatch<A: gpui::Action>(shell: &mut TestShell, action: A) {
    shell.update(|s, window, cx| window.focus(&s.focus, cx));
    shell.draw();
    shell.update(|_, window, cx| window.dispatch_action(Box::new(action), cx));
}

/// Port forwards, Broadcast input, Session logging and Theme: the commands of a Session.
fn dispatch_session_commands(shell: &mut TestShell) {
    dispatch(shell, OpenPortForwards);
    dispatch(shell, ToggleBroadcast);
    dispatch(shell, ToggleSessionLogging);
    dispatch(shell, OpenThemePicker);
}

/// No port forwards panel, broadcast list, theme picker or log came of them.
fn assert_session_commands_did_nothing(shell: &TestShell) {
    shell.read(|s, cx| {
        assert!(s.panels.forwards.is_none());
        assert!(!s.is_overlay_open(Overlay::Broadcast));
        assert!(!s.is_overlay_open(Overlay::Theme));
        let logging = s
            .tabs
            .iter()
            .filter_map(|t| t.session())
            .any(|session| session.read(cx).is_logging());
        assert!(!logging);
    });
}

/// The window on `seed_two_tabs`' folder with Settings in the Main area, and the folder.
fn settings_over_two_tabs() -> (TestShell, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    seed_two_tabs(dir.path());
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, window, cx| s.toggle_settings(window, cx));
    assert!(shell.read(|s, _| s.in_settings()));
    (shell, dir)
}

/// The window on `seed_two_tabs`' folder, `beta` in front, and the folder.
fn two_tabs() -> (TestShell, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    seed_two_tabs(dir.path());
    (TestShell::open(dir.path()), dir)
}

#[test]
fn with_no_tab_open_every_command_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());

    dispatch_session_commands(&mut shell);
    dispatch(&mut shell, RenameTab);

    assert_session_commands_did_nothing(&shell);
    assert!(shell.read(|s, _| s.renaming.is_none()));
}

#[test]
fn with_the_files_tab_in_front_a_sessions_commands_do_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, window, cx| s.open_files_tab(None, window, cx));

    dispatch_session_commands(&mut shell);

    assert_session_commands_did_nothing(&shell);
}

#[test]
fn with_the_files_tab_in_front_rename_tab_renames_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, window, cx| s.open_files_tab(None, window, cx));

    dispatch(&mut shell, RenameTab);

    assert!(shell.read(|s, _| s.is_renaming(0)));
}

#[test]
fn with_settings_in_the_main_area_a_sessions_commands_do_nothing() {
    let (mut shell, _dir) = settings_over_two_tabs();

    dispatch_session_commands(&mut shell);

    assert_session_commands_did_nothing(&shell);
}

#[test]
fn with_settings_in_the_main_area_rename_tab_renames_the_active_tab() {
    let (mut shell, _dir) = settings_over_two_tabs();

    dispatch(&mut shell, RenameTab);

    assert!(shell.read(|s, _| s.is_renaming(1)));
}

#[test]
fn port_forwards_opens_for_the_active_tab() {
    let (mut shell, _dir) = two_tabs();

    dispatch(&mut shell, OpenPortForwards);

    assert_eq!(
        shell.read(|s, _| s.forwards_tab().map(super::Shell::forwards_title)),
        Some("Port forwards on beta".to_owned())
    );
}

#[test]
fn broadcast_input_opens_the_receiver_list_for_the_active_tab() {
    let (mut shell, _dir) = two_tabs();
    let beta_pane = shell.read(|s, _| s.tabs[1].focused());

    dispatch(&mut shell, ToggleBroadcast);

    assert!(shell.read(|s, _| s.is_overlay_open(Overlay::Broadcast)));
    assert_eq!(
        shell.read(|s, _| s.broadcast.as_ref().map(|b| b.source)),
        Some(beta_pane)
    );
}

#[test]
fn broadcast_input_while_broadcasting_stops_it() {
    let (mut shell, _dir) = two_tabs();
    let beta_tab = shell.read(|s, _| s.tabs[1].id);
    dispatch(&mut shell, ToggleBroadcast);
    let alpha_pane = shell.read(|s, _| s.tabs[0].focused());
    shell.update(|s, _, cx| s.toggle_broadcast_target(alpha_pane, cx));
    assert!(shell.read(|s, _| s.is_broadcasting(beta_tab)));

    dispatch(&mut shell, ToggleBroadcast);

    assert!(!shell.read(|s, _| s.is_broadcasting(beta_tab)));
    assert!(!shell.read(|s, _| s.is_overlay_open(Overlay::Broadcast)));
}

#[test]
fn session_logging_starts_on_the_active_tab_only() {
    let (mut shell, _dir) = two_tabs();

    dispatch(&mut shell, ToggleSessionLogging);

    shell.read(|s, cx| {
        assert!(!s.tabs[0].session().unwrap().read(cx).is_logging());
        assert!(s.tabs[1].session().unwrap().read(cx).is_logging());
    });
}

#[test]
fn session_logging_while_logging_stops_it() {
    let (mut shell, _dir) = two_tabs();
    dispatch(&mut shell, ToggleSessionLogging);
    assert!(shell.read(|s, cx| s.tabs[1].session().unwrap().read(cx).is_logging()));

    dispatch(&mut shell, ToggleSessionLogging);

    assert!(!shell.read(|s, cx| s.tabs[1].session().unwrap().read(cx).is_logging()));
}

#[test]
fn rename_tab_renames_the_active_tab() {
    let (mut shell, _dir) = two_tabs();

    dispatch(&mut shell, RenameTab);

    assert!(shell.read(|s, _| !s.is_renaming(0) && s.is_renaming(1)));
}

#[test]
fn theme_opens_the_theme_picker_for_the_active_tabs_host() {
    let (mut shell, _dir) = two_tabs();

    dispatch(&mut shell, OpenThemePicker);

    assert!(shell.read(|s, _| s.is_overlay_open(Overlay::Theme)));
    let target = shell.read(|s, cx| s.theme_picker().unwrap().read(cx).revert_state().0);
    assert_eq!(target, ThemeTarget::Host("beta".into()));
}

#[test]
fn theme_on_a_split_tab_acts_on_the_host_of_its_focused_pane() {
    let (mut shell, _dir) = two_tabs();
    let beta = shell.read(|s, _| s.focused_pane().unwrap());
    let spec = super::testing::spec("deploy@10.0.0.2");
    shell.update(|s, window, cx| {
        s.split_with(
            beta,
            crate::split::Direction::Right,
            crate::session::Launch::SshIdle(spec),
            "alpha",
            window,
            cx,
        );
    });
    let target = |shell: &mut TestShell| {
        dispatch(shell, OpenThemePicker);
        let target = shell.read(|s, cx| s.theme_picker().unwrap().read(cx).revert_state().0);
        shell.update(|s, _, cx| {
            s.discard_theme_picker(cx);
            s.close_overlay(Overlay::Theme);
        });
        target
    };

    assert_eq!(
        target(&mut shell),
        ThemeTarget::Host("alpha".into()),
        "the new pane has the focus"
    );
    shell.update(|s, window, cx| s.focus_pane(beta, window, cx));
    assert_eq!(target(&mut shell), ThemeTarget::Host("beta".into()));
}

#[test]
fn rebinding_a_command_with_no_default_chord_dispatches_it() {
    let dir = tempfile::tempdir().unwrap();
    seed_two_tabs(dir.path());
    let mut shell = TestShell::open(dir.path());

    shell.update(|s, _, cx| s.set_shortcut(ShortcutId::RenameTab, "cmd-shift-y", cx));
    shell.update(|s, window, cx| window.focus(&s.focus, cx));
    shell.draw();
    shell.dispatch_keystroke("cmd-shift-y");

    assert!(shell.read(|s, _| s.is_renaming(1)));
}

#[test]
fn a_broadcast_row_picks_its_pane_after_the_list_changed_under_it() {
    let (mut shell, _dir) = two_tabs();
    shell.update(|s, window, cx| {
        let spec = super::testing::spec("deploy@10.0.0.3");
        s.open_tab(super::Launch::SshIdle(spec), "gamma", window, cx);
    });
    let (source, gamma) = shell.read(|s, _| (s.tabs[1].focused(), s.tabs[2].focused()));
    shell.update(|s, _, cx| s.open_broadcast_picker(1, gpui::Point::default(), cx));
    let row = shell.update(|s, window, cx| {
        let list = s.chrome_list(window, cx);
        let rows = s.broadcast_rows(source, &list, cx);
        rows.into_iter().find(|r| r.label == "gamma").unwrap()
    });
    // The Tab before it closes between the frame and the click.
    shell.update(|s, window, cx| s.close_tab_at(0, window, cx));

    shell.update(|s, _, cx| s.toggle_broadcast_target(row.id, cx));

    assert!(shell.read(|s, _| s.broadcast.as_ref().unwrap().targets == [gamma]));
}

#[test]
fn a_broadcast_row_whose_tab_closed_picks_nothing() {
    let (mut shell, _dir) = two_tabs();
    let alpha = shell.read(|s, _| s.tabs[0].focused());
    shell.update(|s, _, cx| s.open_broadcast_picker(1, gpui::Point::default(), cx));
    // The row's own Tab closes between the frame and the click.
    shell.update(|s, window, cx| s.close_tab_at(0, window, cx));

    shell.update(|s, _, cx| s.toggle_broadcast_target(alpha, cx));

    assert!(shell.read(|s, _| s.broadcast.as_ref().unwrap().targets.is_empty()));
}

#[test]
fn broadcasting_within_a_single_split_tab_targets_its_sibling_pane_and_stops_when_closed() {
    let dir = tempfile::tempdir().unwrap();
    connections::save(dir.path(), &[connection("dev"), connection("alpha")]).unwrap();
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, window, cx| {
        let spec = super::testing::spec("deploy@10.0.0.1");
        s.open_tab(super::Launch::SshIdle(spec), "dev", window, cx);
    });
    let dev_pane = shell.read(|s, _| s.focused_pane().unwrap());
    let tab_id = shell.read(|s, _| s.tabs[0].id);
    shell.update(|s, window, cx| {
        let spec = super::testing::spec("deploy@10.0.0.2");
        s.split_with(
            dev_pane,
            crate::split::Direction::Right,
            super::Launch::SshIdle(spec),
            "alpha",
            window,
            cx,
        );
    });
    let alpha_pane = shell.read(|s, _| s.focused_pane().unwrap());
    assert_ne!(dev_pane, alpha_pane);
    shell.update(|s, window, cx| s.focus_pane(dev_pane, window, cx));

    dispatch(&mut shell, ToggleBroadcast);
    let rows = shell.update(|s, window, cx| {
        let list = s.chrome_list(window, cx);
        s.broadcast_rows(dev_pane, &list, cx)
    });
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, alpha_pane);
    assert_eq!(rows[0].label, "alpha");

    shell.update(|s, _, cx| {
        s.toggle_broadcast_target(alpha_pane, cx);
        // Close the picker while keeping the chosen target, as Escape or clicking a pane does.
        assert!(s.on_broadcast_escape(cx));
    });
    assert!(shell.read(|s, _| s.is_broadcasting(tab_id)));
    assert!(!shell.read(|s, _| s.is_overlay_open(Overlay::Broadcast)));

    // Closing the receiver pane ends the broadcast cleanly.
    shell.update(|s, window, cx| {
        s.focus_pane(alpha_pane, window, cx);
        s.close_pane_or_tab(window, cx);
    });
    assert!(!shell.read(|s, _| s.is_broadcasting(tab_id)));
    assert!(shell.read(|s, _| s.broadcast.is_none()));
}
