//! Pieces of the Files tab's window that stand apart from the panels: the buttons, what follows
//! the pointer in a drag, the transfer list and the dialogs.

use crate::theme::surface::{Fill, Ground, Mark, Status, Surface, Text};

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::files_tab::{Dialog, Dragged, FilesView, Target};
use crate::icons::icon;
use crate::theme::Theme;

/// What follows the pointer while items are dragged between panels.
impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let label = match self.entries.as_slice() {
            [one] => one.name.clone(),
            many => format!("{} items", many.len()),
        };
        drag_ghost(label)
    }
}

/// The dark pill that follows the pointer in a drag of files, here and from the Files panel.
pub(crate) fn drag_ghost(text: String) -> gpui::Div {
    div()
        .px(px(10.))
        .py(px(4.))
        .rounded(px(8.))
        .bg(gpui::hsla(0., 0., 0.15, 0.92))
        .text_color(gpui::white())
        .text_size(px(12.))
        .child(SharedString::from(text))
}

/// A small text button on `on`, the surface it sits on; unavailable ones are dimmed and ignore
/// clicks. A plain one lays the hover fill over `on` under the pointer, a stack the list names.
pub(crate) fn action(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    t: &Theme,
    on: Surface,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(7.))
        .text_size(px(12.))
        .cursor_pointer()
        .when(primary, |el| {
            el.bg(t.layer(Fill::Accent))
                .text_color(t.text_on(Text::OnAccent, Surface::on(on.ground, Fill::Accent)))
        })
        .when(!primary, |el| {
            debug_assert!(
                on.fill.hovered().is_some(),
                "no hover is listed over {on:?}"
            );
            let pointed = Surface::on(on.ground, on.fill.hovered().unwrap_or(on.fill));
            el.text_color(t.text_on_hover(Text::Main, on, pointed))
                .hover(move |s| s.bg(t.layer(pointed.fill)))
        })
        .child(label.into())
}

/// A tick box `size` square on each of `surfaces` in turn, filled with the accent when `on`: a
/// mark, its edge the accent mark there when picked, a hairline when not.
pub(crate) fn tick_box(on: bool, size: f32, t: &Theme, surfaces: &[Surface]) -> gpui::Div {
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(if size > 12.0 { 4. } else { 3. }))
        .border_1()
        .border_color(tick_edge(on, t, surfaces))
        .when(on, |el| el.bg(t.layer(Fill::Accent)))
}

/// A tick box's edge on `surfaces`: the accent mark when picked, the hairline border when not.
fn tick_edge(on: bool, t: &Theme, surfaces: &[Surface]) -> gpui::Hsla {
    if on {
        t.mark_on_each(Mark::Status(Status::Accent), surfaces)
    } else {
        t.border
    }
}

/// What an icon button is drawn on: the terminal background, and the active fill under the
/// pointer.
const ICON_BUTTON: [Surface; 2] = [
    Surface::TERMINAL,
    Surface::on(Ground::Terminal, Fill::Active),
];

/// An icon button's glyph: the icon colour, at rest and under the pointer.
fn icon_button_glyph(t: &Theme) -> gpui::Hsla {
    t.mark_on_each(Mark::Icon, &ICON_BUTTON)
}

