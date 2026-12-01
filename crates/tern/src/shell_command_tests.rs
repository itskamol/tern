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

#[test]
fn commands_do_nothing_with_no_tab_files_tab_or_settings_except_rename() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());

    // No tab open: all five commands do nothing.
    dispatch(&mut shell, OpenPortForwards);
    dispatch(&mut shell, ToggleBroadcast);
    dispatch(&mut shell, ToggleSessionLogging);
    dispatch(&mut shell, OpenThemePicker);
    dispatch(&mut shell, RenameTab);
    shell.read(|s, _| {
        assert!(s.panels.forwards.is_none());
        assert!(!s.is_overlay_open(Overlay::Broadcast));
        assert!(!s.is_overlay_open(Overlay::Theme));
        assert!(s.renaming.is_none());
    });

    // Files tab in front: session commands do nothing, Rename Tab renames the Files tab.
    shell.update(|s, window, cx| s.open_files_tab(None, window, cx));
    dispatch(&mut shell, OpenPortForwards);
    dispatch(&mut shell, ToggleBroadcast);
    dispatch(&mut shell, ToggleSessionLogging);
    dispatch(&mut shell, OpenThemePicker);
    shell.read(|s, _| {
        assert!(s.panels.forwards.is_none());
        assert!(!s.is_overlay_open(Overlay::Broadcast));
        assert!(!s.is_overlay_open(Overlay::Theme));
    });
    dispatch(&mut shell, RenameTab);
    assert!(shell.read(|s, _| s.is_renaming(0)));
    shell.update(|s, window, cx| s.cancel_rename(window, cx));

    // Session tab open, but Settings in the Main area: session commands do nothing, Rename Tab works.
    let dir2 = tempfile::tempdir().unwrap();
    seed_two_tabs(dir2.path());
    let mut shell = TestShell::open(dir2.path());
    shell.update(|s, window, cx| s.toggle_settings(window, cx));
    assert!(shell.read(|s, _| s.in_settings()));

    dispatch(&mut shell, OpenPortForwards);
    dispatch(&mut shell, ToggleBroadcast);
    dispatch(&mut shell, ToggleSessionLogging);
    dispatch(&mut shell, OpenThemePicker);
    shell.read(|s, cx| {
        assert!(s.panels.forwards.is_none());
        assert!(!s.is_overlay_open(Overlay::Broadcast));
        assert!(!s.is_overlay_open(Overlay::Theme));
        assert!(!s.tabs[1].session().unwrap().read(cx).is_logging());
    });
    dispatch(&mut shell, RenameTab);
    assert!(shell.read(|s, _| s.is_renaming(1)));
}

#[test]
fn commands_act_on_active_tab_and_toggle_broadcast_and_logging() {
    let dir = tempfile::tempdir().unwrap();
    seed_two_tabs(dir.path());
    let mut shell = TestShell::open(dir.path());
    let beta_id = shell.read(|s, _| s.tabs[1].id);

    // Port forwards opens for the active tab (beta).
    dispatch(&mut shell, OpenPortForwards);
    assert_eq!(
        shell.read(|s, _| s.panels.forwards.as_ref().map(|p| p.tab)),
        Some(beta_id)
    );
    shell.update(|s, window, cx| s.close_forwards_panel(window, cx));

    // Broadcast input opens the picker for beta, and stops broadcasting when already active.
    dispatch(&mut shell, ToggleBroadcast);
    assert!(shell.read(|s, _| s.is_overlay_open(Overlay::Broadcast)));
    assert_eq!(
        shell.read(|s, _| s.broadcast.as_ref().map(|b| b.source)),
        Some(beta_id)
    );
    shell.update(|s, _, cx| s.toggle_broadcast_target(0, cx));
    assert!(shell.read(|s, _| s.is_broadcasting(beta_id)));
    dispatch(&mut shell, ToggleBroadcast);
    assert!(!shell.read(|s, _| s.is_broadcasting(beta_id)));
    assert!(!shell.read(|s, _| s.is_overlay_open(Overlay::Broadcast)));

    // Session logging starts on beta only, then stops on a second dispatch.
    dispatch(&mut shell, ToggleSessionLogging);
    shell.read(|s, cx| {
        assert!(!s.tabs[0].session().unwrap().read(cx).is_logging());
        assert!(s.tabs[1].session().unwrap().read(cx).is_logging());
    });
    dispatch(&mut shell, ToggleSessionLogging);
    shell.read(|s, cx| {
        assert!(!s.tabs[1].session().unwrap().read(cx).is_logging());
    });

    // Rename tab renames the active tab (beta).
    dispatch(&mut shell, RenameTab);
    assert!(shell.read(|s, _| !s.is_renaming(0) && s.is_renaming(1)));
    shell.update(|s, window, cx| s.cancel_rename(window, cx));

    // Theme opens the theme picker for beta.
    dispatch(&mut shell, OpenThemePicker);
    assert!(shell.read(|s, _| s.is_overlay_open(Overlay::Theme)));
    let target = shell.read(|s, cx| s.theme_picker().unwrap().read(cx).revert_state().0);
    assert_eq!(target, ThemeTarget::Host("beta".into()));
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
