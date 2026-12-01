//! The palettes: zeron's values, what each look changes, and the contrast walk over the list
//! of surfaces in every look.
#![allow(clippy::unwrap_used)]

use super::*;

/// Every palette a window can get: both appearances, with and without Increase contrast and
/// Reduce transparency, at 1x with Sharper text and at 2x. The one list of looks every test of
/// the theme's colours walks.
pub(crate) fn every_look() -> impl Iterator<Item = Theme> {
    (0..16u8).map(|bits| {
        Theme::resolve(Look {
            light: bits & 1 != 0,
            increase_contrast: bits & 2 != 0,
            reduce_transparency: bits & 4 != 0,
            standard_density: bits & 8 != 0,
        })
    })
}

/// `c` as `0xRRGGBB`, for the tests of colours outside the theme.
pub(crate) fn rgb_u32(c: Hsla) -> u32 {
    super::rgb_u32(c)
}

/// The ratio `color`, laid on `on` as the drawing lays it, holds there.
pub(crate) fn ratio_on(t: &Theme, color: Hsla, on: Surface) -> f32 {
    let under = t.fill(on);
    contrast_ratio(rgb_u32(flatten(color, under)), rgb_u32(under))
}

/// The light palette with nothing else on.
pub(crate) fn light() -> Theme {
    Theme::resolve(Look {
        light: true,
        ..Look::default()
    })
}

/// `t` under macOS's Increase contrast.
fn strengthened(t: Theme) -> Theme {
    Theme::resolve(Look {
        increase_contrast: true,
        ..t.look()
    })
}

#[test]
fn light_palette_is_zerons() {
    let t = light();
    assert!(t.light);
    assert_eq!(rgb_u32(t.shell), 0xf3f3f5);
    assert_eq!(rgb_u32(t.text), 0x303035);
    assert_eq!(rgb_u32(t.muted), 0x62626a);
    assert_eq!(rgb_u32(t.faint), 0x797981);
    assert_eq!(rgb_u32(t.accent), 0x5b43e8);
    assert_eq!(rgb_u32(t.on_accent), 0xffffff);
    assert_eq!(rgb_u32(t.terminal_background), 0xfafafa);
    assert_eq!(rgb_u32(t.popup), 0xffffff);
    assert!(!Theme::zeron_dark().light);
    assert_eq!(rgb_u32(Theme::zeron_dark().on_accent), 0x0d0d0d);
    let light = Look {
        light: true,
        ..Look::default()
    };
    assert!(Theme::resolve(light).light && !Theme::resolve(Look::default()).light);
}

#[test]
fn washes_and_hairlines_flip_tone_with_appearance() {
    let (dark, light) = (Theme::zeron_dark(), light());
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
    let (dark, light) = (Theme::zeron_dark(), light());
    assert_eq!(dark.scrim(0.6).a, 0.6);
    assert!((light.scrim(0.6).a - 0.32).abs() < 1e-6);
    assert!((light.scrim(0.3).a - 0.16).abs() < 1e-6);
    assert_eq!(light.scrim(0.6).l, 0.0);
}

#[test]
fn text_is_readable_on_its_surfaces_in_both_appearances() {
    for t in [Theme::zeron_dark(), light()] {
        let term = t.terminal(13.0, None);
        let shell = rgb_u32(t.shell);
        assert!(contrast_ratio(rgb_u32(t.text), shell) >= 7.0);
        assert!(contrast_ratio(rgb_u32(t.muted), shell) >= 4.5);
        assert!(contrast_ratio(rgb_u32(term.foreground), rgb_u32(term.background)) >= 7.0);
        assert!(contrast_ratio(rgb_u32(t.accent), shell) >= 3.0);
        assert!(contrast_ratio(rgb_u32(t.on_accent), rgb_u32(t.accent)) >= 4.5);
    }
}

/// Both palettes, plain and strengthened.
fn palettes() -> Vec<(&'static str, Theme)> {
    let mut all = Vec::new();
    for base in [Theme::zeron_dark(), light()] {
        let tag = if base.light { "light" } else { "dark" };
        all.push((tag, base));
        all.push((tag, strengthened(base)));
    }
    all
}