pub(crate) fn icon_button(id: String, glyph: &'static str, t: &Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(id))
        .flex_none()
        .size(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .cursor_pointer()
        .hover(|s| s.bg(t.layer(ICON_BUTTON[1].fill)))
        .child(icon(glyph).size(px(15.)).text_color(icon_button_glyph(t)))
}

/// What the Dotfiles toggle is drawn on: shown, the active fill, which the hover fill takes the
/// place of under the pointer; hidden, the terminal background and the hover fill on it.
fn dotfiles_surfaces(shown: bool) -> [Surface; 2] {
    let pointed = Surface::on(Ground::Terminal, Fill::Hover);
    if shown {
        [Surface::on(Ground::Terminal, Fill::Active), pointed]
    } else {
        [Surface::TERMINAL, pointed]
    }
}

/// The toggle's word: the accent while dotfiles are shown, muted while hidden.
fn dotfiles_color(shown: bool, t: &Theme) -> gpui::Hsla {
    let text = if shown {
        Text::Plain(Status::Accent)
    } else {
        Text::Muted
    };
    t.text_on_each(text, &dotfiles_surfaces(shown))
}

/// The Dotfiles toggle pill, shared by the Files panel and the Files tab.
pub(crate) fn dotfiles_toggle(
    id: impl Into<gpui::ElementId>,
    shown: bool,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(22.))
        .px(px(6.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .cursor_pointer()
        .text_size(px(11.))
        .text_color(dotfiles_color(shown, t))
        .when(shown, |el| el.bg(t.layer(Fill::Active)))
        .hover(|s| s.bg(t.layer(Fill::Hover)))
        .child("Dotfiles")
}

impl FilesView {
    pub(crate) fn dialog_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.theme;
        let dialog = self.dialog.as_ref()?;
        let (title, detail, field, go) = match dialog {
            Dialog::NewFolder { input, .. } => ("New folder", None, Some(input.clone()), "Create"),
            Dialog::Rename { entry, input, .. } => (
                "Rename",
                Some(entry.name.clone()),
                Some(input.clone()),
                "Rename",
            ),
            Dialog::Delete { side, entries } => {
                let host = matches!(self.panels[*side].target, Target::Host(_));
                let what = match entries.as_slice() {
                    [one] => format!("\u{201c}{}\u{201d}", one.name),
                    many => format!("{} items", many.len()),
                };
                (
                    if host { "Delete" } else { "Move to the Trash" },
                    Some(if host {
                        format!(
                            "Delete {what} from {}? This cannot be undone.",
                            self.panels[*side].target.label()
                        )
                    } else {
                        format!("Move {what} to the Trash?")
                    }),
                    None,
                    if host { "Delete" } else { "Move to Trash" },
                )
            }
        };
        let card = div()
            .id("files-dialog")
            .w(px(380.))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .rounded(px(14.))
            .border_1()
            .border_color(t.border)
            .bg(t.popup)
            .text_color(t.text_on(Text::Main, Surface::POPUP))
            .child(div().text_size(px(14.)).child(title))
            .children(detail.map(|d| {
                div()
                    .text_size(px(12.))
                    .text_color(t.text_on(Text::Muted, Surface::POPUP))
                    .child(SharedString::from(d))
            }))
            .children(field.map(|input| {
                div()
                    .h(px(28.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded(px(7.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.layer(Fill::Hover))
                    .text_size(px(12.))
                    .child(input)
            }))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        action("files-dialog-cancel", "Cancel", false, &t, Surface::POPUP)
                            .on_click(cx.listener(|this, _, w, cx| this.close_dialog(w, cx))),
                    )
                    .child(
                        action("files-dialog-ok", go, true, &t, Surface::POPUP)
                            .on_click(cx.listener(|this, _, w, cx| this.confirm_dialog(w, cx))),
                    ),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .bg(t.scrim(0.35))
                .flex()
                .items_center()
                .justify_center()
                .child(card)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::{every_look, ratio_on};

    #[test]
    fn the_dotfiles_toggle_holds_shown_or_hidden_at_rest_and_under_the_pointer() {
        for t in every_look() {
            for shown in [true, false] {
                for on in dotfiles_surfaces(shown) {
                    let r = ratio_on(&t, dotfiles_color(shown, &t), on);
                    assert!(r >= 4.5, "{:?} shown {shown} {on:?}: {r:.2}", t.look());
                }
            }
        }
    }

    #[test]
    fn an_icon_buttons_glyph_holds_at_rest_and_under_the_pointer() {
        for t in every_look() {
            for on in ICON_BUTTON {
                let r = ratio_on(&t, icon_button_glyph(&t), on);
                assert!(r >= 3.0, "{:?} {on:?}: {r:.2}", t.look());
            }
        }
    }

    #[test]
    fn a_picked_tick_boxs_edge_is_the_accent_mark_on_each_surface_it_is_drawn_on() {
        // The Send to… menu's Move row, and "for the rest" on a name conflict in the Files
        // panel (under the upload tint too) and in the Files tab.
        let surfaces = [
            Surface::POPUP,
            Surface::on(Ground::Terminal, Fill::TransferConflict),
            Surface::on(Ground::Terminal, Fill::UploadConflict),
            Surface::on(Ground::Popup, Fill::TransferConflict),
        ];
        for t in every_look() {
            for on in surfaces {
                let edge = tick_edge(true, &t, &[on]);
                assert_eq!(
                    edge,
                    t.mark_on(Mark::Status(Status::Accent), Surface::POPUP)
                );
                let r = ratio_on(&t, edge, on);
                assert!(r >= 3.0, "{:?} {on:?}: {r:.2}", t.look());
            }
        }
    }
}
