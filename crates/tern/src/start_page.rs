//! Start page: what the Main area shows when no Tab is open. Its rows are worked out here, from
//! the chrome list's Host descriptions, the recent names, the keymap and the Main area's height,
//! and the page is drawn from them. The page never scrolls: the command rows always show, and the
//! recent Hosts take the whole rows that are left. The heights are this module's, so the room it
//! counts for a row or a heading is the room it draws it in; a failure's reason is counted at its
//! cap, two lines, whether it takes both or not.

use crate::commands::ShortcutId;
use crate::host_description::HostDescription;
use crate::keymap::Keymap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartPage {
    pub heading: Heading,
    /// No Saved connection exists: the page offers "New connection" and the import.
    pub nothing_saved: bool,
    /// Newest first, each with a Saved connection behind it.
    pub recent: Vec<HostDescription>,
    /// Always the four commands that work with no Tab, in [`START_COMMANDS`] order.
    pub commands: Vec<CommandRow>,
}

/// The commands that work with no Tab open, in the order the page lists them.
pub const START_COMMANDS: [ShortcutId; 4] = [
    ShortcutId::HostPicker,
    ShortcutId::NewConnection,
    ShortcutId::BrowseFiles,
    ShortcutId::Settings,
];

/// What the page's heading says: why nothing is open, and what to do or what went wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub title: &'static str,
    pub detail: Option<String>,
    /// The most lines `detail` is drawn in, and the room the page counts for it; it is drawn in
    /// fewer when it is short.
    lines: usize,
}

/// The title when an open failed with no Tab to report it in; the reason is the detail.
pub const COULD_NOT_OPEN: &str = "Could not open that";

impl Heading {
    fn of(error: Option<&str>, nothing_saved: bool) -> Self {
        match error {
            // A failure's reason may wrap: it is held to two lines, ending in an ellipsis, so
            // the recent Hosts below stay whole rows.
            Some(e) => Self {
                title: COULD_NOT_OPEN,
                detail: Some(e.to_owned()),
                lines: 2,
            },
            None if nothing_saved => Self {
                title: "No hosts yet",
                detail: Some("Add a connection, or copy your hosts over from ~/.ssh/config".into()),
                lines: 1,
            },
            None => Self {
                title: "No session open",
                detail: None,
                lines: 0,
            },
        }
    }

    /// The most lines the detail is drawn in, and the room counted for it.
    pub fn detail_lines(&self) -> usize {
        self.lines
    }

    /// The tip of the detail: a failure's whole reason, which the two lines may cut. The other
    /// details are short and fixed, so they have none.
    pub fn tip(&self) -> Option<&str> {
        self.detail
            .as_deref()
            .filter(|_| self.title == COULD_NOT_OPEN)
    }
}

/// A command row: what it runs, its name in the Commands table and its chord now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandRow {
    pub id: ShortcutId,
    pub name: &'static str,
    /// As a key chip shows it; "—" when the command has none.
    pub chord: String,
}

impl StartPage {
    /// `hosts` describes every Saved connection, as the chrome list does. `recent` is newest
    /// first. `height` is the Main area's, in points; `error` is why an open failed, which the
    /// heading gives.
    pub fn of(
        hosts: &[HostDescription],
        recent: &[&str],
        keymap: &Keymap,
        height: f32,
        error: Option<&str>,
    ) -> Self {
        let nothing_saved = hosts.is_empty();
        let heading = Heading::of(error, nothing_saved);
        let recent = recent
            .iter()
            .filter_map(|name| hosts.iter().find(|h| h.name == *name))
            .take(recent_rows(height, &heading, nothing_saved))
            .cloned()
            .collect();
        Self {
            heading,
            nothing_saved,
            recent,
            commands: START_COMMANDS
                .iter()
                .map(|&id| CommandRow {
                    id,
                    name: crate::commands::by_id(id).map_or("", |c| c.label),
                    chord: crate::keymap::badge(keymap.combo(id)),
                })
                .collect(),
        }
    }
}

/// The page's heights, in points. A text line is gpui's 1.618 times the text size, rounded to
/// the nearest point, so a row that holds `text_sm` is taller than its padding alone says.
pub(crate) mod size {
    /// The column's gap between the heading, the buttons, the recent Hosts and the commands.
    pub const GAP: f32 = 16.;
    /// The heading's gap between the title and the detail line.
    pub const HEADING_GAP: f32 = 4.;
    /// The title's line: what gpui gives 15 pt text (1.618 times, rounded), the line the heading
    /// had before the page.
    pub const TITLE_LINE: f32 = 24.;
    pub const DETAIL_LINE: f32 = 23.;
    /// "New connection" and "Import from ~/.ssh/config…".
    pub const BUTTON: f32 = 28.;
    /// The host picker's row: at least `row::MIN_HEIGHT`, and a `text_sm` line with `row::PAD_Y`
    /// above and below.
    pub const RECENT_MIN: f32 = crate::picker::row::MIN_HEIGHT;
    pub const RECENT_PAD_Y: f32 = crate::picker::row::PAD_Y;
    pub const RECENT_ROW: f32 = {
        let row = DETAIL_LINE + 2. * RECENT_PAD_Y;
        if row > RECENT_MIN { row } else { RECENT_MIN }
    };
    pub const RECENT_GAP: f32 = 2.;
    /// The sidebar Host row.
    pub const COMMAND_ROW: f32 = 29.;
    /// The gap the hints that came before these rows had.
    pub const COMMAND_GAP: f32 = 8.;
    /// Kept clear above and below the column, so it never touches the Main area's edges: the
    /// column's own gap.
    pub const MARGIN: f32 = GAP;
}

