//! The main window built on a configuration folder the test passes in, and shown to use that
//! folder and no other.
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use gpui::PlatformInput;
use tern_ssh::SecretString;
use tern_vault::Vault;

use super::hostlist::Recent;
use super::testing::TestShell;
use crate::connections::{self, Connection};
use crate::keeper::{Keeper, LockRule};
use crate::keymap::ShortcutId;
use crate::saved_connections::{Origin, SavedConnections};
use crate::settings::Settings;
use crate::snippets::{self, Snippet};
use crate::tabs_store::{SavedKind, SavedTab, SavedTabs};

/// Set for the child run of [`the_window_leaves_every_other_folder_alone`]: the folder to open.
const GIVEN: &str = "TERN_TEST_GIVEN_DIR";

pub(super) fn host(name: &str) -> Connection {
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

pub(super) fn names(of: &[&str]) -> Vec<String> {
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
fn failed_open_with_no_tab_says_why_on_the_start_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    assert!(shell.read(|s, _| s.tabs.active_tab().is_none()));

    shell.update(|s, window, cx| s.connect_target("deploy@example.com:notaport", window, cx));

    let heading = shell
        .update(|s, window, cx| s.chrome_list(window, cx).start_page)
        .unwrap()
        .heading;
    assert_eq!(heading.title, "Could not open that");
    assert_eq!(
        heading.detail.as_deref(),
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
fn failed_open_with_no_tab_while_settings_is_open_is_kept_for_the_start_page() {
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
        "the Start page shows it when Settings closes"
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

fn lock_rule(shell: &TestShell) -> LockRule {
    shell.read(|_, cx| Keeper::lock_rule(cx))
}

#[test]
fn a_window_built_on_a_folder_tells_the_keeper_its_lock_rule() {
    let dir = tempfile::tempdir().unwrap();
    Settings {
        vault_lock_minutes: 5,
        vault_lock_on_sleep: false,
        ..Settings::default()
    }
    .save(dir.path())
    .unwrap();
    let shell = TestShell::open(dir.path());
    assert_eq!(
        lock_rule(&shell),
        LockRule {
            minutes: 5,
            on_sleep: false
        }
    );
}

#[test]
fn a_settings_edit_tells_the_keeper_the_new_lock_rule() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, _, cx| {
        s.update_settings(
            |st| {
                st.vault_lock_minutes = 60;
                st.vault_lock_on_sleep = false;
            },
            cx,
        )
    });
    assert_eq!(
        lock_rule(&shell),
        LockRule {
            minutes: 60,
            on_sleep: false
        }
    );
}

#[test]
fn a_sync_that_changed_the_settings_tells_the_keeper_the_new_lock_rule() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    Settings {
        vault_lock_minutes: 5,
        vault_lock_on_sleep: false,
        ..Settings::default()
    }
    .save(dir.path())
    .unwrap();
    shell.update(|s, _, cx| s.reload_synced(cx));
    assert_eq!(
        lock_rule(&shell),
        LockRule {
            minutes: 5,
            on_sleep: false
        }
    );
}

/// The vault is open in `shell`'s keeper and the person last typed at `t0`.
fn open_vault_after_input_at(shell: &mut TestShell, t0: Instant) {
    shell.update(|_, _, cx| {
        Keeper::adopt(Vault::new(SecretString::from("p".to_owned())), cx);
        Keeper::person_was_active(t0, cx);
    });
    assert!(shell.read(|_, cx| Keeper::len(cx).is_some()));
}

#[test]
fn the_vault_locks_at_the_idle_time_and_not_a_moment_before() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, _, cx| s.update_settings(|st| st.vault_lock_minutes = 5, cx));
    let t0 = Instant::now();
    open_vault_after_input_at(&mut shell, t0);
    let limit = Duration::from_secs(5 * 60);

    let early = t0 + limit - Duration::from_nanos(1);
    assert_eq!(
        shell.update(|_, _, cx| Keeper::lock_if_idle(early, cx)),
        None
    );
    assert!(shell.read(|_, cx| Keeper::len(cx).is_some()));

    let on_time = shell.update(|_, _, cx| Keeper::lock_if_idle(t0 + limit, cx));
    assert_eq!(on_time, Some(5));
    assert!(shell.read(|_, cx| Keeper::len(cx).is_none()));
}

#[test]
fn with_the_idle_lock_off_the_vault_never_locks_for_idleness() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, _, cx| s.update_settings(|st| st.vault_lock_minutes = 0, cx));
    let t0 = Instant::now();
    open_vault_after_input_at(&mut shell, t0);
    let years = t0 + Duration::from_secs(10 * 365 * 24 * 3600);
    assert_eq!(
        shell.update(|_, _, cx| Keeper::lock_if_idle(years, cx)),
        None
    );
    assert!(shell.read(|_, cx| Keeper::len(cx).is_some()));
}

/// What the person does to the window, as the window's listeners see it.
fn key() -> PlatformInput {
    PlatformInput::KeyDown(gpui::KeyDownEvent {
        keystroke: gpui::Keystroke::parse("a").unwrap(),
        is_held: false,
        prefer_character_input: false,
    })
}

fn mouse_down() -> PlatformInput {
    PlatformInput::MouseDown(gpui::MouseDownEvent {
        button: gpui::MouseButton::Left,
        position: gpui::point(gpui::px(300.), gpui::px(300.)),
        modifiers: gpui::Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    })
}

