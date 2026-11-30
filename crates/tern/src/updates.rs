//! The app-owned update sequence: check → download → stage → install, with the state it needs:
//! whether a check runs, how the last one ended, the staged update, the daily stamp, and the
//! once-only install.
//!
//! One entity in an app global, beside the Activity log, so the sequence runs and reports with
//! no window. What it does is reported through the [`ActivityLog`]; an open window draws its
//! state, offers "Restart now", and shows the snackbar for an outcome with an action
//! ([`UpdateEvent`]). What starts the install at quit and the daily check stays with the
//! window. The network, the download and the swap sit behind [`Steps`], so tests fake them.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Global};

use crate::activity_log::ActivityLog;
use crate::messages::{Kind, Work};
use crate::update_feed::{Live, due, last_check, now_secs, write_stamp};
use crate::update_outcome::{CheckState, Found, Outcome, Trouble, reason, version_row};

/// The running version.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// A downloaded, checked update, ready to be swapped in.
pub trait Installable: std::fmt::Debug + Send {
    fn version(&self) -> &str;

    /// Hands the update to the swap helper, which runs once this process has exited.
    ///
    /// # Errors
    /// The helper could not be started.
    fn install(&self) -> Result<(), String>;
}

/// What the sequence needs from outside: the feed, the download and (through
/// [`Installable`]) the install. The real ones are [`Live`].
pub trait Steps: std::fmt::Debug + Send + Sync {
    /// Whether this build knows where releases come from.
    fn has_feed(&self) -> bool;

    /// Asks the feed for a release newer than the running one. Blocking; runs on the
    /// background executor.
    ///
    /// # Errors
    /// Why the feed could not be read.
    fn check(&self) -> Result<Option<Found>, Trouble>;

    /// Downloads and checks `found`; `None` when this build cannot install it by itself or a
    /// step failed. Blocking; runs on the background executor.
    fn stage(&self, found: &Found) -> Option<Box<dyn Installable>>;
}

/// What an open window must do for an outcome the log cannot show on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateEvent {
    /// An outcome with something to click ("Restart now", "Download"): the window shows its
    /// snackbar. The list entry is already kept.
    Announce(Outcome),
}

struct GlobalUpdates(Entity<Updates>);
impl Global for GlobalUpdates {}

/// The update check, the staged update and the daily stamp.
#[derive(Debug)]
pub struct Updates {
    steps: Arc<dyn Steps>,
    config_dir: Option<PathBuf>,
    check: CheckState,
    staged: Option<Box<dyn Installable>>,
}

impl EventEmitter<UpdateEvent> for Updates {}

impl Updates {
    /// Installs the single app-global [`Updates`] over the real feed. `config_dir` holds the
    /// daily stamp. Needs the [`ActivityLog`] installed first.
    pub fn install(config_dir: Option<PathBuf>, cx: &mut App) -> Entity<Self> {
        Self::install_with(config_dir, Arc::new(Live::new()), cx)
    }

    pub fn install_with(
        config_dir: Option<PathBuf>,
        steps: Arc<dyn Steps>,
        cx: &mut App,
    ) -> Entity<Self> {
        let entity = cx.new(|_| Self {
            steps,
            config_dir,
            check: CheckState::default(),
            staged: None,
        });
        cx.set_global(GlobalUpdates(entity.clone()));
        entity
    }

