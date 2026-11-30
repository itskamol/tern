//! The window's side of updates: it decides whether the daily check runs, starts the install at
//! quit, draws the state [`Updates`] holds and offers "Restart now". The sequence itself is app
//! owned.

use gpui::{App, Context};

use super::{Alert, Shell};
use crate::update_feed::Feed;
use crate::update_outcome::Outcome;
use crate::updates::{CURRENT, UpdateEvent, Updates};

/// The Alert for how a check ended; "Restart now" and "Download" go with the outcomes that have
/// something to do next.
fn outcome_alert(outcome: &Outcome) -> Alert {
    let text = outcome.message(CURRENT);
    let toast = match outcome {
        Outcome::Failed(_) => Alert::failure(text),
        _ => Alert::new(text),
    };
    if outcome.restarts() {
        return toast
            .staying(20)
            .action("Restart now", |s, _, cx| s.restart_to_update(cx));
    }
    match outcome.download_url() {
        Some(url) => {
            let url = url.to_string();
            toast.action("Download", move |_, _, cx| cx.open_url(&url))
        }
        None => toast,
    }
}

impl Shell {
    /// Watches [`Updates`]: repaints with it and shows the snackbar for an outcome with an
    /// action. Also hands a staged update to the swap helper when tern quits, whatever closed.
    pub(super) fn attach_updates(&mut self, cx: &mut Context<Self>) {
        let updates = Updates::global(cx);
        self.update_subs = vec![
            cx.observe(&updates, |_, _, cx| cx.notify()),
            cx.subscribe(&updates, |s, _, event: &UpdateEvent, cx| match event {
                UpdateEvent::Announce(outcome) => s.show_snackbar(outcome_alert(outcome), cx),
            }),
        ];
        cx.on_app_quit(|_, cx| {
            // Failures are logged inside; tern is quitting either way.
            let _ = Updates::global(cx).update(cx, |u, _| u.install_staged());
            async {}
        })
        .detach();
    }

    /// Runs the daily check when the setting allows it and it is due. A test feed
    /// (`TERN_UPDATE_FEED`) is checked on every launch, also from a debug build. Quiet unless it
    /// finds something.
    pub(crate) fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        let Some(feed) = Feed::get() else { return };
        // Debug builds are test instances, started many times a day; they call GitHub never.
        if (cfg!(debug_assertions) && !feed.is_custom()) || !self.settings.check_for_updates {
            return;
        }
        Updates::global(cx).update(cx, |u, cx| u.daily_check(feed.is_custom(), cx));
    }

    /// "Check for Updates…": checks now, whether or not the daily check is on or due, and says
    /// how it went.
    pub(crate) fn check_now(&mut self, cx: &mut Context<Self>) {
        Updates::global(cx).update(cx, |u, cx| u.check_now(cx));
    }

    /// Whether a check is running; the menu item and the Settings button are off meanwhile.
    pub(crate) fn update_check_running(&self, cx: &App) -> bool {
        Updates::global(cx).read(cx).running()
    }

    /// What the Version row says about the last check.
    pub(super) fn update_row_text(&self, cx: &App) -> String {
        Updates::global(cx).read(cx).row_text()
    }

    /// A downloaded update waits to be installed.
    pub(super) fn update_waiting(&self, cx: &App) -> bool {
        Updates::global(cx).read(cx).waiting().is_some()
    }

    /// Installs the waiting update and quits; tern opens again as the new version.
    pub(super) fn restart_to_update(&mut self, cx: &mut Context<Self>) {
        match Updates::global(cx).update(cx, |u, _| u.install_staged()) {
            Ok(true) => cx.quit(),
            Ok(false) => {}
            Err(e) => self.alert_failed(format!("Could not update: {e}"), cx),
        }
    }
}
