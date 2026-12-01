#![allow(clippy::unwrap_used, clippy::disallowed_methods)]
//! The sync module with an in-memory remote in a test app that has no window: what an outcome
//! says, one Alert for a failure that keeps repeating, and a conflict asked, answered and run
//! again. No window and no git remote; the vault is the real one.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Mutex;

use gpui::TestApp;
use tern_sync::RemoteBundle;

use super::*;
use crate::agents::attention::{AgentAttention, AttentionCue};
use crate::agents::coordinator::AgentCoordinator;
use crate::decision_center::DecisionCenter;
use crate::keymap::{Keymap, ShortcutId};
use crate::messages::Kind;

/// A remote held in memory, as a gist or a repository would hold the bundle. Every Mac that is
/// handed a clone of it syncs with the same one; `fail` makes it unreachable with that text.
#[derive(Clone, Default)]
struct Hub {
    bundle: Arc<Mutex<Option<RemoteBundle>>>,
    fail: Arc<Mutex<Option<String>>>,
}

impl Hub {
    fn down(&self, why: Option<&str>) {
        *self.fail.lock().unwrap() = why.map(str::to_owned);
    }

    fn remote_for(&self) -> RemoteFor {
        let hub = self.clone();
        Arc::new(move |_, _| Ok(Box::new(hub.clone())))
    }
}

impl Remote for Hub {
    fn fetch(&self) -> Result<Option<RemoteBundle>, String> {
        match self.fail.lock().unwrap().clone() {
            Some(why) => Err(why),
            None => Ok(self.bundle.lock().unwrap().clone()),
        }
    }

    fn push(
        &self,
        hash: &str,
        seq: u64,
        device: &str,
        vault: &[u8],
        sealed: &[u8],
    ) -> Result<(), String> {
        *self.bundle.lock().unwrap() = Some(RemoteBundle {
            hash: hash.to_owned(),
            updated_at: 0,
            device: device.to_owned(),
            seq,
            vault: vault.to_vec(),
            sealed: sealed.to_vec(),
        });
        Ok(())
    }
}

/// An Agent coordinator that never needs to get anyone's attention.
#[derive(Debug)]
struct Quiet;

impl AgentAttention for Quiet {
    fn is_app_active(&self) -> bool {
        true
    }
    fn alert_background(&self, _: &AttentionCue) {}
}

const PASS: &str = "pw";
const HOSTS: &str =
    r#"{"version":1,"connections":[{"name":"web","host":"10.0.0.1","port":22,"user":"u"}]}"#;

/// One Mac: a settings folder, the app-wide pieces a sync touches, and no window.
struct Mac {
    app: TestApp,
    dir: tempfile::TempDir,
    module: Entity<SyncModule>,
    told: Rc<RefCell<Vec<SyncEvent>>>,
}

