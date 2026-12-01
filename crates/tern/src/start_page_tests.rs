//! What the Start page lists, worked out without drawing.
#![allow(clippy::unwrap_used)]

use super::*;

fn saved(name: &str) -> Connection {
    Connection {
        name: name.into(),
        host: format!("{name}.example.com"),
        port: 22,
        user: "deploy".into(),
        ..Connection::default()
    }
}

/// The window's minimum height less the titlebar.
const MIN_MAIN: f32 = 562.0;

fn recent_names(page: &StartPage) -> Vec<&str> {
    page.recent.iter().map(|h| h.name.as_str()).collect()
}

#[test]
fn recent_hosts_are_listed_newest_first() {
    let page = StartPage::of(
        &[saved("web"), saved("db"), saved("cache")],
        &["cache", "web"],
        &Keymap::default(),
        MIN_MAIN,
        None,
    );
    assert_eq!(recent_names(&page), ["cache", "web"]);
    assert_eq!(page.recent[0].address, "deploy@cache.example.com");
}

#[test]
fn a_recent_name_with_no_saved_connection_behind_it_is_left_out() {
    let page = StartPage::of(
        &[saved("web"), saved("db")],
        &["renamed", "db", "removed", "web"],
        &Keymap::default(),
        MIN_MAIN,
        None,
    );
    assert_eq!(recent_names(&page), ["db", "web"]);
}

fn commands(page: &StartPage) -> Vec<(&str, &str)> {
    page.commands
        .iter()
        .map(|c| (c.name, c.chord.as_str()))
        .collect()
}

#[test]
fn the_four_commands_are_listed_by_their_table_name_with_their_chord() {
    let page = StartPage::of(&[], &[], &Keymap::default(), MIN_MAIN, None);
    let chords = if cfg!(target_os = "macos") {
        ["⌘T", "⌘N", "⌥⌘O", "⌘,"]
    } else {
        ["Ctrl+Shift+T", "Ctrl+Shift+N", "Ctrl+Alt+Shift+O", "Ctrl+,"]
    };
    assert_eq!(
        commands(&page),
        [
            ("New tab (pick a host)", chords[0]),
            ("New connection", chords[1]),
            ("Files tab", chords[2]),
            ("Open settings", chords[3]),
        ]
    );
}

#[test]
fn a_rebound_chord_is_the_one_shown() {
    let mut keymap = Keymap::default();
    keymap.set(ShortcutId::Settings, "ctrl-alt-s");
    let page = StartPage::of(&[], &[], &keymap, MIN_MAIN, None);
    let shown = if cfg!(target_os = "macos") {
        "⌃⌥S"
    } else {
        "Ctrl+Alt+S"
    };
    assert_eq!(commands(&page)[3], ("Open settings", shown));
}

fn twenty() -> (Vec<Connection>, Vec<String>) {
    let names: Vec<String> = (0..20).map(|i| format!("host-{i:02}")).collect();
    (names.iter().map(|n| saved(n)).collect(), names)
}

fn shown_at(height: f32) -> StartPage {
    let (connections, names) = twenty();
    let recent: Vec<&str> = names.iter().map(String::as_str).collect();
    StartPage::of(&connections, &recent, &Keymap::default(), height, None)
}

#[test]
fn at_the_window_s_minimum_height_ten_recent_hosts_fit_and_every_command_shows() {
    let page = shown_at(MIN_MAIN);
    assert_eq!(page.recent.len(), 10);
    assert_eq!(recent_names(&page)[9], "host-09");
    assert_eq!(page.commands.len(), 4);
}

#[test]
fn no_recent_row_shows_when_not_one_fits_and_the_commands_still_do() {
    let page = shown_at(200.0);
    assert_eq!(page.recent, []);
    assert_eq!(page.commands.len(), 4);
}

#[test]
fn a_failed_open_s_reason_takes_its_room_from_the_recent_hosts() {
    let (connections, names) = twenty();
    let recent: Vec<&str> = names.iter().map(String::as_str).collect();
    let reason = "a reason long enough to wrap onto a third line ".repeat(4);
    let page = StartPage::of(
        &connections,
        &recent,
        &Keymap::default(),
        MIN_MAIN,
        Some(&reason),
    );
    assert_eq!(page.recent.len(), 8);
    assert_eq!(page.heading.title, "Could not open that");
    assert_eq!(page.heading.detail.as_deref(), Some(reason.as_str()));
    assert_eq!(
        page.heading.detail_lines(),
        2,
        "however long, the reason is drawn in the two lines the count gave it"
    );
}

#[test]
fn the_heading_says_why_the_page_is_empty_in_the_lines_the_count_gives_it() {
    let page = StartPage::of(&[], &[], &Keymap::default(), MIN_MAIN, None);
    assert_eq!(page.heading.title, "No hosts yet");
    assert_eq!(page.heading.detail_lines(), 1);
    let page = StartPage::of(&[saved("web")], &[], &Keymap::default(), MIN_MAIN, None);
    assert_eq!(page.heading.title, "No session open");
    assert_eq!(page.heading.detail, None);
    assert_eq!(page.heading.detail_lines(), 0);
}
