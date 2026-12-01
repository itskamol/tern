//! The list itself: for each opaque surface, the texts and the marks the chrome draws on it.
//! The match is exhaustive, so a new ground or fill does not build until what it carries is
//! listed here, and `Surface::all` walks every variant there is.

use super::{Fill, Ground, Mark, Status, Surface, Text, Wash};

use Mark::{Faint, Icon};
use Text::{Main, MenuRow, Muted, Placeholder, RowName, Secondary, SyncWord, Title};

const DANGER: Text = Text::Plain(Status::Danger);
const WARNING: Text = Text::Plain(Status::Warning);
const SUCCESS: Text = Text::Plain(Status::Success);
const ACCENT: Text = Text::Plain(Status::Accent);
/// The status colours on a mark: a connection's dot, a folder's icon, a picked tick box's edge.
const DANGER_MARK: Mark = Mark::Status(Status::Danger);
const WARNING_MARK: Mark = Mark::Status(Status::Warning);
const SUCCESS_MARK: Mark = Mark::Status(Status::Success);
const ACCENT_MARK: Mark = Mark::Status(Status::Accent);

/// What a status dot can be drawn as: the faint mark or a status colour.
const DOTS: &[Mark] = &[Faint, DANGER_MARK, WARNING_MARK, SUCCESS_MARK, ACCENT_MARK];

/// What one surface carries.
#[derive(Debug, Clone, Copy)]
pub(super) struct Listed {
    pub(super) texts: &'static [Text],
    pub(super) marks: &'static [Mark],
}

const fn both(texts: &'static [Text], marks: &'static [Mark]) -> Listed {
    Listed { texts, marks }
}

const fn texts(texts: &'static [Text]) -> Listed {
    Listed { texts, marks: &[] }
}

const fn marks(marks: &'static [Mark]) -> Listed {
    Listed { texts: &[], marks }
}

const NOTHING: Listed = Listed {
    texts: &[],
    marks: &[],
};

/// Every mark a dot or a status icon can take, beside the faint one and the icon colour.
const ALL_MARKS: &[Mark] = &[
    Faint,
    Icon,
    DANGER_MARK,
    WARNING_MARK,
    SUCCESS_MARK,
    ACCENT_MARK,
];

/// A Tab at rest, under the pointer, active, and under a drag that would land on it: where its
/// LOG and BCAST badges are drawn.
const TAB: &[(Ground, Fill)] = &[
    (Ground::Window, Fill::None),
    (Ground::Window, Fill::Hover),
    (Ground::Window, Fill::Active),
    (Ground::Window, Fill::DropTarget),
];

/// Every surface a text field is built on (`Theme::input_colors_on`): where a selection is drawn.
const FIELD: &[(Ground, Fill)] = &[
    (Ground::Window, Fill::None),
    (Ground::Popup, Fill::None),
    (Ground::Window, Fill::Field),
    (Ground::Popup, Fill::Hover),
    (Ground::Window, Fill::CardField),
    (Ground::Terminal, Fill::Hover),
    (Ground::Window, Fill::Active),
    (Ground::Terminal, Fill::Active),
    (Ground::Terminal, Fill::UploadPicked),
];

