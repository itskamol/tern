//! Activity, Alert, and Decision on the window (ADR 0002). [`crate::messages`] decides where a
//! message goes and [`crate::decisions`] owns the FIFO Decision queue; this file raises messages,
//! schedules wake-ups, and draws the Decision card and Activity list.

use crate::theme::surface::{Status, Surface, Text};

use std::time::{Instant, SystemTime};

use gpui::prelude::FluentBuilder;
use gpui::{
    Anchor, AnyElement, App, Context, Entity, InteractiveElement, IntoElement, MouseDownEvent,
    ParentElement, Pixels, Point, SharedString, StatefulInteractiveElement, Styled, Subscription,
    Task, Window, anchored, deferred, div, point, px,
};

#[path = "shell_decision_card.rs"]
mod decision_card;
#[path = "shell_toast.rs"]
mod toast;

use decision_card::ChoiceCard;
pub(crate) use toast::{Alert, CubicBezier};

use super::Shell;
use crate::activity_log::{ActivityLog, LogEvent};
use crate::clipboard::Answer;
use crate::decision_center::{DecisionCenter, DecisionKind};
use crate::decisions::{DecisionChoice, DecisionId};
use crate::messages::{Place, SHOWN_FOR, Work};
use crate::session::Session;
use crate::theme::{SPACE_SM, TITLEBAR_HEIGHT};

const CLIPBOARD_ONCE: &str = "once";
const CLIPBOARD_ALWAYS: &str = "always";
const CLIPBOARD_DENY: &str = "deny";

/// Whether the Activity list is open. A press outside it closes it before the titlebar button
/// hears the same press, so the button is told which press that was and does not reopen it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum ListState {
    #[default]
    Closed,
    Open,
    ClosedBy(Point<Pixels>),
    /// The button's own press closed it; the click that follows must not reopen it.
    Swallow,
}

impl ListState {
    fn pressed_outside(self, at: Point<Pixels>) -> Self {
        match self {
            Self::Open => Self::ClosedBy(at),
            other => other,
        }
    }

    fn button_down(self, at: Point<Pixels>) -> Self {
        match self {
            Self::ClosedBy(by) if by == at => Self::Swallow,
            other => other,
        }
    }

    fn button_click(self) -> Self {
        match self {
            Self::Open | Self::Swallow => Self::Closed,
            Self::Closed | Self::ClosedBy(_) => Self::Open,
        }
    }
}

fn clipboard_choices() -> Vec<DecisionChoice> {
    vec![
        DecisionChoice::primary(CLIPBOARD_ONCE, "Allow once"),
        DecisionChoice::secondary(CLIPBOARD_ALWAYS, "Always for this host"),
        DecisionChoice::secondary(CLIPBOARD_DENY, "Deny"),
    ]
}

#[derive(Debug, Default)]
pub(super) struct ActivityUi {
    /// The snackbar an Alert shows as; nothing outside this module can show one.
    snackbars: toast::Snackbars,
    /// Which Decision currently has its full multi-line command expanded.
    expanded_decision: Option<DecisionId>,
    list_state: ListState,
    /// The one wake-up for when the newest Activity's time is up; a newer one replaces it.
    wake: Option<Task<()>>,
    /// This window's view of the app-owned [`ActivityLog`].
    _subs: Vec<Subscription>,
}

impl Shell {
    /// Watches the app-owned [`ActivityLog`]: it repaints with the log and shows what is raised
    /// from now on. What was raised while no window was open is in the list, not replayed.
    pub(super) fn attach_activity_log(&mut self, cx: &mut Context<Self>) {
        let log = ActivityLog::global(cx);
        self.activity._subs = vec![
            cx.observe(&log, |_, _, cx| cx.notify()),
            cx.subscribe(&log, |s, _, event: &LogEvent, cx| match event {
                LogEvent::Activity => s.wake_when_activity_ends(cx),
                LogEvent::Failure(text) => s.show_snackbar(Alert::failure(text.clone()), cx),
            }),
        ];
        if log.read(cx).showing(Instant::now(), true).is_some() {
            self.wake_when_activity_ends(cx);
        }
    }

