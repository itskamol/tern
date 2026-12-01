//! The opaque surfaces the chrome draws on, the text colours and the marks each may carry.
//!
//! A draw site asks the theme for a text's colour on a named surface (`Theme::text_on`) and a
//! mark's on one (`Theme::mark_on`), and the theme's contrast test walks this same list
//! (`theme_listing.rs`), so a pairing a site can ask for is one the test checks. A site whose
//! fill comes under the pointer names both surfaces (`Theme::text_on_hover`). The derived
//! colours (secondary, placeholder, the status text shades) are searched over the surfaces
//! that list them. Grounds, fills and status colours are each declared once, with the list of
//! all of them the walk goes over, and the list's match is exhaustive: a new fill does not
//! build until what it carries is listed, and cannot be missed by the walk.
//!
//! The list is for opaque surfaces: the window colour as a standard-density display or Reduce
//! transparency draws it. What shows through the frost on Retina cannot be computed.

use gpui::Hsla;

use super::{Theme, contrast_ratio, flatten, rgb_u32};

#[path = "theme_listing.rs"]
mod listing;

/// Declares an enum of plain variants with `ALL`, every one of them in order: one declaration
/// for the lookup and the walk, so a new variant is walked as soon as it builds.
macro_rules! walked {
    ($(#[$meta:meta])* pub enum $name:ident { $($(#[$vmeta:meta])* $variant:ident,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $($(#[$vmeta])* $variant,)+
        }

        impl $name {
            /// Every variant, in the order declared.
            pub const ALL: &'static [$name] = &[$($name::$variant,)+];
        }
    };
}

walked! {
    /// What a surface is drawn over.
    pub enum Ground {
        /// The window colour (`Theme::shell`).
        Window,
        Popup,
        /// The theme's own terminal background: the empty Main area, the Start page and the
        /// Files tab. The Files panel and the status line are drawn on the Focused pane's
        /// Host's scheme, which is this colour while the Host has none and otherwise outside
        /// this list.
        Terminal,
    }
}

walked! {
    /// The fill a surface lays on its ground.
    pub enum Fill {
        None,
        /// A search field: ink at 0.04.
        Field,
        /// `Theme::row_hover`, also the fill of most text fields.
        Hover,
        /// The sidebar's filled row; on the terminal ground, a Start page command row under
        /// the pointer.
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
        /// A text field on a Settings card, or a card's row under the pointer: the hover fill
        /// over the card.
        CardField,
        /// A control under the pointer on a card's row under the pointer (the vault's Delete):
        /// ink at 0.10 over the row's fill.
        CardControl,
        /// The active fill over the active fill: a Tab's badge on the active Tab, the Send to…
        /// button on a picked Files row.
        Badge,
        /// The active fill over the hover fill: a Tab's badge on a Tab under the pointer, the
        /// Send to… button under the pointer on a Files row.
        HoverBadge,
        /// The active fill over the drop target: a Tab's badge on a Tab a drag would land on.
        DropBadge,
        /// The hover fill over the hover fill: the Send to… button on a Files row under the
        /// pointer, a Tab's close button under the pointer on a Tab under it too.
        DoubleHover,
        /// The hover fill over the active fill: the active Tab's close button under the pointer, a
        /// menu row's key chip under the pointer.
        HoverOnActive,
        /// A control under the pointer on the active fill, the Send to… button on a picked Files
        /// row: ink at 0.16 over it.
        ControlOnActive,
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
        /// The picked one of a Settings card's segmented buttons (the cursor shape): ink at
        /// 0.16 over the card.
        SegmentPicked,
        /// A Tab or a group's header that a dragged Tab, Host or row would land on: the accent
        /// at 0.25.
        DropTarget,
        /// The Files panel while files from Finder are dragged over it: the accent at 0.08.
        Upload,
        /// A picked Files row while files from Finder are dragged over the panel: the active
        /// fill over the upload tint.
        UploadPicked,
        /// The shell-folder line's box while files from Finder are dragged over the panel: the
        /// hover fill over the upload tint.
        UploadHover,
        /// The Files panel's clipboard row under the upload tint.
        UploadClipboard,
        /// A control under the pointer on the clipboard row under the upload tint: the hover
        /// fill over it.
        UploadClipboardControl,
        /// The Sync pill under the pointer.
        SyncHover,
        /// The Settings sidebar's picked page.
        SettingsNav,
        /// A transfer whose name is taken where it goes: the warning colour at 0.08.
        TransferConflict,
        /// A button of a name conflict under the pointer: the hover fill over the conflict.
        ConflictControl,
        /// A name conflict in the Files panel while files from Finder are dragged over it: the
        /// warning colour at 0.08 over the upload tint.
        UploadConflict,
        /// A button of a name conflict under the pointer under the upload tint: the hover fill
        /// over it.
        UploadConflictControl,
        /// The Files panel's clipboard row: the accent at 0.08.
        ClipboardRow,
        /// The words a Settings search matched: the accent at 0.22 over the card.
        SettingsSearchHit,
        /// The words a Settings search matched in a card's row under the pointer: the accent at
        /// 0.22 over the card's field fill.
        CardFieldSearchHit,
    }
}

