//! A fill is painted as its translucent layer: three draw sites (the sidebar's filled row, a
//! Settings card, a Settings button at rest) are checked against what they paint, and a
//! control's hover is laid on the fill the control sits on.
#![allow(clippy::expect_used)]

use gpui::{Hsla, Styled as _};

use crate::theme::surface::{Fill, Surface};
use crate::theme::tests::{every_look, rgb_u32 as rgb};
use crate::theme::{Theme, flatten};

#[test]
fn a_fill_is_translucent_but_the_solid_ones_and_none() {
    for t in every_look() {
        for s in Surface::all().filter(|s| s.wash.is_none()) {
            let a = t.layer(s.fill).a;
            match s.fill {
                Fill::None => assert_eq!(a, 0.0, "{:?}", t.look()),
                Fill::Danger | Fill::Accent => assert_eq!(a, 1.0, "{:?}", t.look()),
                _ => assert!(a > 0.0 && a < 1.0, "{:?} {:?}: {a}", t.look(), s),
            }
        }
    }
}

fn solid(style: &gpui::StyleRefinement) -> Hsla {
    style
        .background
        .as_ref()
        .and_then(|f| f.color())
        .and_then(|b| b.as_solid())
        .expect("a solid background")
}

fn is_ink_at(t: &Theme, painted: Hsla, alpha: f32) -> bool {
    let ink = t.ink(alpha);
    rgb(painted) == rgb(ink) && (painted.a - alpha).abs() < 1e-4
}

#[test]
fn the_sidebars_filled_row_is_painted_as_ink_at_its_listed_strength() {
    for t in every_look() {
        let alpha = if t.light { 0.09 } else { 0.11 };
        let painted = super::colors::row_fill(&t);
        assert!(is_ink_at(&t, painted, alpha), "{:?}: {painted:?}", t.look());
    }
}

#[test]
fn a_settings_card_is_painted_as_ink_at_forty_five_thousandths() {
    for t in every_look() {
        let mut card = crate::settings_widgets::card(&t);
        let painted = solid(card.style());
        assert!(is_ink_at(&t, painted, 0.045), "{:?}: {painted:?}", t.look());
    }
}

#[test]
fn a_settings_button_at_rest_is_painted_as_ink_at_six_hundredths() {
    for t in every_look() {
        let mut button = crate::settings_widgets::button(&t, "fill-layer-button", "Go");
        let painted = solid(button.style());
        assert!(is_ink_at(&t, painted, 0.06), "{:?}: {painted:?}", t.look());
    }
}

#[test]
fn a_controls_hover_is_laid_on_the_fill_the_control_sits_on() {
    for t in every_look() {
        for s in Surface::all().filter(|s| s.wash.is_none()) {
            let Some(hovered) = s.fill.hovered() else {
                continue;
            };
            let pointed = Surface::on(s.ground, hovered);
            assert_eq!(
                rgb(t.fill(pointed)),
                rgb(flatten(t.layer(hovered), t.fill(s))),
                "{:?} {s:?}",
                t.look()
            );
        }
    }
}