    /// Only the newest Activity shows, so only its time needs a repaint: replacing the task
    /// drops the older wait.
    fn wake_when_activity_ends(&mut self, cx: &mut Context<Self>) {
        self.activity.wake = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHOWN_FOR).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        }));
    }

    /// An Activity: "Copied 3 files", "Synced". Quiet, in the status line or the titlebar.
    /// Forwards to the [`ActivityLog`].
    pub(crate) fn activity(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        ActivityLog::global(cx).update(cx, |log, cx| log.activity(text, cx));
    }

    /// Work in progress shown as an Activity ("Downloading\u{2026}"), replaced in place until
    /// [`Self::end_progress_activity`].
    pub(crate) fn progress_activity(
        &mut self,
        work: Work,
        text: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        ActivityLog::global(cx).update(cx, |log, cx| log.set_progress(work, text, cx));
    }

    pub(crate) fn end_progress_activity(&mut self, work: Work, cx: &mut Context<Self>) {
        ActivityLog::global(cx).update(cx, |log, cx| log.end_progress(work, cx));
    }

    /// An Alert for something that did not work, with no action.
    pub(crate) fn alert_failed(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text: SharedString = text.into();
        ActivityLog::global(cx).update(cx, |log, cx| log.alert_failed(text.to_string(), cx));
    }

    /// An Alert: a failure, or a message with one action. The snackbar, kept in the list too.
    /// Its action needs this window, so the log is only told to keep the entry.
    pub(crate) fn alert(&mut self, alert: Alert, cx: &mut Context<Self>) {
        ActivityLog::global(cx).update(cx, |log, cx| {
            log.keep_alert(alert.text(), alert.has_action(), alert.failed(), cx);
        });
        self.show_snackbar(alert, cx);
    }

    /// The status line is drawn: the setting is on, Settings is closed and a Tab with a Session
    /// is in front.
    pub(super) fn status_line_showing(&self) -> bool {
        self.settings.show_status_line
            && !self.in_settings()
            && self.tabs.active_tab().and_then(|t| t.session()).is_some()
    }

    /// The Activity on screen now and where it goes.
    fn activity_now(&self, cx: &App) -> Option<(Place, SharedString)> {
        let status_line = self.status_line_showing();
        ActivityLog::global(cx)
            .read(cx)
            .showing(Instant::now(), status_line)
            .map(|(place, text)| (place, SharedString::from(text.to_owned())))
    }

    /// A session holds a clipboard write (the setting is Ask): its Decision waits in line. A
    /// second write from the same session replaces the held text, not the question.
    pub(super) fn ask_clipboard(
        &mut self,
        session: &Entity<Session>,
        chars: usize,
        cx: &mut Context<Self>,
    ) {
        let weak = session.downgrade();
        let who = session.read(cx).label();
        let question = crate::clipboard::question(&who, chars);
        DecisionCenter::global(cx).update(cx, |d, cx| {
            d.enqueue_clipboard(weak, who, question, clipboard_choices(), cx);
        });
    }

    /// The person clicked one of the front Decision's choices. Late or mismatched clicks are
    /// ignored by [`DecisionQueue::answer`].
    fn answer_decision(&mut self, id: DecisionId, choice: &str, cx: &mut Context<Self>) {
        if self.activity.expanded_decision == Some(id) {
            self.activity.expanded_decision = None;
        }
        let resolved = DecisionCenter::global(cx).update(cx, |d, cx| d.answer(id, choice, cx));
        if let Some(DecisionKind::Clipboard { session, .. }) = resolved {
            let answer = match choice {
                CLIPBOARD_ONCE => Some(Answer::Once),
                CLIPBOARD_ALWAYS => Some(Answer::Always),
                CLIPBOARD_DENY => Some(Answer::Deny),
                _ => None,
            };
            if let (Some(answer), Some(session)) = (answer, session.upgrade()) {
                session.update(cx, |s, cx| s.answer_clipboard(answer, cx));
            }
        }
        cx.notify();
    }

    /// Drops the clipboard Decisions of `alias`'s sessions: their writes went through or are gone.
    /// Non-clipboard Decisions for `alias` stay queued.
    pub(super) fn forget_decisions_of(&mut self, alias: &str, cx: &mut Context<Self>) {
        DecisionCenter::global(cx).update(cx, |d, cx| d.forget_clipboard_of(alias, cx));
    }

    /// The front Decision's card: either the contextual `Unlock Vault` card or a click-only choice
    /// card rendered by `shell_decision_card.rs`.
    fn decision_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let decisions = DecisionCenter::try_global(cx)?;
        let front = decisions.update(cx, |d, cx| d.front_snapshot(Instant::now(), cx))?;
        if let DecisionKind::AgentVaultUnlock { caller, host } = front.kind {
            return self.render_agent_vault_unlock_card(
                &caller,
                &host,
                front.position,
                front.remaining_secs,
                window,
                cx,
            );
        }
        let question = match front.kind {
            DecisionKind::Clipboard { session, who } => {
                let chars = session
                    .upgrade()
                    .and_then(|s| s.read(cx).clipboard_waiting())?;
                crate::clipboard::question(&who, chars)
            }
            DecisionKind::AgentApproval { .. } | DecisionKind::AgentVaultUnlock { .. } => {
                front.prompt.question
            }
        };
        let card = ChoiceCard {
            id: front.id,
            queue_label: front.position.label(),
            urgent: front.remaining_secs.is_some_and(|s| s <= 10),
            countdown: front.remaining_secs.map(|s| format!("{s}s")),
            question,
            details: front.prompt.details,
            command: front.prompt.command,
            full_command: front.prompt.full_command,
            footnote: front.prompt.footnote,
            choices: front.prompt.choices,
        };
        Some(self.render_choice_decision_card(card, cx))
    }

    /// The top right under the titlebar: the front Decision card, then the snackbar under it, so
    /// neither covers the other.
    pub(super) fn render_top_right(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let decision = self.decision_card(window, cx);
        let snackbar = self.render_snackbar(window, cx);
        if decision.is_none() && snackbar.is_none() {
            return None;
        }
        Some(
            deferred(
                anchored()
                    .position(point(px(0.), px(TITLEBAR_HEIGHT)))
                    .child(
                        div()
                            .w(window.viewport_size().width)
                            .p(px(SPACE_SM))
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap(px(SPACE_SM))
                            .children(decision)
                            .children(snackbar),
                    ),
            )
            .priority(3)
            .into_any_element(),
        )
    }

    /// The Activity on screen now, for the status line and for the titlebar: at most one is set.
    pub(crate) fn activity_slots(&self, cx: &App) -> (Option<SharedString>, Option<SharedString>) {
        match self.activity_now(cx) {
            Some((Place::StatusLine, text)) => (Some(text), None),
            Some((Place::Titlebar, text)) => (None, Some(text)),
            Some((Place::Snackbar | Place::Card, _)) | None => (None, None),
        }
    }

    #[cfg(test)]
    pub(crate) fn snackbar_text(&self) -> Option<&str> {
        self.activity.snackbars.showing_text()
    }

    /// The snackbar on show has started to leave.
    #[cfg(test)]
    pub(crate) fn snackbar_is_leaving(&mut self) -> bool {
        self.activity.snackbars.showing_is_leaving()
    }

    /// Presses the action of the snackbar on show, as its click does; false when it has none.
    #[cfg(test)]
    pub(crate) fn trigger_snackbar_action(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(run) = self.activity.snackbars.showing_action() else {
            return false;
        };
        self.press_snackbar_action(&run, window, cx);
        true
    }

    pub(super) fn activity_list_open(&self) -> bool {
        self.activity.list_state == ListState::Open
    }

    /// The titlebar button's press, heard after the list's own outside-press handler.
    pub(crate) fn activity_button_down(&mut self, e: &MouseDownEvent) {
        self.activity.list_state = self.activity.list_state.button_down(e.position);
    }

    pub(crate) fn toggle_activity_list(&mut self, cx: &mut Context<Self>) {
        self.activity.list_state = self.activity.list_state.button_click();
        cx.notify();
    }

    /// Escape closes the list; returns whether it was open.
    pub(super) fn close_activity_list(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.activity_list_open();
        if open {
            self.activity.list_state = ListState::Closed;
            cx.notify();
        }
        open
    }

    /// The Activity list under the titlebar's right end, newest first. Card, rows and header are
    /// tern's port forwards popover's (340 wide, 6 inset, 12 radius, 13 pt; rows 8 × 6 with a
    /// 7 radius and 10 gap; an 11 pt muted header); its height is the Files tab's source
    /// menu's (320). The time is the status line's 11 pt.
    pub(super) fn render_activity_list(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.activity_list_open() {
            return None;
        }
        let t = self.theme;
        let now = SystemTime::now();
        let log = ActivityLog::global(cx);
        let entries = log.read(cx).entries();
        let empty = entries.len() == 0;
        let rows = entries.rev().enumerate().map(|(ix, e)| {
            div()
                .id(("activity-row", ix))
                .px(px(8.))
                .py(px(6.))
                .rounded(px(7.))
                .flex()
                .items_start()
                .gap(px(10.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(e.failed, |el| {
                            el.text_color(t.text_on(Text::Plain(Status::Danger), Surface::POPUP))
                        })
                        .child(SharedString::from(e.text.clone())),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(t.text_on(Text::Muted, Surface::POPUP))
                        .child(SharedString::from(crate::files_text::modified(e.at, now))),
                )
        });
        let card = div()
            .id("activity-list")
            .occlude()
            .w(px(340.))
            .max_h(px(320.))
            .overflow_y_scroll()
            .p(px(6.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .rounded(px(12.))
            .border_1()
            .border_color(t.border)
            .bg(t.popup)
            .shadow_lg()
            .text_size(px(13.))
            .text_color(t.text_on(Text::Main, Surface::POPUP))
            .on_mouse_down_out(cx.listener(|s, e: &MouseDownEvent, _, cx| {
                s.activity.list_state = s.activity.list_state.pressed_outside(e.position);
                cx.notify();
            }))
            .child(
                div()
                    .px(px(8.))
                    .py(px(4.))
                    .text_size(px(11.))
                    .text_color(t.text_on(Text::Muted, Surface::POPUP))
                    .child("Activity"),
            )
            .when(empty, |el| {
                el.child(
                    div()
                        .px(px(8.))
                        .py(px(6.))
                        .text_color(t.text_on(Text::Muted, Surface::POPUP))
                        .child("Nothing yet"),
                )
            })
            .children(rows);
        let right = window.viewport_size().width - px(SPACE_SM);
        Some(
            deferred(
                anchored()
                    .anchor(Anchor::TopRight)
                    .position(point(right, px(TITLEBAR_HEIGHT)))
                    .snap_to_window_with_margin(px(SPACE_SM))
                    .child(card),
            )
            .priority(2)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::Arc;

    use gpui::TestApp;

    use super::*;
    use crate::agents::attention::{AgentAttention, AttentionCue};
    use crate::agents::coordinator::AgentCoordinator;
    use crate::keeper::Keeper;
    use crate::keymap::Keymap;
    use crate::messages::Kind;
    use crate::platform::SshRuntime;
    use crate::saved_connections::SavedConnections;
    use crate::shell::open_main_window_with;
    use crate::shell::testing::TestShell;
    use crate::tabs_store::DiskTabs;

    #[derive(Debug)]
    struct Silent;
    impl AgentAttention for Silent {
        fn is_app_active(&self) -> bool {
            true
        }
        fn alert_background(&self, _: &AttentionCue) {}
    }

    /// A click on the titlebar button: its press, then the click.
    fn button(list: ListState, at: Point<Pixels>) -> ListState {
        list.button_down(at).button_click()
    }

    #[test]
    fn the_button_opens_the_list_and_closes_it_again() {
        let at = point(px(880.), px(20.));
        let open = button(ListState::Closed, at);
        assert_eq!(open, ListState::Open);
        // The press on the button is outside the list: the list hears it first.
        assert_eq!(button(open.pressed_outside(at), at), ListState::Closed);
    }

    #[test]
    fn a_press_elsewhere_closes_the_list_and_the_next_button_click_opens_it() {
        let closed = ListState::Open.pressed_outside(point(px(300.), px(300.)));
        assert_eq!(button(closed, point(px(880.), px(20.))), ListState::Open);
    }

    #[test]
    fn a_press_outside_a_closed_list_changes_nothing() {
        let at = point(px(300.), px(300.));
        assert_eq!(ListState::Closed.pressed_outside(at), ListState::Closed);
    }

    #[test]
    fn alert_raised_with_no_window_is_kept_in_list_and_not_replayed_as_snackbar() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = TestApp::new();
        let log = app.update(|cx| {
            SshRuntime::install(cx).unwrap();
            cx.set_global(Keymap::load(dir.path()));
            Keeper::install_at(dir.path().join("vault.age"), cx);
            let log = ActivityLog::install(cx);
            SavedConnections::install(Some(dir.path().to_path_buf()), cx);
            crate::sync_module::SyncModule::install(Some(dir.path().to_path_buf()), cx);
            crate::updates::Updates::install_with(
                Some(dir.path().to_path_buf()),
                crate::updates::fake::Fake::new(),
                cx,
            );
            let decisions = DecisionCenter::install(cx);
            AgentCoordinator::install_for_test(
                dir.path().to_path_buf(),
                None,
                decisions,
                Arc::new(Silent),
                false,
                cx,
            );
            log
        });

        // Raise an Alert while no window is open.
        app.update(|cx| log.update(cx, |l, cx| l.alert_failed("Sync failed", cx)));
        app.run_until_parked();

        // Open the main window afterwards: the Alert stays in the list and is not replayed.
        let window = app.update(|cx| {
            open_main_window_with(
                cx,
                Some(dir.path().to_path_buf()),
                Box::new(DiskTabs::new(Some(dir.path().to_path_buf()))),
                TestShell::outside(dir.path()),
            )
            .unwrap()
        });
        app.run_until_parked();

        let kept: Vec<(Kind, String, bool)> = app.read(|cx| {
            log.read(cx)
                .entries()
                .map(|e| (e.kind, e.text.clone(), e.failed))
                .collect()
        });
        assert_eq!(kept, [(Kind::Alert, "Sync failed".to_owned(), true)]);
        assert_eq!(
            app.read(|cx| window.read(cx).unwrap().snackbar_text().map(str::to_owned)),
            None
        );

        // An Alert raised while the window IS open shows as a snackbar as today.
        app.update(|cx| log.update(cx, |l, cx| l.alert_failed("Connection refused", cx)));
        app.run_until_parked();

        assert_eq!(
            app.read(|cx| window.read(cx).unwrap().snackbar_text().map(str::to_owned)),
            Some("Connection refused".to_owned())
        );
    }
}
