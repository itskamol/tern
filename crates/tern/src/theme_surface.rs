//! The opaque surfaces the chrome draws text on, and the text colours each may carry.
//!
//! A draw site asks the theme for a text colour on a named surface (`Theme::text_on`), and the
//! theme's contrast test walks this same list, so a pairing a site can ask for is one the test
//! checks. The derived colours (secondary, placeholder, the status text shades) are searched
//! over the surfaces that list them. Every match below is exhaustive: a new fill does not
//! build until its texts are listed.
//!
//! The list is for opaque surfaces: the window colour as a standard-density display or Reduce
//! transparency draws it. What shows through the frost on Retina cannot be computed.

use gpui::Hsla;

use super::{Theme, contrast_ratio, flatten, rgb_u32};

/// What a surface is drawn over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ground {
    /// The window colour (`Theme::shell`).
    Window,
    Popup,
    /// The theme's own terminal background: the status line, the empty Main area, the start
    /// page and the Files panel.
    Terminal,
}

/// The fill a surface lays on its ground.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    None,
    /// A search field: ink at 0.04.
    Field,
    /// `Theme::row_hover`, also the fill of most text fields.
    Hover,
    /// The sidebar's filled row; on the terminal ground, a Start page command row under the
    /// pointer.
    Filled,
    /// The `PROD` badge: the danger colour, solid, on any ground.
    Danger,
    /// A primary button, a picked checkbox, a pane's number: the accent colour, solid.
    Accent,
    /// `Theme::row_active`: the active Tab, the picker's active row, a menu row under the
    /// pointer, a picked Files row.
    Active,
    /// A Settings card: ink at 0.045.
    Card,
    /// A text field on a Settings card, or a card's row under the pointer: the hover fill over
    /// the card.
    CardField,
    /// A Tab's badge on the active Tab: the active fill over the active fill.
    Badge,
    /// A Tab's badge on a Tab under the pointer: the active fill over the hover fill.
    HoverBadge,
    /// A titlebar control under the pointer: ink at 0.11.
    Control,
    /// A control under the pointer on the Files clipboard row: the hover fill over the row.
    ClipboardControl,
    /// A Settings button at rest.
    Button,
    /// A Settings button under the pointer: the active fill.
    ButtonHover,
    /// A selected Settings button.
    ButtonSelected,
    /// The picked one of a Settings card's segmented buttons (the cursor shape): ink at 0.16
    /// over the card.
    SegmentPicked,
    /// A Tab or a group's header that a dragged Tab, Host or row would land on: the accent at
    /// 0.25.
    DropTarget,
    /// The Files panel while files from Finder are dragged over it: the accent at 0.08.
    Upload,
    /// The Sync pill under the pointer.
    SyncHover,
    SettingsNav,
    TransferConflict,
    ClipboardRow,
    SettingsSearchHit,
}

impl Fill {
    /// The fill this one's layer is laid on, when that is another fill and not the ground.
    fn beneath(self) -> Option<Fill> {
        match self {
            // Every Settings button is drawn on a card.
            Fill::CardField
            | Fill::SettingsSearchHit
            | Fill::SegmentPicked
            | Fill::Button
            | Fill::ButtonHover
            | Fill::ButtonSelected => Some(Fill::Card),
            Fill::Badge => Some(Fill::Active),
            Fill::ClipboardControl => Some(Fill::ClipboardRow),
            Fill::HoverBadge => Some(Fill::Hover),
            _ => None,
        }
    }
}

/// A status colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Danger,
    Warning,
    Success,
    Accent,
}

/// A status wash over a fill: the colour marks the state, the word on it is main.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wash {
    /// Any status colour at 0.14.
    Status(Status),
    /// The LOG badge on a Tab: danger at 0.18.
    Log,
    /// The BCAST badge on a Tab: accent at 0.22.
    Broadcast,
}

