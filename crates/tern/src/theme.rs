// Adapted from zeron crates/theme/src/builtins.rs `zeron_dark` / `zeron_light` and
// crates/ui/src/theme.rs (MIT).
//! The Zeron Dark and Light palettes and layout tokens, values copied from zeron's source.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{Hsla, Pixels, hsla, px, rgb};
use tern_term::TerminalTheme;

use themes::Scheme;

#[path = "theme_surface.rs"]
pub mod surface;
pub use surface::{Mark, Surface, Text};

/// Whether the window can blur the desktop behind it (macOS vibrancy). Windows and Linux
/// compositors differ too much, so there the window is opaque.
pub const BLURS_BEHIND: bool = cfg!(target_os = "macos");

/// Window frost over the blurred desktop (zeron `Theme::GLASS_ALPHA`, macOS).
pub const GLASS_ALPHA: f32 = 0.80;
pub const TITLEBAR_HEIGHT: f32 = 38.0;
pub const TITLEBAR_TOP_PAD: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
/// zeron `Theme::SPACE_LG` (crates/ui/src/theme.rs:842): the gap between nav groups.
pub const SPACE_LG: f32 = 16.0;
pub const UI_FONT: &str = "Geist";
pub const MONO_FONT: &str = "Geist Mono";
pub const CONTROL_RADIUS: f32 = 6.0;
/// The accent border around the focused pane of a split tab, in points.
pub const FOCUS_BORDER: f32 = 2.0;
/// How much of its strength a pane without the keyboard keeps in a split tab.
pub const UNFOCUSED_OPACITY: f32 = 0.85;

/// Whether the window is on a standard-density display (scale factor below 1.5) with sharper
/// text on. Set once per frame by `Shell::render`, so moving the window to another monitor
/// switches modes on the next frame; Retina never sees any of the helpers below change a value.
static LOW_DPI: AtomicBool = AtomicBool::new(false);

/// The scale factor under which a display counts as standard density.
pub const LOW_DPI_BELOW: f32 = 1.5;

pub fn set_low_dpi(on: bool) {
    LOW_DPI.store(on, Ordering::Relaxed);
}

pub fn low_dpi() -> bool {
    LOW_DPI.load(Ordering::Relaxed)
}

/// `v` rounded to a whole pixel at 1x, where a fraction puts glyph and icon edges on half
/// pixels; untouched on Retina.
pub fn snap(v: f32) -> f32 {
    if low_dpi() { v.round() } else { v }
}

/// `snap` as `Pixels`.
pub fn crisp(v: f32) -> Pixels {
    px(snap(v))
}

/// An icon size that centres in `outer` on whole pixels: at 1x an odd gap between box and icon
/// would leave the icon on a half pixel, so the icon grows by one.
pub fn fit(outer: f32, size: f32) -> f32 {
    if low_dpi() && ((outer - size).abs() % 2.0) > 0.5 {
        size + 1.0
    } else {
        size
    }
}

/// Everything the app's palette is built from. [`Theme::resolve`] is the one way to the
/// palette, so each of these is read from one place, and a palette always knows what it was
/// built from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Look {
    /// The light appearance (Settings, or the system's for System).
    pub light: bool,
    /// macOS's Increase contrast.
    pub increase_contrast: bool,
    /// macOS's Reduce transparency: nothing may show through a surface.
    pub reduce_transparency: bool,
    /// A standard-density display with Sharper text on (`low_dpi`).
    pub standard_density: bool,
}

const ANSI_DARK: [u32; 16] = [
    0x242424, 0xf87171, 0x4ade80, 0xfacc15, 0x60a5fa, 0xc084fc, 0x22d3ee, 0xd4d4d8, 0x52525b,
    0xfca5a5, 0x86efac, 0xfde047, 0x93c5fd, 0xd8b4fe, 0x67e8f9, 0xfafafa,
];

/// zeron `ANSI_LIGHT` (crates/theme/src/builtins.rs:234-237).
const ANSI_LIGHT: [u32; 16] = [
    0x1f1f1f, 0xdc2626, 0x16a34a, 0xb45309, 0x2563eb, 0x9333ea, 0x0e7490, 0x3f3f46, 0x71717a,
    0xb91c1c, 0x15803d, 0x92400e, 0x1d4ed8, 0x7e22ce, 0x155e75, 0x18181b,
];

