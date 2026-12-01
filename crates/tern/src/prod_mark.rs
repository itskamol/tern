//! The `PROD` mark: how a prod Host is marked wherever the window shows it. One drawing, so a
//! place that lists a Host only chooses where the mark goes and how much room it keeps.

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
#[path = "prod_mark_tests.rs"]
mod tests;