/// A text colour a draw site may ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Text {
    Main,
    Muted,
    /// The dimmest step of muted that holds on every surface listing it.
    Secondary,
    /// A text field's placeholder, worked out like secondary over the field surfaces.
    Placeholder,
    /// The sidebar's title, a row's name and the Sync pill's word: main at their strength.
    Title,
    RowName,
    SyncWord,
    /// A menu row: main at 0.9.
    MenuRow,
    /// A status colour used as plain text: its text shade.
    Plain(Status),
    /// A word on a solid danger fill: white or near-black by the rule for text on an accent.
    OnDanger,
    /// A word or a tick on the solid accent fill: `Theme::on_accent`.
    OnAccent,
    /// Not text: a dot, an icon, a Tab's close mark. Faint at full strength, held to 3:1.
    Mark,
    /// An icon: muted at full strength, a mark held to 3:1.
    Icon,
    /// A status colour on a mark (a dot, a status icon, a picked box's edge): the palette
    /// colour itself, not its text shade, held to 3:1.
    StatusMark(Status),
}

impl Text {
    /// The ratio this text holds on every surface it is listed for.
    pub fn floor(self, on: Surface) -> f32 {
        match self {
            Text::Mark | Text::Icon | Text::StatusMark(_) => 3.0,
            Text::Main if on == Surface::WINDOW => 7.0,
            _ => 4.5,
        }
    }
}

/// A named surface: a fill on a ground, maybe under a status wash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Surface {
    pub ground: Ground,
    pub fill: Fill,
    pub wash: Option<Wash>,
}

const GROUNDS: [Ground; 3] = [Ground::Window, Ground::Popup, Ground::Terminal];
const FILLS: [Fill; 24] = [
    Fill::None,
    Fill::Field,
    Fill::Hover,
    Fill::Filled,
    Fill::Danger,
    Fill::Accent,
    Fill::Active,
    Fill::Card,
    Fill::CardField,
    Fill::Badge,
    Fill::HoverBadge,
    Fill::Control,
    Fill::ClipboardControl,
    Fill::Button,
    Fill::ButtonHover,
    Fill::ButtonSelected,
    Fill::SegmentPicked,
    Fill::DropTarget,
    Fill::Upload,
    Fill::SyncHover,
    Fill::SettingsNav,
    Fill::TransferConflict,
    Fill::ClipboardRow,
    Fill::SettingsSearchHit,
];
const WASHES: [Wash; 6] = [
    Wash::Status(Status::Danger),
    Wash::Status(Status::Warning),
    Wash::Status(Status::Success),
    Wash::Status(Status::Accent),
    Wash::Log,
    Wash::Broadcast,
];

use Text::{Icon, Main, Mark, MenuRow, Muted, Placeholder, RowName, Secondary, SyncWord, Title};

const DANGER: Text = Text::Plain(Status::Danger);
const WARNING: Text = Text::Plain(Status::Warning);
const SUCCESS: Text = Text::Plain(Status::Success);
const ACCENT: Text = Text::Plain(Status::Accent);
/// The status colours on a mark: a connection's dot, a folder's icon, a picked box.
const DANGER_MARK: Text = Text::StatusMark(Status::Danger);
const WARNING_MARK: Text = Text::StatusMark(Status::Warning);
const SUCCESS_MARK: Text = Text::StatusMark(Status::Success);
const ACCENT_MARK: Text = Text::StatusMark(Status::Accent);

impl Surface {
    pub const WINDOW: Surface = Surface::on(Ground::Window, Fill::None);
    pub const POPUP: Surface = Surface::on(Ground::Popup, Fill::None);
    pub const TERMINAL: Surface = Surface::on(Ground::Terminal, Fill::None);
    /// The sidebar's and Settings' search field.
    pub const SEARCH_FIELD: Surface = Surface::on(Ground::Window, Fill::Field);

    pub const fn on(ground: Ground, fill: Fill) -> Surface {
        Surface {
            ground,
            fill,
            wash: None,
        }
    }

