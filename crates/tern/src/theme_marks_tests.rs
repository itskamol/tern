//! The marks that are not text (icons, dots, a checkbox's tick) and the words on a solid accent
//! fill: each asks the theme on the surface it is drawn on, at the colour it had before the
//! theme listed it, and the debug build that refuses a pairing the list does not name.

use super::surface::{Fill, Ground, Mark, Status, Surface, Text};
use super::tests::{every_look, light, near};
use super::{Theme, rgb_u32};

#[test]
fn an_icon_is_muted_at_full_strength_on_every_surface_listing_it() {
    for t in every_look() {
        let mut listed = 0;
        for s in Surface::all().filter(|s| s.marks().contains(&Mark::Icon)) {
            listed += 1;
            let want = if t.light { 0x62626a } else { 0xa9a9ae };
            assert_eq!(
                rgb_u32(t.mark_on(Mark::Icon, s)),
                want,
                "{:?} {s:?}",
                t.look()
            );
        }
        assert!(listed > 0);
    }
}

#[test]
fn a_status_mark_takes_the_fewest_five_percent_steps_toward_main_that_hold_three_to_one() {
    use Status::{Accent, Danger, Success, Warning};
    let mark = |t: &Theme, s| rgb_u32(t.mark_on(Mark::Status(s), Surface::WINDOW));
    // Worked out apart from the theme: light danger needs 1 step (the vault's Delete under its
    // own pointer, ink 0.10 over a card's row under the pointer: 2.98 at 0 steps, 3.18 at 1);
    // every other colour, in light and in dark, is the palette's own.
    let light = light();
    assert!(
        near(mark(&light, Danger), 0xd32627),
        "{:06x}",
        mark(&light, Danger)
    );
    for (s, palette) in [(Warning, 0xb45309), (Success, 0x15803d), (Accent, 0x5b43e8)] {
        assert_eq!(mark(&light, s), palette, "{s:?}");
    }
    let dark = Theme::zeron_dark();
    for (s, palette) in [
        (Danger, 0xf87171),
        (Warning, 0xfbbf24),
        (Success, 0x34d399),
        (Accent, 0x8b7cf6),
    ] {
        assert_eq!(mark(&dark, s), palette, "{s:?}");
    }
    // Not its text shade: light danger as text takes 5 steps.
    assert_ne!(
        mark(&light, Danger),
        rgb_u32(light.text_on(Text::Plain(Danger), Surface::WINDOW))
    );
}

#[test]
fn a_word_on_the_accent_fill_is_the_on_accent_colour() {
    for t in every_look() {
        for ground in [Ground::Window, Ground::Popup, Ground::Terminal] {
            let s = Surface::on(ground, Fill::Accent);
            assert_eq!(s.texts(), &[Text::OnAccent]);
            assert_eq!(rgb_u32(t.fill(s)), rgb_u32(t.accent));
            assert_eq!(rgb_u32(t.text_on(Text::OnAccent, s)), rgb_u32(t.on_accent));
        }
    }
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "not listed")]
fn a_debug_build_refuses_a_pairing_the_list_does_not_name() {
    // A Popup carries no titlebar control: nothing is listed for it.
    Theme::zeron_dark().text_on(Text::Main, Surface::on(Ground::Popup, Fill::Control));
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "SyncWord on Surface { ground: Popup")]
fn a_debug_build_refuses_a_text_whose_resting_surface_the_list_does_not_name() {
    // The Sync word is listed on the pill's hover fill, never on a popup.
    Theme::zeron_dark().text_on_hover(
        Text::SyncWord,
        Surface::POPUP,
        Surface::on(Ground::Window, Fill::SyncHover),
    );
}
