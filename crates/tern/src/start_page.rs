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
    /// Newest first, each with a Saved connection behind it.
    pub recent: Vec<HostDescription>,
    /// Always the four commands that work with no Tab, in [`COMMANDS`] order.
    pub commands: Vec<CommandRow>,
}

/// The commands that work with no Tab open, in the order the page lists them.
pub const COMMANDS: [ShortcutId; 4] = [
    ShortcutId::HostPicker,
    ShortcutId::NewConnection,
    ShortcutId::BrowseFiles,
    ShortcutId::Settings,
];

/// A command row: what it runs, its name in the Commands table and its chord now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandRow {
    pub id: ShortcutId,
    pub name: &'static str,
    /// As a key chip shows it; "—" when the command has none.
    pub chord: String,
}

impl StartPage {
    /// `recent` is newest first. `height` is the Main area's, in points; `failed` is set when
    /// an open failed and the heading gives its reason.
    pub fn of(
        connections: &[Connection],
        recent: &[&str],
        keymap: &Keymap,
        height: f32,
        failed: bool,
    ) -> Self {
        let recent = recent
            .iter()
            .filter_map(|name| connections.iter().find(|c| c.name == *name))
            .take(recent_rows(height, failed, connections.is_empty()))
            .map(|c| HostDescription::saved(c, None))
            .collect();
        Self {
            recent,
            commands: COMMANDS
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
    pub const RECENT_ROW: f32 = 31.;
    pub const RECENT_GAP: f32 = 2.;
    /// The sidebar Host row.
    pub const COMMAND_ROW: f32 = 29.;
    /// Today's gap between the hints.
    pub const COMMAND_GAP: f32 = 8.;
    /// Kept clear above and below the column, so it never touches the Main area's edges.
    pub const MARGIN: f32 = 16.;
}

/// How many recent rows fit in a Main area `height` tall. A failed open's reason may wrap, so
/// it is given two lines.
fn recent_rows(height: f32, failed: bool, nothing_saved: bool) -> usize {
    let detail_lines = if failed {
        2.
    } else if nothing_saved {
        1.
    } else {
        0.
    };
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
    let rows = COMMANDS.len() as f32;
    let commands = size::GAP + rows * size::COMMAND_ROW + (rows - 1.) * size::COMMAND_GAP;
    let left = height - 2. * size::MARGIN - heading - buttons - commands - size::GAP;
    let rows = (left + size::RECENT_GAP) / (size::RECENT_ROW + size::RECENT_GAP);
    if rows < 1. { 0 } else { rows.floor() as usize }
}

#[cfg(test)]
#[path = "start_page_tests.rs"]
mod tests;