#[test]
fn secondary_text_keeps_aa_contrast_on_the_shell_and_popup() {
    for (tag, t) in palettes() {
        let text = rgb_u32(t.text_on(Text::Secondary, Surface::WINDOW));
        for surface in [t.shell, t.popup] {
            let ratio = contrast_ratio(text, rgb_u32(surface));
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
    for base in [Theme::zeron_dark(), light()] {
        let strong = strengthened(base);
        assert_eq!(
            rgb_u32(strong.text_on(Text::Secondary, Surface::WINDOW)),
            rgb_u32(strong.muted)
        );
        assert_eq!(strong.faint, strong.muted);
        assert_ne!(base.faint, base.muted);
    }
}

#[test]
fn increase_contrast_edges_keep_three_to_one_on_the_shell() {
    for base in [Theme::zeron_dark(), light()] {
        let edge = |t: Theme| contrast_ratio(rgb_u32(flatten(t.border, t.shell)), rgb_u32(t.shell));
        assert!(edge(strengthened(base)) >= 3.0);
        assert!(edge(base) < 1.5);
    }
}

#[test]
fn default_terminal_palette_follows_the_appearance() {
    let dark = Theme::zeron_dark().terminal(13.0, None);
    let light = light().terminal(13.0, None);
    assert_eq!(rgb_u32(dark.ansi[1]), 0xf87171);
    assert_eq!(rgb_u32(light.ansi[1]), 0xdc2626);
    assert_eq!(rgb_u32(light.ansi[15]), 0x18181b);
    assert_eq!(rgb_u32(light.background), 0xfafafa);
}

#[test]
fn a_chosen_scheme_stays_as_chosen_in_light_mode() {
    let scheme = themes::find("Dracula").unwrap();
    let on_light = light().terminal(13.0, Some(scheme));
    let on_dark = Theme::zeron_dark().terminal(13.0, Some(scheme));
    assert_eq!(on_light.background, on_dark.background);
    assert_eq!(on_light.ansi, on_dark.ansi);
    assert_eq!(rgb_u32(on_light.background), scheme.background);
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
    let light = light();
    let on_dark = light.on(hex(0x0e0e0d));
    assert!(!on_dark.light);
    assert!(contrast_ratio(rgb_u32(on_dark.muted), 0x0e0e0d) >= 4.5);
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
        standard_density: false,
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

#[test]
fn a_placeholder_is_readable_in_the_light_search_field_on_a_popup_and_on_the_window() {
    let t = light();
    let placeholder = rgb_u32(t.input_colors().placeholder);
    let search = flatten(t.ink(0.04), t.shell);
    for (name, surface) in [("window", t.shell), ("popup", t.popup), ("search", search)] {
        let ratio = contrast_ratio(placeholder, rgb_u32(surface));
        assert!(ratio >= 4.5, "{name}: {ratio}");
    }
}

/// The ratio each text must hold, stated here and not read from the theme, so a floor lowered
/// in the theme is caught: 7:1 for main on the window colour, 4.5:1 for the rest.
fn required(text: Text, on: Surface) -> f32 {
    match text {
        Text::Main if on == Surface::WINDOW => 7.0,
        _ => 4.5,
    }
}

/// What a mark must hold on every surface: 3:1.
const MARK_FLOOR: f32 = 3.0;

#[test]
fn every_listed_text_holds_its_ratio_on_its_surface_in_every_look() {
    let mut short = Vec::new();
    for t in every_look() {
        for surface in Surface::all() {
            let on = rgb_u32(t.fill(surface));
            for &text in surface.texts() {
                // A named strength is laid on the surface as the drawing lays it.
                let drawn = flatten(t.text_on(text, surface), t.fill(surface));
                let ratio = contrast_ratio(rgb_u32(drawn), on);
                if ratio < required(text, surface) {
                    short.push(format!(
                        "{:?} {text:?} on {surface:?}: {ratio:.2}",
                        t.look()
                    ));
                }
            }
            for &mark in surface.marks() {
                let ratio = contrast_ratio(rgb_u32(t.mark_on(mark, surface)), on);
                if ratio < MARK_FLOOR {
                    short.push(format!(
                        "{:?} {mark:?} on {surface:?}: {ratio:.2}",
                        t.look()
                    ));
                }
            }
        }
    }
    assert!(short.is_empty(), "{}", short.join("\n"));
}

#[test]
fn no_text_is_held_below_four_and_a_half_to_one() {
    for surface in Surface::all() {
        for &text in surface.texts() {
            assert!(text.floor(surface) >= 4.5, "{text:?} on {surface:?}");
        }
    }
}

#[test]
fn the_walk_reaches_every_ground_and_every_fill() {
    for &ground in surface::Ground::ALL {
        assert!(Surface::all().any(|s| s.ground == ground), "{ground:?}");
    }
    for &fill in surface::Fill::ALL {
        assert!(Surface::all().any(|s| s.fill == fill), "{fill:?}");
    }
}

#[test]
fn the_walk_reaches_every_wash() {
    use surface::{Status, Wash};
    // Exhaustive: a new wash does not build here until the walk is shown to reach it.
    let reached = |w: Wash| match w {
        Wash::Status(_) | Wash::Log | Wash::Broadcast | Wash::Selection => {
            Surface::all().any(|s| s.wash == Some(w))
        }
    };
    for &s in Status::ALL {
        assert!(reached(Wash::Status(s)), "{s:?}");
    }
    assert!(reached(Wash::Log) && reached(Wash::Broadcast) && reached(Wash::Selection));
}

#[test]
fn a_tabs_wash_is_listed_on_a_tabs_surfaces_and_a_selection_on_a_fields_only() {
    use surface::{Fill, Ground, Status, Wash};
    let on = Surface::on;
    // A Tab at rest, under the pointer, active, and under a drag that would land on it.
    let tab = [
        on(Ground::Window, Fill::None),
        on(Ground::Window, Fill::Hover),
        on(Ground::Window, Fill::Active),
        on(Ground::Window, Fill::DropTarget),
    ];
    // Every surface a text field is built on (`Theme::input_colors_on`).
    let field = [
        Surface::WINDOW,
        Surface::POPUP,
        Surface::SEARCH_FIELD,
        Surface::POPUP_FIELD,
        Surface::CARD_FIELD,
        Surface::TERMINAL_FIELD,
        Surface::TAB_FIELD,
        on(Ground::Terminal, Fill::Active),
        on(Ground::Terminal, Fill::UploadPicked),
    ];
    let bases = |w: Wash| -> Vec<Surface> {
        Surface::all()
            .filter(|s| s.wash == Some(w))
            .map(|s| Surface { wash: None, ..s })
            .collect()
    };
    for w in [Wash::Log, Wash::Broadcast] {
        let mut got = bases(w);
        got.sort_by_key(|s| format!("{s:?}"));
        let mut want = tab.to_vec();
        want.sort_by_key(|s| format!("{s:?}"));
        assert_eq!(got, want, "{w:?}");
    }
    let mut got = bases(Wash::Selection);
    got.sort_by_key(|s| format!("{s:?}"));
    let mut want = field.to_vec();
    want.sort_by_key(|s| format!("{s:?}"));
    assert_eq!(got, want);
    // The general status wash stays general: on a Settings button as on the window.
    let button = on(Ground::Window, Fill::Button);
    assert!(bases(Wash::Status(Status::Danger)).contains(&button));
}

/// Each channel of `a` within one 8-bit step of `b`: the palette's HSL round trip may land
/// a channel one step off a value worked out in RGB.
pub(crate) fn near(a: u32, b: u32) -> bool {
    (0..3).all(|i| ((a >> (8 * i)) & 0xff).abs_diff((b >> (8 * i)) & 0xff) <= 1)
}

#[test]
fn in_light_secondary_and_placeholder_come_out_as_muted() {
    for t in every_look().filter(|t| t.light) {
        let on = |x| rgb_u32(t.text_on(x, Surface::WINDOW));
        assert_eq!(on(Text::Secondary), 0x62626a, "{:?}", t.look());
        assert_eq!(on(Text::Placeholder), 0x62626a, "{:?}", t.look());
        assert_eq!(rgb_u32(t.input_colors().placeholder), 0x62626a);
    }
}

#[test]
fn in_dark_secondary_is_a_little_brighter_than_before_and_still_dimmer_than_muted() {
    let t = Theme::zeron_dark();
    let secondary = rgb_u32(t.text_on(Text::Secondary, Surface::WINDOW));
    assert!(near(secondary, 0x929296), "{secondary:06x}");
    let placeholder = rgb_u32(t.input_colors().placeholder);
    assert!(
        placeholder < 0xa9a9ae && placeholder > 0x797981,
        "{placeholder:06x}"
    );
}

#[test]
fn secondary_is_muted_under_increase_contrast_and_at_standard_density() {
    for t in every_look().filter(|t| t.increase_contrast || t.standard_density) {
        assert_eq!(
            rgb_u32(t.text_on(Text::Secondary, Surface::WINDOW)),
            rgb_u32(t.muted),
            "{:?}",
            t.look()
        );
    }
}

#[test]
fn the_placeholder_is_muted_under_increase_contrast_and_keeps_its_retina_shade_at_standard_density()
{
    for t in every_look() {
        let placeholder = rgb_u32(t.input_colors().placeholder);
        if t.increase_contrast {
            assert_eq!(placeholder, rgb_u32(t.muted), "{:?}", t.look());
        } else {
            let retina = Theme::resolve(Look {
                standard_density: false,
                ..t.look()
            });
            assert_eq!(placeholder, rgb_u32(retina.input_colors().placeholder));
        }
    }
}

#[test]
fn the_light_active_fill_is_ink_at_nine_hundredths_and_the_dark_one_keeps_its_value() {
    let (light, dark) = (light(), Theme::zeron_dark());
    assert!((light.row_active.a - 0.09).abs() < 1e-6);
    assert!((dark.row_active.a - 0.10).abs() < 1e-6);
    assert_eq!(rgb_u32(dark.muted), 0xa9a9ae);
    assert_eq!(rgb_u32(dark.text), 0xe8e8ea);
}

#[test]
fn a_status_colour_as_text_takes_the_fewest_five_percent_steps_toward_main() {
    use surface::Status::{Accent, Danger, Success, Warning};
    let light = light();
    let shade = |t: &Theme, s| rgb_u32(t.text_on(Text::Plain(s), Surface::WINDOW));
    // Worked out apart from the theme: light danger needs 5 steps (a Settings button under the
    // pointer, ink 0.09 over a card's 0.045, is its darkest surface: 4.01 at 3 steps, 4.25 at
    // 4, 4.53 at 5), warning and success 2.
    assert!(
        near(shade(&light, Danger), 0xb1282a),
        "{:06x}",
        shade(&light, Danger)
    );
    assert!(near(shade(&light, Warning), 0xa7500d));
    assert!(near(shade(&light, Success), 0x18783c));
    assert_eq!(shade(&light, Accent), 0x5b43e8);
    let dark = Theme::zeron_dark();
    for (s, palette) in [
        (Danger, 0xf87171),
        (Warning, 0xfbbf24),
        (Success, 0x34d399),
        (Accent, 0x8b7cf6),
    ] {
        assert_eq!(shade(&dark, s), palette);
    }
}

#[test]
fn named_strengths_are_main_at_their_strength_on_every_surface_and_follow_density() {
    let retina = Theme::zeron_dark();
    let standard = Theme::resolve(Look {
        standard_density: true,
        ..Look::default()
    });
    // As drawn: the same translucent colour wherever it is asked, so a row drawn at rest and
    // under the pointer is the strength it names on both.
    let drawn = |t: &Theme, x, a: f32| {
        for s in Surface::all().filter(|s| s.texts().contains(&x)) {
            let c = t.text_on(x, s);
            assert_eq!(rgb_u32(c), rgb_u32(t.text), "{x:?} on {s:?}");
            assert!((c.a - a).abs() < 1e-6, "{x:?} on {s:?}: {}", c.a);
        }
    };
    for x in [Text::Title, Text::RowName, Text::SyncWord] {
        drawn(&retina, x, 0.8);
        drawn(&standard, x, 0.9);
    }
    drawn(&retina, Text::MenuRow, 0.9);
    drawn(&standard, Text::MenuRow, 0.9);
}

#[test]
fn a_mark_is_faint_at_full_strength() {
    for t in every_look() {
        assert_eq!(
            rgb_u32(t.mark_on(Mark::Faint, Surface::WINDOW)),
            rgb_u32(t.faint)
        );
    }
}