impl Fill {
    /// The fill a control's hover lays on this one: the hover fill on the bare ground, or the
    /// stack the list names. `None`: no control with a hover sits on it.
    pub fn hovered(self) -> Option<Fill> {
        match self {
            Fill::None => Some(Fill::Hover),
            Fill::TransferConflict => Some(Fill::ConflictControl),
            Fill::ClipboardRow => Some(Fill::ClipboardControl),
            Fill::UploadClipboard => Some(Fill::UploadClipboardControl),
            Fill::UploadConflict => Some(Fill::UploadConflictControl),
            Fill::Field
            | Fill::Hover
            | Fill::Filled
            | Fill::Danger
            | Fill::Accent
            | Fill::Active
            | Fill::Card
            | Fill::CardField
            | Fill::CardControl
            | Fill::Badge
            | Fill::HoverBadge
            | Fill::DropBadge
            | Fill::DoubleHover
            | Fill::HoverOnActive
            | Fill::ControlOnActive
            | Fill::Control
            | Fill::ClipboardControl
            | Fill::Button
            | Fill::ButtonHover
            | Fill::ButtonSelected
            | Fill::SegmentPicked
            | Fill::DropTarget
            | Fill::Upload
            | Fill::UploadPicked
            | Fill::UploadHover
            | Fill::UploadClipboardControl
            | Fill::SyncHover
            | Fill::SettingsNav
            | Fill::ConflictControl
            | Fill::UploadConflictControl
            | Fill::SettingsSearchHit
            | Fill::CardFieldSearchHit => None,
        }
    }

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
            Fill::DropBadge => Some(Fill::DropTarget),
            Fill::UploadPicked | Fill::UploadHover | Fill::UploadClipboard => Some(Fill::Upload),
            Fill::UploadClipboardControl => Some(Fill::UploadClipboard),
            Fill::DoubleHover => Some(Fill::Hover),
            Fill::HoverOnActive => Some(Fill::Active),
            Fill::ControlOnActive => Some(Fill::Active),
            Fill::ConflictControl => Some(Fill::TransferConflict),
            Fill::UploadConflict => Some(Fill::Upload),
            Fill::UploadConflictControl => Some(Fill::UploadConflict),
            Fill::CardFieldSearchHit | Fill::CardControl => Some(Fill::CardField),
            Fill::None
            | Fill::Field
            | Fill::Hover
            | Fill::Filled
            | Fill::Danger
            | Fill::Accent
            | Fill::Active
            | Fill::Card
            | Fill::Control
            | Fill::DropTarget
            | Fill::Upload
            | Fill::SyncHover
            | Fill::SettingsNav
            | Fill::TransferConflict
            | Fill::ClipboardRow => None,
        }
    }
}

walked! {
    /// A status colour.
    pub enum Status {
        Danger,
        Warning,
        Success,
        Accent,
    }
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
    /// The text selected in a field: accent at 0.35.
    Selection,
}

impl Wash {
    /// Every wash: one for each status colour, the Tab's two, and a field's selection.
    fn all() -> impl Iterator<Item = Wash> {
        Status::ALL.iter().map(|&s| Wash::Status(s)).chain([
            Wash::Log,
            Wash::Broadcast,
            Wash::Selection,
        ])
    }
}

/// A text colour a draw site may ask for. Marks are not text: they are [`Mark`]s.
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
}

impl Text {
    /// The ratio this text holds on every surface it is listed for.
    pub fn floor(self, on: Surface) -> f32 {
        match self {
            Text::Main if on == Surface::WINDOW => 7.0,
            _ => 4.5,
        }
    }
}

/// Not text: a dot, an icon, a Tab's close mark. Each at full strength, held to 3:1 on every
/// surface it is listed for, and asked of the theme apart from text (`Theme::mark_on`), so no
/// word can be drawn in a mark's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// The idle dot, a close mark, a chevron: faint at full strength.
    Faint,
    /// An icon: muted at full strength.
    Icon,
    /// A status colour on a mark (a dot, a status icon, a picked box's edge): its mark shade,
    /// not its text shade.
    Status(Status),
}

