// Adapted from zeron crates/ui/src/shell/command_palette.rs (palette card and overlay) (MIT).
//! Connection form overlay rendering and shared form widgets (`row`, `note`, `button`).

use crate::theme::surface::{Fill, Ground, Status, Surface, Text};

use crate::hover::HoverFade as _;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, ElementId, Entity, Focusable, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, anchored, deferred,
    div, point, px,
};

use super::{ConnectionForm, FORM_MARGIN, Shell, VaultStep};
use crate::keeper::{Ask, Keeper};
use crate::prod_mark;
use crate::settings_widgets::description_text;
use crate::sidebar;
use crate::text_input::TextInput;
use crate::theme::Theme;

/// Under the Tags field: what makes a Host prod.
const PROD_LINE: &str = "A tag or a group named prod or production marks the Host as prod.";

impl Shell {
    pub(in super::super) fn render_form(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let form = self.form.as_ref()?;
        let t = &self.theme;
        let step = self.vault_step(cx);
        let viewport = window.viewport_size();
        let title = if form.editing.is_some() {
            "Edit connection"
        } else {
            "New connection"
        };
        // Existing groups, one click to reuse a spelling instead of typing it again.
        let groups = div().flex().flex_wrap().gap(px(6.)).children(
            sidebar::group_names(Self::saved(cx).list())
                .into_iter()
                .enumerate()
                .map(|(n, name)| {
                    let pick = name.clone();
                    div()
                        .id(("group-chip", n))
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(6.))
                        .text_xs()
                        .text_color(t.text_on_hover(
                            Text::Muted,
                            Surface::on(Ground::Popup, Fill::Hover),
                            Surface::on(Ground::Popup, Fill::Active),
                        ))
                        .hover_fade(
                            format!("group-chip-{n}"),
                            t.layer(Fill::Hover),
                            t.layer(Fill::Active),
                        )
                        .cursor_pointer()
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            if let Some(form) = shell.form.as_ref() {
                                let group = form.group.clone();
                                group.update(cx, |i, cx| i.set_text(pick.clone(), cx));
                            }
                        }))
                        .child(SharedString::from(name))
                }),
        );
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(16.))
            .py(px(12.))
            .child(row("Name", &form.name, t))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(div().flex_1().child(row("Host", &form.host, t)))
                    .child(div().w(px(96.)).child(row("Port", &form.port, t))),
            )
            .child(row("User", &form.user, t))
            .child(row("Key file", &form.key, t))
            .child(row("Group", &form.group, t))
            .child(groups)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(row("Tags", &form.tags, t))
                    .child(description_text(t, Surface::POPUP, PROD_LINE)),
            )
            .child(row("Password", &form.password, t))
            .child(self.advanced_section(form, cx));
        match step {
            VaultStep::None => {}
            VaultStep::Unlock => body = body.child(self.unlock_rows(form, cx)),
            VaultStep::Create => {
                body = body
                    .child(note(
                        "No vault yet: this creates one, locked with this passphrase.",
                        t,
                    ))
                    .child(row("New vault passphrase", &form.unlock.passphrase, t))
                    .child(row("Repeat passphrase", &form.vault_repeat, t));
            }
        }
        let busy = form.busy;
        let card =
            div()
                .id("connection-form")
                .w(px(
                    460.0_f32.min(f32::from(viewport.width) - 2. * FORM_MARGIN)
                ))
                // The sheet never outgrows the window: the body scrolls between a header and
                // a footer that stay put, so Save is always reachable.
                .max_h(viewport.height - px(2. * FORM_MARGIN))
                .overflow_hidden()
                .flex()
                .flex_col()
                .rounded(px(16.))
                .border_1()
                .border_color(t.border)
                .bg(t.popup)
                .text_color(t.text_on(Text::Main, Surface::POPUP))
                .on_key_down(cx.listener(Self::on_form_key))
                .child(
                    div()
                        .flex_none()
                        .px(px(16.))
                        .py(px(12.))
                        .border_b_1()
                        .border_color(t.hairline)
                        .text_size(px(14.))
                        .flex()
                        .items_center()
                        .gap(px(prod_mark::GAP))
                        .child(title)
                        .when(form.is_prod(cx), |el| el.child(prod_mark::mark(t))),
                )
                .child(
                    div()
                        .id("connection-form-body")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(body),
                )
                .child(
                    div()
                        .flex_none()
                        .px(px(16.))
                        .py(px(10.))
                        .border_t_1()
                        .border_color(t.hairline)
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(t.text_on(Text::Plain(Status::Danger), Surface::POPUP))
                                .children(form.error.clone().map(SharedString::from)),
                        )
                        .child(button("form-cancel", "Cancel", false, t).on_click(
                            cx.listener(|shell, _, window, cx| shell.close_form(window, cx)),
                        ))
                        .child(
                            button("form-save", if busy { "Saving…" } else { "Save" }, true, t)
                                .on_click(cx.listener(|shell, _, window, cx| {
                                    shell.submit_form(window, cx)
                                })),
                        ),
                );
        Some(
            deferred(
                anchored().position(point(px(0.), px(0.))).child(
                    div()
                        .occlude()
                        .w(viewport.width)
                        .h(viewport.height)
                        .bg(t.scrim(0.35))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(card),
                ),
            )
            .priority(2)
            .into_any_element(),
        )
    }
}

