//! The list of copies in progress, as the Files tab and the Files panel both show it: each
//! batch's label, progress and route, and a name clash answered in the batch's own row. The
//! rows are the shell's (`Transfers`); a click goes straight to them, so the list needs no view
//! of its own.

use crate::theme::surface::{Fill, Ground, Surface, Text};

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use tern_ssh::{Conflict, Question};

use crate::files_tab_parts::{action, tick_box};
use crate::files_text;
use crate::hover::Accessible as _;
use crate::theme::Theme;
use crate::transfers::{self, Row, Transfers};

/// The list's height when it is full: the Files tab's, so a long list never hides the files.
const MAX_HEIGHT: f32 = 180.0;

/// The rows, under a header with Cancel all; `None` when nothing is copying.
pub fn transfer_list(transfers: &Entity<Transfers>, t: Theme, cx: &App) -> Option<AnyElement> {
    let rows = transfers.read(cx).rows();
    if rows.is_empty() {
        return None;
    }
    let all = transfers.clone();
    let header = div()
        .flex_none()
        .px(px(12.))
        .h(px(26.))
        .flex()
        .items_center()
        .justify_between()
        .text_size(px(11.))
        .text_color(t.text_on(Text::Secondary, Surface::TERMINAL))
        .child("Transfers")
        .child(
            div()
                .id("transfers-cancel-all")
                .cursor_pointer()
                .text_color(t.text_on(Text::Muted, Surface::TERMINAL))
                .hover(|s| s.text_color(t.text_on(Text::Main, Surface::TERMINAL)))
                .child("Cancel all")
                .on_click(move |_, _, cx| all.update(cx, |t, _| t.cancel_all())),
        );
    // A row waiting on an answer comes first, so it is never below the list's fold.
    let state = transfers.read(cx);
    let asking = rows
        .iter()
        .filter(|r| state.question_for(r.batch).is_some());
    let rest = rows
        .iter()
        .filter(|r| state.question_for(r.batch).is_none());
    let list = asking.chain(rest).fold(
        div()
            .id("transfers-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll(),
        |list, row| {
            let question = state.question_for(row.batch);
            list.child(row_view(transfers, row, question, t))
        },
    );
    Some(
        div()
            .flex_none()
            .max_h(px(MAX_HEIGHT))
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(t.hairline)
            .child(header)
            .child(list)
            .into_any_element(),
    )
}

fn row_view(
    transfers: &Entity<Transfers>,
    row: &Row,
    question: Option<&Question>,
    t: Theme,
) -> AnyElement {
    let batch = row.batch;
    let detail = match (&row.progress, question) {
        (_, Some(_)) => "Waiting for an answer".to_owned(),
        (Some(p), None) => transfers::detail(p),
        (None, None) => "Waiting\u{2026}".to_owned(),
    };
    let pct = row
        .progress
        .as_ref()
        .map_or(0, |p| files_text::percent(p.done, p.total));
    let cancel = transfers.clone();
    let text = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(
            div()
                .truncate()
                .child(SharedString::from(row.label.clone())),
        )
        .child(
            div().h(px(3.)).rounded(px(2.)).bg(t.row_active).child(
                div()
                    .h_full()
                    .rounded(px(2.))
                    .bg(t.accent)
                    .w(gpui::relative(pct as f32 / 100.0)),
            ),
        )
        .child(
            div()
                .truncate()
                .text_size(px(11.))
                .text_color(t.text_on(Text::Secondary, Surface::TERMINAL))
                .child(SharedString::from(detail)),
        )
        .child(
            div()
                .id(("transfer-route", batch as usize))
                .truncate()
                .text_size(px(11.))
                .text_color(t.text_on(Text::Secondary, Surface::TERMINAL))
                .hint(row.route.clone(), &t)
                .child(SharedString::from(row.route.clone())),
        );
    let top = div().flex().items_center().gap(px(10.)).child(text).child(
        action(
            ("transfer-cancel", batch as usize),
            "Cancel",
            false,
            &t,
            Surface::TERMINAL,
        )
        .on_click(move |_, _, cx| cancel.update(cx, |t, _| t.cancel(batch))),
    );
    div()
        .px(px(12.))
        .py(px(4.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .text_size(px(12.))
        .child(top)
        .when_some(question, |el, q| {
            el.child(conflict_prompt(transfers, row, q, t, Ground::Terminal))
        })
        .into_any_element()
}

/// What a name conflict is drawn on: its warning tint on `ground`, and on the terminal also
/// over the Files panel's upload tint while files from Finder are dragged over it.
fn conflict_surfaces(ground: Ground) -> &'static [Surface] {
    const TERMINAL: [Surface; 2] = [
        Surface::on(Ground::Terminal, Fill::TransferConflict),
        Surface::on(Ground::Terminal, Fill::UploadConflict),
    ];
    const POPUP: [Surface; 1] = [Surface::on(Ground::Popup, Fill::TransferConflict)];
    const WINDOW: [Surface; 1] = [Surface::on(Ground::Window, Fill::TransferConflict)];
    match ground {
        Ground::Terminal => &TERMINAL,
        Ground::Popup => &POPUP,
        Ground::Window => &WINDOW,
    }
}

/// The conflict's words and "for the rest", on each of its surfaces.
fn conflict_word(t: &Theme, ground: Ground) -> gpui::Hsla {
    t.text_on_each(Text::Main, conflict_surfaces(ground))
}

/// A plain button's word on the conflict: on each of its surfaces and their hover fills.
fn conflict_button_word(t: &Theme, ground: Ground) -> gpui::Hsla {
    let pointed = conflict_surfaces(ground)
        .iter()
        .map(|s| Surface::on(s.ground, s.fill.hovered().unwrap_or(s.fill)));
    let all: Vec<Surface> = conflict_surfaces(ground)
        .iter()
        .copied()
        .chain(pointed)
        .collect();
    t.text_on_each(Text::Main, &all)
}

/// A name that is taken: Skip, Keep both (its hover names the copy's new name) or Replace, and
/// "for the rest" when more of the batch could clash. Reused by both inline transfer rows and
/// the shell's modal conflict sheet.
pub fn conflict_prompt(
    transfers: &Entity<Transfers>,
    row: &Row,
    q: &Question,
    t: Theme,
    ground: Ground,
) -> AnyElement {
    let surface = Surface::on(ground, Fill::TransferConflict);
    let batch = row.batch;
    let choose = |id: &'static str, text: &'static str, choice: Conflict, primary: bool| {
        let transfers = transfers.clone();
        action((id, batch as usize), text, primary, &t, surface)
            .when(!primary, |el| {
                el.text_color(conflict_button_word(&t, ground))
            })
            .on_click(move |_, _, cx| transfers.update(cx, |t, cx| t.answer(batch, choice, cx)))
    };
    let what = if q.is_dir { "folder" } else { "file" };
    let buttons = div()
        .flex()
        .flex_wrap()
        .gap(px(6.))
        .child(choose("transfer-skip", "Skip", Conflict::Skip, false))
        .child(
            choose("transfer-keep-both", "Keep both", Conflict::KeepBoth, false).hint(
                format!("Saves the copy as \u{201c}{}\u{201d}", q.keep_both),
                &t,
            ),
        )
        .child(choose(
            "transfer-replace",
            "Replace",
            Conflict::Replace,
            true,
        ));
    let rest = row.many.then(|| {
        let (transfers, on) = (transfers.clone(), row.rest);
        div()
            .id(("transfer-rest", batch as usize))
            .flex()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .text_size(px(11.))
            .text_color(conflict_word(&t, ground))
            .switch("For the rest", on)
            .on_click(move |_, _, cx| transfers.update(cx, |t, cx| t.toggle_rest(batch, cx)))
            .child(tick_box(on, 12., &t, conflict_surfaces(ground)))
            .child("for the rest")
    });
    div()
        .p(px(8.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .rounded(px(7.))
        .bg(t.layer(surface.fill))
        .child(
            div()
                .text_color(conflict_word(&t, ground))
                .child(SharedString::from(format!(
                    "A {what} named \u{201c}{}\u{201d} is already there",
                    q.name
                ))),
        )
        .child(buttons)
        .children(rest)
        .into_any_element()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::theme::surface::{Mark, Status};
    use crate::theme::tests::{every_look, ratio_on};

    #[test]
    fn a_name_conflict_holds_on_its_tint_and_under_the_upload_tint() {
        for t in every_look() {
            for ground in [Ground::Terminal, Ground::Popup] {
                let edge = t.mark_on_each(Mark::Status(Status::Accent), conflict_surfaces(ground));
                for &on in conflict_surfaces(ground) {
                    let pointed = Surface::on(on.ground, on.fill.hovered().unwrap());
                    for (color, floor, under) in [
                        (conflict_word(&t, ground), 4.5, on),
                        (conflict_button_word(&t, ground), 4.5, on),
                        (conflict_button_word(&t, ground), 4.5, pointed),
                        (edge, 3.0, on),
                    ] {
                        let r = ratio_on(&t, color, under);
                        assert!(r >= floor, "{:?} {under:?}: {r:.2}", t.look());
                    }
                }
            }
        }
    }
}
