// Adapted from zeron crates/ui/src/files/tree.rs (render_tree_row) (MIT) for the row shape.
//! The Files tab's window: two panels (source, path bar, column titles, rows, footer), the transfer
//! list, and the dialogs. The state and what the buttons do live in `files_tab.rs`.

use crate::theme::surface::{Fill, Ground, Mark, Status, Surface, Text};

use std::time::SystemTime;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, ExternalPaths, Focusable, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, Window, div, px, uniform_list,
};

use crate::empty_state;
use crate::files_model::SortKey;
use crate::files_tab::{Dragged, FilesView, Panel, State, Target};
use crate::files_text;
use crate::icons::{self, icon};
use crate::panel_login::Step;

const ROW_HEIGHT: f32 = 26.0;
/// Column widths shared by the titles and the rows, so the two cannot drift apart.
const ICON_WIDTH: f32 = 15.0;
const SIZE_WIDTH: f32 = 64.0;
const MODIFIED_WIDTH: f32 = 92.0;

use crate::files_tab_parts::{action, dotfiles_toggle, icon_button};

impl FilesView {
    fn typing_in_a_path(&self, window: &Window, cx: &Context<Self>) -> Option<usize> {
        (0..2).find(|&side| self.panels[side].path.focus_handle(cx).is_focused(window))
    }

    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let plain = !e.keystroke.modifiers.platform && !e.keystroke.modifiers.control;
        if self.dialog.is_some() {
            match key {
                "enter" => self.confirm_dialog(window, cx),
                "escape" => self.close_dialog(window, cx),
                _ => return,
            }
            return cx.stop_propagation();
        }
        // A login question in a panel has the keyboard while its field does.
        for side in 0..2 {
            let Some(login) = self.panels[side].login.clone() else {
                continue;
            };
            let asking = match login.read(cx).step() {
                Step::Asking(q) => Some(q.input.as_ref().map(|i| i.focus_handle(cx))),
                _ => None,
            };
            if let Some(Some(field)) = asking
                && field.is_focused(window)
            {
                match key {
                    "enter" => login.update(cx, |l, cx| l.submit(cx)),
                    "escape" => login.update(cx, |l, cx| l.cancel(cx)),
                    _ => return,
                }
                window.focus(&self.focus, cx);
                // The next question may keep this field ("Repeat vault passphrase"): it is to
                // take the keyboard again, as a new field would.
                self.asked = None;
                return cx.stop_propagation();
            }
        }
        if let Some(side) = self.typing_in_a_path(window, cx) {
            match key {
                "enter" => self.go_typed(side, cx),
                "escape" => {}
                _ => return,
            }
            window.focus(&self.focus, cx);
            return cx.stop_propagation();
        }
        let side = self.active;
        let shift = e.keystroke.modifiers.shift;
        match key {
            "down" | "up" if let Some(delta) = pick_step(key, &e.keystroke.modifiers) => {
                self.step(side, delta, shift, cx);
            }
            "enter" if plain => {
                if let Some(ix) = self.panels[side].anchor_row() {
                    self.open_row(side, ix, cx);
                }
            }
            "backspace" if e.keystroke.modifiers.platform => self.start_delete(side, cx),
            "backspace" if plain => self.up(side, cx),
            "tab" if plain => {
                self.active = Self::other(side);
                cx.notify();
            }
            "f2" => self.start_rename(side, window, cx),
            "escape" => {
                if self.menu.take().is_none() {
                    self.panels[side].model.unpick();
                }
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn panel(&mut self, side: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let body = self.body(side, window, cx);
        let p = &self.panels[side];
        let active = self.active == side;
        let ready = p.state == State::Ready;
        let under_pointer = Surface::on(Ground::Terminal, Fill::Active);
        let header =
            div()
                .flex_none()
                .px(px(10.))
                .h(px(34.))
                .flex()
                .items_center()
                .gap(px(8.))
                .border_b_1()
                .border_color(t.hairline)
                .child(
                    div()
                        .id(("files-source", side))
                        .min_w_0()
                        .h(px(24.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .rounded(px(7.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .hover(|s| s.bg(t.layer(Fill::Active)))
                        .child(
                            icon(match p.target {
                                Target::Mac => icons::HOME,
                                Target::Host(_) => icons::SERVER,
                            })
                            .size(px(14.))
                            .text_color(t.mark_on_hover(
                                Mark::Icon,
                                Surface::TERMINAL,
                                under_pointer,
                            )),
                        )
                        .child(div().truncate().child(SharedString::from(p.target.label())))
                        .child(icon(icons::CHEVRON_RIGHT).size(px(12.)).text_color(
                            t.mark_on_hover(Mark::Faint, Surface::TERMINAL, under_pointer),
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(side, cx))),
                );
        let path_bar = div()
            .flex_none()
            .px(px(8.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(4.))
            .child(
                icon_button(format!("files-home-{side}"), icons::HOME, &t)
                    .on_click(cx.listener(move |this, _, _, cx| this.go_home(side, cx))),
            )
            .child(
                icon_button(format!("files-up-{side}"), icons::ARROW_UP, &t)
                    .on_click(cx.listener(move |this, _, _, cx| this.up(side, cx))),
            )
            .child(
                div()
                    .id(("files-path", side))
                    .flex_1()
                    .min_w_0()
                    .h(px(26.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded(px(7.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.layer(Fill::Hover))
                    .overflow_hidden()
                    .text_size(px(12.))
                    .text_color(t.text_on(Text::Main, Surface::on(Ground::Terminal, Fill::Hover)))
                    .child(p.path.clone()),
            )
            .child(
                icon_button(format!("files-refresh-{side}"), icons::RESTART, &t)
                    .on_click(cx.listener(move |this, _, _, cx| this.refresh(side, cx))),
            )
            .child(
                icon_button(format!("files-mkdir-{side}"), icons::PLUS, &t).on_click(
                    cx.listener(move |this, _, w, cx| this.start_new_folder(side, w, cx)),
                ),
            )
            .child(
                dotfiles_toggle(("files-dotfiles", side), p.show_hidden(), &t)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_hidden(side, cx))),
            );
        let title = |label: &'static str, key: SortKey| {
            let arrow = if p.sort.key == key {
                if p.sort.ascending { " ↑" } else { " ↓" }
            } else {
                ""
            };
            div()
                .id(SharedString::from(format!("files-sort-{side}-{label}")))
                .cursor_pointer()
                .child(SharedString::from(format!("{label}{arrow}")))
                .on_click(cx.listener(move |this, _, _, cx| this.sort_by(side, key, cx)))
        };
        let columns = div()
            .flex_none()
            .h(px(22.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .border_b_1()
            .border_color(t.hairline)
            .text_size(px(11.))
            .text_color(t.text_on(Text::Secondary, Surface::TERMINAL))
            .child(div().w(px(ICON_WIDTH)).flex_none())
            .child(div().flex_1().min_w_0().child(title("Name", SortKey::Name)))
            .child(
                div()
                    .w(px(SIZE_WIDTH))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .child(title("Size", SortKey::Size)),
            )
            .child(
                div()
                    .w(px(MODIFIED_WIDTH))
                    .flex_none()
                    .child(title("Modified", SortKey::Modified)),
            );
        let picked = p.selection.len();
        let login_note = p
            .login
            .as_ref()
            .and_then(|l| l.read(cx).note().map(str::to_owned));
        let footer = div()
            .flex_none()
            .px(px(10.))
            .py(px(7.))
            .border_t_1()
            .border_color(t.hairline)
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(if p.notice.is_some() {
                        t.text_on(Text::Plain(Status::Danger), Surface::TERMINAL)
                    } else {
                        t.text_on(Text::Secondary, Surface::TERMINAL)
                    })
                    .child(SharedString::from(footer_text(
                        p.notice.as_deref(),
                        login_note.as_deref(),
                        picked,
                    ))),
            )
            .child(
                action(
                    ("files-rename", side),
                    "Rename",
                    picked == 1,
                    &t,
                    Surface::TERMINAL,
                )
                .when(picked == 1, |el| {
                    el.on_click(cx.listener(move |this, _, w, cx| this.start_rename(side, w, cx)))
                }),
            )
            .child(
                action(
                    ("files-delete", side),
                    "Delete",
                    picked > 0,
                    &t,
                    Surface::TERMINAL,
                )
                .when(picked > 0, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| this.start_delete(side, cx)))
                }),
            )
            .child(
                action(
                    ("files-copy", side),
                    if side == 0 { "Copy →" } else { "← Copy" },
                    picked > 0 && ready,
                    &t,
                    Surface::TERMINAL,
                )
                .when(picked > 0 && ready, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| this.copy_picked(side, cx)))
                }),
            );
        let menu = (self.menu == Some(side)).then(|| self.source_menu(side, cx));
        let offer = self.save_offer(side, cx);
        div()
            .id(("files-panel", side))
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .border_1()
            .border_color(if active {
                t.accent.opacity(0.5)
            } else {
                t.hairline
            })
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    if this.active != side {
                        this.active = side;
                        cx.notify();
                    }
                }),
            )
            .drag_over::<Dragged>(move |s, _, _, _| s.border_color(t.accent))
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.border_color(t.accent))
            .on_drop(cx.listener(move |this, d: &Dragged, _, cx| {
                if d.from != side {
                    this.copy(d.from, d.entries.clone(), side, cx);
                }
            }))
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                this.drop_files(side, paths.paths(), cx);
            }))
            .child(header)
            .child(path_bar)
            .child(columns)
            .child(div().flex_1().min_h_0().flex().flex_col().child(body))
            .children(offer)
            .child(footer)
            .children(menu)
            .into_any_element()
    }

    /// The panel's list of places: the Mac, then every host.
    fn source_menu(&self, side: usize, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let mut targets = vec![Target::Mac];
        targets.extend(self.hosts.iter().map(|h| Target::Host(h.alias.clone())));
        let item = |ix: usize, target: Target| {
            let picked = self.panels[side].target == target;
            let surfaces = source_row_surfaces(picked);
            div()
                .id(("files-source-item", side * 1000 + ix))
                .h(px(26.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(t.text_on_each(Text::Main, &surfaces))
                .hover(|s| s.bg(t.layer(Fill::Hover)))
                .when(picked, |el| el.bg(t.layer(Fill::Active)))
                .child(
                    icon(match target {
                        Target::Mac => icons::HOME,
                        Target::Host(_) => icons::SERVER,
                    })
                    .size(px(14.))
                    .text_color(t.mark_on_each(Mark::Icon, &surfaces)),
                )
                .child(div().truncate().child(SharedString::from(target.label())))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_target(side, target.clone(), cx);
                }))
        };
        div()
            .id(("files-source-menu", side))
            .absolute()
            .top(px(34.))
            .left(px(8.))
            .w(px(240.))
            .max_h(px(320.))
            .overflow_y_scroll()
            .occlude()
            .py(px(4.))
            .rounded(px(10.))
            .border_1()
            .border_color(t.border)
            .bg(t.popup)
            .shadow_lg()
            .children(targets.into_iter().enumerate().map(|(ix, tg)| item(ix, tg)))
            .into_any_element()
    }

    fn body(&mut self, side: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let (state, empty, count) = {
            let p = &self.panels[side];
            (p.state.clone(), p.visible_len() == 0, p.visible_len())
        };
        let note = |text: SharedString, color: gpui::Hsla| {
            div()
                .p(px(12.))
                .text_size(px(12.))
                .text_color(color)
                .child(text)
        };
        // A question after the connection is up (a new vault's passphrase) shows over the folder.
        let asking = self.panels[side]
            .login
            .as_ref()
            .is_some_and(|l| matches!(l.read(cx).step(), Step::Asking(_)));
        match &state {
            _ if asking => self.connecting(side, window, cx),
            State::Connecting => self.connecting(side, window, cx),
            State::Loading if empty => {
                note("Loading…".into(), t.text_on(Text::Muted, Surface::TERMINAL))
                    .into_any_element()
            }
            State::Failed(why) => self.failure(side, why.text(), "Retry", cx),
            State::Dropped(why) => self.failure(side, why.text(), "Reconnect", cx),
            _ if empty => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(empty_state::view(
                    &t,
                    Surface::TERMINAL,
                    empty_state::FOLDER,
                    "This folder is empty.",
                ))
                .into_any_element(),
            _ => uniform_list(
                ("files-rows", side),
                count,
                cx.processor(move |this, range, _, cx| this.rows(side, range, cx)),
            )
            .flex_1()
            .min_h_0()
            .into_any_element(),
        }
    }

    /// The rows of panel `side` in `range`.
    fn rows(
        &mut self,
        side: usize,
        range: std::ops::Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let t = self.theme;
        let now = SystemTime::now();
        let picked = self.picked(side);
        let p: &Panel = &self.panels[side];
        range
            .filter_map(|ix| p.row(ix).map(|e| (ix, e.clone())))
            .map(|(ix, e)| {
                let selected = p.selection.contains(&e.path);
                let modified = e
                    .modified
                    .map(|m| files_text::modified(m, now))
                    .unwrap_or_default();
                let dragged = Dragged {
                    from: side,
                    entries: if selected {
                        picked.clone()
                    } else {
                        vec![e.clone()]
                    },
                };
                // On the active fill when picked, else at rest and on the hover fill under the
                // pointer.
                let on = |fill| Surface::on(Ground::Terminal, fill);
                let (rest, pointed) = if selected {
                    (on(Fill::Active), on(Fill::Active))
                } else {
                    (Surface::TERMINAL, on(Fill::Hover))
                };
                let detail = t.text_on_hover(Text::Muted, rest, pointed);

                div()
                    .id(("files-row", side * 1_000_000 + ix))
                    // A uniform_list lays each row out on its own; without a width it shrinks to
                    // its name and Size and Modified drift off their column titles.
                    .w_full()
                    .h(px(ROW_HEIGHT))
                    .flex_none()
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .when(selected, |el| el.bg(t.layer(Fill::Active)))
                    .when(!selected, |el| el.hover(|s| s.bg(t.layer(Fill::Hover))))
                    .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                        window.focus(&this.focus, cx);
                        if ev.click_count() >= 2 {
                            this.open_row(side, ix, cx);
                        } else {
                            let m = ev.modifiers();
                            this.click_row(side, ix, m.platform || m.control, m.shift, cx);
                        }
                    }))
                    .on_drag(dragged, |d, _, _, cx| cx.new(|_| d.clone()))
                    .child(
                        icon(if e.is_dir {
                            icons::FOLDER
                        } else {
                            icons::DOCUMENT
                        })
                        .size(px(ICON_WIDTH))
                        .flex_none()
                        .text_color(if e.is_dir {
                            t.mark_on_hover(Mark::Status(Status::Accent), rest, pointed)
                        } else {
                            t.mark_on_hover(Mark::Icon, rest, pointed)
                        }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(e.name.clone())),
                    )
                    .child(
                        div()
                            .w(px(SIZE_WIDTH))
                            .flex_none()
                            .flex()
                            .justify_end()
                            .text_color(detail)
                            .child(SharedString::from(if e.is_dir {
                                String::new()
                            } else {
                                files_text::human_size(e.size)
                            })),
                    )
                    .child(
                        div()
                            .w(px(MODIFIED_WIDTH))
                            .flex_none()
                            .truncate()
                            .text_color(detail)
                            .child(SharedString::from(modified)),
                    )
                    .into_any_element()
            })
            .collect()
    }
}

