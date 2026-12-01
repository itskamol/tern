//! What the tabs menu, the port forwards popover, the disconnect Alert and a Tab's title after a
//! relaunch name. The menu, the popover and the title are the Focused pane's Host or the
//! person's title; the Alert is the Host of the Pane whose Session closed. None is the Host
//! the Tab was opened on.
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

use super::testing::TestShell;
use super::window_tests::{host, names};
use crate::connections;

/// A Tab opened on `first` and split with `second`, over Idle Sessions so no network dial runs.
fn open_split_tab(shell: &mut TestShell, first: &str, second: &str) {
    let spec_a = crate::shell::testing::spec("deploy@10.0.0.1");
    let spec_b = crate::shell::testing::spec("deploy@10.0.0.2");
    shell.update(|s, window, cx| {
        s.open_tab(crate::session::Launch::SshIdle(spec_a), first, window, cx);
    });
    shell.draw();
    let first_pane = shell.read(|s, _| s.focused_pane().unwrap());
    shell.update(|s, window, cx| {
        s.split_with(
            first_pane,
            crate::split::Direction::Right,
            crate::session::Launch::SshIdle(spec_b),
            second,
            window,
            cx,
        );
    });
    assert_eq!(shell.read(|s, _| s.tabs[0].panes().len()), 2);
}

#[test]
fn tabs_menu_names_split_tab_by_focused_pane_host() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    open_split_tab(&mut shell, "web-01", "db-01");

    shell.update(|s, _, cx| s.open_tabs_menu(gpui::point(gpui::px(10.), gpui::px(10.)), cx));

    assert_eq!(shell.read(|s, _| s.menu_labels()), names(&["db-01  ✓"]));
}

#[test]
fn tabs_menu_names_split_tab_by_custom_title() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    open_split_tab(&mut shell, "web-01", "db-01");
    shell.update(|s, _, _| s.tabs.set_title(0, Some("deploy".into())));

    shell.update(|s, _, cx| s.open_tabs_menu(gpui::point(gpui::px(10.), gpui::px(10.)), cx));

    assert_eq!(shell.read(|s, _| s.menu_labels()), names(&["deploy  ✓"]));
}

#[test]
fn forwards_popover_names_focused_pane_host_on_split_tab() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    open_split_tab(&mut shell, "web-01", "db-01");

    shell.update(|s, window, cx| {
        s.open_forwards_panel(0, gpui::point(gpui::px(10.), gpui::px(10.)), window, cx);
    });

    assert_eq!(
        shell.read(|s, _| s.forwards_tab().map(super::Shell::forwards_title)),
        Some("Port forwards on db-01".to_owned())
    );
}

#[test]
fn forwards_popover_names_custom_title_when_set() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    open_split_tab(&mut shell, "web-01", "db-01");
    shell.update(|s, _, _| s.tabs.set_title(0, Some("deploy".into())));

    shell.update(|s, window, cx| {
        s.open_forwards_panel(0, gpui::point(gpui::px(10.), gpui::px(10.)), window, cx);
    });

    assert_eq!(
        shell.read(|s, _| s.forwards_tab().map(super::Shell::forwards_title)),
        Some("Port forwards on deploy".to_owned())
    );
}

#[test]
fn disconnect_alert_names_closed_panes_host_and_show_focuses_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    open_split_tab(&mut shell, "web-01", "db-01");
    let first_pane = shell.read(|s, _| s.tabs[0].panes()[0].id);
    let second_pane = shell.read(|s, _| s.tabs[0].panes()[1].id);
    let second_session = shell.read(|s, _| s.tabs[0].panes()[1].session().unwrap().clone());

    // Leave focus on the first pane of tab 0, then bring another tab in front.
    shell.update(|s, window, cx| s.focus_pane(first_pane, window, cx));
    let other_spec = crate::shell::testing::spec("deploy@10.0.0.3");
    shell.update(|s, window, cx| {
        s.open_tab(
            crate::session::Launch::SshIdle(other_spec),
            "app-01",
            window,
            cx,
        );
    });
    assert_eq!(shell.read(|s, _| s.tabs.active()), 1);

    shell.update(|_, _, cx| second_session.update(cx, |sess, cx| sess.close_for_test(cx)));

    assert_eq!(
        shell.read(|s, _| s.snackbar_text().map(str::to_owned)),
        Some("db-01 disconnected".to_owned())
    );
    assert!(!shell.update(|s, _, _| s.snackbar_is_leaving()), "on show");
    assert!(shell.update(|s, window, cx| s.trigger_snackbar_action(window, cx)));
    assert!(
        shell.update(|s, _, _| s.snackbar_is_leaving()),
        "the press dismisses it, as a click does"
    );
    assert_eq!(shell.read(|s, _| s.tabs.active()), 0);
    assert_eq!(shell.read(|s, _| s.focused_pane()), Some(second_pane));
}