/// What `surface` carries. A washed surface carries main only, and only over a fill that
/// carries text: a solid fill takes no wash. A status wash may lie on any such fill; a Tab's
/// washes lie on a Tab, a selection in a text field.
pub(super) fn listed(surface: Surface) -> Listed {
    if let Some(wash) = surface.wash {
        let at = (surface.ground, surface.fill);
        let reaches = match wash {
            Wash::Status(_) => true,
            Wash::Log | Wash::Broadcast => TAB.contains(&at),
            Wash::Selection => FIELD.contains(&at),
        };
        let base = listed(Surface::on(surface.ground, surface.fill));
        return if !reaches
            || matches!(surface.fill, Fill::Danger | Fill::Accent)
            || base.texts.is_empty()
        {
            NOTHING
        } else {
            texts(&[Main])
        };
    }
    match (surface.ground, surface.fill) {
        (Ground::Window, Fill::None) => both(
            &[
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
            ],
            ALL_MARKS,
        ),
        (Ground::Popup, Fill::None) => both(
            &[
                Main,
                Muted,
                Secondary,
                Placeholder,
                MenuRow,
                DANGER,
                WARNING,
                SUCCESS,
                ACCENT,
            ],
            ALL_MARKS,
        ),
        (Ground::Terminal, Fill::None) => both(
            &[Main, Muted, Secondary, DANGER, WARNING, SUCCESS, ACCENT],
            ALL_MARKS,
        ),
        (Ground::Window, Fill::Field) => both(&[Main, Muted, Placeholder], &[Faint, Icon]),
        (Ground::Window, Fill::Hover) => {
            both(&[Main, Muted, Secondary, Placeholder, RowName], ALL_MARKS)
        }
        (Ground::Popup, Fill::Hover) => both(
            &[Main, Muted, Secondary, Placeholder, DANGER, ACCENT],
            &[Faint, Icon],
        ),
        (Ground::Terminal, Fill::Hover) => both(
            &[Main, Muted, Secondary, Placeholder, DANGER, ACCENT],
            &[Faint, Icon, ACCENT_MARK],
        ),
        (Ground::Window, Fill::Filled) => both(&[Main, Muted, Secondary, RowName], DOTS),
        (Ground::Terminal, Fill::Filled) => texts(&[Main, Muted]),
        (_, Fill::Danger) => texts(&[Text::OnDanger]),
        (_, Fill::Accent) => texts(&[Text::OnAccent]),
        (Ground::Window, Fill::Active) => both(&[Main, Muted, Secondary, Placeholder], DOTS),
        (Ground::Terminal, Fill::Active) => both(
            &[Main, Muted, Secondary, Placeholder, DANGER, ACCENT],
            &[Faint, Icon, ACCENT_MARK],
        ),
        (Ground::Popup, Fill::Active) => {
            both(&[Main, Muted, Secondary, MenuRow, DANGER], ALL_MARKS)
        }
        (Ground::Window, Fill::Card) => both(
            &[Main, Muted, Secondary, DANGER, WARNING, SUCCESS, ACCENT],
            &[Faint],
        ),
        (Ground::Window, Fill::CardField) => both(&[Main, Muted, Placeholder], &[DANGER_MARK]),
        // The vault's Delete under its own pointer: its trash mark.
        (Ground::Window, Fill::CardControl) => marks(&[DANGER_MARK]),
        (Ground::Terminal, Fill::ClipboardControl) => marks(&[Icon]),
        // A Tab's badge; its close mark under the pointer is main.
        (
            Ground::Window,
            Fill::Badge
            | Fill::HoverBadge
            | Fill::DropBadge
            | Fill::DoubleHover
            | Fill::HoverOnActive,
        ) => texts(&[Main]),
        // The Send to… button on a Files row: its icon.
        (
            Ground::Terminal,
            Fill::Badge | Fill::HoverBadge | Fill::DoubleHover | Fill::ControlOnActive,
        ) => marks(&[Icon]),
        // A menu row's key chip under the pointer: the chip's hover fill on the row's.
        (Ground::Popup, Fill::HoverOnActive) => texts(&[Muted]),
        (Ground::Window, Fill::Control) => marks(&[Faint, Icon]),
        // Muted cannot hold on a button laid on a card: its texts are main.
        (Ground::Window, Fill::Button | Fill::ButtonHover) => texts(&[Main, DANGER]),
        (Ground::Window, Fill::ButtonSelected | Fill::SegmentPicked) => texts(&[Main]),
        (Ground::Window, Fill::SyncHover) => both(&[Main, Muted, SyncWord], ALL_MARKS),
        // The faint mark cannot hold on the accent: a dot there takes the icon colour.
        (Ground::Window, Fill::DropTarget) => both(
            &[Main],
            &[Icon, DANGER_MARK, WARNING_MARK, SUCCESS_MARK, ACCENT_MARK],
        ),
        (Ground::Terminal, Fill::Upload) => both(
            &[Main, Muted, Secondary, DANGER, ACCENT],
            &[Faint, Icon, ACCENT_MARK],
        ),
        (Ground::Terminal, Fill::UploadPicked) => {
            // Muted cannot hold on the two tints in light: a picked row's size and date are main.
            both(&[Main, DANGER], &[Icon, ACCENT_MARK])
        }
        (Ground::Window, Fill::SettingsNav) => both(&[Main, Muted], &[Icon]),
        // A name conflict: its words, and "for the rest"'s picked box.
        (Ground::Terminal | Ground::Popup, Fill::TransferConflict) => both(&[Main], &[ACCENT_MARK]),
        (Ground::Terminal | Ground::Popup, Fill::ConflictControl) => texts(&[Main]),
        // A name conflict in the Files panel under the upload tint, and a button on it under the
        // pointer.
        (Ground::Terminal, Fill::UploadConflict) => both(&[Main], &[ACCENT_MARK]),
        (Ground::Terminal, Fill::UploadConflictControl) => texts(&[Main]),
        (Ground::Terminal, Fill::ClipboardRow) => both(&[Main, Secondary], &[Faint, Icon]),
        // The shell-folder line's box under an upload.
        (Ground::Terminal, Fill::UploadHover) => texts(&[Main]),
        (Ground::Terminal, Fill::UploadClipboard) => both(&[Main, Secondary], &[Icon]),
        (Ground::Terminal, Fill::UploadClipboardControl) => marks(&[Icon]),
        (Ground::Window, Fill::SettingsSearchHit | Fill::CardFieldSearchHit) => texts(&[Main]),
        (Ground::Popup, Fill::Filled)
        | (
            Ground::Popup | Ground::Terminal,
            Fill::Field
            | Fill::Card
            | Fill::CardField
            | Fill::Control
            | Fill::Button
            | Fill::ButtonHover
            | Fill::ButtonSelected
            | Fill::SegmentPicked
            | Fill::DropTarget
            | Fill::SyncHover,
        )
        | (Ground::Popup, Fill::Badge | Fill::HoverBadge | Fill::DoubleHover)
        | (Ground::Popup | Ground::Terminal, Fill::DropBadge)
        | (Ground::Terminal, Fill::HoverOnActive)
        | (Ground::Window | Ground::Popup, Fill::ControlOnActive)
        | (Ground::Popup | Ground::Terminal, Fill::CardControl)
        | (
            Ground::Popup | Ground::Terminal,
            Fill::SettingsNav | Fill::SettingsSearchHit | Fill::CardFieldSearchHit,
        )
        | (Ground::Window, Fill::TransferConflict | Fill::ConflictControl | Fill::ClipboardRow)
        | (
            Ground::Window | Ground::Popup,
            Fill::Upload | Fill::UploadHover | Fill::UploadClipboard | Fill::UploadClipboardControl,
        )
        | (Ground::Window | Ground::Popup, Fill::UploadPicked)
        | (Ground::Window | Ground::Popup, Fill::UploadConflict | Fill::UploadConflictControl)
        | (Ground::Popup, Fill::ClipboardRow)
        | (Ground::Window | Ground::Popup, Fill::ClipboardControl) => NOTHING,
    }
}
