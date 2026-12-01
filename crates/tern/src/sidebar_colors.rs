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
mod tests {
    //! The sidebar's colours against the theme's list: the filled row is ink at 0.09 in light and
    //! keeps its dark value, and every text is the colour the theme gives it on the surface it is
    //! drawn on.

    use super::*;
    use crate::theme::{Look, contrast_ratio, flatten};

    fn every_look() -> Vec<Theme> {
        (0..16u8)
            .map(|bits| {
                Theme::resolve(Look {
                    light: bits & 1 != 0,
                    increase_contrast: bits & 2 != 0,
                    reduce_transparency: bits & 4 != 0,
                    standard_density: bits & 8 != 0,
                })
            })
            .collect()
    }

    fn rgb(c: Hsla) -> u32 {
        let c = gpui::Rgba::from(c);
        let ch = |v: f32| (v * 255.0).round() as u32;
        ch(c.r) << 16 | ch(c.g) << 8 | ch(c.b)
    }

    #[test]
    fn the_filled_row_is_ink_at_nine_hundredths_in_light_and_eleven_in_dark() {
        for t in every_look() {
            let ink = if t.light { 0.09 } else { 0.11 };
            assert_eq!(
                rgb(flatten(row_fill(&t), t.shell)),
                rgb(flatten(t.ink(ink), t.shell)),
                "{:?}",
                t.look()
            );
        }
    }

    #[test]
    fn the_filled_row_is_the_layer_the_theme_names() {
        for t in every_look() {
            assert_eq!(row_fill(&t), t.layer(Fill::Filled), "{:?}", t.look());
            assert_eq!(
                rgb(flatten(row_fill(&t), t.shell)),
                rgb(t.fill(FILLED)),
                "{:?}",
                t.look()
            );
        }
    }

    #[test]
    fn a_hosts_address_is_readable_on_the_filled_row_and_on_the_window() {
        for t in every_look() {
            for filled in [true, false] {
                let on = t.fill(row_surface(filled));
                let ratio = contrast_ratio(rgb(row_address(&t, filled)), rgb(on));
                assert!(ratio >= 4.5, "{:?} filled {filled}: {ratio:.2}", t.look());
            }
        }
    }

    #[test]
    fn each_text_is_the_colour_the_theme_gives_it_on_its_surface() {
        for t in every_look() {
            let look = t.look();
            assert_eq!(title(&t), t.text_on(Text::Title, WINDOW), "{look:?}");
            assert_eq!(
                section_label(&t),
                t.text_on(Text::Secondary, WINDOW),
                "{look:?}"
            );
            assert_eq!(no_match(&t), t.text_on(Text::Muted, WINDOW), "{look:?}");
            for filled in [true, false] {
                let on = row_surface(filled);
                assert_eq!(
                    row_name(&t, true, filled),
                    t.text_on(Text::Main, on),
                    "{look:?}"
                );
                assert_eq!(
                    row_name(&t, false, filled),
                    t.text_on(Text::RowName, on),
                    "{look:?}"
                );
                assert_eq!(
                    row_address(&t, filled),
                    t.text_on(Text::Secondary, on),
                    "{look:?}"
                );
            }
        }
    }

    #[test]
    fn a_rows_name_holds_on_the_surface_it_is_drawn_on() {
        for t in every_look() {
            for (active, filled) in [(true, true), (false, true), (false, false)] {
                let on = t.fill(row_surface(filled));
                let ratio = contrast_ratio(rgb(row_name(&t, active, filled)), rgb(on));
                let floor = if active && !filled { 7.0 } else { 4.5 };
                assert!(
                    ratio >= floor,
                    "{:?} {active} {filled}: {ratio:.2}",
                    t.look()
                );
            }
        }
    }
}
