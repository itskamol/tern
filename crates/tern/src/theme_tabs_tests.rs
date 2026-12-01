//! The Tab strip's colours and the popups': the state washes, the badges, the close mark, the
//! menu's rows and the host picker's texts.
#![allow(clippy::unwrap_used)]

use super::surface::{Fill, Ground, Status, Wash};
use super::tests::{every_look, light};
use super::*;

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
                    rgb_u32(flatten(paint, t.fill(base))),
                    rgb_u32(t.fill(washed)),
                    "{:?} {wash:?} on {fill:?}",
                    t.look()
                );
                let ratio = contrast_ratio(
                    rgb_u32(t.text_on(Text::Main, washed)),
                    rgb_u32(t.fill(washed)),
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
            let ratio = contrast_ratio(rgb_u32(t.text_on(Text::Main, s)), rgb_u32(t.fill(s)));
            assert!(ratio >= 4.5, "{:?} {fill:?}: {ratio:.2}", t.look());
        }
    }
}

#[test]
fn tab_close_mark_and_faint_dots_hold_three_to_one_at_full_strength() {
    for t in every_look() {
        assert_eq!(t.faint.a, 1.0, "{:?}", t.look());
        assert_eq!(
            rgb_u32(crate::indicator::Dot::Idle.color(&t)),
            rgb_u32(t.mark_on(Mark::Faint, Surface::WINDOW)),
            "{:?}",
            t.look()
        );
        for fill in [Fill::None, Fill::Hover, Fill::Active] {
            let s = Surface::on(Ground::Window, fill);
            let mark = t.mark_on(Mark::Faint, s);
            assert_eq!(rgb_u32(mark), rgb_u32(t.faint), "{:?} {fill:?}", t.look());
            let ratio = contrast_ratio(rgb_u32(mark), rgb_u32(t.fill(s)));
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
            rgb_u32(t.fill(Surface::on(Ground::Window, Fill::Active))),
            rgb_u32(flatten(t.ink(expected), t.shell)),
            "{:?}",
            t.look()
        );
        assert_eq!(
            rgb_u32(t.fill(Surface::on(Ground::Popup, Fill::Active))),
            rgb_u32(flatten(t.ink(expected), t.popup)),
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
                rgb_u32(row),
                rgb_u32(flatten(t.text.opacity(0.9), t.fill(s))),
                "{:?} {fill:?}",
                t.look()
            );
            assert!(
                contrast_ratio(rgb_u32(row), rgb_u32(t.fill(s))) >= 4.5,
                "{:?} {fill:?}",
                t.look()
            );
            let danger = t.text_on(Text::Plain(Status::Danger), s);
            let ratio = contrast_ratio(rgb_u32(danger), rgb_u32(t.fill(s)));
            assert!(
                ratio >= 4.5,
                "{:?} danger on {fill:?}: {ratio:.2}",
                t.look()
            );
        }
    }
    // Minimality: in light, fewer than 5 steps (25%) toward main fails 4.5:1 on at least one
    // surface listed for danger, and 5 steps is the first that holds on all of them.
    let light = light();
    let danger_surfaces: Vec<Surface> = Surface::all()
        .filter(|s| s.texts().contains(&Text::Plain(Status::Danger)))
        .collect();
    for steps in 0..5 {
        let candidate = rgb_u32(flatten(
            light.text.opacity(steps as f32 * 0.05),
            light.danger,
        ));
        assert!(
            danger_surfaces
                .iter()
                .any(|&s| contrast_ratio(candidate, rgb_u32(light.fill(s))) < 4.5),
            "step {steps} already passed every danger surface"
        );
    }
    let chosen = rgb_u32(light.text_on(
        Text::Plain(Status::Danger),
        Surface::on(Ground::Popup, Fill::Active),
    ));
    let five_steps = rgb_u32(flatten(light.text.opacity(0.25), light.danger));
    assert_eq!(chosen, five_steps);
}

#[test]
fn picker_recent_and_placeholder_hold_aa_on_popup_and_active_row() {
    for t in every_look() {
        for fill in [Fill::None, Fill::Active] {
            let s = Surface::on(Ground::Popup, fill);
            let recent = t.text_on(Text::Secondary, s);
            let ratio = contrast_ratio(rgb_u32(recent), rgb_u32(t.fill(s)));
            assert!(
                ratio >= 4.5,
                "{:?} recent on {fill:?}: {ratio:.2}",
                t.look()
            );
        }
        let popup = Surface::on(Ground::Popup, Fill::None);
        let placeholder = t.text_on(Text::Placeholder, popup);
        let ratio = contrast_ratio(rgb_u32(placeholder), rgb_u32(t.fill(popup)));
        assert!(ratio >= 4.5, "{:?} placeholder: {ratio:.2}", t.look());
    }
}
