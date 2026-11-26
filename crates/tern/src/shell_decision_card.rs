//! Choice-based Decision card rendering (Clipboard and Agent approval Decisions, ADR 0002/0004).
//!
//! Card geometry matches the Activity list (340 wide, 12 radius, 13 pt, inset and gap `SPACE_SM`);
//! meta row uses 11 pt, details use 12 pt with a 52 px label column and 4 px row gap, command box
//! uses `SPACE_SM`×`CONTROL_RADIUS` inset with `CONTROL_RADIUS` radius and 11/16 `MONO_FONT`, and
//! buttons match the connection form's, `CONTROL_RADIUS` (6) apart (`docs/ui.md`).

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};

use super::super::{Shell, connections_ui::action_button};
use crate::decisions::{DecisionChoice, DecisionDetail, DecisionId};
use crate::theme::{CONTROL_RADIUS, MONO_FONT, SPACE_SM};

pub(super) struct ChoiceCard {
    pub(super) id: DecisionId,
    pub(super) queue_label: Option<String>,
    pub(super) urgent: bool,
    pub(super) countdown: Option<String>,
    pub(super) question: String,
    pub(super) details: Vec<DecisionDetail>,
    pub(super) command: Option<String>,
    pub(super) full_command: Option<String>,
    pub(super) footnote: Option<String>,
    pub(super) choices: Vec<DecisionChoice>,
}

impl Shell {
    /// Draws a click-only choice Decision card (never bound to bare Enter or Space).
    pub(super) fn render_choice_decision_card(
        &self,
        card: ChoiceCard,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = card.id;
        let expanded = self.activity.expanded_decision == Some(id);
        let t = self.theme;
        let show_meta = card.queue_label.is_some() || card.countdown.is_some();
        div()
            .id("decision")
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
            .when(show_meta, |el| {
                let left = match card.queue_label {
                    Some(label) => div()
                        .px(px(CONTROL_RADIUS))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(t.row_hover)
                        .text_color(t.text)
                        .child(SharedString::from(label)),
                    None => div().text_color(t.muted).child("Decision"),
                };
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(11.))
                        .child(left)
                        .when_some(card.countdown, |row, text| {
                            row.child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_color(if card.urgent { t.danger } else { t.muted })
                                    .child(SharedString::from(text)),
                            )
                        }),
                )
            })
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(SharedString::from(card.question)),
            )
            .when(!card.details.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .text_size(px(12.))
                        .children(card.details.into_iter().map(|d| {
                            div()
                                .flex()
                                .items_start()
                                .gap(px(CONTROL_RADIUS))
                                .child(
                                    div()
                                        .flex_none()
                                        .min_w(px(52.))
                                        .text_color(t.muted)
                                        .child(SharedString::from(format!("{}:", d.label))),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_1()
                                        .min_w_0()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(CONTROL_RADIUS))
                                        .child(
                                            div()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .text_color(t.text)
                                                .child(SharedString::from(d.value)),
                                        )
                                        .when_some(d.badge, |row, badge| {
                                            row.child(
                                                div()
                                                    .flex_none()
                                                    .px(px(CONTROL_RADIUS))
                                                    .py(px(1.))
                                                    .rounded(px(4.))
                                                    .bg(t.danger.opacity(0.14))
                                                    .text_size(px(11.))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(t.danger)
                                                    .child(SharedString::from(badge)),
                                            )
                                        }),
                                )
                        })),
                )
            })
            .when_some(card.command, |el, cmd| {
                let has_full = card.full_command.is_some();
                let displayed = if expanded {
                    card.full_command.clone().unwrap_or(cmd)
                } else {
                    cmd
                };
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .id("decision-command-box")
                                .w_full()
                                .min_w_0()
                                .when(expanded, |b| b.max_h(px(180.)).overflow_y_scroll())
                                .when(!expanded, |b| b.overflow_hidden())
                                .px(px(SPACE_SM))
                                .py(px(CONTROL_RADIUS))
                                .rounded(px(CONTROL_RADIUS))
                                .bg(t.row_hover)
                                .border_1()
                                .border_color(t.hairline)
                                .font_family(MONO_FONT)
                                .text_size(px(11.))
                                .line_height(px(16.))
                                .text_color(t.text)
                                .child(SharedString::from(displayed)),
                        )
                        .when(has_full, |col| {
                            col.child(
                                div()
                                    .id("decision-command-toggle")
                                    .self_start()
                                    .text_size(px(11.))
                                    .text_color(t.accent)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.activity.expanded_decision =
                                            if s.activity.expanded_decision == Some(id) {
                                                None
                                            } else {
                                                Some(id)
                                            };
                                        cx.notify();
                                    }))
                                    .child(if expanded {
                                        "Show less"
                                    } else {
                                        "Show full command"
                                    }),
                            )
                        }),
                )
            })
            .child(div().flex().flex_wrap().gap(px(CONTROL_RADIUS)).children(
                card.choices.into_iter().enumerate().map(|(ix, choice)| {
                    let choice_id = choice.id;
                    action_button(
                        ("decision-choice", ix),
                        format!("decision-button-{ix}"),
                        choice.label,
                        choice.primary,
                        &t,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.answer_decision(id, &choice_id, cx);
                    }))
                }),
            ))
            .when_some(card.footnote, |el, note| {
                el.child(
                    div()
                        .text_size(px(11.))
                        .text_color(t.muted)
                        .child(SharedString::from(note)),
                )
            })
            .into_any_element()
    }
}
