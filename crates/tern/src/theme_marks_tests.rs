//! The marks that are not text (icons, dots, a checkbox's tick) and the words on a solid accent
//! fill: each asks the theme on the surface it is drawn on, at the colour it had before the
//! theme listed it, and the debug build that refuses a pairing the list does not name.

use super::surface::{Fill, Ground, Mark, Status, Surface, Text};
use super::tests::{every_look, light};
use super::{Theme, rgb_u32};

#[test]
fn an_icon_is_muted_at_full_strength_and_held_to_three_to_one() {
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
fn a_status_mark_is_its_palette_colour_and_not_its_text_shade() {
    let light = light();
    for (status, palette) in [
        (Status::Danger, 0xdc2626),
        (Status::Warning, 0xb45309),
        (Status::Success, 0x15803d),
        (Status::Accent, 0x5b43e8),
    ] {
        let mark = Mark::Status(status);
        assert_eq!(rgb_u32(light.mark_on(mark, Surface::WINDOW)), palette);
    }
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