/// zeron `INK_HAIRLINE_SCALE` (crates/ui/src/theme.rs:374): light hairlines carry 1.35x the
/// alpha so a 1 px edge survives a bright surround.
const INK_HAIRLINE_SCALE: f32 = 1.35;
/// zeron `INK_FILL_SCALE` (crates/ui/src/theme.rs:368).
const INK_FILL_SCALE: f32 = 1.0;
/// zeron `SCRIM_ALPHA_DARK` (crates/ui/src/theme.rs:1734): the dark-mode modal backdrop.
pub const SCRIM_ALPHA_DARK: f32 = 0.60;

/// Hairline ink: white on dark, black on light (zeron `hairline_for`, theme.rs:1715-1721).
fn hairline_for(light: bool, alpha: f32) -> Hsla {
    if light {
        hsla(0.0, 0.0, 0.0, (alpha * INK_HAIRLINE_SCALE).min(0.5))
    } else {
        hsla(0.0, 0.0, 1.0, alpha)
    }
}

/// Interactive-state wash (zeron `wash_for`, theme.rs:1728-1733).
fn wash_for(light: bool, alpha: f32) -> Hsla {
    if light {
        hsla(0.0, 0.0, 0.10, alpha * INK_FILL_SCALE)
    } else {
        hsla(0.0, 0.0, 0.92, alpha)
    }
}

/// Where titlebar content starts: clear of the traffic lights, or the edge in fullscreen
/// (zeron `titlebar_cluster_start`).
pub fn titlebar_content_start(fullscreen: bool) -> f32 {
    if fullscreen { 12.0 } else { 88.0 }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// Whether this is the light palette.
    pub light: bool,
    /// Whether macOS's Increase contrast is on: secondary text at full strength, strong edges.
    pub increase_contrast: bool,
    /// Whether macOS's Reduce transparency is on: surfaces are opaque.
    pub reduce_transparency: bool,
    /// Whether this palette is for a standard-density display with Sharper text on.
    pub standard_density: bool,
    pub shell: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    /// For marks only (a dot, an icon, a close mark), at full strength: a draw site asks for it
    /// as `Mark::Faint` on a surface, so it is not a field the drawing can read.
    faint: Hsla,
    pub accent: Hsla,
    /// Text on an accent background, chosen to keep contrast (at least 4.5:1).
    pub on_accent: Hsla,
    pub success: Hsla,
    pub danger: Hsla,
    /// Amber: degraded but working (a slow link).
    pub warning: Hsla,
    pub border: Hsla,
    /// Row washes (zeron `wash(0.10)` active, `wash(0.05)` hover).
    pub row_active: Hsla,
    pub row_hover: Hsla,
    /// Divider inside floating cards (zeron `hairline(0.06)`, dark).
    pub hairline: Hsla,
    /// Floating card fill. zeron frosts its palette over a 16 px backdrop blur; tern has no
    /// per-element blur, so this is the shell colour lifted and opaque: any transparency lets
    /// the panel's text show through unblurred.
    pub popup: Hsla,
    pub terminal_background: Hsla,
    /// The text colours searched over the surface list for this palette.
    shades: surface::Shades,
}

impl Theme {
    /// The palette for `look`: zeron's light or dark, strengthened under Increase contrast.
    /// Each look is built once: the status line asks for the other appearance every frame.
    pub fn resolve(look: Look) -> Self {
        static BUILT: [OnceLock<Theme>; 16] = [const { OnceLock::new() }; 16];
        let ix = usize::from(look.light)
            | usize::from(look.increase_contrast) << 1
            | usize::from(look.reduce_transparency) << 2
            | usize::from(look.standard_density) << 3;
        *BUILT[ix].get_or_init(|| Self::build(look))
    }

    fn build(look: Look) -> Self {
        let mut theme = if look.light {
            Self::light_base()
        } else {
            Self::dark_base()
        };
        if look.increase_contrast {
            theme.increase_contrast = true;
            theme.faint = theme.muted;
            theme.border = hairline_for(theme.light, 0.40);
            theme.hairline = hairline_for(theme.light, 0.30);
        }
        theme.reduce_transparency = look.reduce_transparency;
        theme.standard_density = look.standard_density;
        theme.shades = theme.shades();
        theme
    }

    /// What this palette was built from.
    pub fn look(&self) -> Look {
        Look {
            light: self.light,
            increase_contrast: self.increase_contrast,
            reduce_transparency: self.reduce_transparency,
            standard_density: self.standard_density,
        }
    }