    #[must_use]
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalUpdates>().0.clone()
    }

    /// Whether a check runs.
    #[must_use]
    pub fn running(&self) -> bool {
        self.check.running()
    }

    /// The version a downloaded update brings, while one waits to be installed.
    #[must_use]
    pub fn waiting(&self) -> Option<&str> {
        self.staged.as_deref().map(Installable::version)
    }

    /// What the Version row says about the last check.
    #[must_use]
    pub fn row_text(&self) -> String {
        version_row(CURRENT, self.check.shown(), self.waiting())
    }

    /// "Check for Updates…": checks now, whether or not the daily check is on or due, and says
    /// how it went. Does nothing new while a check runs.
    pub fn check_now(&mut self, cx: &mut Context<Self>) {
        self.start(true, cx);
    }

    /// The daily check, once the window has decided it may run: quiet unless it finds something
    /// to act on. It runs when no check was made in the last day, or at once with
    /// `every_launch` (a test feed). Does nothing without a configuration folder to keep the
    /// stamp in.
    pub fn daily_check(&mut self, every_launch: bool, cx: &mut Context<Self>) {
        let Some(dir) = self.config_dir.as_deref() else {
            return;
        };
        if !self.steps.has_feed() || !(every_launch || due(last_check(dir), now_secs())) {
            return;
        }
        self.start(false, cx);
    }

    /// Hands the staged update to the swap helper, once: it is taken first, so a second call
    /// (a second click, a quit after "Restart now") finds nothing. `Ok(false)` when none waits.
    ///
    /// # Errors
    /// The swap helper could not be started.
    pub fn install_staged(&mut self) -> Result<bool, String> {
        let Some(staged) = self.staged.take() else {
            return Ok(false);
        };
        staged.install().map(|()| true).inspect_err(|e| {
            tracing::warn!(error = %e, "update_install_failed");
        })
    }

    /// `manual` checks show their progress and every result; the daily one only what is found.
    fn start(&mut self, manual: bool, cx: &mut Context<Self>) {
        if !self.check.begin() {
            return;
        }
        if !self.steps.has_feed() {
            let failed = Outcome::Failed("this build has no update feed".into());
            return self.finish(failed, manual, cx);
        }
        if manual {
            self.progress(&Outcome::Checking, cx);
        }
        cx.notify();
        let steps = self.steps.clone();
        let dir = self.config_dir.clone();
        let now = now_secs();
        let work = cx.background_spawn(async move {
            if let Some(dir) = dir.as_deref() {
                write_stamp(dir, now);
            }
            steps.check()
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |u, cx| u.checked(result, manual, cx));
        })
        .detach();
    }

    fn checked(
        &mut self,
        result: Result<Option<Found>, Trouble>,
        manual: bool,
        cx: &mut Context<Self>,
    ) {
        let found = match result {
            Ok(Some(found)) => found,
            Ok(None) => return self.finish(Outcome::UpToDate, manual, cx),
            Err(trouble) => {
                return self.finish(Outcome::Failed(reason(&trouble)), manual, cx);
            }
        };
        // Already downloaded by an earlier check: nothing to fetch again.
        if self.waiting() == Some(found.version.as_str()) {
            return self.finish(Outcome::Ready(found.version), manual, cx);
        }
        let downloading = Outcome::Downloading(found.version.clone());
        if manual {
            self.progress(&downloading, cx);
        }
        self.check.progress(downloading);
        cx.notify();
        let steps = self.steps.clone();
        let work = cx.background_spawn(async move {
            let staged = steps.stage(&found);
            (found, staged)
        });
        cx.spawn(async move |this, cx| {
            let (found, staged) = work.await;
            let _ = this.update(cx, |u, cx| {
                let outcome = u.keep_staged(found, staged);
                u.finish(outcome, manual, cx);
            });
        })
        .detach();
    }

    /// A staged update waits for tern to quit, or for "Restart now" (restarting ends open
    /// sessions, so it is never forced); without one, the release page is offered.
    fn keep_staged(&mut self, found: Found, staged: Option<Box<dyn Installable>>) -> Outcome {
        match staged {
            Some(staged) => {
                let version = staged.version().to_owned();
                self.staged = Some(staged);
                Outcome::Ready(version)
            }
            None => Outcome::NotInstallable(found),
        }
    }

    fn progress(&self, outcome: &Outcome, cx: &mut Context<Self>) {
        let text = outcome.message(CURRENT);
        ActivityLog::global(cx).update(cx, |log, cx| log.set_progress(Work::UpdateCheck, text, cx));
    }

    /// Ends the check and reports how it went. The daily check says nothing when tern is up to
    /// date or the check fails; it is only heard when there is a release to act on.
    fn finish(&mut self, outcome: Outcome, manual: bool, cx: &mut Context<Self>) {
        let actionable = matches!(outcome, Outcome::Ready(_) | Outcome::NotInstallable(_));
        match &outcome {
            Outcome::Failed(why) => tracing::info!(error = %why, "update_check_failed"),
            Outcome::UpToDate => tracing::debug!("update_check_current"),
            _ => {}
        }
        self.check.finish(outcome.clone());
        let text = outcome.message(CURRENT);
        let log = ActivityLog::global(cx);
        log.update(cx, |log, cx| log.end_progress(Work::UpdateCheck, cx));
        if manual || actionable {
            match outcome.kind() {
                Kind::Alert if outcome.restarts() || outcome.download_url().is_some() => {
                    log.update(cx, |log, cx| log.keep_alert(text, true, false, cx));
                    cx.emit(UpdateEvent::Announce(outcome));
                }
                Kind::Alert => log.update(cx, |log, cx| log.alert_failed(text, cx)),
                Kind::Activity | Kind::Decision => {
                    log.update(cx, |log, cx| log.activity(text, cx));
                }
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
#[path = "updates_fake.rs"]
pub(crate) mod fake;

#[cfg(test)]
#[path = "updates_tests.rs"]
mod tests;
