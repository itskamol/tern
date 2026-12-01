//! The colours the sidebar's drawing takes from the theme: each text asks for its colour on the
//! surface it is drawn on, and the filled row is painted with the theme's layer for it.

use gpui::Hsla;

use crate::theme::Theme;
use crate::theme::surface::{Fill, Ground, Surface, Text};

/// The sidebar's window colour, and the filled row on it.
const WINDOW: Surface = Surface::WINDOW;
const FILLED: Surface = Surface::on(Ground::Window, Fill::Filled);

/// What a row is drawn on.
fn row_surface(filled: bool) -> Surface {
    if filled { FILLED } else { WINDOW }
}

/// The layer painted on the row the keyboard is on, or that ↑/↓ reached.
pub(super) fn row_fill(t: &Theme) -> Hsla {
    t.layer(Fill::Filled)
}

/// "Hosts".
pub(super) fn title(t: &Theme) -> Hsla {
    t.text_on(Text::Title, WINDOW)
}

/// A section or group label.
pub(super) fn section_label(t: &Theme) -> Hsla {
    t.text_on(Text::Secondary, WINDOW)
}

/// A row's name: main on the row the keyboard is on, a named strength on the others.
pub(super) fn row_name(t: &Theme, active: bool, filled: bool) -> Hsla {
    let text = if active { Text::Main } else { Text::RowName };
    t.text_on(text, row_surface(filled))
}

/// A row's address at its end.
pub(super) fn row_address(t: &Theme, filled: bool) -> Hsla {
    t.text_on(Text::Secondary, row_surface(filled))
}

/// "No hosts match".
pub(super) fn no_match(t: &Theme) -> Hsla {
    t.text_on(Text::Muted, WINDOW)
}

#[cfg(test)]
#[path = "sidebar_colors_tests.rs"]
mod tests;