#[test]
fn disconnect_alert_not_raised_in_front_tab_with_settings_closed() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    open_split_tab(&mut shell, "web-01", "db-01");
    let second_session = shell.read(|s, _| s.tabs[0].panes()[1].session().unwrap().clone());

    shell.update(|_, _, cx| second_session.update(cx, |sess, cx| sess.close_for_test(cx)));

    assert_eq!(
        shell.read(|s, _| s.snackbar_text().map(str::to_owned)),
        None
    );
    let entries = shell.read(|_, cx| {
        crate::activity_log::ActivityLog::global(cx)
            .read(cx)
            .entries()
            .count()
    });
    assert_eq!(entries, 0);
}

#[test]
fn disconnect_alert_raised_while_settings_open_and_show_focuses_pane() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    open_split_tab(&mut shell, "web-01", "db-01");
    let first_pane = shell.read(|s, _| s.tabs[0].panes()[0].id);
    let second_pane = shell.read(|s, _| s.tabs[0].panes()[1].id);
    let second_session = shell.read(|s, _| s.tabs[0].panes()[1].session().unwrap().clone());

    shell.update(|s, window, cx| {
        s.focus_pane(first_pane, window, cx);
        s.toggle_settings(window, cx);
    });
    assert!(shell.read(|s, _| s.in_settings()));

    shell.update(|_, _, cx| second_session.update(cx, |sess, cx| sess.close_for_test(cx)));

    assert_eq!(
        shell.read(|s, _| s.snackbar_text().map(str::to_owned)),
        Some("db-01 disconnected".to_owned())
    );
    assert!(shell.update(|s, window, cx| s.trigger_snackbar_action(window, cx)));
    assert!(!shell.read(|s, _| s.in_settings()));
    assert_eq!(shell.read(|s, _| s.tabs.active()), 0);
    assert_eq!(shell.read(|s, _| s.focused_pane()), Some(second_pane));
}

#[test]
fn saved_tabs_in_old_format_restore_and_keep_custom_title_everywhere() {
    let dir = tempfile::tempdir().unwrap();
    connections::save(dir.path(), &[host("web-01"), host("db-01")]).unwrap();
    let old_json = r#"{
  "tabs": [
    {
      "kind": "ssh",
      "alias": "web-01",
      "title": "primary"
    },
    {
      "kind": "ssh",
      "alias": "db-01"
    }
  ],
  "active": 1
}"#;
    std::fs::write(dir.path().join("tabs.json"), old_json).unwrap();

    let mut shell = TestShell::open(dir.path());

    assert_eq!(
        shell.read(|s, _| s.tabs.active()),
        1,
        "active slot restored"
    );
    let strip_labels: Vec<String> = shell.update(|s, window, cx| {
        let list = s.chrome_list(window, cx);
        s.tab_infos(&list, cx)
            .into_iter()
            .map(|info| info.label().to_owned())
            .collect()
    });
    assert_eq!(strip_labels, names(&["primary", "db-01"]));

    shell.update(|s, _, cx| s.open_tabs_menu(gpui::point(gpui::px(10.), gpui::px(10.)), cx));
    assert_eq!(
        shell.read(|s, _| s.menu_labels()),
        names(&["primary", "db-01  ✓"])
    );

    shell.update(|s, window, cx| {
        s.open_forwards_panel(0, gpui::point(gpui::px(10.), gpui::px(10.)), window, cx);
    });
    assert_eq!(
        shell.read(|s, _| s.forwards_tab().map(super::Shell::forwards_title)),
        Some("Port forwards on primary".to_owned())
    );

    let rewritten: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("tabs.json")).unwrap())
            .unwrap();
    let expected: serde_json::Value = serde_json::from_str(old_json).unwrap();
    assert_eq!(rewritten, expected);
}
