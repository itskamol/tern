//! The `PROD` mark: how the chrome marks a prod Host. The one drawing of it in the chrome, so a
//! place that lists a Host only chooses where the mark goes and how much room it keeps. The
//! Agent Decision card is outside it.

use gpui::{FontWeight, IntoElement, ParentElement as _, SharedString, Styled as _, div, px};

use crate::theme::Theme;
use crate::theme::surface::{Fill, Ground, Surface, Text};

/// The word on the mark.
const WORD: &str = "PROD";
/// The mark's text size, in points: the size the Agent Decision's details give theirs.
const TEXT_SIZE: f32 = 11.;
/// Padding either side of the word, and above and below it.
const PAD_X: f32 = 6.;
const PAD_Y: f32 = 1.;
const RADIUS: f32 = 4.;
/// Between the name and the mark: the gap the Decision's details put between a label and its value.
pub const GAP: f32 = 6.;
/// What a capital of the word takes, as a share of the text size: the mean advance of P, R, O
/// and D in Geist SemiBold (`assets/fonts/Geist-SemiBold.ttf`) is 0.706 em.
const CAP_WIDTH: f32 = 0.71;

/// What the mark is drawn on: its own solid fill, whatever is under it.
const BADGE: Surface = Surface::on(Ground::Window, Fill::Danger);

/// What VoiceOver reads for a Host's name: the name, then "production" when the Host is marked.
/// The one place the word is written, so a row, a Tab and a broadcast row say it alike.
pub fn said(name: &str, prod: bool) -> String {
    if prod {
        format!("{name}, production")
    } else {
        name.to_owned()
    }
}

/// What the mark takes of a row, beyond the name: its gap and its box, so a row can fit its
/// texts to what is left.
pub fn room() -> f32 {
    GAP + 2. * PAD_X + WORD.len() as f32 * TEXT_SIZE * CAP_WIDTH
}

/// The mark: a solid badge on the danger colour, its word coloured by the theme's rule for
/// text on that fill. The caller places it and puts `GAP` before it.
pub fn mark(t: &Theme) -> impl IntoElement + use<> {
    let badge = BADGE;
    div()
        .flex_none()
        .px(px(PAD_X))
        .py(px(PAD_Y))
        .rounded(px(RADIUS))
        .bg(t.layer(badge.fill))
        .text_size(px(TEXT_SIZE))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.text_on(Text::OnDanger, badge))
        .child(SharedString::from(WORD))
}

#[cfg(test)]
mod tests {
    //! The `PROD` badge's colours: the theme's rule for text on a fill, held on the danger colour.

    use super::BADGE;
    use crate::theme::surface::{Fill, Surface, Text};
    use crate::theme::{Theme, contrast_ratio};
    use gpui::Hsla;

    fn rgb(c: Hsla) -> u32 {
        let c = gpui::Rgba::from(c);
        let ch = |v: f32| (v * 255.0).round() as u32;
        ch(c.r) << 16 | ch(c.g) << 8 | ch(c.b)
    }

    fn ratio(t: &Theme) -> f32 {
        contrast_ratio(rgb(t.text_on(Text::OnDanger, BADGE)), rgb(t.fill(BADGE)))
    }

    #[test]
    fn the_badge_is_solid_danger_with_white_text_in_light_and_near_black_in_dark() {
        let light = crate::theme::tests::light();
        assert_eq!(rgb(light.fill(BADGE)), rgb(light.danger));
        assert_eq!(rgb(light.text_on(Text::OnDanger, BADGE)), 0xff_ffff);
        assert!((ratio(&light) - 4.83).abs() < 0.01, "{}", ratio(&light));

        let dark = Theme::zeron_dark();
        assert_eq!(rgb(dark.fill(BADGE)), rgb(dark.danger));
        assert_eq!(rgb(dark.text_on(Text::OnDanger, BADGE)), 0x0d_0d0d);
        assert!((ratio(&dark) - 7.03).abs() < 0.01, "{}", ratio(&dark));
    }

    #[test]
    fn the_badge_is_listed_so_the_contrast_walk_checks_it() {
        assert!(Surface::all().any(|s| s == BADGE && s.texts() == [Text::OnDanger]));
        // Solid: no wash is ever laid over it.
        assert!(Surface::all().all(|s| s.fill != Fill::Danger || s.wash.is_none()));
    }
}