/// The ratio every mark holds on every surface it is listed for.
pub const MARK_FLOOR: f32 = 3.0;

/// A named surface: a fill on a ground, maybe under a status wash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Surface {
    pub ground: Ground,
    pub fill: Fill,
    pub wash: Option<Wash>,
}

impl Surface {
    pub const WINDOW: Surface = Surface::on(Ground::Window, Fill::None);
    pub const POPUP: Surface = Surface::on(Ground::Popup, Fill::None);
    pub const TERMINAL: Surface = Surface::on(Ground::Terminal, Fill::None);
    /// The sidebar's and Settings' search field.
    pub const SEARCH_FIELD: Surface = Surface::on(Ground::Window, Fill::Field);
    /// A text field on a popup or a sheet: the hover fill.
    pub const POPUP_FIELD: Surface = Surface::on(Ground::Popup, Fill::Hover);
    /// A text field on a Settings card.
    pub const CARD_FIELD: Surface = Surface::on(Ground::Window, Fill::CardField);
    /// A text field in the Files tab: the hover fill on the terminal background.
    pub const TERMINAL_FIELD: Surface = Surface::on(Ground::Terminal, Fill::Hover);
    /// The active Tab's title being typed.
    pub const TAB_FIELD: Surface = Surface::on(Ground::Window, Fill::Active);

    pub const fn on(ground: Ground, fill: Fill) -> Surface {
        Surface {
            ground,
            fill,
            wash: None,
        }
    }

    /// The texts that may be drawn here. Empty: the chrome draws no text on this surface.
    pub fn texts(self) -> &'static [Text] {
        listing::listed(self).texts
    }

    /// The marks that may be drawn here.
    pub fn marks(self) -> &'static [Mark] {
        listing::listed(self).marks
    }

    /// Every surface the chrome draws a text or a mark on, washed ones included.
    pub fn all() -> impl Iterator<Item = Surface> {
        Ground::ALL
            .iter()
            .flat_map(|&g| Fill::ALL.iter().map(move |&f| Surface::on(g, f)))
            .flat_map(|s| {
                std::iter::once(s).chain(Wash::all().map(move |w| Surface { wash: Some(w), ..s }))
            })
            .filter(|s| !s.texts().is_empty() || !s.marks().is_empty())
    }

    /// The surfaces that list `text`.
    fn listing(text: Text) -> impl Iterator<Item = Surface> {
        Surface::all().filter(move |s| s.texts().contains(&text))
    }
}

/// The colours searched over the list once per palette: the dim texts, and each status
/// colour's text shade and mark shade, mixed toward main in 5 % steps by the fewest that hold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Shades {
    pub(super) secondary: Hsla,
    pub(super) placeholder: Hsla,
    pub(super) danger: Hsla,
    pub(super) warning: Hsla,
    pub(super) success: Hsla,
    pub(super) accent: Hsla,
    /// Each status colour as a mark, in `Status::ALL`'s order.
    pub(super) marks: [Hsla; 4],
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
        marks: [Hsla::transparent_black(); 4],
    };
}

