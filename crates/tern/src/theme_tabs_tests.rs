#![allow(clippy::unwrap_used)]

use super::surface::{Fill, Ground, Status, Wash};
use super::*;

fn rgb_of(c: Hsla) -> u32 {
    let c = gpui::Rgba::from(c);
    let ch = |v: f32| (v * 255.0).round() as u32;
    ch(c.r) << 16 | ch(c.g) << 8 | ch(c.b)
}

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

#[test]
fn log_and_broadcast_washes_hold_aa_with_main_text_on_active_and_inactive_tabs() {
    for t in every_look() {
        for wash in [Wash::Log, Wash::Broadcast] {
            let paint = t.wash(wash);
            for fill in [Fill::None, Fill::Hover, Fill::Active] {
                let base = Surface::on(Ground::Window, fill);
                let washed = Surface {
                    wash: Some(wash),
                    ..base
                };
                assert_eq!(
                    rgb_of(flatten(paint, t.fill(base))),
                    rgb_of(t.fill(washed)),
                    "{:?} {wash:?} on {fill:?}",
                    t.look()
                );
                let ratio = contrast_ratio(
                    rgb_of(t.text_on(Text::Main, washed)),
                    rgb_of(t.fill(washed)),
                );
                assert!(
                    ratio >= 4.5,
                    "{:?} {wash:?} on {fill:?}: {ratio:.2}",
                    t.look()
                );
            }
        }
        for fill in [Fill::Badge, Fill::HoverBadge] {
            let s = Surface::on(Ground::Window, fill);
            let ratio = contrast_ratio(rgb_of(t.text_on(Text::Main, s)), rgb_of(t.fill(s)));
            assert!(ratio >= 4.5, "{:?} {fill:?}: {ratio:.2}", t.look());
        }
    }
}

#[test]
fn tab_close_mark_and_faint_dots_hold_three_to_one_at_full_strength() {
    for t in every_look() {
        assert_eq!(t.faint.a, 1.0, "{:?}", t.look());
        assert_eq!(
            rgb_of(crate::indicator::Dot::Idle.color(&t)),
            rgb_of(t.text_on(Text::Mark, Surface::WINDOW)),
            "{:?}",
            t.look()
        );
        for fill in [Fill::None, Fill::Hover, Fill::Active] {
            let s = Surface::on(Ground::Window, fill);
            let mark = t.text_on(Text::Mark, s);
            assert_eq!(rgb_of(mark), rgb_of(t.faint), "{:?} {fill:?}", t.look());
            let ratio = contrast_ratio(rgb_of(mark), rgb_of(t.fill(s)));
            assert!(ratio >= 3.0, "{:?} {fill:?}: {ratio:.2}", t.look());
        }
    }
}

#[test]
fn active_tab_picker_row_and_hovered_menu_row_use_nine_hundredths_in_light() {
    for t in every_look() {
        let expected = if t.light { 0.09 } else { 0.10 };
        assert!((t.row_active.a - expected).abs() < 1e-6, "{:?}", t.look());
        assert_eq!(
            rgb_of(t.fill(Surface::on(Ground::Window, Fill::Active))),
            rgb_of(flatten(t.ink(expected), t.shell)),
            "{:?}",
            t.look()
        );
        assert_eq!(
            rgb_of(t.fill(Surface::on(Ground::Popup, Fill::Active))),
            rgb_of(flatten(t.ink(expected), t.popup)),
            "{:?}",
            t.look()
        );
    }
}

#[test]
fn menu_row_keeps_its_strength_and_destructive_row_holds_aa_under_the_pointer() {
    for t in every_look() {
        for fill in [Fill::None, Fill::Active] {
            let s = Surface::on(Ground::Popup, fill);
            let row = t.text_on(Text::MenuRow, s);
            assert_eq!(
                rgb_of(row),
                rgb_of(flatten(t.text.opacity(0.9), t.fill(s))),
                "{:?} {fill:?}",
                t.look()
            );
            assert!(
                contrast_ratio(rgb_of(row), rgb_of(t.fill(s))) >= 4.5,
                "{:?} {fill:?}",
                t.look()
            );
            let danger = t.text_on(Text::Plain(Status::Danger), s);
            let ratio = contrast_ratio(rgb_of(danger), rgb_of(t.fill(s)));
            assert!(
                ratio >= 4.5,
                "{:?} danger on {fill:?}: {ratio:.2}",
                t.look()
            );
        }
    }
    // Minimality: in light, fewer than 3 steps (15%) toward main fails 4.5:1 on at least one
    // surface listed for danger, and 3 steps is the first that holds on all of them.
    let light = Theme::zeron_light();
    let danger_surfaces: Vec<Surface> = Surface::all()
        .filter(|s| s.texts().contains(&Text::Plain(Status::Danger)))
        .collect();
    for steps in 0..3 {
        let candidate = rgb_of(flatten(
            light.text.opacity(steps as f32 * 0.05),
            light.danger,
        ));
        assert!(
            danger_surfaces
                .iter()
                .any(|&s| contrast_ratio(candidate, rgb_of(light.fill(s))) < 4.5),
            "step {steps} already passed every danger surface"
        );
    }
    let chosen = rgb_of(light.text_on(
        Text::Plain(Status::Danger),
        Surface::on(Ground::Popup, Fill::Active),
    ));
    let three_steps = rgb_of(flatten(light.text.opacity(0.15), light.danger));
    assert_eq!(chosen, three_steps);
}

#[test]
fn picker_recent_and_placeholder_hold_aa_on_popup_and_active_row() {
    for t in every_look() {
        for fill in [Fill::None, Fill::Active] {
            let s = Surface::on(Ground::Popup, fill);
            let recent = t.text_on(Text::Secondary, s);
            let ratio = contrast_ratio(rgb_of(recent), rgb_of(t.fill(s)));
            assert!(
                ratio >= 4.5,
                "{:?} recent on {fill:?}: {ratio:.2}",
                t.look()
            );
        }
        let popup = Surface::on(Ground::Popup, Fill::None);
        let placeholder = t.text_on(Text::Placeholder, popup);
        let ratio = contrast_ratio(rgb_of(placeholder), rgb_of(t.fill(popup)));
        assert!(ratio >= 4.5, "{:?} placeholder: {ratio:.2}", t.look());
    }
}