impl Render for FilesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let left = self.panel(0, window, cx);
        let right = self.panel(1, window, cx);
        let transfers = crate::transfer_rows::transfer_list(&self.transfers, self.theme, cx);
        let dialog = self.dialog_view(cx);
        div()
            .id("files-tab")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .text_color(t.text_on(Text::Main, Surface::TERMINAL))
            .on_key_down(cx.listener(Self::on_key))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap(px(1.))
                    .child(left)
                    .child(right),
            )
            .children(transfers)
            .children(dialog)
    }
}

/// The line under a panel: a failure first, then what the login said ("From the vault: …", the source first
/// so a narrow footer cuts the host, not the source), then how many rows are picked.
fn footer_text(notice: Option<&str>, login_note: Option<&str>, picked: usize) -> String {
    match (notice, login_note, picked) {
        (Some(text), _, _) => text.to_owned(),
        (None, Some(text), 0) => text.to_owned(),
        (None, _, 0) => "Drag files here, or from Finder".to_owned(),
        (None, _, 1) => "1 selected".to_owned(),
        (None, _, n) => format!("{n} selected"),
    }
}

/// The arrow keys move the pick by one row; Shift extends it, and Alt makes no difference, as on
/// `main`. Command and Control keep their other meanings.
fn pick_step(key: &str, m: &gpui::Modifiers) -> Option<isize> {
    if m.platform || m.control {
        return None;
    }
    match key {
        "down" => Some(1),
        "up" => Some(-1),
        _ => None,
    }
}