/// How many recent rows fit in a Main area `height` tall, below `heading` in the lines it is
/// drawn in.
fn recent_rows(height: f32, heading: &Heading, nothing_saved: bool) -> usize {
    let detail_lines = heading.detail_lines() as f32;
    let heading = size::TITLE_LINE
        + if detail_lines > 0. {
            size::HEADING_GAP + detail_lines * size::DETAIL_LINE
        } else {
            0.
        };
    let buttons = if nothing_saved {
        size::GAP + size::BUTTON
    } else {
        0.
    };
    let rows = START_COMMANDS.len() as f32;
    let commands = size::GAP + rows * size::COMMAND_ROW + (rows - 1.) * size::COMMAND_GAP;
    let left = height - 2. * size::MARGIN - heading - buttons - commands - size::GAP;
    let rows = (left + size::RECENT_GAP) / (size::RECENT_ROW + size::RECENT_GAP);
    if rows < 1. { 0 } else { rows.floor() as usize }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    //! What the Start page lists, worked out without drawing.

    use super::*;
    use crate::connections::Connection;

    fn saved(name: &str) -> HostDescription {
        let connection = Connection {
            name: name.into(),
            host: format!("{name}.example.com"),
            port: 22,
            user: "deploy".into(),
            ..Connection::default()
        };
        HostDescription::saved(&connection, None)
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

    fn twenty() -> (Vec<HostDescription>, Vec<String>) {
        let names: Vec<String> = (0..20).map(|i| format!("host-{i:02}")).collect();
        (names.iter().map(|n| saved(n)).collect(), names)
    }

    fn shown_at(height: f32) -> StartPage {
        let (hosts, names) = twenty();
        let recent: Vec<&str> = names.iter().map(String::as_str).collect();
        StartPage::of(&hosts, &recent, &Keymap::default(), height, None)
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
        let (hosts, names) = twenty();
        let recent: Vec<&str> = names.iter().map(String::as_str).collect();
        let reason = "a reason long enough to wrap onto a third line ".repeat(4);
        let page = StartPage::of(&hosts, &recent, &Keymap::default(), MIN_MAIN, Some(&reason));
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

    #[test]
    fn the_page_says_whether_nothing_is_saved_so_the_buttons_are_not_decided_when_drawing() {
        let none = StartPage::of(&[], &[], &Keymap::default(), MIN_MAIN, None);
        assert!(none.nothing_saved);
        let some = StartPage::of(&[saved("web")], &[], &Keymap::default(), MIN_MAIN, None);
        assert!(!some.nothing_saved);
        // A failure does not change it: the buttons follow what is saved.
        let failed = StartPage::of(&[], &[], &Keymap::default(), MIN_MAIN, Some("no route"));
        assert!(failed.nothing_saved);
    }

    #[test]
    fn a_failure_s_whole_reason_is_the_heading_s_tip_and_no_other_detail_has_one() {
        let reason = "a reason long enough to wrap onto a third line ".repeat(4);
        let failed = StartPage::of(
            &[saved("web")],
            &[],
            &Keymap::default(),
            MIN_MAIN,
            Some(&reason),
        );
        assert_eq!(failed.heading.tip(), Some(reason.as_str()));
        let empty = StartPage::of(&[], &[], &Keymap::default(), MIN_MAIN, None);
        assert_eq!(empty.heading.tip(), None);
        let idle = StartPage::of(&[saved("web")], &[], &Keymap::default(), MIN_MAIN, None);
        assert_eq!(idle.heading.tip(), None);
    }

    #[test]
    fn the_title_is_counted_at_the_24_points_gpui_gives_15_point_text() {
        // With a Host saved and no failure the page is the title, the four commands and the
        // recent rows: 32 of margin, 24 of title, 156 of commands, 16 of gap, then 33 a row less
        // the gap after the last (31 a row, 2 between). Ten rows fit from 556, and not below.
        let rows = |height: f32| {
            let (hosts, names) = twenty();
            let recent: Vec<&str> = names.iter().map(String::as_str).collect();
            StartPage::of(&hosts, &recent, &Keymap::default(), height, None)
                .recent
                .len()
        };
        assert_eq!(rows(556.0), 10);
        assert_eq!(rows(555.5), 9);
    }
}
