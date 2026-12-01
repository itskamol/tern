//! The `PROD` badge's colours: the theme's rule for text on a fill, held on the danger colour.

use crate::theme::surface::{Fill, Ground, Surface, Text};
use crate::theme::{Theme, contrast_ratio};
use gpui::Hsla;

fn rgb(c: Hsla) -> u32 {
    let c = gpui::Rgba::from(c);
    let ch = |v: f32| (v * 255.0).round() as u32;
    ch(c.r) << 16 | ch(c.g) << 8 | ch(c.b)
}

const BADGE: Surface = Surface::on(Ground::Window, Fill::Danger);

fn ratio(t: &Theme) -> f32 {
    contrast_ratio(rgb(t.text_on(Text::OnDanger, BADGE)), rgb(t.fill(BADGE)))
}

#[test]
fn the_badge_is_solid_danger_with_white_text_in_light_and_near_black_in_dark() {
    let light = Theme::zeron_light();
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
