//! The main window built on a configuration folder the test passes in, and shown to use that
//! folder and no other.
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use super::hostlist::Recent;
use super::testing::TestShell;
use crate::connections::{self, Connection};
use crate::keymap::ShortcutId;
use crate::saved_connections::{Origin, SavedConnections};
use crate::settings::Settings;
use crate::snippets::{self, Snippet};
use crate::tabs_store::{SavedKind, SavedTab, SavedTabs};

/// Set for the child run of [`the_window_leaves_every_other_folder_alone`]: the folder to open.
const GIVEN: &str = "TERN_TEST_GIVEN_DIR";

fn host(name: &str) -> Connection {
    Connection {
        name: name.into(),
        host: "10.0.0.1".into(),
        port: 22,
        user: "deploy".into(),
        ..Connection::default()
    }
}

/// A folder holding one of everything the window reads at start-up, all named `tag`.
fn seed(dir: &Path, tag: &str, sidebar_width: f32) {
    let alias = format!("{tag}-host");
    connections::save(dir, &[host(&alias)]).unwrap();
    Settings {
        sidebar_width,
        ..Settings::default()
    }
    .save(dir)
    .unwrap();
    snippets::save(
        dir,
        &[Snippet {
            name: format!("{tag}-snippet"),
            command: "uptime".into(),
        }],
    )
    .unwrap();
    SavedTabs {
        tabs: vec![SavedTab {
            kind: SavedKind::Ssh {
                alias: alias.clone(),
            },
            title: None,
        }],
        active: 0,
    }
    .save(dir)
    .unwrap();
    let mut recent = Recent::default();
    recent.touch(&alias, 1);
    recent.save(dir).unwrap();
}

/// What a person sees on opening: the sidebar's hosts, the tab strip, the sidebar's width,
/// the snippets and the recent connections.
#[derive(Debug, PartialEq)]
struct Shown {
    hosts: Vec<String>,
    tabs: Vec<String>,
    sidebar_width: f32,
    snippets: Vec<String>,
    recent: Vec<String>,
}

fn shown(shell: &TestShell) -> Shown {
    shell.read(|s, cx| Shown {
        hosts: s.hosts(cx).iter().map(|h| h.alias.clone()).collect(),
        tabs: s.tabs.iter().map(|t| t.front().host.clone()).collect(),
        sidebar_width: s.settings.sidebar_width,
        snippets: s.snippets.items.iter().map(|i| i.name.clone()).collect(),
        recent: s.recent_aliases(),
    })
}

fn names(of: &[&str]) -> Vec<String> {
    of.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn the_window_shows_what_the_folder_it_was_given_holds() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path(), "given", 300.0);
    let shell = TestShell::open(dir.path());
    assert_eq!(
        shown(&shell),
        Shown {
            hosts: names(&["given-host"]),
            tabs: names(&["given-host"]),
            sidebar_width: 300.0,
            snippets: names(&["given-snippet"]),
            recent: names(&["given-host"]),
        }
    );
}

/// Every file directly under `dir`, with its bytes.
fn contents(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file())
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read(&p).unwrap(),
            )
        })
        .collect()
}

/// The child half of the decoy run: opens the window on `$TERN_TEST_GIVEN_DIR` while
/// `$TERN_CONFIG_DIR` names the decoy, uses it, and checks the given folder took every write.
/// It does nothing in a plain run.
#[test]
fn child_of_the_decoy_run() {
    let Some(given) = std::env::var_os(GIVEN) else {
        return;
    };
    let given = Path::new(&given);
    let mut shell = TestShell::open(given);
    assert_eq!(shown(&shell).hosts, names(&["given-host"]), "hosts");
    assert_eq!(shown(&shell).tabs, names(&["given-host"]), "tabs");
    assert_eq!(shown(&shell).sidebar_width, 300.0, "sidebar width");
    assert_eq!(
        shown(&shell).snippets,
        names(&["given-snippet"]),
        "snippets"
    );
    assert_eq!(shown(&shell).recent, names(&["given-host"]), "recent");

    shell.update(|s, _, cx| s.update_settings(|set| set.sidebar_collapsed = true, cx));
    shell.update(|s, _, _| s.record_recent("later-host"));
    shell.update(|s, _, cx| {
        s.delete_snippet(0, cx);
        s.delete_snippet(0, cx);
    });
    shell.update(|s, _, cx| s.set_shortcut(ShortcutId::Snippets, "cmd-shift-9", cx));
    shell.update(|s, window, cx| s.close_tab_at(0, window, cx));
    Settings {
        sidebar_width: 260.0,
        ..Settings::default()
    }
    .save(given)
    .unwrap();
    shell.update(|s, _, cx| s.reload_synced(cx));
    assert_eq!(shown(&shell).sidebar_width, 260.0, "settings after a sync");

    let files = contents(given);
    let text = |name: &str| String::from_utf8(files[name].clone()).unwrap();
    assert!(text("recent.json").contains("later-host"), "recent saved");
    assert!(text("recent.json").contains("given-host"), "recent kept");
    assert!(!text("snippets.json").contains("given-snippet"), "snippet");
    assert!(text("keymap.json").contains("cmd-shift-9"), "shortcut");
    assert!(!text("tabs.json").contains("given-host"), "tabs saved");
}