/// What a row of the source menu is drawn on: the popup, or the active fill when picked, and
/// the hover fill that takes its place under the pointer.
fn source_row_surfaces(picked: bool) -> [Surface; 2] {
    let rest = if picked {
        Surface::on(Ground::Popup, Fill::Active)
    } else {
        Surface::POPUP
    };
    [rest, Surface::on(Ground::Popup, Fill::Hover)]
}

#[cfg(test)]
mod tests {
    use super::{Mark, Text, source_row_surfaces};
    use super::{footer_text, pick_step};
    use crate::theme::tests::{every_look, ratio_on};

    #[test]
    fn a_source_menu_row_holds_picked_or_not_at_rest_and_under_the_pointer() {
        for t in every_look() {
            for picked in [true, false] {
                let surfaces = source_row_surfaces(picked);
                let (name, mark) = (
                    t.text_on_each(Text::Main, &surfaces),
                    t.mark_on_each(Mark::Icon, &surfaces),
                );
                for on in surfaces {
                    let (r, m) = (ratio_on(&t, name, on), ratio_on(&t, mark, on));
                    assert!(r >= 4.5 && m >= 3.0, "{:?} {on:?}: {r:.2} {m:.2}", t.look());
                }
            }
        }
    }

    #[test]
    fn the_arrow_keys_move_the_pick_with_or_without_alt_or_shift_but_not_with_command() {
        let with = |f: fn(&mut gpui::Modifiers)| {
            let mut m = gpui::Modifiers::default();
            f(&mut m);
            m
        };
        assert_eq!(pick_step("down", &with(|_| {})), Some(1));
        assert_eq!(pick_step("up", &with(|m| m.alt = true)), Some(-1));
        assert_eq!(pick_step("down", &with(|m| m.shift = true)), Some(1));
        assert_eq!(pick_step("down", &with(|m| m.platform = true)), None);
        assert_eq!(pick_step("up", &with(|m| m.control = true)), None);
        assert_eq!(pick_step("left", &with(|_| {})), None);
    }

    #[test]
    fn the_login_note_shows_under_the_listing_until_something_else_has_to_be_said() {
        const NOTE: &str = "From the vault: the password for u@h.";
        let note = Some(NOTE);
        assert_eq!(footer_text(None, note, 0), NOTE);
        assert_eq!(
            footer_text(Some("Could not copy."), note, 0),
            "Could not copy."
        );
        assert_eq!(footer_text(None, note, 2), "2 selected");
        assert_eq!(
            footer_text(None, None, 0),
            "Drag files here, or from Finder"
        );
    }
}