impl Shell {
    /// The question the vault asks now: the PIN while one is set, else the passphrase, with a
    /// switch to the other while a PIN is set.
    fn unlock_rows(&self, form: &ConnectionForm, cx: &mut Context<Self>) -> gpui::Div {
        let t = &self.theme;
        let (ask, input) = form.unlock.selected(cx);
        let by_pin = ask == Ask::Pin;
        let switch = Keeper::pin_set(cx).then(|| {
            let label = if by_pin {
                "Use passphrase instead"
            } else {
                "Use PIN instead"
            };
            button("form-vault-switch", label, false, t).on_click(cx.listener(
                |shell, _, window, cx| {
                    if let Some(form) = shell.form.as_mut() {
                        form.unlock.toggle();
                        form.error = None;
                        let focus = form.unlock.selected(cx).1.focus_handle(cx);
                        window.focus(&focus, cx);
                    }
                    cx.notify();
                },
            ))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(row(
                if by_pin {
                    "Vault PIN"
                } else {
                    "Vault passphrase"
                },
                input,
                t,
            ))
            .children(switch)
    }
}

pub(in super::super) fn row(
    label: &'static str,
    input: &Entity<TextInput>,
    t: &Theme,
) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_xs()
                .text_color(t.text_on(Text::Muted, Surface::POPUP))
                .child(label),
        )
        .child(
            div()
                .h(px(30.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .border_1()
                .border_color(t.border)
                .bg(t.layer(Fill::Hover))
                .overflow_hidden()
                .text_sm()
                .child(input.clone()),
        )
}

pub(crate) fn note(text: &'static str, t: &Theme) -> impl IntoElement + use<> {
    div()
        .text_xs()
        .text_color(t.text_on(Text::Muted, Surface::POPUP))
        .child(text)
}

/// A form's button, on a popup.
pub(crate) fn button(
    id: &'static str,
    label: impl Into<SharedString>,
    primary: bool,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
    button_on(Ground::Popup, id, label, primary, t)
}

/// A form's button drawn on `ground`, the surface it sits on, which its words are asked on.
pub(crate) fn button_on(
    ground: Ground,
    id: &'static str,
    label: impl Into<SharedString>,
    primary: bool,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
    drawn_on(ground, id, format!("form-button-{id}"), label, primary, t)
}

pub(crate) fn action_button(
    id: impl Into<ElementId>,
    hover_key: impl Into<SharedString>,
    label: impl Into<SharedString>,
    primary: bool,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
    drawn_on(Ground::Popup, id, hover_key, label, primary, t)
}

fn drawn_on(
    ground: Ground,
    id: impl Into<ElementId>,
    hover_key: impl Into<SharedString>,
    label: impl Into<SharedString>,
    primary: bool,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(28.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .text_sm()
        .cursor_pointer()
        .when(primary, |el| {
            el.bg(t.layer(Fill::Accent))
                .text_color(t.text_on(Text::OnAccent, Surface::on(ground, Fill::Accent)))
        })
        .when(!primary, |el| {
            el.hover_fade(hover_key, t.layer(Fill::Hover), t.layer(Fill::Active))
                .text_color(t.text_on_hover(
                    Text::Main,
                    Surface::on(ground, Fill::Hover),
                    Surface::on(ground, Fill::Active),
                ))
        })
        .child(label.into())
}