#[test]
fn the_window_leaves_every_other_folder_alone() {
    let given = tempfile::tempdir().unwrap();
    let decoy = tempfile::tempdir().unwrap();
    seed(given.path(), "given", 300.0);
    seed(decoy.path(), "decoy", 380.0);
    let before = contents(decoy.path());

    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "shell::window_tests::child_of_the_decoy_run"])
        .args(["--nocapture", "--test-threads=1"])
        .env("TERN_CONFIG_DIR", decoy.path())
        .env(GIVEN, given.path())
        .output()
        .unwrap();
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "child failed:\n{log}");
    assert!(log.contains("1 passed"), "child did not run:\n{log}");
    assert_eq!(contents(decoy.path()), before, "the decoy folder changed");
}

/// Whatever changes the catalog, the open Files tab lists the new hosts: no caller has to say so.
#[test]
fn an_open_files_tab_lists_a_host_the_catalog_just_gained() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path(), "given", 300.0);
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, window, cx| s.open_files_tab(None, window, cx));
    shell.update(|_, _, cx| {
        SavedConnections::global(cx).update(cx, |saved, cx| {
            saved
                .save(None, host("later-host"), Origin::Local, cx)
                .unwrap();
        });
    });

    let listed = shell.read(|s, cx| {
        s.tabs
            .iter()
            .flat_map(|t| t.panes())
            .find_map(|p| match &p.content {
                super::Content::Files(view) => Some(
                    view.read(cx)
                        .hosts
                        .iter()
                        .map(|h| h.alias.clone())
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
    });
    assert_eq!(listed, Some(names(&["given-host", "later-host"])));
}

#[test]
fn a_check_for_updates_in_the_window_leaves_one_entry_in_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    shell.updates.offer("0.9.0");
    shell.update(|s, _, cx| s.check_now(cx));
    let kept = shell.read(|_, cx| {
        crate::activity_log::ActivityLog::global(cx)
            .read(cx)
            .entries()
            .map(|e| e.text.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(kept, ["tern 0.9.0 is ready; it installs when tern quits"]);
    assert!(shell.read(|s, cx| s.update_waiting(cx)));
    assert_eq!(shell.updates.installs(), 0);
}

#[test]
fn with_the_window_open_the_daily_check_runs_at_launch_and_a_staged_update_installs_once_at_quit() {
    let dir = tempfile::tempdir().unwrap();
    let fake = crate::updates::fake::Fake::new();
    fake.offer("0.9.0");
    let mut shell = TestShell::open_with(dir.path(), fake.clone());
    assert_eq!(fake.checks(), 1);
    assert!(shell.read(|s, cx| s.update_waiting(cx)));
    assert_eq!(fake.installs(), 0);
    shell.quit();
    assert_eq!(fake.installs(), 1);
}

#[test]
fn turning_check_for_updates_off_in_the_window_stops_the_daily_check() {
    let dir = tempfile::tempdir().unwrap();
    let fake = crate::updates::fake::Fake::new();
    let mut shell = TestShell::open_with(dir.path(), fake.clone());
    assert_eq!(fake.checks(), 1);
    shell.update(|s, _, cx| s.update_settings(|st| st.check_for_updates = false, cx));
    fake.pass(std::time::Duration::from_secs(3 * 24 * 60 * 60));
    shell.advance_clock(std::time::Duration::from_secs(3 * 24 * 60 * 60));
    assert_eq!(fake.checks(), 1);
}

#[test]
fn a_sync_that_turns_check_for_updates_off_stops_the_daily_check() {
    let dir = tempfile::tempdir().unwrap();
    let fake = crate::updates::fake::Fake::new();
    let mut shell = TestShell::open_with(dir.path(), fake.clone());
    assert_eq!(fake.checks(), 1);
    Settings {
        check_for_updates: false,
        ..Settings::default()
    }
    .save(dir.path())
    .unwrap();
    shell.update(|s, _, cx| s.reload_synced(cx));
    fake.pass(std::time::Duration::from_secs(3 * 24 * 60 * 60));
    shell.advance_clock(std::time::Duration::from_secs(3 * 24 * 60 * 60));
    assert_eq!(fake.checks(), 1);
}

#[test]
fn failed_open_with_a_tab_in_front_raises_an_alert() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path(), "front", 300.0);
    let mut shell = TestShell::open(dir.path());
    assert!(shell.read(|s, _| s.tabs.active_tab().is_some()));

    shell.update(|s, window, cx| s.connect_target("deploy@example.com:notaport", window, cx));

    let expected = "Could not open that: invalid port in connection target: notaport";
    let entries: Vec<_> = shell.read(|_, cx| {
        crate::activity_log::ActivityLog::global(cx)
            .read(cx)
            .entries()
            .map(|e| (e.kind, e.text.clone(), e.failed))
            .collect()
    });
    assert_eq!(
        entries,
        [(crate::messages::Kind::Alert, expected.to_owned(), true)]
    );
    assert_eq!(
        shell.read(|s, _| s.snackbar_text().map(str::to_owned)),
        Some(expected.to_owned())
    );
    assert_eq!(shell.read(|s, _| s.error.clone()), None);
}

#[test]
fn failed_split_raises_an_alert() {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path(), "front", 300.0);
    let mut shell = TestShell::open(dir.path());
    let pane = shell.read(|s, _| s.focused_pane().unwrap());

    shell.update(|s, window, cx| {
        s.split_with_target(
            pane,
            crate::split::Direction::Right,
            "deploy@example.com:notaport",
            window,
            cx,
        );
    });

    let expected = "Could not open that: invalid port in connection target: notaport";
    let entries: Vec<_> = shell.read(|_, cx| {
        crate::activity_log::ActivityLog::global(cx)
            .read(cx)
            .entries()
            .map(|e| (e.kind, e.text.clone(), e.failed))
            .collect()
    });
    assert_eq!(
        entries,
        [(crate::messages::Kind::Alert, expected.to_owned(), true)]
    );
    assert_eq!(
        shell.read(|s, _| s.snackbar_text().map(str::to_owned)),
        Some(expected.to_owned())
    );
    assert_eq!(shell.read(|s, _| s.error.clone()), None);
}

#[test]
fn failed_open_with_no_tab_shows_the_empty_window_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    assert!(shell.read(|s, _| s.tabs.active_tab().is_none()));

    shell.update(|s, window, cx| s.connect_target("deploy@example.com:notaport", window, cx));

    let (title, detail) = shell.read(|s, cx| s.empty_window_message(cx));
    assert_eq!(title.as_ref(), "Could not open that");
    assert_eq!(
        detail.as_deref(),
        Some("invalid port in connection target: notaport")
    );
    let entries = shell.read(|_, cx| {
        crate::activity_log::ActivityLog::global(cx)
            .read(cx)
            .entries()
            .len()
    });
    assert_eq!(entries, 0);
    assert_eq!(
        shell.read(|s, _| s.snackbar_text().map(str::to_owned)),
        None
    );
}

