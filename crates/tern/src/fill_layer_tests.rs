//! A fill is painted as its translucent layer, and the theme's `fill` is that layer laid on what
//! is under it. The stacked fills are checked against layers worked out here, and three draw
//! sites (the sidebar's filled row, a Settings card, a Settings button at rest) are checked
//! against what they paint.
#![allow(clippy::expect_used)]

use gpui::{Hsla, Styled as _};

use crate::theme::surface::{Fill, Ground, Surface};
use crate::theme::tests::{every_look, rgb_u32 as rgb};
use crate::theme::{Theme, flatten};

fn ground(t: &Theme, g: Ground) -> Hsla {
    match g {
        Ground::Window => t.shell,
        Ground::Popup => t.popup,
        Ground::Terminal => t.terminal_background,
    }
}

/// The layers a stacked fill is laid as, bottom first, worked out from what each one is: a
/// Settings button or field on a card, a Tab's badge on its Tab, a control on the clipboard row.
fn stacked(t: &Theme, fill: Fill) -> Option<Vec<Hsla>> {
    let card = t.ink(0.045);
    Some(match fill {
        Fill::CardField => vec![card, t.row_hover],
        Fill::SettingsSearchHit => vec![card, t.accent.opacity(0.22)],
        Fill::SegmentPicked => vec![card, t.ink(0.16)],
        Fill::Button => vec![card, t.ink(0.06)],
        Fill::ButtonHover => vec![card, t.row_active],
        Fill::ButtonSelected => vec![card, t.ink(0.18)],
        Fill::Badge => vec![t.row_active, t.row_active],
        Fill::HoverBadge => vec![t.row_hover, t.row_active],
        Fill::DropBadge => vec![t.accent.opacity(0.25), t.row_active],
        Fill::ClipboardControl => vec![t.accent.opacity(0.08), t.row_hover],
        Fill::UploadPicked => vec![t.accent.opacity(0.08), t.row_active],
        Fill::UploadHover => vec![t.accent.opacity(0.08), t.row_hover],
        Fill::UploadClipboard => vec![t.accent.opacity(0.08), t.accent.opacity(0.08)],
        Fill::UploadClipboardControl => {
            vec![t.accent.opacity(0.08), t.accent.opacity(0.08), t.row_hover]
        }
        Fill::DoubleHover => vec![t.row_hover, t.row_hover],
        Fill::HoverOnActive => vec![t.row_active, t.row_hover],
        Fill::ConflictControl => vec![t.warning.opacity(0.08), t.row_hover],
        Fill::CardFieldSearchHit => vec![card, t.row_hover, t.accent.opacity(0.22)],
        Fill::CardControl => vec![card, t.row_hover, t.ink(0.10)],
        _ => return None,
    })
}

#[test]
fn a_stacked_fill_is_its_layers_laid_in_turn_on_the_ground() {
    for t in every_look() {
        for s in Surface::all().filter(|s| s.wash.is_none()) {
            let Some(layers) = stacked(&t, s.fill) else {
                continue;
            };
            let want = layers
                .into_iter()
                .fold(ground(&t, s.ground), |under, layer| flatten(layer, under));
            assert_eq!(rgb(want), rgb(t.fill(s)), "{:?} {s:?}", t.look());
        }
    }
}

#[test]
fn every_other_listed_surface_is_its_layer_laid_on_the_ground() {
    for t in every_look() {
        for s in Surface::all().filter(|s| s.wash.is_none() && stacked(&t, s.fill).is_none()) {
            assert_eq!(
                rgb(flatten(t.layer(s.fill), ground(&t, s.ground))),
                rgb(t.fill(s)),
                "{:?} {s:?}",
                t.look()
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