    /// The texts that may be drawn here. Empty: the chrome draws no text on this surface.
    pub fn texts(self) -> &'static [Text] {
        if self.wash.is_some() {
            // A solid fill takes no wash.
            return if matches!(self.fill, Fill::Danger | Fill::Accent)
                || Surface::on(self.ground, self.fill).texts().is_empty()
            {
                &[]
            } else {
                &[Main]
            };
        }
        match (self.ground, self.fill) {
            (Ground::Window, Fill::None) => &[
                Main,
                Muted,
                Secondary,
                Placeholder,
                Title,
                RowName,
                SyncWord,
                DANGER,
                WARNING,
                SUCCESS,
                ACCENT,
                Mark,
                Icon,
                DANGER_MARK,
                WARNING_MARK,
                SUCCESS_MARK,
                ACCENT_MARK,
            ],
            (Ground::Popup, Fill::None) => &[
                Main,
                Muted,
                Secondary,
                Placeholder,
                MenuRow,
                DANGER,
                WARNING,
                SUCCESS,
                ACCENT,
                Mark,
                Icon,
                DANGER_MARK,
                WARNING_MARK,
                SUCCESS_MARK,
                ACCENT_MARK,
            ],
            (Ground::Terminal, Fill::None) => &[
                Main,
                Muted,
                Secondary,
                DANGER,
                WARNING,
                SUCCESS,
                ACCENT,
                Mark,
                Icon,
                DANGER_MARK,
                WARNING_MARK,
                SUCCESS_MARK,
                ACCENT_MARK,
            ],
            (Ground::Window, Fill::Field) => &[Main, Muted, Placeholder, Mark, Icon],
            (Ground::Window, Fill::Hover) => &[Main, Muted, Secondary, Placeholder, RowName, Mark],
            (Ground::Popup, Fill::Hover) => &[
                Main,
                Muted,
                Secondary,
                Placeholder,
                DANGER,
                ACCENT,
                Mark,
                Icon,
            ],
            (Ground::Terminal, Fill::Hover) => &[
                Main,
                Muted,
                Secondary,
                Placeholder,
                DANGER,
                ACCENT,
                Mark,
                Icon,
                ACCENT_MARK,
            ],
            (Ground::Window, Fill::Filled) => &[
                Main,
                Muted,
                Secondary,
                RowName,
                Mark,
                DANGER_MARK,
                WARNING_MARK,
                SUCCESS_MARK,
                ACCENT_MARK,
            ],
            (Ground::Terminal, Fill::Filled) => &[Main, Muted],
            (_, Fill::Danger) => &[Text::OnDanger],
            (_, Fill::Accent) => &[Text::OnAccent],
            (Ground::Window, Fill::Active) => &[Main, Muted, Secondary, Placeholder, Mark],
            (Ground::Terminal, Fill::Active) => &[
                Main,
                Muted,
                Secondary,
                Placeholder,
                DANGER,
                ACCENT,
                Mark,
                Icon,
                ACCENT_MARK,
            ],
            (Ground::Popup, Fill::Active) => &[
                Main,
                Muted,
                Secondary,
                MenuRow,
                DANGER,
                Mark,
                Icon,
                DANGER_MARK,
                WARNING_MARK,
                SUCCESS_MARK,
                ACCENT_MARK,
            ],
            (Ground::Window, Fill::Card) => &[
                Main, Muted, Secondary, DANGER, WARNING, SUCCESS, ACCENT, Mark,
            ],
            (Ground::Window, Fill::CardField) => &[Main, Muted, Placeholder, DANGER_MARK],
            (Ground::Terminal, Fill::ClipboardControl) => &[Icon],
            (Ground::Window, Fill::Badge | Fill::HoverBadge) => &[Main],
            (Ground::Window, Fill::Control) => &[Mark, Icon],
            // Muted cannot hold on a button laid on a card: its texts are main.
            (Ground::Window, Fill::Button | Fill::ButtonHover) => &[Main, DANGER],
            (Ground::Window, Fill::ButtonSelected | Fill::SegmentPicked) => &[Main],
            (Ground::Window, Fill::SyncHover) => &[Main, Muted, SyncWord, Mark, Icon],
            (Ground::Window, Fill::DropTarget) => &[Main],
            (Ground::Terminal, Fill::Upload) => {
                &[Main, Muted, Secondary, ACCENT, Mark, Icon, ACCENT_MARK]
            }
            (Ground::Popup, Fill::Filled)
            | (
                Ground::Popup | Ground::Terminal,
                Fill::Field
                | Fill::Card
                | Fill::CardField
                | Fill::Badge
                | Fill::HoverBadge
                | Fill::Control
                | Fill::Button
                | Fill::ButtonHover
                | Fill::ButtonSelected
                | Fill::SegmentPicked
                | Fill::DropTarget
                | Fill::SyncHover,
            ) => &[],
            (Ground::Window, Fill::SettingsNav) => &[Main, Muted],
            (Ground::Terminal | Ground::Popup, Fill::TransferConflict) => &[Main],
            (Ground::Terminal, Fill::ClipboardRow) => &[Main, Secondary, Mark, Icon],
            (Ground::Window, Fill::SettingsSearchHit) => &[Main],
            (Ground::Popup | Ground::Terminal, Fill::SettingsNav | Fill::SettingsSearchHit)
            | (Ground::Window, Fill::TransferConflict | Fill::ClipboardRow | Fill::Upload)
            | (Ground::Popup, Fill::Upload)
            | (Ground::Popup, Fill::ClipboardRow)
            | (Ground::Window | Ground::Popup, Fill::ClipboardControl) => &[],
        }
    }

    /// Every surface the chrome draws text on, washed ones included.
    pub fn all() -> impl Iterator<Item = Surface> {
        GROUNDS
            .into_iter()
            .flat_map(|g| FILLS.into_iter().map(move |f| Surface::on(g, f)))
            .flat_map(|s| {
                std::iter::once(s).chain(
                    WASHES
                        .into_iter()
                        .map(move |w| Surface { wash: Some(w), ..s }),
                )
            })
            .filter(|s| !s.texts().is_empty())
    }

    /// The surfaces that list `text`.
    fn listing(text: Text) -> impl Iterator<Item = Surface> {
        Surface::all().filter(move |s| s.texts().contains(&text))
    }
}