#[test]
fn failed_open_with_no_tab_while_settings_is_open_is_kept_for_the_empty_window() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, window, cx| s.toggle_settings(window, cx));
    assert!(shell.read(|s, _| s.in_settings()));

    shell.update(|s, window, cx| s.connect_target("deploy@example.com:notaport", window, cx));

    let kept = shell.read(|_, cx| {
        crate::activity_log::ActivityLog::global(cx)
            .read(cx)
            .entries()
            .count()
    });
    assert_eq!(kept, 0, "nothing is raised for the Activity list");
    assert_eq!(
        shell.read(|s, _| s.error.clone()),
        Some("invalid port in connection target: notaport".to_owned()),
        "the empty window shows it when Settings closes"
    );
}

#[test]
fn leaving_settings_or_switching_sections_clears_settings_search_field() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());

    shell.update(|s, window, cx| s.toggle_settings(window, cx));
    shell.update(|s, _, cx| {
        s.settings_search_input()
            .update(cx, |input, cx| input.set_text("key", cx));
    });
    assert_eq!(
        shell.read(|s, cx| s.settings_search_input().read(cx).text().to_owned()),
        "key"
    );

    // Switching sections clears the search field.
    shell.update(|s, window, cx| s.open_settings_at_about(window, cx));
    assert_eq!(
        shell.read(|s, cx| s.settings_search_input().read(cx).text().to_owned()),
        ""
    );

    // Leaving Settings also clears the search field for the next visit.
    shell.update(|s, _, cx| {
        s.settings_search_input()
            .update(cx, |input, cx| input.set_text("font", cx));
    });
    shell.update(|s, window, cx| s.toggle_settings(window, cx));
    assert_eq!(
        shell.read(|s, cx| s.settings_search_input().read(cx).text().to_owned()),
        ""
    );
}

