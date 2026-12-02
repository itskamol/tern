//! Drawing a Files tab panel's login questions, connection failure card, and vault save offer.
//! The login state machine lives in `panel_login.rs`; this module only turns its step into elements.

use crate::theme::surface::{Fill, Status, Surface, Text};

use gpui::{
    AnyElement, Context, Focusable, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::files_tab::FilesView;
use crate::files_tab_parts::action;
use crate::panel_login::Step;

impl FilesView {
    /// The bar offering to save a password or passphrase typed during this panel's login.
    pub(crate) fn save_offer(&self, side: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.theme;
        let (login, what) = self.panels[side].login.clone().and_then(|l| {
            let what = l.read(cx).save_offer()?;
            Some((l, what))
        })?;
        let (yes, no) = (login.clone(), login);
        Some(
            div()
                .flex_none()
                .px(px(10.))
                .py(px(6.))
                .border_t_1()
                .border_color(t.hairline)
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(11.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(SharedString::from(format!("Save {what} in the vault?"))),
                )
                .child(
                    action(("files-save", side), "Save", true, &t, Surface::TERMINAL)
                        .on_click(move |_, _, cx| yes.update(cx, |l, cx| l.answer_offer(true, cx))),
                )
                .child(
                    action(
                        ("files-nosave", side),
                        "Not now",
                        false,
                        &t,
                        Surface::TERMINAL,
                    )
                    .on_click(move |_, _, cx| no.update(cx, |l, cx| l.answer_offer(false, cx))),
                )
                .into_any_element(),
        )
    }

    /// Why a panel has no folder to show, and the button that tries again: a login that failed
    /// asks its own connection again; anything else connects from the start.
    pub(crate) fn failure(
        &self,
        side: usize,
        why: String,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        div()
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .items_start()
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(t.text_on(Text::Plain(Status::Danger), Surface::TERMINAL))
                    .child(SharedString::from(why)),
            )
            .child(
                action(("files-retry", side), label, true, &t, Surface::TERMINAL).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.retry(side, cx);
                        cx.notify();
                    }),
                ),
            )
            .into_any_element()
    }

    /// A host panel that is still connecting: what the connection is asking, or that it waits.
    pub(crate) fn connecting(
        &mut self,
        side: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let Some(login) = self.panels[side].login.clone() else {
            return div()
                .p(px(12.))
                .text_size(px(12.))
                .text_color(t.text_on(Text::Muted, Surface::TERMINAL))
                .child("Connecting…")
                .into_any_element();
        };
        let failed = match login.read(cx).step() {
            Step::Failed(why) => Some(why.clone()),
            _ => None,
        };
        if let Some(why) = failed {
            return self.failure(side, why, "Retry", cx);
        }
        let (lines, input, yes_no, skippable, note) = {
            let l = login.read(cx);
            let Step::Asking(q) = l.step() else {
                let text = l.note().unwrap_or("Connecting…").to_owned();
                return div()
                    .p(px(12.))
                    .text_size(px(12.))
                    .text_color(t.text_on(Text::Muted, Surface::TERMINAL))
                    .child(SharedString::from(text))
                    .into_any_element();
            };
            (
                q.lines.clone(),
                q.input.clone(),
                q.yes_no,
                q.skippable,
                l.note().map(str::to_owned),
            )
        };
        if let Some(input) = &input {
            // A new question's field takes the keyboard once, so typing reaches it.
            let id = input.entity_id();
            if self.asked != Some(id) {
                self.asked = Some(id);
                window.focus(&input.focus_handle(cx), cx);
            }
        }
        let mut card = div()
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .text_size(px(12.));
        for line in lines {
            card = card.child(
                div()
                    .text_color(t.text_on(Text::Main, Surface::TERMINAL))
                    .child(SharedString::from(line)),
            );
        }
        if let Some(input) = input {
            card = card.child(
                div()
                    .h(px(26.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded(px(7.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.layer(Fill::Hover))
                    .child(input),
            );
        }
        if let Some(note) = note {
            card = card.child(
                div()
                    .text_color(t.text_on(Text::Muted, Surface::TERMINAL))
                    .child(SharedString::from(note)),
            );
        }
        let buttons = if yes_no {
            div()
                .flex()
                .gap(px(8.))
                .child(
                    action(("files-yes", side), "Yes", true, &t, Surface::TERMINAL).on_click(
                        cx.listener(move |this, _, _, cx| {
                            if let Some(l) = this.panels[side].login.clone() {
                                l.update(cx, |l, cx| l.answer_yes(true, cx));
                            }
                        }),
                    ),
                )
                .child(
                    action(("files-no", side), "No", false, &t, Surface::TERMINAL).on_click(
                        cx.listener(move |this, _, _, cx| {
                            if let Some(l) = this.panels[side].login.clone() {
                                l.update(cx, |l, cx| l.answer_yes(false, cx));
                            }
                        }),
                    ),
                )
        } else {
            div()
                .flex()
                .gap(px(8.))
                .child(
                    action(
                        ("files-continue", side),
                        "Continue",
                        true,
                        &t,
                        Surface::TERMINAL,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(l) = this.panels[side].login.clone() {
                            l.update(cx, |l, cx| l.submit(cx));
                        }
                        this.asked = None;
                    })),
                )
                .child(
                    action(
                        ("files-skip", side),
                        if skippable { "Skip" } else { "Cancel" },
                        false,
                        &t,
                        Surface::TERMINAL,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(l) = this.panels[side].login.clone() {
                            l.update(cx, |l, cx| l.cancel(cx));
                        }
                    })),
                )
        };
        card.child(buttons).into_any_element()
    }
}
