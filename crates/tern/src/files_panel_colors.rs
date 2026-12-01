//! The colours of the Files panel, each asked of the theme on every surface it is drawn on: a
//! row's (the terminal background at rest, the hover fill under the pointer, the active fill
//! when picked, and the upload tint while files from Finder are dragged over the panel), and the
//! surfaces of a breadcrumb, an accent action, the shell-folder line, the clipboard row and a
//! control on it, and a name being typed.

use gpui::Hsla;

use crate::text_input::InputColors;
use crate::theme::Theme;
use crate::theme::surface::{Fill, Ground, Mark, Status, Surface, Text};

/// The panel's group: a drag of files from Finder over it lays the upload tint under every row.
pub(super) const PANEL: &str = "files-panel";

const fn on(fill: Fill) -> Surface {
    Surface::on(Ground::Terminal, fill)
}

/// A breadcrumb in the path bar: on the terminal background, and on the hover fill under the
/// pointer.
pub(super) const CRUMB: [Surface; 2] = [Surface::TERMINAL, on(Fill::Hover)];

/// A breadcrumb's name: main for the folder shown, muted for the ones above it.
pub(super) fn crumb(t: &Theme, last: bool) -> Hsla {
    t.text_on_each(if last { Text::Main } else { Text::Muted }, &CRUMB)
}

/// A text button in the accent's text shade ("Back to shell folder", "Copy line"): on the
/// terminal background, on the hover fill under the pointer, and under the upload tint.
pub(super) const ACCENT_ACTION: [Surface; 3] =
    [Surface::TERMINAL, on(Fill::Hover), on(Fill::Upload)];

/// The accent action's word, on each surface it lies on.
pub(super) fn accent_action(t: &Theme) -> Hsla {
    t.text_on_each(Text::Plain(Status::Accent), &ACCENT_ACTION)
}

/// The shell-folder line's box: the hover fill, and the hover fill over the upload tint.
pub(super) const SNIPPET: [Surface; 2] = [on(Fill::Hover), on(Fill::UploadHover)];
/// The clipboard row, at rest and under the upload tint.
pub(crate) const CLIP: [Surface; 2] = [on(Fill::ClipboardRow), on(Fill::UploadClipboard)];
/// A control on the clipboard row under the pointer, at rest and under the upload tint.
pub(crate) const CLIP_CONTROL: [Surface; 2] =
    [on(Fill::ClipboardControl), on(Fill::UploadClipboardControl)];

/// A name being typed (a picked row renamed, or the new-folder row): on the active fill, and on
/// the active fill over the upload tint while files from Finder are dragged over the panel.
pub(crate) fn edit_field(t: &Theme) -> InputColors {
    t.input_colors_tinted(on(Fill::Active), on(Fill::UploadPicked))
}

/// What a row is drawn on, picked or not.
#[derive(Debug, Clone, Copy)]
pub(super) struct Row {
    pub(super) picked: bool,
}

impl Row {
    /// At rest, under the pointer, and under an upload.
    fn surfaces(self) -> [Surface; 3] {
        if self.picked {
            [on(Fill::Active), on(Fill::Active), on(Fill::UploadPicked)]
        } else {
            [Surface::TERMINAL, on(Fill::Hover), on(Fill::Upload)]
        }
    }

    /// `text` on every surface the row is drawn on.
    fn text(self, t: &Theme, text: Text) -> Hsla {
        t.text_on_each(text, &self.surfaces())
    }

    /// `mark` on every surface the row is drawn on.
    fn mark(self, t: &Theme, mark: Mark) -> Hsla {
        t.mark_on_each(mark, &self.surfaces())
    }

    /// A folder's icon in the accent, a file's in the icon colour.
    pub(super) fn icon(self, t: &Theme, is_dir: bool) -> Hsla {
        self.mark(
            t,
            if is_dir {
                Mark::Status(Status::Accent)
            } else {
                Mark::Icon
            },
        )
    }

    /// The name of a row a delete would remove.
    pub(super) fn doomed(self, t: &Theme) -> Hsla {
        self.text(t, Text::Plain(Status::Danger))
    }

    /// A size or a date: muted.
    pub(super) fn detail(self, t: &Theme) -> Hsla {
        let [rest, pointed, _] = self.surfaces();
        t.text_on_hover(Text::Muted, rest, pointed)
    }

