#![allow(clippy::unwrap_used)]

use super::*;

fn rgb_of(c: Hsla) -> u32 {
    let c = gpui::Rgba::from(c);
    let ch = |v: f32| (v * 255.0).round() as u32;
    ch(c.r) << 16 | ch(c.g) << 8 | ch(c.b)
}

#[test]
fn light_palette_is_zerons() {
    let t = Theme::zeron_light();
    assert!(t.light);
    assert_eq!(rgb_of(t.shell), 0xf3f3f5);
    assert_eq!(rgb_of(t.text), 0x303035);
    assert_eq!(rgb_of(t.muted), 0x62626a);
    assert_eq!(rgb_of(t.faint), 0x797981);
    assert_eq!(rgb_of(t.accent), 0x5b43e8);
    assert_eq!(rgb_of(t.on_accent), 0xffffff);
    assert_eq!(rgb_of(t.terminal_background), 0xfafafa);
    assert_eq!(rgb_of(t.popup), 0xffffff);
    assert!(!Theme::zeron_dark().light);
    assert_eq!(rgb_of(Theme::zeron_dark().on_accent), 0x0d0d0d);
    let light = Look {
        light: true,
        ..Look::default()
    };
    assert!(Theme::resolve(light).light && !Theme::resolve(Look::default()).light);
}

#[test]
fn washes_and_hairlines_flip_tone_with_appearance() {
    let (dark, light) = (Theme::zeron_dark(), Theme::zeron_light());
    // Dark: pale ink; light: soft black at the same alpha.
    assert!(dark.ink(0.1).l > 0.9 && light.ink(0.1).l < 0.2);
    assert!((light.ink(0.1).a - 0.1).abs() < 1e-6);
    // Light hairlines carry 1.35x the alpha; dark ones are unscaled.
    assert!((light.hairline.a - 0.06 * 1.35).abs() < 1e-6 && light.hairline.l == 0.0);
    assert!((dark.hairline.a - 0.06).abs() < 1e-6 && dark.hairline.l == 1.0);
    assert!((light.border.a - 0.08 * 1.35).abs() < 1e-6);
    // The scaled alpha is capped at 0.5.
    assert_eq!(hairline_for(true, 0.9).a, 0.5);
}

#[test]
fn scrim_is_black_and_gentler_on_light() {
    let (dark, light) = (Theme::zeron_dark(), Theme::zeron_light());
    assert_eq!(dark.scrim(0.6).a, 0.6);
    assert!((light.scrim(0.6).a - 0.32).abs() < 1e-6);
    assert!((light.scrim(0.3).a - 0.16).abs() < 1e-6);
    assert_eq!(light.scrim(0.6).l, 0.0);
}

#[test]
fn text_is_readable_on_its_surfaces_in_both_appearances() {
    for t in [Theme::zeron_dark(), Theme::zeron_light()] {
        let term = t.terminal(13.0, None);
        let shell = rgb_of(t.shell);
        assert!(contrast_ratio(rgb_of(t.text), shell) >= 7.0);
        assert!(contrast_ratio(rgb_of(t.muted), shell) >= 4.5);
        assert!(contrast_ratio(rgb_of(term.foreground), rgb_of(term.background)) >= 7.0);
        assert!(contrast_ratio(rgb_of(t.accent), shell) >= 3.0);
        assert!(contrast_ratio(rgb_of(t.on_accent), rgb_of(t.accent)) >= 4.5);
    }
}

/// Both palettes, plain and strengthened.
fn palettes() -> Vec<(&'static str, Theme)> {
    let mut all = Vec::new();
    for base in [Theme::zeron_dark(), Theme::zeron_light()] {
        let tag = if base.light { "light" } else { "dark" };
        all.push((tag, base));
        all.push((tag, base.with_increased_contrast()));
    }
    all
}

#[test]
fn secondary_text_keeps_aa_contrast_on_the_shell_and_popup() {
    for (tag, t) in palettes() {
        let text = rgb_of(flatten(t.secondary(), t.shell));
        for surface in [t.shell, t.popup] {
            let ratio = contrast_ratio(text, rgb_of(surface));
            assert!(
                ratio >= 4.5,
                "{tag} (strong {}): {ratio}",
                t.increase_contrast
            );
        }
    }
}

#[test]
fn secondary_text_is_full_strength_under_increase_contrast() {
    for base in [Theme::zeron_dark(), Theme::zeron_light()] {
        let strong = base.with_increased_contrast();
        assert_eq!(strong.secondary(), strong.muted);
        assert_eq!(strong.faint, strong.muted);
        assert_ne!(base.faint, base.muted);
    }
}

#[test]
fn increase_contrast_edges_keep_three_to_one_on_the_shell() {
    for base in [Theme::zeron_dark(), Theme::zeron_light()] {
        let edge = |t: Theme| contrast_ratio(rgb_of(flatten(t.border, t.shell)), rgb_of(t.shell));
        assert!(edge(base.with_increased_contrast()) >= 3.0);
        assert!(edge(base) < 1.5);
    }
}

#[test]
fn default_terminal_palette_follows_the_appearance() {
    let dark = Theme::zeron_dark().terminal(13.0, None);
    let light = Theme::zeron_light().terminal(13.0, None);
    assert_eq!(rgb_of(dark.ansi[1]), 0xf87171);
    assert_eq!(rgb_of(light.ansi[1]), 0xdc2626);
    assert_eq!(rgb_of(light.ansi[15]), 0x18181b);
    assert_eq!(rgb_of(light.background), 0xfafafa);
}

#[test]
fn a_chosen_scheme_stays_as_chosen_in_light_mode() {
    let scheme = themes::find("Dracula").unwrap();
    let on_light = Theme::zeron_light().terminal(13.0, Some(scheme));
    let on_dark = Theme::zeron_dark().terminal(13.0, Some(scheme));
    assert_eq!(on_light.background, on_dark.background);
    assert_eq!(on_light.ansi, on_dark.ansi);
    assert_eq!(rgb_of(on_light.background), scheme.background);
}

#[test]
fn reduce_transparency_makes_the_window_fill_the_shell_colour() {
    let solid = Theme::resolve(Look {
        reduce_transparency: true,
        ..Look::default()
    });
    assert_eq!(solid.surface(), solid.shell);
}

#[test]
fn text_on_a_dark_scheme_takes_the_dark_palette_under_the_light_appearance() {
    let light = Theme::zeron_light();
    let on_dark = light.on(hex(0x0e0e0d));
    assert!(!on_dark.light);
    assert!(contrast_ratio(rgb_of(on_dark.muted), 0x0e0e0d) >= 4.5);
    assert_eq!(light.on(light.shell), light);
    let dark = Theme::zeron_dark();
    assert!(dark.on(hex(0xfafafa)).light);
}

#[test]
fn a_palette_is_rebuilt_from_what_it_was_built_from() {
    let look = Look {
        light: true,
        increase_contrast: true,
        reduce_transparency: false,
    };
    let t = Theme::resolve(look);
    assert_eq!(t.look(), look);
    assert!(t.light && t.increase_contrast);
    assert_eq!(t.faint, t.muted, "Increase contrast strengthens faint text");
    // The other appearance keeps every other input, so a dark terminal scheme under the
    // light appearance keeps contrast.
    let other = t.on(t.terminal_background.opacity(1.0)).on(hex(0x0e0e0d));
    assert!(!other.light && other.increase_contrast);
    assert_eq!(Theme::resolve(Look::default()), Theme::zeron_dark());
}