fn mouse_move() -> PlatformInput {
    PlatformInput::MouseMove(gpui::MouseMoveEvent {
        position: gpui::point(gpui::px(300.), gpui::px(300.)),
        pressed_button: None,
        modifiers: gpui::Modifiers::default(),
    })
}

fn scroll() -> PlatformInput {
    PlatformInput::ScrollWheel(gpui::ScrollWheelEvent {
        position: gpui::point(gpui::px(300.), gpui::px(300.)),
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(10.))),
        modifiers: gpui::Modifiers::default(),
        touch_phase: gpui::TouchPhase::Moved,
    })
}

/// The app's clock, which `advance_clock` moves and the keeper reads.
fn clock(shell: &TestShell) -> Instant {
    shell.read(|_, cx| cx.background_executor().now())
}

#[test]
fn key_mouse_and_scroll_input_to_the_window_tell_the_keeper_the_person_was_active() {
    for (name, event) in [
        ("key", key()),
        ("mouse down", mouse_down()),
        ("mouse move", mouse_move()),
        ("scroll", scroll()),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = TestShell::open(dir.path());
        shell.update(|s, _, cx| s.update_settings(|st| st.vault_lock_minutes = 5, cx));
        shell.draw();
        // The person last did something four minutes ago: two minutes from now the vault is due.
        let started = clock(&shell);
        open_vault_after_input_at(&mut shell, started);
        shell.advance_clock(Duration::from_secs(4 * 60));
        let in_two_minutes = clock(&shell) + Duration::from_secs(2 * 60);
        assert!(
            shell.read(|_, cx| Keeper::idle_due(in_two_minutes, cx)),
            "{name}: due before the input"
        );
        shell.dispatch_event(event);
        assert!(
            !shell.read(|_, cx| Keeper::idle_due(in_two_minutes, cx)),
            "{name}: input to the window pushes the lock back"
        );
    }
}

#[test]
fn the_keeper_locks_an_idle_vault_with_a_window_open_and_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, _, cx| s.update_settings(|st| st.vault_lock_minutes = 5, cx));
    let started = clock(&shell);
    open_vault_after_input_at(&mut shell, started);

    shell.advance_clock(Duration::from_secs(5 * 60));

    assert!(shell.read(|_, cx| Keeper::len(cx).is_none()));
    let texts: Vec<String> = shell.read(|_, cx| {
        crate::activity_log::ActivityLog::global(cx)
            .read(cx)
            .entries()
            .map(|e| e.text.clone())
            .collect()
    });
    assert_eq!(texts, ["Vault locked after 5 minutes idle"]);
}

#[test]
fn a_shown_key_is_hidden_when_the_keeper_locks_for_idleness() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, _, cx| s.update_settings(|st| st.vault_lock_minutes = 5, cx));
    let started = clock(&shell);
    open_vault_after_input_at(&mut shell, started);
    shell.update(|s, _, cx| {
        s.ensure_vault_ui(cx);
        s.vault_ui.as_mut().unwrap().shown_key = Some((
            "laptop".to_owned(),
            tern_vault::keys::KeyInfo {
                algorithm: "ssh-ed25519".to_owned(),
                public: "ssh-ed25519 AAAA".to_owned(),
                fingerprint: "SHA256:x".to_owned(),
            },
        ));
    });

    shell.advance_clock(Duration::from_secs(5 * 60));

    assert!(shell.read(|_, cx| Keeper::len(cx).is_none()));
    assert!(shell.read(|s, _| s.vault_ui.as_ref().unwrap().shown_key.is_none()));
}

#[test]
fn the_keeper_leaves_a_vault_that_is_not_idle_open() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, _, cx| s.update_settings(|st| st.vault_lock_minutes = 5, cx));
    let started = clock(&shell);
    open_vault_after_input_at(&mut shell, started);

    shell.advance_clock(Duration::from_secs(4 * 60));

    assert!(shell.read(|_, cx| Keeper::len(cx).is_some()));
}

#[test]
fn a_locked_vault_is_never_due_for_the_idle_lock() {
    let dir = tempfile::tempdir().unwrap();
    let mut shell = TestShell::open(dir.path());
    shell.update(|s, _, cx| s.update_settings(|st| st.vault_lock_minutes = 5, cx));
    let t0 = Instant::now();
    shell.update(|_, _, cx| Keeper::person_was_active(t0, cx));
    let later = t0 + Duration::from_secs(3600);
    assert!(!shell.read(|_, cx| Keeper::idle_due(later, cx)));
}

#[test]
fn a_sleep_locks_the_vault_only_when_the_keeper_was_told_to_lock_on_sleep() {
    use crate::lock_on_sleep::Cause;
    for (on_sleep, locked) in [(true, true), (false, false)] {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = TestShell::open(dir.path());
        shell.update(|s, _, cx| s.update_settings(|st| st.vault_lock_on_sleep = on_sleep, cx));
        open_vault_after_input_at(&mut shell, Instant::now());
        shell.update(|s, _, cx| s.lock_vault_for(Cause::Sleep, cx));
        assert_eq!(
            shell.read(|_, cx| Keeper::len(cx).is_none()),
            locked,
            "lock on sleep {on_sleep}"
        );
    }
}
