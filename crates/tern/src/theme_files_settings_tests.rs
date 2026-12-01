//! Contrast coverage for the fills added by Files and Settings.

use super::surface::{Fill, Ground, Surface, Text};
use super::{Theme, flatten, rgb_u32};

#[test]
fn special_files_and_settings_fills_are_listed_with_readable_text() {
    for t in [Theme::zeron_light(), Theme::zeron_dark()] {
        for (ground, background, overlay, label) in [
            (
                Ground::Terminal,
                t.terminal_background,
                t.warning.opacity(0.08),
                "transfer conflict",
            ),
            (
                Ground::Terminal,
                t.terminal_background,
                t.accent.opacity(0.08),
                "clipboard row",
            ),
            (
                Ground::Window,
                t.shell,
                t.ink(if t.light { 0.06 } else { 0.11 }),
                "Settings navigation",
            ),
        ] {
            assert!(
                Surface::all().any(|s| s.ground == ground
                    && s.texts().contains(&Text::Main)
                    && rgb_u32(t.fill(s)) == rgb_u32(flatten(overlay, background))),
                "{label}"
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
