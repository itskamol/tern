//! App-owned sync (Settings → Sync keeps only its page): whether a sync is running, the question
//! left open by a conflict, the last status, the automatic-sync timing and the file watcher.
//!
//! One entity in an app global, beside the Activity log and the catalog, so a sync runs the same
//! with Settings closed. It reports through the Activity log, reloads what a sync changed that
//! the app owns (shortcuts, Saved connections) and tells subscribers, so an open window can
//! re-read what it owns (settings, snippets). The window tells the module what it needs from
//! the settings it owns ([`SyncModule::configure`]); the module keeps the values it was last
//! told, so automatic sync keeps its schedule when the window closes.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Global};
use tern_sync::Plan;
use tern_sync::bundle::{self, Remote};
use tern_vault::Vault;

use crate::activity_log::ActivityLog;
use crate::keeper::{Began, Keeper, LockRule};
use crate::saved_connections::SavedConnections;
use crate::settings::Settings;

#[path = "sync_engine.rs"]
mod engine;
#[path = "sync_timing.rs"]
mod timing;
#[path = "sync_watch.rs"]
mod watch;
use engine::{Outcome, Resolutions, Snapshot, run, snapshot};
pub(crate) use tern_sync::bundle::Side;
use timing::{End, Facts, Next, Timing};

/// How often the watcher looks at the synced files, for a window test that lets a poll pass.
#[cfg(test)]
pub(crate) const WATCH_POLL: std::time::Duration = watch::POLL;

/// The last sync's outcome.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) enum SyncOutcome {
    #[default]
    None,
    UpToDate,
    Uploaded,
    Downloaded,
    Merged,
    WaitingForChoice,
    Failed(String),
}

impl SyncOutcome {
    /// The sentence shown in Settings → Sync and on the Sync pill's hover tip / VoiceOver label.
    #[must_use]
    pub(crate) fn sentence(&self) -> Option<Cow<'static, str>> {
        match self {
            Self::None => None,
            Self::UpToDate => Some(Cow::Borrowed("Up to date")),
            Self::Uploaded => Some(Cow::Borrowed("Uploaded this Mac's changes")),
            Self::Downloaded => Some(Cow::Borrowed("Downloaded the remote's changes")),
            Self::Merged => Some(Cow::Borrowed("Merged this Mac with the remote")),
            Self::WaitingForChoice => Some(Cow::Borrowed("Waiting for your choice")),
            Self::Failed(reason) => Some(Cow::Owned(format!("Last sync failed: {reason}"))),
        }
    }
}

/// What Settings → Sync and the sidebar's Sync pill read, so they cannot disagree: the last
/// sync's outcome, and whether automatic sync is waiting for the vault. The wait is kept apart
/// from the outcome: while it lasts the sentence says the wait, and the pill's dot keeps the
/// failure, which stays marked until a sync succeeds.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct SyncState {
    pub(crate) last: SyncOutcome,
    pub(crate) waiting_for_vault: bool,
}

impl SyncState {
    /// The sentence shown in Settings → Sync and on the Sync pill's hover tip / VoiceOver label:
    /// the wait for the vault while there is one, else the last outcome.
    #[must_use]
    pub(crate) fn sentence(&self) -> Option<Cow<'static, str>> {
        if self.waiting_for_vault {
            return Some(Cow::Borrowed(
                "Automatic sync is waiting for the vault to be unlocked",
            ));
        }
        self.last.sentence()
    }
}

/// What the person still has to decide after a conflict.
#[derive(Debug, Clone)]
pub(crate) struct Ask {
    /// Nothing is known about the last sync: one choice for the whole bundle.
    pub(crate) whole: bool,
    pub(crate) items: Vec<String>,
    pub(crate) choices: Resolutions,
}

/// What a subscriber is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SyncEvent {
    /// A sync replaced synced files: whatever the subscriber keeps of settings and snippets is
    /// to be read again. Shortcuts and the catalog are already, and the catalog says so itself.
    Changed,
    /// A sync the person started has ended; `ok` when it did not fail.
    Ended { ok: bool },
}

/// What the window tells the module about the settings it owns.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Config {
    auto: bool,
    remote_url: Option<String>,
}

