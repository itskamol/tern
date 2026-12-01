//! Start page: what the Main area shows when no Tab is open. Its rows are worked out here, from
//! the Saved connections, the recent names, the keymap and the Main area's height, and the page
//! is drawn from them. The page never scrolls: the command rows always show, and the recent
//! Hosts take the whole rows that are left. The heights are this module's, so the rows it counts
//! are the rows it draws.

use crate::commands::ShortcutId;
use crate::connections::Connection;
use crate::host_description::HostDescription;
use crate::keymap::Keymap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartPage {
    pub heading: Heading,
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
    /// The lines `detail` is drawn in, and counted at.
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

    /// The lines the detail is drawn in, and counted at.
    pub fn detail_lines(&self) -> usize {
        self.lines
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
    /// `recent` is newest first. `height` is the Main area's, in points; `error` is why an open
    /// failed, which the heading gives.
    pub fn of(
        connections: &[Connection],
        recent: &[&str],
        keymap: &Keymap,
        height: f32,
        error: Option<&str>,
    ) -> Self {
        let nothing_saved = connections.is_empty();
        let heading = Heading::of(error, nothing_saved);
        let recent = recent
            .iter()
            .filter_map(|name| connections.iter().find(|c| c.name == *name))
            .take(recent_rows(height, &heading, nothing_saved))
            .map(|c| HostDescription::saved(c, None))
            .collect();
        Self {
            heading,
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

/// The page's heights, in points. A text line is gpui's 1.618 times the text size, rounded
/// up, so a row that holds `text_sm` is taller than its padding alone says.
pub(crate) mod size {
    /// The column's gap between the heading, the buttons, the recent Hosts and the commands.
    pub const GAP: f32 = 16.;
    /// The heading's gap between the title and the detail line.
    pub const HEADING_GAP: f32 = 4.;
    pub const TITLE_LINE: f32 = 25.;
    pub const DETAIL_LINE: f32 = 23.;
    /// "New connection" and "Import from ~/.ssh/config…".
    pub const BUTTON: f32 = 28.;
    /// The host picker row: at least 30, and a `text_sm` line with 4 above and below.
    pub const RECENT_MIN: f32 = 30.;
    pub const RECENT_PAD_Y: f32 = 4.;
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
#[path = "start_page_tests.rs"]
mod tests;
