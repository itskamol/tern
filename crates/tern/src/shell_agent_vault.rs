//! In-window contextual `Unlock Vault` card for approved Agent requests waiting on a locked Vault.
//!
//! Approved requests wait in a bounded queue. Only a click starts a credential-store read;
//! manual entry uses the same PIN and passphrase unlock path as Settings.

use crate::theme::surface::{Status, Surface, Text};

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, EntityId, Focusable, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, px,
};

use super::vault_ui::VaultUnlockFields;
use super::{Shell, connections_ui::button};
use crate::decision_center::DecisionCenter;
use crate::decisions::QueuePosition;
use crate::keeper::{Answer, Ask, Keeper};
use crate::theme::{CONTROL_RADIUS, MONO_FONT, SPACE_SM};

pub(super) struct AgentVaultPromptUi {
    fields: VaultUnlockFields,
    manual: bool,
    busy: bool,
    error: Option<String>,
    focused_for_active: bool,
    _repaint: Vec<Subscription>,
}

impl std::fmt::Debug for AgentVaultPromptUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentVaultPromptUi")
            .field("busy", &self.busy)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

impl AgentVaultPromptUi {
    /// Draws the answer to what was tried on `card`; true when the vault opened. An answer for
    /// a card that has been replaced since is dropped.
    fn finish(&mut self, card: EntityId, answer: &Answer) -> bool {
        if self.fields.pin.entity_id() != card {
            return false;
        }
        self.busy = false;
        // A Keychain that gave nothing leaves the Keychain button where it is, to click again.
        if !answer.retry_by_click() {
            self.fields.follow(answer.ask());
            self.manual |= answer.ask().is_some();
        }
        self.error = answer.message();
        *answer == Answer::Opened
    }
}

impl Shell {
    /// Prepares the contextual in-window `Unlock Vault` inputs when an Agent vault-unlock
    /// Decision is active.
    pub(super) fn prepare_agent_vault_prompt(&mut self, cx: &mut Context<Self>) {
        self.ensure_agent_vault_prompt(cx);
        if let Some(ui) = self.agents.vault_prompt.as_mut() {
            ui.error = None;
            ui.focused_for_active = false;
        }
        cx.notify();
    }

    /// Cancels every waiting Agent Vault unlock Decision and clears the contextual card.
    pub(super) fn cancel_agent_vault_waits(&mut self, cx: &mut Context<Self>) -> usize {
        let cancelled =
            DecisionCenter::global(cx).update(cx, |d, cx| d.cancel_agent_vault_unlocks(cx));
        self.clear_agent_vault_prompt(cx);
        if cancelled > 0 {
            tracing::info!(cancelled, "agent_vault_waits_cancelled");
            cx.notify();
        }
        cancelled
    }

    fn ensure_agent_vault_prompt(&mut self, cx: &mut Context<Self>) {
        if self.agents.vault_prompt.is_some() {
            return;
        }
        let fields = VaultUnlockFields::new(self.theme.input_colors(), cx);
        let repaint = vec![
            cx.observe(&fields.pin, |_, _, cx| cx.notify()),
            cx.observe(&fields.passphrase, |_, _, cx| cx.notify()),
        ];
        self.agents.vault_prompt = Some(AgentVaultPromptUi {
            fields,
            manual: false,
            busy: false,
            error: None,
            focused_for_active: false,
            _repaint: repaint,
        });
    }

    pub(super) fn clear_agent_vault_prompt(&mut self, cx: &mut Context<Self>) {
        if let Some(ui) = self.agents.vault_prompt.take() {
            ui.fields.pin.update(cx, |i, cx| i.set_text("", cx));
            ui.fields.passphrase.update(cx, |i, cx| i.set_text("", cx));
        }
    }