/// How a sync is reached: the person's git repository or their gist, unless a test says
/// otherwise. Called off the UI thread.
type RemoteFor = Arc<dyn Fn(&Path, Option<&str>) -> Result<Box<dyn Remote>, String> + Send + Sync>;

/// Who started a sync. Only a person's may type a passphrase. It holds that passphrase, so it
/// has no `Debug`.
#[derive(Clone)]
enum Who {
    Background,
    Person { passphrase: Option<String> },
}

impl Who {
    fn person(passphrase: &str) -> Self {
        Self::Person {
            passphrase: Some(passphrase.to_owned()).filter(|p| !p.is_empty()),
        }
    }

    fn is_person(&self) -> bool {
        matches!(self, Self::Person { .. })
    }
}

struct GlobalSyncModule(Entity<SyncModule>);
impl Global for GlobalSyncModule {}

pub(crate) struct SyncModule {
    dir: Option<PathBuf>,
    remote: RemoteFor,
    config: Config,
    watcher: watch::Watcher,
    timing: Timing,
    busy: bool,
    ask: Option<Ask>,
    /// The text of the last automatic failure already shown as an Alert.
    alerted: Option<String>,
    state: SyncState,
}

impl EventEmitter<SyncEvent> for SyncModule {}

impl SyncModule {
    /// Installs the single app-global module over the configuration folder `dir`.
    pub(crate) fn install(dir: Option<PathBuf>, cx: &mut App) -> Entity<Self> {
        Self::install_with(dir, Arc::new(bundle::remote_for), cx)
    }

    fn install_with(dir: Option<PathBuf>, remote: RemoteFor, cx: &mut App) -> Entity<Self> {
        let entity = cx.new(|_| Self {
            dir,
            remote,
            config: Config::default(),
            watcher: watch::Watcher::default(),
            timing: Timing::default(),
            busy: false,
            ask: None,
            alerted: None,
            state: SyncState::default(),
        });
        cx.set_global(GlobalSyncModule(entity.clone()));
        entity
    }

