//! Contrast coverage for the fills added by Files and Settings.

use super::surface::{Fill, Ground, Surface, Text};
use super::{Theme, flatten, rgb_u32};

#[test]
fn special_files_and_settings_fills_are_listed_with_readable_text() {
    for t in [super::tests::light(), Theme::zeron_dark()] {
        // Each named surface: listed with main, and the colour its draw site paints. The
        // clipboard row and the upload tint share a ground and an opacity, so the surface is
        // named, not found by its colour.
        for (surface, background, overlay) in [
            (
                Surface::on(Ground::Terminal, Fill::TransferConflict),
                t.terminal_background,
                t.warning.opacity(0.08),
            ),
            (
                Surface::on(Ground::Terminal, Fill::ClipboardRow),
                t.terminal_background,
                t.accent.opacity(0.08),
            ),
            (
                Surface::on(Ground::Window, Fill::SettingsNav),
                t.shell,
                t.ink(if t.light { 0.06 } else { 0.11 }),
            ),
        ] {
            assert!(
                Surface::all().any(|s| s == surface) && surface.texts().contains(&Text::Main),
                "{surface:?}"
            );
            assert_eq!(
                rgb_u32(t.fill(surface)),
                rgb_u32(flatten(overlay, background)),
                "{surface:?}"
            );
        }
        for fill in [
            Fill::Button,
            Fill::ButtonHover,
            Fill::ButtonSelected,
            Fill::SyncHover,
        ] {
            assert!(Surface::all().any(|s| s == Surface::on(Ground::Window, fill)));
        }
    }
}