impl Mac {
    fn new(hub: &Hub) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut app = TestApp::new();
        let told = Rc::new(RefCell::new(Vec::new()));
        let module = app.update(|cx| {
            cx.set_global(Keymap::load(dir.path()));
            Keeper::install_at(dir.path().join("vault.age"), cx);
            ActivityLog::install(cx);
            SavedConnections::install(Some(dir.path().to_path_buf()), cx);
            let module =
                SyncModule::install_with(Some(dir.path().to_path_buf()), hub.remote_for(), cx);
            let told = Rc::clone(&told);
            cx.subscribe(&module, move |_, event: &SyncEvent, _| {
                told.borrow_mut().push(*event);
            })
            .detach();
            module
        });
        Self {
            app,
            dir,
            module,
            told,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.path(name), text).unwrap();
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap()
    }

    fn with(&mut self, f: impl FnOnce(&mut SyncModule, &mut Context<SyncModule>)) {
        let module = self.module.clone();
        self.app.update(|cx| module.update(cx, f));
        self.app.run_until_parked();
    }

    /// The person presses Sync now with the passphrase typed.
    fn sync_now(&mut self) {
        self.with(|m, cx| m.sync_now(PASS, cx));
    }

    /// The timer found something due, with nobody to type a passphrase.
    fn background(&mut self) {
        self.with(|m, cx| m.begin(Who::Background, None, Resolutions::new(), cx));
    }

    /// Time passes: the watcher looks at the files once for each poll.
    fn polls(&mut self, n: u32) {
        for _ in 0..n {
            self.app.advance_clock(watch::POLL);
            self.app.run_until_parked();
        }
    }

    /// Whether the timer that looks at the synced files is running.
    fn timer(&self) -> bool {
        self.app.read(|cx| self.module.read(cx).watcher.running())
    }

    /// An Agent coordinator with a Grant on each Host of the catalog, as an Agent would hold.
    fn grant_every_host(&mut self) -> Entity<AgentCoordinator> {
        let dir = self.dir.path().to_path_buf();
        self.app.update(|cx| {
            SavedConnections::global(cx).update(cx, |saved, cx| saved.reload(cx));
            let decisions = DecisionCenter::install(cx);
            let coordinator = AgentCoordinator::install_for_test(
                dir,
                None,
                decisions,
                Arc::new(Quiet),
                false,
                cx,
            );
            let saved = SavedConnections::global(cx).read(cx).list().to_vec();
            coordinator.update(cx, |c, cx| c.grant_all(&saved, cx));
            coordinator
        })
    }

    fn outcome(&self) -> SyncOutcome {
        self.app
            .read(|cx| self.module.read(cx).state().last.clone())
    }

    fn ask(&self) -> Option<Ask> {
        self.app.read(|cx| self.module.read(cx).ask().cloned())
    }

    /// Everything the Activity log holds, oldest first.
    fn log(&self) -> Vec<(Kind, String)> {
        self.app.read(|cx| {
            ActivityLog::global(cx)
                .read(cx)
                .entries()
                .map(|e| (e.kind, e.text.clone()))
                .collect()
        })
    }

    fn alerts(&self) -> Vec<String> {
        self.log()
            .into_iter()
            .filter(|(kind, _)| *kind == Kind::Alert)
            .map(|(_, text)| text)
            .collect()
    }

    fn hosts(&self) -> Vec<String> {
        self.app.read(|cx| {
            SavedConnections::global(cx)
                .read(cx)
                .list()
                .iter()
                .map(|c| c.name.clone())
                .collect()
        })
    }

    fn shortcut(&self, id: ShortcutId) -> String {
        self.app
            .read(|cx| cx.global::<Keymap>().combo(id).to_owned())
    }

    /// Whether the app has a key binding for `combo`.
    fn bound(&self, combo: &str) -> bool {
        let keystroke = gpui::Keystroke::parse(combo).unwrap();
        self.app
            .read(|cx| !cx.all_bindings_for_input(&[keystroke]).is_empty())
    }

    fn take_told(&self) -> Vec<SyncEvent> {
        std::mem::take(&mut *self.told.borrow_mut())
    }

    /// Whether a sync is running.
    fn busy(&self) -> bool {
        self.app.read(|cx| self.module.read(cx).busy())
    }

    /// `dir` synced as another Mac would: no window, its own vault, the same passphrase.
    fn other_mac(hub: &Hub, dir: &Path) -> Result<Outcome, String> {
        let hub = hub.clone();
        let remote = move || -> Result<Box<dyn Remote>, String> { Ok(Box::new(hub.clone())) };
        run(dir, &remote, None, Some(PASS), None, &Resolutions::new()).1
    }
}

fn text(entries: &[(Kind, String)], kind: Kind) -> Vec<&str> {
    entries
        .iter()
        .filter(|(k, _)| *k == kind)
        .map(|(_, t)| t.as_str())
        .collect()
}