    /// The colours a text field draws with on the search field (`Surface::SEARCH_FIELD`).
    pub fn input_colors(&self) -> crate::text_input::InputColors {
        self.input_colors_on(Surface::SEARCH_FIELD)
    }

    /// The colours a text field draws with on `on`, the surface it sits on: its text there and
    /// over its selection, its placeholder there.
    pub fn input_colors_on(&self, on: Surface) -> crate::text_input::InputColors {
        self.input_colors_for(on, None)
    }

    /// The colours of a field on `on` that lies on `tinted` while files from Finder are dragged
    /// over it: its text on both, and its placeholder main during a drag.
    pub fn input_colors_tinted(
        &self,
        on: Surface,
        tinted: Surface,
    ) -> crate::text_input::InputColors {
        self.input_colors_for(on, Some(tinted))
    }

    /// The colours of a field on `on`, and on `tinted` during a drag when there is one.
    pub fn input_colors_for(
        &self,
        on: Surface,
        tinted: Option<Surface>,
    ) -> crate::text_input::InputColors {
        let selected = |s: Surface| Surface {
            wash: Some(surface::Wash::Selection),
            ..s
        };
        let mut under = vec![on, selected(on)];
        under.extend(tinted.into_iter().flat_map(|s| [s, selected(s)]));
        let placeholder = self.text_on(Text::Placeholder, on);
        crate::text_input::InputColors {
            text: self.text_on_each(Text::Main, &under),
            placeholder,
            dragged_placeholder: tinted.map_or(placeholder, |s| self.text_on(Text::Main, s)),
            cursor: self.accent,
            selection: self.wash(surface::Wash::Selection),
            on,
            tinted,
        }
    }

    /// The dark palette.
    pub fn zeron_dark() -> Self {
        Self::resolve(Look::default())
    }

    /// zeron `zeron_light` (crates/theme/src/builtins.rs:273-304); washes, hairlines and the
    /// popup from crates/ui/src/theme.rs:1715-1733 (`popup` is the variant's `card`, #ffffff).
    fn light_base() -> Self {
        Self {
            light: true,
            increase_contrast: false,
            reduce_transparency: false,
            standard_density: false,
            shell: hex(0xf3f3f5),
            text: hex(0x303035),
            muted: hex(0x62626a),
            faint: hex(0x797981),
            accent: hex(0x5b43e8),
            on_accent: on_accent_for(hex(0x5b43e8)),
            success: hex(0x15803d),
            danger: hex(0xdc2626),
            warning: hex(0xb45309),
            border: hairline_for(true, 0.08),
            row_active: wash_for(true, 0.09),
            row_hover: wash_for(true, 0.05),
            hairline: hairline_for(true, 0.06),
            popup: hex(0xffffff),
            terminal_background: hex(0xfafafa),
            shades: surface::Shades::UNSET,
        }
    }

    fn dark_base() -> Self {
        Self {
            light: false,
            increase_contrast: false,
            reduce_transparency: false,
            standard_density: false,
            shell: hex(0x0d0d0d),
            text: hex(0xe8e8ea),
            muted: hex(0xa9a9ae),
            faint: hex(0x85858a),
            accent: hex(0x8b7cf6),
            on_accent: on_accent_for(hex(0x8b7cf6)),
            success: hex(0x34d399),
            danger: hex(0xf87171),
            warning: hex(0xfbbf24),
            border: hairline_for(false, 0.08),
            row_active: wash_for(false, 0.10),
            row_hover: wash_for(false, 0.05),
            hairline: hairline_for(false, 0.06),
            popup: hsla(0.0, 0.0, 0.09, 1.0),
            terminal_background: hex(0x090909),
            shades: surface::Shades::UNSET,
        }
    }

    /// The terminal palette: a bundled scheme when one is chosen, else zeron's dark one.
    pub fn terminal(&self, font_size: f32, scheme: Option<&Scheme>) -> TerminalTheme {
        let mut t = TerminalTheme {
            background: self.terminal_background,
            foreground: self.text,
            cursor: self.text,
            selection: self.accent.opacity(0.35),
            font_family: MONO_FONT.into(),
            font_size,
            ..TerminalTheme::default()
        };
        let ansi = match scheme {
            Some(s) => {
                t.background = hex(s.background);
                t.foreground = hex(s.foreground);
                t.cursor = hex(s.cursor);
                t.selection = hex(s.selection).opacity(0.6);
                s.ansi
            }
            None if self.light => ANSI_LIGHT,
            None => ANSI_DARK,
        };
        for (slot, color) in t.ansi.iter_mut().zip(ansi) {
            *slot = hex(color);
        }
        t
    }