/// The colours searched over the list once per palette.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Shades {
    pub(super) secondary: Hsla,
    pub(super) placeholder: Hsla,
    pub(super) danger: Hsla,
    pub(super) warning: Hsla,
    pub(super) success: Hsla,
    pub(super) accent: Hsla,
}

impl Shades {
    /// Before the palette's first search.
    pub(super) const UNSET: Shades = Shades {
        secondary: Hsla::transparent_black(),
        placeholder: Hsla::transparent_black(),
        danger: Hsla::transparent_black(),
        warning: Hsla::transparent_black(),
        success: Hsla::transparent_black(),
        accent: Hsla::transparent_black(),
    };
}

impl Theme {
    /// `surface` as the opaque colour text is drawn on: its fill's layer laid on what is under
    /// it. A draw site paints [`Theme::layer`], never this.
    pub fn fill(&self, surface: Surface) -> Hsla {
        let ground = match surface.ground {
            Ground::Window => self.shell,
            Ground::Popup => self.popup,
            Ground::Terminal => self.terminal_background,
        };
        let under = surface
            .fill
            .beneath()
            .map_or(ground, |f| self.fill(Surface::on(surface.ground, f)));
        let filled = flatten(self.layer(surface.fill), under);
        match surface.wash {
            None => filled,
            Some(wash) => flatten(self.wash(wash), filled),
        }
    }

    /// The colour a draw site paints for `fill`: the translucent layer, laid on what is already
    /// there. For a stacked fill it is the top layer only, the one below having been painted
    /// first. A solid fill is its own layer and `Fill::None` paints nothing.
    pub fn layer(&self, fill: Fill) -> Hsla {
        match fill {
            Fill::None => gpui::transparent_black(),
            Fill::Field => self.ink(0.04),
            Fill::Hover | Fill::CardField | Fill::ClipboardControl => self.row_hover,
            Fill::Filled => self.ink(if self.light { 0.09 } else { 0.11 }),
            Fill::Danger => self.danger,
            Fill::Accent => self.accent,
            Fill::Active | Fill::ButtonHover | Fill::Badge | Fill::HoverBadge => self.row_active,
            Fill::Card => self.ink(0.045),
            Fill::Control => self.ink(0.11),
            Fill::Button => self.ink(0.06),
            Fill::ButtonSelected => self.ink(0.18),
            Fill::SegmentPicked => self.ink(0.16),
            Fill::DropTarget => self.accent.opacity(0.25),
            Fill::Upload => self.accent.opacity(0.08),
            Fill::SyncHover => self.ink(0.09),
            Fill::SettingsNav => self.ink(if self.light { 0.06 } else { 0.11 }),
            Fill::TransferConflict => self.warning.opacity(0.08),
            Fill::ClipboardRow => self.accent.opacity(0.08),
            Fill::SettingsSearchHit => self.accent.opacity(0.22),
        }
    }