    fn submit_agent_vault_unlock(&mut self, clicked: bool, cx: &mut Context<Self>) {
        let decisions = DecisionCenter::global(cx);
        if !decisions.read(cx).has_agent_vault_unlocks() {
            self.clear_agent_vault_prompt(cx);
            return;
        }
        if !Keeper::locked(cx) {
            decisions.update(cx, |d, cx| {
                d.resolve_agent_vault_unlocks(cx);
            });
            self.clear_agent_vault_prompt(cx);
            return;
        }
        let Some(ui) = self.agents.vault_prompt.as_mut() else {
            return;
        };
        let keychain = Keeper::click_can_recover(cx) && !ui.manual;
        if ui.busy || (keychain && !clicked) {
            return;
        }

        let typed = if keychain {
            None
        } else {
            match ui.fields.read(cx) {
                Ok((typed, _)) => Some(typed),
                Err(message) => {
                    ui.error = Some(message.into());
                    cx.notify();
                    return;
                }
            }
        };

        ui.busy = true;
        ui.error = None;
        let card = ui.fields.pin.entity_id();
        // Only the person's click may read the Keychain (ADR 0003): nothing an Agent does gets here.
        let work = match typed {
            Some(typed) => Keeper::attempt(Some(typed), cx),
            None => Keeper::attempt_by_click(cx),
        };
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |s, cx| s.finish_agent_vault_unlock(card, &answer, cx));
        })
        .detach();
        cx.notify();
    }

    fn finish_agent_vault_unlock(
        &mut self,
        card: EntityId,
        answer: &Answer,
        cx: &mut Context<Self>,
    ) {
        if let Some(ui) = self.agents.vault_prompt.as_mut() {
            if ui.finish(card, answer) {
                self.vault_unlock_succeeded(cx);
            }
            cx.notify();
        }
    }

    fn toggle_agent_vault_passphrase(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ui) = self.agents.vault_prompt.as_mut() {
            ui.fields.toggle();
            ui.error = None;
            let (_, input) = ui.fields.selected(cx);
            let focus = input.focus_handle(cx);
            if window.is_window_active() {
                window.focus(&focus, cx);
            }
            cx.notify();
        }
    }

    /// Draws the contextual `Unlock Vault` card when an Agent Vault unlock Decision is at the
    /// front of the unified Decision queue.
    pub(super) fn render_agent_vault_unlock_card(
        &mut self,
        caller: &str,
        host: &str,
        position: QueuePosition,
        remaining_secs: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.ensure_agent_vault_prompt(cx);
        let pin_set = Keeper::pin_set(cx);
        let keychain = Keeper::click_can_recover(cx) && !self.agents.vault_prompt.as_ref()?.manual;
        let window_active = window.is_window_active();
        let (active_input, by_pin, busy, error, should_focus) = {
            let ui = self.agents.vault_prompt.as_mut()?;
            let (ask, input) = ui.fields.selected(cx);
            let by_pin = ask == Ask::Pin;
            let input = input.clone();
            let should_focus = if window_active {
                if ui.focused_for_active {
                    false
                } else {
                    ui.focused_for_active = true;
                    true
                }
            } else {
                ui.focused_for_active = false;
                false
            };
            (input, by_pin, ui.busy, ui.error.clone(), should_focus)
        };
        if should_focus && !keychain {
            window.focus(&active_input.focus_handle(cx), cx);
        }

        let t = self.theme;
        let urgent = remaining_secs.is_some_and(|s| s <= 10);
        let countdown = remaining_secs.map(|s| format!("{s}s"));
        let header_label = match position.label() {
            Some(label) => format!("Unlock Vault · {label}"),
            None => "Unlock Vault".to_owned(),
        };
        let prompt_line = format!("{caller} is waiting to connect to {host}");

        Some(
            div()
                .id("agent-vault-unlock")
                .occlude()
                .w(px(340.))
                .p(px(SPACE_SM))
                .flex()
                .flex_col()
                .gap(px(SPACE_SM))
                .rounded(px(12.))
                .border_1()
                .border_color(t.border)
                .bg(t.popup)
                .shadow_lg()
                .text_size(px(13.))
                .text_color(t.text)
                .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                    if e.keystroke.key == "enter" {
                        s.submit_agent_vault_unlock(false, cx);
                    } else if e.keystroke.key == "escape" {
                        s.cancel_agent_vault_waits(cx);
                    }
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(11.))
                        .child(
                            div()
                                .text_color(t.muted)
                                .child(SharedString::from(header_label)),
                        )
                        .when_some(countdown, |row, text| {
                            row.child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_color(if urgent {
                                        t.text_on(Text::Plain(Status::Danger), Surface::POPUP)
                                    } else {
                                        t.muted
                                    })
                                    .child(SharedString::from(text)),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(SharedString::from(prompt_line)),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(t.muted)
                                .child(if keychain {
                                    "Unlock the vault to continue the approved request."
                                } else if by_pin {
                                    "Enter the vault PIN to continue once."
                                } else {
                                    "Enter the vault passphrase to continue once."
                                }),
                        ),
                )
                .when(!keychain, |el| {
                    el.child(
                        div()
                            .w_full()
                            .h(px(30.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(t.border)
                            .bg(t.row_hover)
                            .overflow_hidden()
                            .text_sm()
                            .child(active_input),
                    )
                })
                .when_some(error, |el, msg| {
                    el.child(
                        div()
                            .text_size(px(12.))
                            .text_color(t.text_on(Text::Plain(Status::Danger), Surface::POPUP))
                            .child(SharedString::from(msg)),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(CONTROL_RADIUS))
                        .child(
                            button(
                                "agent-vault-submit",
                                if busy {
                                    "Unlocking…".to_owned()
                                } else if keychain {
                                    format!("Unlock with {}", crate::keeper::keychain::STORE_NAME)
                                } else {
                                    "Unlock".to_owned()
                                },
                                true,
                                &t,
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.submit_agent_vault_unlock(true, cx);
                            })),
                        )
                        .child(button("agent-vault-cancel", "Cancel", false, &t).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.cancel_agent_vault_waits(cx);
                            }),
                        ))
                        .when(keychain && !busy, |row| {
                            row.child(
                                button(
                                    "agent-vault-manual",
                                    if pin_set { "Use PIN" } else { "Use passphrase" },
                                    false,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    |s, _, _, cx| {
                                        if let Some(ui) = s.agents.vault_prompt.as_mut() {
                                            ui.manual = true;
                                            ui.error = None;
                                            ui.focused_for_active = false;
                                            cx.notify();
                                        }
                                    },
                                )),
                            )
                        })
                        .when(pin_set && !keychain && !busy, |row| {
                            row.child(
                                button(
                                    "agent-vault-switch",
                                    if by_pin { "Use passphrase" } else { "Use PIN" },
                                    false,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    |s, _, w, cx| {
                                        s.toggle_agent_vault_passphrase(w, cx);
                                    },
                                )),
                            )
                        }),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
#[path = "shell_agent_vault_tests.rs"]
mod tests;