#[test]
fn overlay_open_state_comes_from_the_overlay_slot() {
    use crate::main_area::Overlay;

    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());

    assert!(!shell.read(|s, _| s.has_overlay()));
    assert!(!shell.read(|s, _| s.is_overlay_open(Overlay::Picker)));

    shell.update(|s, window, cx| s.toggle_picker(window, cx));
    assert!(shell.read(|s, _| s.has_overlay()));
    assert!(shell.read(|s, _| s.is_overlay_open(Overlay::Picker)));

    // Opening another overlay replaces the picker in the single slot.
    shell.update(|s, window, cx| {
        s.open_import_with_hosts(Vec::new(), String::new(), window, cx);
    });
    assert!(shell.read(|s, _| s.has_overlay()));
    assert!(!shell.read(|s, _| s.is_overlay_open(Overlay::Picker)));
    assert!(shell.read(|s, _| s.is_overlay_open(Overlay::Import)));

    // Toggling the picker while Import is open replaces Import, and toggling again closes it.
    shell.update(|s, window, cx| s.toggle_picker(window, cx));
    assert!(shell.read(|s, _| s.is_overlay_open(Overlay::Picker)));
    assert!(!shell.read(|s, _| s.is_overlay_open(Overlay::Import)));
    shell.update(|s, window, cx| s.toggle_picker(window, cx));
    assert!(!shell.read(|s, _| s.has_overlay()));
    assert!(!shell.read(|s, _| s.is_overlay_open(Overlay::Picker)));

    // Context menu also reports through the overlay slot.
    shell.update(|s, _, cx| s.open_tabs_menu(gpui::point(gpui::px(10.), gpui::px(10.)), cx));
    assert!(shell.read(|s, _| s.has_overlay()));
    assert!(shell.read(|s, _| s.is_overlay_open(Overlay::ContextMenu)));
    shell.update(|s, _, cx| s.close_menu(cx));
    assert!(!shell.read(|s, _| s.has_overlay()));
    assert!(!shell.read(|s, _| s.is_overlay_open(Overlay::ContextMenu)));
}

/// Opens a split tab with `first` on the left and `second` on the right (focus in `second`),
/// using idle sessions so no network dial runs.
fn open_split_tab(shell: &mut TestShell, first: &str, second: &str) {
    let spec_a = tern_ssh::ConnectSpec::parse("deploy@10.0.0.1").unwrap();
    let spec_b = tern_ssh::ConnectSpec::parse("deploy@10.0.0.2").unwrap();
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
        shell.read(|s, _| s.forwards_panel_title()),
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
        shell.read(|s, _| s.forwards_panel_title()),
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
    let other_spec = tern_ssh::ConnectSpec::parse("deploy@10.0.0.3").unwrap();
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
    assert!(shell.update(|s, window, cx| s.trigger_snackbar_action(window, cx)));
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
    let strip_labels: Vec<String> = shell.read(|s, cx| {
        s.tab_infos(cx)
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
        shell.read(|s, _| s.forwards_panel_title()),
        Some("Port forwards on primary".to_owned())
    );

    let rewritten: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("tabs.json")).unwrap())
            .unwrap();
    let expected: serde_json::Value = serde_json::from_str(old_json).unwrap();
    assert_eq!(rewritten, expected);
}
