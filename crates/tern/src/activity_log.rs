//! App-global Activity log (ADR 0002): the list of Activity and Alerts, and the Activity on
//! screen now ([`Messages`]).
//!
//! Lives at the `App` level, beside the Agent coordinator and the Decision center, so anything
//! with the app's context can raise a message and nothing is lost while no window is open. The
//! window observes this entity and draws it: status line, titlebar, snackbar, list. An Alert
//! raised with no window stays in the list; the window shows a snackbar only for what is raised
//! while it listens, so a window that opens later does not replay old failures.

use std::time::{Instant, SystemTime};

use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Global};

use crate::messages::{Entry, Kind, Messages, Place, Work};

/// What an open window must show at once; the list itself is read from the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogEvent {
    /// A new Activity: its time on screen starts now.
    Activity,
    /// An Alert for something that did not work, with no action: the window shows its snackbar.
    Failure(String),
}

struct GlobalActivityLog(Entity<ActivityLog>);
impl Global for GlobalActivityLog {}

/// The Activity list and the Activity on screen now.
#[derive(Debug, Default)]
pub struct ActivityLog {
    messages: Messages,
}

impl EventEmitter<LogEvent> for ActivityLog {}

impl ActivityLog {
    /// Installs the single app-global [`ActivityLog`] and returns its entity handle.
    pub fn install(cx: &mut App) -> Entity<Self> {
        let entity = cx.new(|_| Self::default());
        cx.set_global(GlobalActivityLog(entity.clone()));
        entity
    }

    #[must_use]
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalActivityLog>().0.clone()
    }

    #[must_use]
    pub fn try_global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalActivityLog>().map(|g| g.0.clone())
    }

    /// Raises something in the log when the app has one, from code that has only the app's
    /// context: the one way for a module that may run with no window.
    pub fn raise(cx: &mut App, raise: impl FnOnce(&mut Self, &mut Context<Self>)) {
        if let Some(log) = Self::try_global(cx) {
            log.update(cx, raise);
        }
    }

    /// An Activity: "Copied 3 files", "Synced". Quiet, in the status line or the titlebar.
    pub fn activity(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.keep(Kind::Activity, text, false, false);
        cx.emit(LogEvent::Activity);
        cx.notify();
    }

    /// An Alert for something that did not work, with no action. An open window shows it as a
    /// snackbar; with none, it waits in the list.
    pub fn alert_failed(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        let text = text.into();
        self.keep(Kind::Alert, text.clone(), false, true);
        cx.emit(LogEvent::Failure(text));
        cx.notify();
    }

    /// Keeps an Alert the window shows itself, because its action needs the window: only the
    /// list entry is made here.
    pub fn keep_alert(
        &mut self,
        text: impl Into<String>,
        has_action: bool,
        failed: bool,
        cx: &mut Context<Self>,
    ) {
        self.keep(Kind::Alert, text, has_action, failed);
        cx.notify();
    }

    /// Keeps a newly enqueued Decision's question in the list.
    pub fn keep_decision(&mut self, question: impl Into<String>, cx: &mut Context<Self>) {
        self.keep(Kind::Decision, question, false, false);
        cx.notify();
    }

    /// Work in progress shown as an Activity ("Downloading\u{2026}"), replaced in place until
    /// [`Self::end_progress`]. Observers are told only when what shows changed.
    pub fn set_progress(&mut self, work: Work, text: impl Into<String>, cx: &mut Context<Self>) {
        if self.messages.set_progress(work, text) {
            cx.notify();
        }
    }

    pub fn end_progress(&mut self, work: Work, cx: &mut Context<Self>) {
        if self.messages.end_progress(work) {
            cx.notify();
        }
    }

    /// The list, oldest first.
    pub fn entries(&self) -> impl DoubleEndedIterator<Item = &Entry> + ExactSizeIterator {
        self.messages.list()
    }

    /// The Activity on screen at `now` and where it goes.
    #[must_use]
    pub fn showing(&self, now: Instant, status_line: bool) -> Option<(Place, &str)> {
        self.messages.showing(now, status_line)
    }

    fn keep(&mut self, kind: Kind, text: impl Into<String>, has_action: bool, failed: bool) {
        self.messages.raise(
            kind,
            text,
            has_action,
            failed,
            SystemTime::now(),
            Instant::now(),
        );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::disallowed_methods)]
    use gpui::TestApp;

    use super::*;

    #[test]
    fn an_activity_and_an_alert_raised_with_no_window_are_read_back_from_the_list() {
        let mut app = TestApp::new();
        let log = app.update(ActivityLog::install);
        app.update(|cx| {
            ActivityLog::global(cx).update(cx, |l, cx| {
                l.activity("Copied 3 files", cx);
                l.alert_failed("Could not open web-01", cx);
            });
        });
        let kept: Vec<_> = app.read(|cx| {
            log.read(cx)
                .entries()
                .map(|e| (e.kind, e.text.clone(), e.failed))
                .collect()
        });
        assert_eq!(
            kept,
            [
                (Kind::Activity, "Copied 3 files".to_owned(), false),
                (Kind::Alert, "Could not open web-01".to_owned(), true),
            ]
        );
    }

    #[test]
    fn an_activity_raised_with_no_window_is_the_one_on_screen_when_a_window_looks() {
        let mut app = TestApp::new();
        let log = app.update(ActivityLog::install);
        app.update(|cx| log.update(cx, |l, cx| l.activity("Synced", cx)));
        let shown = app.read(|cx| {
            log.read(cx)
                .showing(Instant::now(), true)
                .map(|(place, text)| (place, text.to_owned()))
        });
        assert_eq!(shown, Some((Place::StatusLine, "Synced".to_owned())));
    }
}