    /// A size or a date under an upload: muted, and main on a picked row, where the upload
    /// tint under the active fill leaves muted short of 4.5:1 in light.
    pub(super) fn detail_on_upload(self, t: &Theme) -> Hsla {
        let [_, _, upload] = self.surfaces();
        t.text_on(if self.picked { Text::Main } else { Text::Muted }, upload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::{every_look, rgb_u32};
    use crate::theme::{contrast_ratio, flatten};

    fn ratio(t: &Theme, color: Hsla, on: Surface) -> f32 {
        let under = t.fill(on);
        contrast_ratio(rgb_u32(flatten(color, under)), rgb_u32(under))
    }

    #[test]
    fn a_breadcrumb_holds_at_rest_and_under_the_pointer() {
        for t in every_look() {
            for last in [true, false] {
                for under in CRUMB {
                    let r = ratio(&t, crumb(&t, last), under);
                    assert!(r >= 4.5, "{:?} last {last} {under:?}: {r:.2}", t.look());
                }
            }
        }
    }

    #[test]
    fn an_accent_action_holds_at_rest_under_the_pointer_and_under_an_upload() {
        for t in every_look() {
            for under in ACCENT_ACTION {
                let r = ratio(&t, accent_action(&t), under);
                assert!(r >= 4.5, "{:?} {under:?}: {r:.2}", t.look());
            }
        }
    }

    #[test]
    fn the_shell_folder_line_and_the_clipboard_row_hold_at_rest_and_under_an_upload() {
        for t in every_look() {
            let main = t.text_on_each(Text::Main, &SNIPPET);
            let route = t.text_on_each(Text::Secondary, &CLIP);
            let (icon, forget) = (
                t.mark_on_each(Mark::Icon, &CLIP),
                t.mark_on_each(Mark::Icon, &CLIP_CONTROL),
            );
            for (color, floor, surfaces) in [
                (main, 4.5, SNIPPET),
                (t.text_on_each(Text::Main, &CLIP), 4.5, CLIP),
                (route, 4.5, CLIP),
                (icon, 3.0, CLIP),
                (forget, 3.0, CLIP_CONTROL),
            ] {
                for under in surfaces {
                    let r = ratio(&t, color, under);
                    assert!(r >= floor, "{:?} {under:?}: {r:.2}", t.look());
                }
            }
        }
    }

    #[test]
    fn a_name_fields_text_and_placeholder_hold_at_rest_and_under_an_upload() {
        for t in every_look() {
            let c = edit_field(&t);
            for (dragging, under) in [(false, on(Fill::Active)), (true, on(Fill::UploadPicked))] {
                let r = ratio(&t, c.placeholder_shown(dragging), under);
                assert!(r >= 4.5, "{:?} placeholder on {under:?}: {r:.2}", t.look());
                let r = ratio(&t, c.text, under);
                assert!(r >= 4.5, "{:?} text on {under:?}: {r:.2}", t.look());
            }
        }
    }

    #[test]
    fn a_rows_size_and_date_hold_under_an_upload_picked_or_not() {
        for t in every_look() {
            for picked in [true, false] {
                let row = Row { picked };
                let [_, _, upload] = row.surfaces();
                let r = ratio(&t, row.detail_on_upload(&t), upload);
                assert!(r >= 4.5, "{:?} picked {picked}: {r:.2}", t.look());
            }
        }
    }

    #[test]
    fn a_rows_icons_and_doomed_name_hold_on_every_surface_picked_or_not() {
        for t in every_look() {
            for picked in [true, false] {
                let row = Row { picked };
                for on in row.surfaces() {
                    for is_dir in [true, false] {
                        let r = ratio(&t, row.icon(&t, is_dir), on);
                        assert!(r >= 3.0, "{:?} {on:?} dir {is_dir}: {r:.2}", t.look());
                    }
                    let r = ratio(&t, row.doomed(&t), on);
                    assert!(r >= 4.5, "{:?} {on:?}: {r:.2}", t.look());
                    let r = ratio(&t, row.detail(&t), on);
                    assert!(
                        r >= 4.5 || on.fill == Fill::UploadPicked,
                        "{:?} {on:?}: {r:.2}",
                        t.look()
                    );
                }
            }
        }
    }
}