    #[must_use]
    pub(crate) fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalSyncModule>().0.clone()
    }

    #[must_use]
    pub(crate) fn busy(&self) -> bool {
        self.busy
    }

    #[must_use]
    pub(crate) fn ask(&self) -> Option<&Ask> {
        self.ask.as_ref()
    }

    #[must_use]
    pub(crate) fn state(&self) -> &SyncState {
        &self.state
    }

    /// Sets whether a sync runs and what the pill reads, for a window test of a state only a
    /// remote brings: a sync running, its outcome, a failure, a wait for a choice after a
    /// conflict. A window test has no remote to sync with. The wait for the vault is not set this
    /// way: a window test reaches it as a person does, through [`SyncModule::configure`] and a
    /// poll with the vault locked. The module's own transitions are tested through a fake remote
    /// in `sync_module_tests.rs`.
    #[cfg(test)]
    pub(crate) fn set_state_for_test(
        &mut self,
        busy: bool,
        state: SyncState,
        cx: &mut Context<Self>,
    ) {
        self.busy = busy;
        self.state = state;
        cx.notify();
    }

    /// Tells the module the sync settings: automatic sync on or off, and the git remote (none:
    /// a gist). Called when the window opens and after anything that can change them. The module
    /// keeps them until told again, so a closed window leaves the schedule as it was.
    pub(crate) fn configure(
        &mut self,
        auto: bool,
        remote_url: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let config = Config { auto, remote_url };
        // The same settings again change nothing; looking would read and hash the synced files.
        if self.config == config {
            return;
        }
        self.config = config;
        self.watch(cx);
    }

    /// The window came to the front, perhaps after work on another Mac: look at the remote.
    pub(crate) fn window_came_forward(&mut self, cx: &mut Context<Self>) {
        if self.timing.window_came_forward(Instant::now()) {
            cx.notify();
        }
    }

    /// Syncs because the person asked to. `passphrase` unlocks or starts the vault when it is
    /// locked; empty means none typed.
    pub(crate) fn sync_now(&mut self, passphrase: &str, cx: &mut Context<Self>) {
        self.begin(Who::person(passphrase), None, Resolutions::new(), cx);
    }

    /// Answers a whole-bundle conflict: `Plan::Push` keeps this Mac, `Plan::Pull` takes the
    /// remote's copy.
    pub(crate) fn use_side(&mut self, plan: Plan, passphrase: &str, cx: &mut Context<Self>) {
        self.begin(Who::person(passphrase), Some(plan), Resolutions::new(), cx);
    }

    /// Records the answer for one conflicted item; the sync runs again once every item has one.
    pub(crate) fn choose(
        &mut self,
        item: &str,
        side: Side,
        passphrase: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(ask) = self.ask.as_mut() else {
            return;
        };
        ask.choices.insert(item.to_owned(), side);
        cx.notify();
        if ask.choices.len() == ask.items.len() {
            let choices = ask.choices.clone();
            self.begin(Who::person(passphrase), None, choices, cx);
        }
    }

    /// Starts or stops the file watcher to match the settings: it runs only while automatic
    /// sync is on and there is a remote or an earlier sync. Called after anything that can
    /// change the answer (the settings, a finished sync).
    fn watch(&mut self, cx: &mut Context<Self>) {
        let dir = self.dir.clone();
        let wanted = watch::wanted(self.config.auto, self.config.remote_url.is_some(), || {
            dir.as_deref()
                .and_then(snapshot)
                .is_some_and(|snap| snap.last.is_some())
        });
        // No look will come, so no look will end the wait for the vault either.
        if !wanted && self.state.waiting_for_vault {
            self.state.waiting_for_vault = false;
            cx.notify();
        }
        self.watcher.set(
            wanted,
            move || dir.as_deref().and_then(snapshot),
            |m: &mut Self, snap, cx| m.look(snap, cx),
            cx,
        );
    }

    /// One look at the files; [`Timing`] says whether a sync is due.
    fn look(&mut self, snap: &Snapshot, cx: &mut Context<Self>) {
        let facts = Facts {
            now: Instant::now(),
            enabled: watch::wanted(self.config.auto, self.config.remote_url.is_some(), || {
                snap.last.is_some()
            }),
            local: &snap.local,
            last: snap.last.as_deref(),
            busy: self.busy || self.ask.is_some(),
            vault_open: Keeper::len(cx).is_some(),
        };
        match self.timing.look(&facts) {
            Next::Run => self.begin(Who::Background, None, Resolutions::new(), cx),
            Next::Wait => {}
            Next::WaitForVault => {
                if !self.state.waiting_for_vault {
                    self.state.waiting_for_vault = true;
                    cx.notify();
                }
            }
        }
    }

    /// Runs a sync off the UI thread. `force` settles a whole-bundle conflict, `resolve` answers
    /// a per-item one. A background run never asks for a passphrase and keeps its errors to the
    /// status line and one Alert.
    fn begin(
        &mut self,
        who: Who,
        force: Option<Plan>,
        resolve: Resolutions,
        cx: &mut Context<Self>,
    ) {
        let Some(dir) = self.dir.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        let passphrase = match &who {
            Who::Background => None,
            Who::Person { passphrase } => passphrase.clone(),
        };
        let remote_url = self.config.remote_url.clone();
        // A copy: the open vault stays in the keeper, so tabs keep reading it while the network
        // is slow, and writes made meanwhile are not lost (see `Keeper::sync_done`).
        let open = Keeper::snapshot(cx);
        let (opening, began) = (open.is_none(), Keeper::began(cx));
        if open.is_none() && passphrase.is_none() {
            if who.is_person() {
                Self::alert(
                    "Enter the vault passphrase first: it encrypts what goes to GitHub",
                    cx,
                );
            }
            return;
        }
        self.busy = true;
        self.ask = None;
        // A sync that runs has the vault it needs: nothing is waiting for it any more.
        self.state.waiting_for_vault = false;
        cx.notify();
        let remote = Arc::clone(&self.remote);
        let work = cx.background_spawn(async move {
            run(
                &dir,
                &|| remote(&dir, remote_url.as_deref()),
                open,
                passphrase.as_deref(),
                force,
                &resolve,
            )
        });
        cx.spawn(async move |this, cx| {
            let (vault, result) = work.await;
            let _ = this.update(cx, |m, cx| {
                m.ended(&who, vault, &result, (opening, began), cx);
            });
        })
        .detach();
    }

    /// A sync ended: the vault goes back to the keeper, the outcome becomes the status and a
    /// message, and what a pull changed is reloaded.
    fn ended(
        &mut self,
        who: &Who,
        vault: Option<Vault>,
        result: &Result<Outcome, String>,
        (opening, began): (bool, Began),
        cx: &mut Context<Self>,
    ) {
        let reload = matches!(result, Ok(Outcome::Pulled | Outcome::Merged));
        if let Some(v) = vault {
            Keeper::sync_done(v, opening, reload, began, cx);
        }
        self.busy = false;
        self.ask = None;
        if let Ok(Outcome::Conflict { whole, items }) = &result {
            self.ask = Some(Ask {
                whole: *whole,
                items: items.clone(),
                choices: Resolutions::new(),
            });
        }
        let end = match &result {
            Ok(Outcome::Conflict { .. }) => End::Other,
            Ok(_) => End::Worked,
            Err(_) if !who.is_person() => End::Failed,
            Err(_) => End::Other,
        };
        self.timing.finished(end, Instant::now());
        self.state.waiting_for_vault = false;
        self.state.last = match &result {
            Ok(Outcome::UpToDate) => SyncOutcome::UpToDate,
            Ok(Outcome::Pushed) => SyncOutcome::Uploaded,
            Ok(Outcome::Pulled) => SyncOutcome::Downloaded,
            Ok(Outcome::Merged) => SyncOutcome::Merged,
            Ok(Outcome::Conflict { .. }) => SyncOutcome::WaitingForChoice,
            Err(e) => SyncOutcome::Failed(e.clone()),
        };
        self.report(who, result, reload, cx);
        if reload {
            self.reload(cx);
        }
        if who.is_person() {
            cx.emit(SyncEvent::Ended { ok: result.is_ok() });
        }
        // A first sync is an earlier sync: the watcher may be due now.
        self.watch(cx);
        cx.notify();
    }

    /// Says what happened through the Activity log.
    fn report(
        &mut self,
        who: &Who,
        result: &Result<Outcome, String>,
        reloaded: bool,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(Outcome::Conflict { .. }) => {
                if !who.is_person() && self.alerted.is_none() {
                    self.alerted = Some("conflict".into());
                    Self::alert("Sync needs your decision: open Settings, Sync", cx);
                }
            }
            Ok(outcome) => {
                self.alerted = None;
                // A quiet background run only speaks when something changed here.
                let text = match outcome {
                    Outcome::UpToDate => "Already up to date",
                    Outcome::Pushed => "Uploaded to the remote",
                    Outcome::Pulled => "Downloaded from the remote",
                    _ => "Merged with the remote",
                };
                if who.is_person() || reloaded {
                    ActivityLog::global(cx).update(cx, |log, cx| log.activity(text, cx));
                }
            }
            Err(e) if !who.is_person() => {
                // Offline retries must not repeat the same Alert.
                if self.alerted.as_deref() != Some(e.as_str()) {
                    self.alerted = Some(e.clone());
                    Self::alert(e.clone(), cx);
                }
            }
            Err(e) => Self::alert(e.clone(), cx),
        }
    }

    fn alert(text: impl Into<String>, cx: &mut App) {
        ActivityLog::global(cx).update(cx, |log, cx| log.alert_failed(text, cx));
    }

    /// After a pull: the shortcuts, the catalog and the vault's lock rule are re-read, then
    /// subscribers are told. The lock rule is one of the synced settings, and the keeper must
    /// not hold the old one while no window is open to tell it the new.
    fn reload(&mut self, cx: &mut Context<Self>) {
        if let Some(dir) = &self.dir {
            cx.set_global(crate::keymap::Keymap::load(dir));
            crate::keymap::apply(cx);
            Keeper::set_lock_rule(LockRule::from(&Settings::load(dir)), cx);
        }
        SavedConnections::global(cx).update(cx, |saved, cx| saved.reload(cx));
        cx.emit(SyncEvent::Changed);
    }
}

#[cfg(test)]
#[path = "sync_module_tests.rs"]
mod tests;