/// Two Macs that have synced once, the second one a plain folder.
fn two_in_step(hub: &Hub) -> (Mac, tempfile::TempDir) {
    let mut a = Mac::new(hub);
    a.write("settings.json", r#"{"appearance":"dark"}"#);
    a.write("snippets.json", r#"["ls"]"#);
    a.sync_now();
    assert_eq!(a.outcome(), SyncOutcome::Uploaded);
    let b = tempfile::tempdir().unwrap();
    let out = Mac::other_mac(hub, b.path());
    assert_eq!(out, Ok(Outcome::Pulled));
    (a, b)
}

#[test]
fn an_outcome_becomes_the_last_outcome_and_the_activity_a_person_reads() {
    let hub = Hub::default();
    let mut a = Mac::new(&hub);
    a.write("hosts.json", HOSTS);

    a.sync_now();
    assert_eq!(a.outcome(), SyncOutcome::Uploaded);
    assert_eq!(a.log(), [(Kind::Activity, "Uploaded to the remote".into())]);

    a.sync_now();
    assert_eq!(a.outcome(), SyncOutcome::UpToDate);
    assert_eq!(text(&a.log(), Kind::Activity)[1], "Already up to date");

    // Another Mac changes something; this one takes it.
    let b = tempfile::tempdir().unwrap();
    assert_eq!(Mac::other_mac(&hub, b.path()), Ok(Outcome::Pulled));
    std::fs::write(b.path().join("snippets.json"), r#"["ls"]"#).unwrap();
    assert_eq!(Mac::other_mac(&hub, b.path()), Ok(Outcome::Pushed));
    a.sync_now();
    assert_eq!(a.outcome(), SyncOutcome::Downloaded);
    assert_eq!(
        text(&a.log(), Kind::Activity)[2],
        "Downloaded from the remote"
    );
    assert_eq!(a.read("snippets.json"), r#"["ls"]"#);
    assert_eq!(a.alerts(), Vec::<String>::new());
}

#[test]
fn a_sync_that_changed_files_reloads_the_catalog_and_the_shortcuts_and_tells_subscribers() {
    let hub = Hub::default();
    let mut a = Mac::new(&hub);
    a.sync_now();
    assert_eq!(a.hosts(), Vec::<String>::new());
    assert_eq!(a.take_told(), [SyncEvent::Ended { ok: true }]);

    let b = tempfile::tempdir().unwrap();
    assert_eq!(Mac::other_mac(&hub, b.path()), Ok(Outcome::Pulled));
    std::fs::write(b.path().join("hosts.json"), HOSTS).unwrap();
    let mut keys = Keymap::default();
    keys.set(ShortcutId::Snippets, "cmd-shift-9");
    keys.save(b.path()).unwrap();
    assert_eq!(Mac::other_mac(&hub, b.path()), Ok(Outcome::Pushed));

    assert_ne!(a.shortcut(ShortcutId::Snippets), "cmd-shift-9");
    assert!(!a.bound("cmd-shift-9"));
    a.sync_now();
    assert_eq!(a.hosts(), ["web"], "the catalog");
    assert_eq!(a.shortcut(ShortcutId::Snippets), "cmd-shift-9", "shortcuts");
    assert!(a.bound("cmd-shift-9"), "and they are bound");
    assert_eq!(
        a.take_told(),
        [SyncEvent::Changed, SyncEvent::Ended { ok: true }],
        "the window is told to read its own"
    );
}

#[test]
fn a_background_sync_is_quiet_unless_it_changed_something_here() {
    let hub = Hub::default();
    let mut a = Mac::new(&hub);
    a.sync_now();
    a.take_told();
    let before = a.log().len();

    a.background();
    assert_eq!(a.outcome(), SyncOutcome::UpToDate);
    assert_eq!(a.log().len(), before, "an up to date run says nothing");
    assert!(
        a.take_told().is_empty(),
        "nobody typed it, nobody is told it ended"
    );

    let b = tempfile::tempdir().unwrap();
    assert_eq!(Mac::other_mac(&hub, b.path()), Ok(Outcome::Pulled));
    std::fs::write(b.path().join("snippets.json"), r#"["ls"]"#).unwrap();
    assert_eq!(Mac::other_mac(&hub, b.path()), Ok(Outcome::Pushed));
    a.background();
    assert_eq!(a.outcome(), SyncOutcome::Downloaded);
    assert_eq!(
        text(&a.log(), Kind::Activity).last(),
        Some(&"Downloaded from the remote"),
        "a change here is said"
    );
    assert_eq!(
        a.take_told(),
        [SyncEvent::Changed],
        "and read again, with no one to focus"
    );
}

#[test]
fn a_failure_the_person_started_alerts_every_time() {
    let hub = Hub::default();
    let mut a = Mac::new(&hub);
    a.sync_now();
    hub.down(Some("unreachable"));

    a.sync_now();
    a.sync_now();
    assert_eq!(a.alerts(), ["unreachable", "unreachable"]);
    assert_eq!(a.outcome(), SyncOutcome::Failed("unreachable".into()));
    assert!(
        a.outcome()
            .sentence()
            .is_some_and(|s| s.contains("unreachable")),
        "the failure sentence carries its reason"
    );
    assert_eq!(a.take_told().last(), Some(&SyncEvent::Ended { ok: false }));
}

#[test]
fn a_failure_that_keeps_repeating_in_the_background_alerts_once() {
    let hub = Hub::default();
    let mut a = Mac::new(&hub);
    a.sync_now();
    hub.down(Some("unreachable"));

    a.background();
    a.background();
    a.background();
    assert_eq!(a.alerts(), ["unreachable"], "the same failure, one Alert");
    assert_eq!(a.outcome(), SyncOutcome::Failed("unreachable".into()));

    hub.down(Some("rate limited"));
    a.background();
    assert_eq!(a.alerts(), ["unreachable", "rate limited"], "another text");

    // Working again clears what was alerted: the next failure is news.
    hub.down(None);
    a.background();
    hub.down(Some("rate limited"));
    a.background();
    assert_eq!(
        a.alerts(),
        ["unreachable", "rate limited", "rate limited"],
        "after it worked"
    );
}

#[test]
fn a_background_sync_with_the_vault_locked_never_asks_for_the_passphrase() {
    let hub = Hub::default();
    let mut a = Mac::new(&hub);
    a.background();
    assert_eq!(a.outcome(), SyncOutcome::None, "it did not even start");
    assert!(a.log().is_empty(), "and said nothing");
    assert!(hub.bundle.lock().unwrap().is_none());

    // A person who typed nothing is told what is missing.
    a.with(|m, cx| m.sync_now("", cx));
    assert_eq!(
        a.alerts(),
        ["Enter the vault passphrase first: it encrypts what goes to GitHub"]
    );
}

#[test]
fn a_sync_that_opens_the_vault_leaves_it_locked_when_a_lock_comes_in_while_it_runs() {
    let hub = Hub::default();
    let mut a = Mac::new(&hub);
    a.sync_now();
    assert_eq!(
        a.app.read(Keeper::len),
        Some(0),
        "the sync opened the vault"
    );

    a.app.update(Keeper::lock);
    let module = a.module.clone();
    a.app.update(|cx| {
        module.update(cx, |m, cx| m.sync_now(PASS, cx));
        Keeper::lock(cx);
    });
    a.app.run_until_parked();
    assert!(!a.busy(), "the sync ended");
    assert_eq!(a.app.read(Keeper::len), None);
}

/// A conflict over two items, one answer each; returns the Mac in conflict and the other one.
fn in_conflict(hub: &Hub) -> (Mac, tempfile::TempDir) {
    let (mut a, b) = two_in_step(hub);
    a.write("settings.json", r#"{"appearance":"light"}"#);
    a.write("snippets.json", r#"["pwd"]"#);
    std::fs::write(b.path().join("settings.json"), r#"{"appearance":"auto"}"#).unwrap();
    std::fs::write(b.path().join("snippets.json"), r#"["top"]"#).unwrap();
    let out = Mac::other_mac(hub, b.path());
    assert_eq!(out, Ok(Outcome::Pushed));
    a.take_told();
    a.background();
    (a, b)
}

#[test]
fn a_conflict_met_in_the_background_waits_for_the_person_and_alerts_once() {
    let hub = Hub::default();
    let (mut a, _b) = in_conflict(&hub);

    let ask = a.ask().unwrap();
    assert!(!ask.whole);
    assert_eq!(ask.items, ["settings.json", "snippets.json"]);
    assert_eq!(a.outcome(), SyncOutcome::WaitingForChoice);
    assert_eq!(
        a.alerts(),
        ["Sync needs your decision: open Settings, Sync"]
    );

    a.background();
    assert_eq!(a.alerts().len(), 1, "still waiting is not a second Alert");
    assert!(a.ask().is_some());
    assert!(a.take_told().is_empty(), "the person did not start it");
}

#[test]
fn a_conflict_is_asked_answered_item_by_item_and_run_again() {
    let hub = Hub::default();
    let (mut a, b) = in_conflict(&hub);
    let before = a.log().len();

    a.with(|m, cx| m.choose("settings.json", Side::Mac, "", cx));
    let ask = a.ask().unwrap();
    assert_eq!(ask.choices.len(), 1, "an answer is kept");
    assert!(!a.busy(), "and nothing runs yet");
    assert_eq!(a.log().len(), before, "nothing was said");

    a.with(|m, cx| m.choose("snippets.json", Side::Remote, "", cx));
    assert!(a.ask().is_none(), "answered");
    assert_eq!(a.outcome(), SyncOutcome::Merged);
    assert_eq!(a.read("settings.json"), r#"{"appearance":"light"}"#, "kept");
    assert_eq!(a.read("snippets.json"), r#"["top"]"#, "taken");
    assert_eq!(
        text(&a.log(), Kind::Activity).last(),
        Some(&"Merged with the remote")
    );
    assert_eq!(
        a.take_told(),
        [SyncEvent::Changed, SyncEvent::Ended { ok: true }]
    );

    // What this Mac kept is what the other one gets.
    assert_eq!(Mac::other_mac(&hub, b.path()), Ok(Outcome::Pulled));
    assert_eq!(
        std::fs::read_to_string(b.path().join("settings.json")).unwrap(),
        r#"{"appearance":"light"}"#
    );
}

#[test]
fn a_whole_bundle_conflict_is_settled_with_this_mac_or_the_remote() {
    let hub = Hub::default();
    let b = tempfile::tempdir().unwrap();
    std::fs::write(b.path().join("hosts.json"), HOSTS).unwrap();
    assert_eq!(Mac::other_mac(&hub, b.path()), Ok(Outcome::Pushed));

    // A Mac that never synced and has connections of its own: nothing to compare with.
    let mut a = Mac::new(&hub);
    a.write("hosts.json", r#"{"version":1,"connections":[]}"#);
    a.sync_now();
    assert!(a.ask().unwrap().whole);
    assert_eq!(a.outcome(), SyncOutcome::WaitingForChoice);
    assert_eq!(a.alerts(), Vec::<String>::new(), "a person is looking");

    a.with(|m, cx| m.use_side(Plan::Pull, PASS, cx));
    assert!(a.ask().is_none());
    assert_eq!(a.outcome(), SyncOutcome::Downloaded);
    assert_eq!(a.hosts(), ["web"], "the remote's copy is the catalog now");

    // The other way: keeping this Mac replaces the remote's copy.
    let mut c = Mac::new(&hub);
    c.write("hosts.json", r#"{"version":1,"connections":[]}"#);
    c.sync_now();
    assert!(c.ask().unwrap().whole);
    c.with(|m, cx| m.use_side(Plan::Push, PASS, cx));
    assert_eq!(c.outcome(), SyncOutcome::Uploaded);
}

#[test]
fn a_sync_that_is_running_is_not_started_twice() {
    let hub = Hub::default();
    let mut a = Mac::new(&hub);
    a.with(|m, cx| {
        m.sync_now(PASS, cx);
        assert!(m.busy());
        m.sync_now(PASS, cx);
    });
    assert_eq!(a.log(), [(Kind::Activity, "Uploaded to the remote".into())]);
}

#[test]
fn telling_the_module_a_configuration_it_has_does_not_look_at_the_files_again() {
    let hub = Hub::default();
    let mut a = Mac::new(&hub);
    a.write("hosts.json", HOSTS);
    a.sync_now();
    // No git remote, an earlier sync: that is what keeps the timer.
    a.with(|m, cx| m.configure(true, None, cx));
    assert!(a.timer());
    // The record of the earlier sync is gone. The same settings again change nothing, so the
    // module does not read and hash the synced files to find that out.
    std::fs::remove_file(a.path("sync.json")).unwrap();
    a.with(|m, cx| m.configure(true, None, cx));
    assert!(a.timer(), "nothing was looked at");
    // A different setting is looked at.
    a.with(|m, cx| m.configure(false, None, cx));
    assert!(!a.timer());
}

#[test]
fn automatic_sync_keeps_its_schedule_with_no_window() {
    let hub = Hub::default();
    let (mut a, b) = two_in_step(&hub);
    a.write("hosts.json", HOSTS);
    a.sync_now();
    let coordinator = a.grant_every_host();
    // Another Mac changes the Host and the snippets meanwhile.
    assert_eq!(Mac::other_mac(&hub, b.path()), Ok(Outcome::Pulled));
    let moved = HOSTS.replace("\"port\":22", "\"port\":2222");
    std::fs::write(b.path().join("hosts.json"), moved).unwrap();
    std::fs::write(b.path().join("snippets.json"), r#"["top"]"#).unwrap();
    assert_eq!(Mac::other_mac(&hub, b.path()), Ok(Outcome::Pushed));
    let granted = |a: &Mac| {
        a.app
            .read(|cx| coordinator.read(cx).snapshot().grants.len())
    };
    assert_eq!(granted(&a), 1);

    assert!(!a.timer(), "nobody has turned automatic sync on");

    // Nobody opened a window: the module was told the settings, and that is all.
    a.with(|m, cx| m.configure(true, Some("git@example.test:tern.git".into()), cx));
    assert!(a.timer());
    a.polls(1);
    assert_eq!(
        a.outcome(),
        SyncOutcome::Downloaded,
        "the sync ran when it was due"
    );
    assert_eq!(a.read("snippets.json"), r#"["top"]"#);
    assert_eq!(granted(&a), 0, "the Host that changed lost its Grant");
    assert_eq!(
        text(&a.log(), Kind::Activity).last(),
        Some(&"Downloaded from the remote"),
        "the Activity list holds it for the window that opens later"
    );

    // Automatic sync off: the timer is gone, and so is every read.
    a.with(|m, cx| m.configure(false, Some("git@example.test:tern.git".into()), cx));
    assert!(!a.timer(), "no timer, so no file is read");
    std::fs::write(b.path().join("snippets.json"), r#"["pwd"]"#).unwrap();
    assert_eq!(Mac::other_mac(&hub, b.path()), Ok(Outcome::Pushed));
    a.polls(200);
    assert_eq!(a.read("snippets.json"), r#"["top"]"#);
}

#[test]
fn an_automatic_sync_with_the_vault_locked_records_waiting_for_vault() {
    let hub = Hub::default();
    let mut a = Mac::new(&hub);
    a.with(|m, cx| m.configure(true, Some("git@example.test:tern.git".into()), cx));
    a.polls(1);
    assert!(a.waiting());
}

const REMOTE: &str = "git@example.test:tern.git";

impl Mac {
    /// Automatic sync on with a remote, the vault locked, one poll: the module is waiting for it.
    fn waiting_for_the_vault(hub: &Hub) -> Self {
        let mut a = Self::new(hub);
        a.with(|m, cx| m.configure(true, Some(REMOTE.into()), cx));
        a.polls(1);
        assert!(a.waiting(), "set up: the wait is on");
        a
    }

    fn waiting(&self) -> bool {
        self.app
            .read(|cx| self.module.read(cx).state().waiting_for_vault)
    }
}

#[test]
fn turning_automatic_sync_off_ends_the_wait_for_the_vault() {
    let hub = Hub::default();
    let mut a = Mac::waiting_for_the_vault(&hub);
    a.with(|m, cx| m.configure(false, Some(REMOTE.into()), cx));
    assert!(!a.waiting());
}

#[test]
fn removing_the_remote_ends_the_wait_for_the_vault() {
    let hub = Hub::default();
    let mut a = Mac::waiting_for_the_vault(&hub);
    a.with(|m, cx| m.configure(true, None, cx));
    assert!(!a.waiting());
}

#[test]
fn a_sync_that_starts_after_the_unlock_is_no_longer_waiting_for_the_vault() {
    let hub = Hub::default();
    let mut a = Mac::waiting_for_the_vault(&hub);
    a.with(|m, cx| {
        m.sync_now(PASS, cx);
        assert!(m.busy(), "it started");
        assert!(
            !m.state().waiting_for_vault,
            "the sync runs now, so the tip is not to say it waits for the vault"
        );
    });
}

#[test]
fn waiting_for_the_vault_keeps_the_last_failure_until_a_sync_succeeds() {
    let hub = Hub::default();
    let mut a = Mac::new(&hub);
    hub.down(Some("unreachable"));
    a.sync_now();
    a.app.update(Keeper::lock);

    a.with(|m, cx| m.configure(true, Some("git@example.test:tern.git".into()), cx));
    a.polls(1);

    assert_eq!(a.outcome(), SyncOutcome::Failed("unreachable".into()));
    let pill = a.app.read(|cx| {
        let m = a.module.read(cx);
        crate::chrome_list::SyncPill::of(m.busy(), m.state())
    });
    assert_eq!(
        pill.dot,
        Some(crate::indicator::Dot::Closed),
        "the danger marker stays"
    );
    assert_eq!(
        pill.tip,
        "Sync, Automatic sync is waiting for the vault to be unlocked"
    );

    // The remote is back and the person unlocks the vault by syncing: the failure goes, with
    // the wait.
    hub.down(None);
    a.sync_now();
    assert_eq!(a.outcome(), SyncOutcome::Uploaded);
    assert!(!a.waiting());
    let pill = a.app.read(|cx| {
        let m = a.module.read(cx);
        crate::chrome_list::SyncPill::of(m.busy(), m.state())
    });
    assert_eq!(pill.dot, None, "the danger marker is gone");
    assert_eq!(pill.tip, "Sync, Uploaded this Mac's changes");
}

#[test]
fn a_background_sync_that_changed_the_idle_time_tells_the_keeper_with_no_window() {
    use crate::keeper::LockRule;
    use crate::settings::Settings;

    let hub = Hub::default();
    let (mut a, b) = two_in_step(&hub);
    let rule = |a: &mut Mac| a.app.read(Keeper::lock_rule);
    assert_eq!(rule(&mut a), LockRule::default());

    // Another Mac changes the idle time and the sleep lock.
    Settings {
        vault_lock_minutes: 5,
        vault_lock_on_sleep: false,
        ..Settings::default()
    }
    .save(b.path())
    .unwrap();
    assert_eq!(Mac::other_mac(&hub, b.path()), Ok(Outcome::Pushed));

    a.background();

    assert_eq!(
        rule(&mut a),
        LockRule {
            minutes: 5,
            on_sleep: false
        }
    );
}
