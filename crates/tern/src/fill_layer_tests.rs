//! A fill is painted as its translucent layer, and the theme's `fill` is that layer laid on what
//! is under it: the value the contrast test walks and the value a draw site paints cannot
//! drift apart.
#![allow(clippy::expect_used)]

use gpui::{Hsla, Styled as _};

use crate::theme::surface::{Fill, Ground, Surface};
use crate::theme::{Look, Theme, flatten};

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

fn ground(t: &Theme, g: Ground) -> Hsla {
    match g {
        Ground::Window => t.shell,
        Ground::Popup => t.popup,
        Ground::Terminal => t.terminal_background,
    }
}

/// The fill a stacked fill's layer is laid over: the spec's list, not the theme's code.
fn below(fill: Fill) -> Option<Fill> {
    match fill {
        Fill::CardField
        | Fill::SettingsSearchHit
        | Fill::SegmentPicked
        | Fill::Button
        | Fill::ButtonHover
        | Fill::ButtonSelected => Some(Fill::Card),
        Fill::Badge => Some(Fill::Active),
        Fill::ClipboardControl => Some(Fill::ClipboardRow),
        Fill::HoverBadge => Some(Fill::Hover),
        _ => None,
    }
}

#[test]
fn every_listed_surface_is_its_layer_laid_on_what_is_under_it() {
    for t in every_look() {
        for s in Surface::all().filter(|s| s.wash.is_none()) {
            let under = match below(s.fill) {
                Some(f) => t.fill(Surface::on(s.ground, f)),
                None => ground(&t, s.ground),
            };
            assert_eq!(
                rgb(flatten(t.layer(s.fill), under)),
                rgb(t.fill(s)),
                "{:?} {:?}",
                t.look(),
                s
            );
        }
    }
}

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