    /// The palette for text drawn on `bg`: this one, or the other appearance's when `bg` is of
    /// the other lightness. A terminal scheme picks its own
    /// background, so the strip under it may be dark under the light appearance.
    pub fn on(&self, bg: Hsla) -> Theme {
        if is_light(bg) == self.light {
            return *self;
        }
        Theme::resolve(Look {
            light: !self.light,
            ..self.look()
        })
    }

    /// Ink at `alpha`: zeron's `wash`, a pale grey over dark surfaces, a soft black over light.
    pub fn ink(&self, alpha: f32) -> Hsla {
        wash_for(self.light, alpha)
    }

    /// Modal backdrop at `alpha_dark` (quoted in dark-mode terms): black in both, about half
    /// as strong on light (zeron `scrim_for`, theme.rs:1750-1755).
    pub fn scrim(&self, alpha_dark: f32) -> Hsla {
        if self.light {
            hsla(0.0, 0.0, 0.0, 0.32 * (alpha_dark / SCRIM_ALPHA_DARK))
        } else {
            hsla(0.0, 0.0, 0.0, alpha_dark)
        }
    }

    /// The shell surface as frost: the blurred desktop shows through at 1 - `GLASS_ALPHA`.
    pub fn glass(&self) -> Hsla {
        self.shell.opacity(GLASS_ALPHA)
    }

    /// The window fill: frost, except on a standard-density display, where the translucent
    /// fill lowers text contrast, or under Reduce transparency, where the plain shell colour
    /// is used. Only macOS blurs what is
    /// behind the window; elsewhere the window is opaque, so the shell colour it is.
    pub fn surface(&self) -> Hsla {
        if self.standard_density || !BLURS_BEHIND || self.reduce_transparency {
            self.shell
        } else {
            self.glass()
        }
    }
}

/// Whether `c` is a light colour: black text reads better on it than white.
pub fn is_light(c: Hsla) -> bool {
    let c = rgb_u32(c);
    contrast_ratio(c, 0x000000) > contrast_ratio(c, 0xffffff)
}