    /// The translucent wash colour for `wash`, to paint over an already-painted surface.
    pub fn wash(&self, wash: Wash) -> Hsla {
        match wash {
            Wash::Status(s) => self.status(s).opacity(0.14),
            Wash::Log => self.danger.opacity(0.18),
            Wash::Broadcast => self.accent.opacity(0.22),
        }
    }

    /// The colour of `text` drawn on `surface`, as an opaque colour.
    pub fn text_on(&self, text: Text, surface: Surface) -> Hsla {
        debug_assert!(
            surface.texts().contains(&text),
            "{text:?} on {surface:?} is not listed: list it in `Surface::texts`, so the walk checks it"
        );
        let color = self.text_color(text);
        // An opaque colour is itself on any surface: kept as the palette has it.
        if color.a >= 1.0 {
            return color;
        }
        flatten(color, self.fill(surface))
    }

    fn text_color(&self, text: Text) -> Hsla {
        let named = if self.standard_density { 0.9 } else { 0.8 };
        match text {
            Text::Main => self.text,
            Text::Muted => self.muted,
            Text::Secondary => self.shades.secondary,
            Text::Placeholder => self.shades.placeholder,
            Text::Title | Text::RowName | Text::SyncWord => self.text.opacity(named),
            Text::MenuRow => self.text.opacity(0.9),
            Text::Plain(Status::Danger) => self.shades.danger,
            Text::Plain(Status::Warning) => self.shades.warning,
            Text::Plain(Status::Success) => self.shades.success,
            Text::Plain(Status::Accent) => self.shades.accent,
            Text::OnDanger => super::on_accent_for(self.danger),
            Text::OnAccent => self.on_accent,
            Text::Mark => self.faint,
            Text::Icon => self.muted,
            Text::StatusMark(s) => self.status(s),
        }
    }

    fn status(&self, s: Status) -> Hsla {
        match s {
            Status::Danger => self.danger,
            Status::Warning => self.warning,
            Status::Success => self.success,
            Status::Accent => self.accent,
        }
    }

    /// Searches the derived colours over this palette's surfaces. Both dim texts are muted at
    /// full strength under Increase contrast; secondary also on a standard-density display,
    /// where thin grayscale text needs the extra step.
    pub(super) fn shades(&self) -> Shades {
        let dim = |text: Text, full: bool| {
            if full {
                return self.muted;
            }
            (12..=20)
                .map(|step| flatten(self.muted.opacity(step as f32 * 0.05), self.shell))
                .find(|c| self.holds(*c, text))
                .unwrap_or(self.muted)
        };
        let shade = |s: Status| {
            let base = self.status(s);
            (0..=20)
                .map(|step| flatten(self.text.opacity(step as f32 * 0.05), base))
                .find(|c| self.holds(*c, Text::Plain(s)))
                .unwrap_or(self.text)
        };
        Shades {
            secondary: dim(Secondary, self.increase_contrast || self.standard_density),
            placeholder: dim(Placeholder, self.increase_contrast),
            danger: shade(Status::Danger),
            warning: shade(Status::Warning),
            success: shade(Status::Success),
            accent: shade(Status::Accent),
        }
    }

    /// Whether `color` keeps `text`'s floor on every surface listing `text`.
    fn holds(&self, color: Hsla, text: Text) -> bool {
        let c = rgb_u32(color);
        Surface::listing(text).all(|s| contrast_ratio(c, rgb_u32(self.fill(s))) >= text.floor(s))
    }
}