impl Theme {
    /// `surface` as the opaque colour text is drawn on: its fill's layer laid on what is under
    /// it. A draw site paints [`Theme::layer`]; the one that paints this is a Tab's drag ghost
    /// (`tabs.rs`), which floats over anything and must be opaque.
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
            Fill::Hover
            | Fill::CardField
            | Fill::ClipboardControl
            | Fill::DoubleHover
            | Fill::HoverOnActive
            | Fill::ConflictControl
            | Fill::UploadConflictControl
            | Fill::UploadHover
            | Fill::UploadClipboardControl => self.row_hover,
            Fill::Filled => self.ink(if self.light { 0.09 } else { 0.11 }),
            Fill::Danger => self.danger,
            Fill::Accent => self.accent,
            Fill::Active
            | Fill::ButtonHover
            | Fill::Badge
            | Fill::HoverBadge
            | Fill::DropBadge
            | Fill::UploadPicked => self.row_active,
            Fill::Card => self.ink(0.045),
            Fill::ControlOnActive => self.ink(0.16),
            Fill::Control => self.ink(0.11),
            Fill::CardControl => self.ink(0.10),
            Fill::Button => self.ink(0.06),
            Fill::ButtonSelected => self.ink(0.18),
            Fill::SegmentPicked => self.ink(0.16),
            Fill::DropTarget => self.accent.opacity(0.25),
            Fill::Upload => self.accent.opacity(0.08),
            Fill::SyncHover => self.ink(0.09),
            Fill::SettingsNav => self.ink(if self.light { 0.06 } else { 0.11 }),
            Fill::TransferConflict | Fill::UploadConflict => self.warning.opacity(0.08),
            Fill::ClipboardRow | Fill::UploadClipboard => self.accent.opacity(0.08),
            Fill::SettingsSearchHit | Fill::CardFieldSearchHit => self.accent.opacity(0.22),
        }
    }

    /// The translucent wash colour for `wash`, to paint over an already-painted surface.
    pub fn wash(&self, wash: Wash) -> Hsla {
        match wash {
            Wash::Status(s) => self.status(s).opacity(0.14),
            Wash::Log => self.danger.opacity(0.18),
            Wash::Broadcast => self.accent.opacity(0.22),
            Wash::Selection => self.accent.opacity(0.35),
        }
    }

    /// The colour of `text` drawn on `surface`, as it is drawn: a named strength is main at its
    /// strength, which the drawing lays on whatever is under it, and so does the walk.
    pub fn text_on(&self, text: Text, surface: Surface) -> Hsla {
        self.text_on_each(text, &[surface])
    }

    /// The colour of `text` where a fill comes under the pointer: drawn on `rest`, and on
    /// `pointed` while the pointer is over it. Both pairings are listed, so the walk checks
    /// the text on each.
    pub fn text_on_hover(&self, text: Text, rest: Surface, pointed: Surface) -> Hsla {
        self.text_on_each(text, &[rest, pointed])
    }

    /// `mark` where a fill comes under the pointer, as [`Theme::text_on_hover`] is for a text.
    pub fn mark_on_hover(&self, mark: Mark, rest: Surface, pointed: Surface) -> Hsla {
        self.mark_on_each(mark, &[rest, pointed])
    }

    /// The colour of `text` drawn in turn on each of `surfaces` (at rest, under the pointer,
    /// under a drag): every pairing is listed, so the walk checks the text on each.
    pub fn text_on_each(&self, text: Text, surfaces: &[Surface]) -> Hsla {
        for &s in surfaces {
            debug_assert!(
                s.texts().contains(&text),
                "{text:?} on {s:?} is not listed: list it in `Surface::texts`, so the walk checks it"
            );
        }
        self.text_color(text)
    }

    /// `mark` drawn in turn on each of `surfaces`, as [`Theme::text_on_each`] is for a text.
    pub fn mark_on_each(&self, mark: Mark, surfaces: &[Surface]) -> Hsla {
        for &s in surfaces {
            debug_assert!(
                s.marks().contains(&mark),
                "{mark:?} on {s:?} is not listed: list it in `Surface::marks`, so the walk checks it"
            );
        }
        self.mark_color(mark)
    }

    /// The colour of `mark` drawn on `surface`: opaque, at full strength.
    pub fn mark_on(&self, mark: Mark, surface: Surface) -> Hsla {
        self.mark_on_each(mark, &[surface])
    }

    fn mark_color(&self, mark: Mark) -> Hsla {
        match mark {
            Mark::Faint => self.faint,
            Mark::Icon => self.muted,
            Mark::Status(s) => self.shades.marks[s as usize],
        }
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
        let toward_main = |s: Status, holds: &dyn Fn(Hsla) -> bool| {
            let base = self.status(s);
            (0..=20)
                .map(|step| flatten(self.text.opacity(step as f32 * 0.05), base))
                .find(|c| holds(*c))
                .unwrap_or(self.text)
        };
        let shade = |s: Status| toward_main(s, &|c| self.holds(c, Text::Plain(s)));
        let mark = |s: Status| toward_main(s, &|c| self.mark_holds(c, Mark::Status(s)));
        Shades {
            secondary: dim(
                Text::Secondary,
                self.increase_contrast || self.standard_density,
            ),
            placeholder: dim(Text::Placeholder, self.increase_contrast),
            danger: shade(Status::Danger),
            warning: shade(Status::Warning),
            success: shade(Status::Success),
            accent: shade(Status::Accent),
            marks: [
                Status::Danger,
                Status::Warning,
                Status::Success,
                Status::Accent,
            ]
            .map(mark),
        }
    }

    /// Whether `color` keeps `text`'s floor on every surface listing `text`.
    fn holds(&self, color: Hsla, text: Text) -> bool {
        let c = rgb_u32(color);
        Surface::listing(text).all(|s| contrast_ratio(c, rgb_u32(self.fill(s))) >= text.floor(s))
    }

    /// Whether `color` keeps a mark's 3:1 on every surface listing `mark`.
    fn mark_holds(&self, color: Hsla, mark: Mark) -> bool {
        let c = rgb_u32(color);
        Surface::all()
            .filter(|s| s.marks().contains(&mark))
            .all(|s| contrast_ratio(c, rgb_u32(self.fill(s))) >= MARK_FLOOR)
    }
}