fn linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn rel_luminance(rgb: u32) -> f32 {
    let (r, g, b) = ((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// WCAG contrast ratio between two `0xRRGGBB` colours.
pub fn contrast_ratio(a_rgb: u32, b_rgb: u32) -> f32 {
    let (a, b) = (rel_luminance(a_rgb), rel_luminance(b_rgb));
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

/// `fg` composited over `bg`, as an opaque colour (zeron `theme::flatten`).
pub fn flatten(fg: Hsla, bg: Hsla) -> Hsla {
    let (f, b) = (gpui::Rgba::from(fg), gpui::Rgba::from(bg));
    let a = fg.a;
    gpui::Rgba {
        r: f.r * a + b.r * (1.0 - a),
        g: f.g * a + b.g * (1.0 - a),
        b: f.b * a + b.b * (1.0 - a),
        a: 1.0,
    }
    .into()
}

pub fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

/// `c` as `0xRRGGBB`, alpha ignored.
fn rgb_u32(c: Hsla) -> u32 {
    let c = gpui::Rgba::from(c);
    let ch = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u32;
    ch(c.r) << 16 | ch(c.g) << 8 | ch(c.b)
}

/// The text colour that sits on `accent`: white or near-black, chosen to keep contrast (at least 4.5:1).
pub fn on_accent_for(accent: Hsla) -> Hsla {
    let acc_rgb = rgb_u32(accent);
    let white_contrast = contrast_ratio(0xff_ffff, acc_rgb);
    let dark_contrast = contrast_ratio(0x0d_0d_0d, acc_rgb);
    if white_contrast >= 4.5 {
        hex(0xff_ffff)
    } else if dark_contrast >= 4.5 {
        hex(0x0d_0d_0d)
    } else if white_contrast >= dark_contrast {
        hex(0xff_ffff)
    } else {
        hex(0x0d_0d_0d)
    }
}

pub mod themes {
    //! Terminal colour schemes: the 725 of iTerm2-Color-Schemes (mbadolato, MIT), bundled in
    //! Ghostty's format by `scripts/import-themes.sh` and parsed once on first use.

    use std::sync::OnceLock;

    /// The built-in scheme: zeron's dark palette, used when no other is chosen.
    const DEFAULT_NAME: &str = "Zeron Dark";
    const DEFAULT_NAME_LIGHT: &str = "Zeron Light";

    /// The name shown for the built-in palette that follows the appearance.
    pub fn default_name(light: bool) -> &'static str {
        if light {
            DEFAULT_NAME_LIGHT
        } else {
            DEFAULT_NAME
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Scheme {
        pub name: String,
        pub background: u32,
        pub foreground: u32,
        pub cursor: u32,
        pub selection: u32,
        pub ansi: [u32; 16],
    }

    static ALL: OnceLock<Vec<Scheme>> = OnceLock::new();

    pub fn all() -> &'static [Scheme] {
        ALL.get_or_init(|| parse(include_str!("../assets/themes.txt")))
    }

    pub fn find(name: &str) -> Option<&'static Scheme> {
        all().iter().find(|s| s.name == name)
    }

    /// Parses `## Name` blocks of `key=value` lines. A block missing its background or
    /// foreground, or with fewer than 16 palette entries, is skipped rather than half-applied.
    pub fn parse(text: &str) -> Vec<Scheme> {
        let mut out = Vec::new();
        let mut lines = text.lines().peekable();
        while let Some(line) = lines.next() {
            let Some(name) = line.strip_prefix("## ") else {
                continue;
            };
            let mut ansi = [None; 16];
            let (mut bg, mut fg, mut cursor, mut selection) = (None, None, None, None);
            while let Some(next) = lines.peek() {
                if next.starts_with("## ") {
                    break;
                }
                let entry = lines.next().unwrap_or_default();
                let Some((key, value)) = entry.split_once('=') else {
                    continue;
                };
                match key {
                    "palette" => {
                        if let Some((ix, hex)) = value.split_once('=')
                            && let (Ok(ix), Some(c)) = (ix.parse::<usize>(), color(hex))
                            && ix < 16
                        {
                            ansi[ix] = Some(c);
                        }
                    }
                    "background" => bg = color(value),
                    "foreground" => fg = color(value),
                    "cursor-color" => cursor = color(value),
                    "selection-background" => selection = color(value),
                    _ => {}
                }
            }
            let (Some(background), Some(foreground)) = (bg, fg) else {
                continue;
            };
            if ansi.iter().any(Option::is_none) {
                continue;
            }
            out.push(Scheme {
                name: name.to_owned(),
                background,
                foreground,
                cursor: cursor.unwrap_or(foreground),
                selection: selection.unwrap_or(ansi[8].unwrap_or(foreground)),
                ansi: ansi.map(|c| c.unwrap_or(0)),
            });
        }
        out
    }

    fn color(hex: &str) -> Option<u32> {
        u32::from_str_radix(hex.trim().trim_start_matches('#'), 16).ok()
    }

    #[cfg(test)]
    #[allow(clippy::unwrap_used)]
    mod tests {
        use super::*;

        #[test]
        fn the_bundle_parses_every_scheme() {
            let all = all();
            assert!(all.len() > 700, "{}", all.len());
            let dracula = find("Dracula").unwrap();
            assert_eq!(dracula.background, 0x282a36);
            assert_eq!(dracula.ansi[1], 0xff5555);
            assert_eq!(dracula.selection, 0x44475a);
        }

        #[test]
        fn incomplete_blocks_are_skipped_and_the_next_one_still_parses() {
            let text = "## Broken\nbackground=#000000\npalette=0=#111111\n\
                    ## Good\nbackground=#101010\nforeground=#eeeeee\n"
                .to_owned()
                + &(0..16)
                    .map(|i| format!("palette={i}=#0000{i:02x}\n"))
                    .collect::<String>();
            let parsed = parse(&text);
            assert_eq!(parsed.len(), 1);
            assert_eq!(parsed[0].name, "Good");
            assert_eq!(parsed[0].ansi[15], 0x00000f);
            assert_eq!(parsed[0].cursor, 0xeeeeee);
        }
    }
}

#[cfg(test)]
#[path = "theme_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "theme_files_settings_tests.rs"]
mod files_settings_tests;

#[cfg(test)]
#[path = "theme_tabs_tests.rs"]
mod tabs_tests;

#[cfg(test)]
#[path = "theme_marks_tests.rs"]
mod marks_tests;
