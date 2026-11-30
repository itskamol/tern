//! The update sequence in a test app with no window: the feed, the download and the install
//! are fakes, so nothing touches the network or the disk beyond the temporary folder.
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

use std::path::Path;
use std::sync::Arc;

use gpui::{Entity, TestApp};

use super::fake::Fake;
use super::*;
use crate::update_feed::last_check;

struct Harness {
    app: TestApp,
    updates: Entity<Updates>,
    log: Entity<ActivityLog>,
}

fn harness(dir: &Path, fake: &Arc<Fake>) -> Harness {
    let mut app = TestApp::new();
    let (log, updates) = app.update(|cx| {
        let log = ActivityLog::install(cx);
        let updates = Updates::install_with(Some(dir.to_path_buf()), fake.clone(), cx);
        (log, updates)
    });
    Harness { app, updates, log }
}

impl Harness {
    fn check_now(&mut self) {
        self.act(|u, cx| u.check_now(cx));
    }

    fn daily_check(&mut self, every_launch: bool) {
        self.act(|u, cx| u.daily_check(every_launch, cx));
    }

    fn act(&mut self, f: impl FnOnce(&mut Updates, &mut Context<Updates>)) {
        self.app.update(|cx| self.updates.update(cx, f));
        self.app.run_until_parked();
    }

    fn install_staged(&mut self) -> Result<bool, String> {
        self.app
            .update(|cx| self.updates.update(cx, |u, _| u.install_staged()))
    }

    /// What the Activity list holds, oldest first.
    fn list(&self) -> Vec<(Kind, String)> {
        self.app.read(|cx| {
            self.log
                .read(cx)
                .entries()
                .map(|e| (e.kind, e.text.clone()))
                .collect()
        })
    }

    fn row(&self) -> String {
        self.app.read(|cx| self.updates.read(cx).row_text())
    }
}

const READY: &str = "tern 0.9.0 is ready; it installs when tern quits";

#[test]
fn restart_now_installs_the_staged_update_once() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    fake.offer("0.9.0");
    let mut h = harness(dir.path(), &fake);
    h.check_now();
    assert_eq!(h.install_staged(), Ok(true), "Restart now");
    assert_eq!(h.install_staged(), Ok(false), "a second click");
    assert_eq!(h.install_staged(), Ok(false), "the install at quit");
    assert_eq!(fake.installs(), 1);
}

#[test]
fn nothing_is_installed_when_nothing_is_staged() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    let mut h = harness(dir.path(), &fake);
    h.check_now();
    assert_eq!(h.install_staged(), Ok(false));
    assert_eq!(fake.installs(), 0);
}

#[test]
fn asking_for_a_check_while_an_update_is_staged_says_it_is_ready_and_downloads_nothing_more() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    fake.offer("0.9.0");
    let mut h = harness(dir.path(), &fake);
    h.check_now();
    assert_eq!(fake.stages(), 1);
    h.check_now();
    assert_eq!(fake.stages(), 1, "no second download");
    assert_eq!(fake.checks(), 2, "the feed is still asked");
    assert_eq!(
        h.list(),
        [
            (Kind::Alert, READY.to_owned()),
            (Kind::Alert, READY.to_owned())
        ]
    );
    assert!(h.row().contains("0.9.0 is downloaded"), "{}", h.row());
}

#[test]
fn the_daily_check_says_nothing_when_tern_is_up_to_date() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    let mut h = harness(dir.path(), &fake);
    h.daily_check(true);
    assert_eq!(fake.checks(), 1);
    assert_eq!(h.list(), []);
}

#[test]
fn the_daily_check_says_nothing_when_the_feed_cannot_be_reached() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    fake.say(Err(Trouble::Unreachable));
    let mut h = harness(dir.path(), &fake);
    h.daily_check(true);
    assert_eq!(fake.checks(), 1);
    assert_eq!(h.list(), []);
    assert!(!h.app.read(|cx| h.updates.read(cx).running()));
}

#[test]
fn the_daily_check_speaks_once_when_an_update_is_ready() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    fake.offer("0.9.0");
    let mut h = harness(dir.path(), &fake);
    h.daily_check(true);
    assert_eq!(h.list(), [(Kind::Alert, READY.to_owned())]);
    assert_eq!(fake.installs(), 0, "nothing is installed until tern quits");
}

#[test]
fn the_daily_check_offers_the_release_page_when_this_build_cannot_install() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::not_installable();
    fake.offer("0.9.0");
    let mut h = harness(dir.path(), &fake);
    h.daily_check(true);
    assert_eq!(
        h.list(),
        [(Kind::Alert, "tern 0.9.0 is available".to_owned())]
    );
    assert_eq!(h.install_staged(), Ok(false));
}

#[test]
fn a_manual_check_tells_the_person_how_it_went() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    let mut h = harness(dir.path(), &fake);
    h.check_now();
    fake.say(Err(Trouble::Status(503)));
    h.check_now();
    assert_eq!(
        h.list(),
        [
            (Kind::Activity, format!("tern is up to date ({CURRENT})")),
            (
                Kind::Alert,
                "Could not check for updates: GitHub answered 503; try again later".to_owned()
            ),
        ]
    );
}

#[test]
fn the_daily_check_runs_once_a_day_and_a_failed_one_counts() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    fake.say(Err(Trouble::Unreachable));
    let mut h = harness(dir.path(), &fake);
    assert_eq!(last_check(dir.path()), None);
    h.daily_check(false);
    assert_eq!(fake.checks(), 1);
    assert!(last_check(dir.path()).is_some(), "stamped though it failed");
    h.daily_check(false);
    assert_eq!(fake.checks(), 1, "not due an instant later");
    h.daily_check(true);
    assert_eq!(fake.checks(), 2, "a test feed is asked on every launch");
}

#[test]
fn a_check_while_one_runs_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    let mut h = harness(dir.path(), &fake);
    h.app.update(|cx| {
        h.updates.update(cx, |u, cx| {
            u.check_now(cx);
            u.check_now(cx);
            u.daily_check(true, cx);
        });
    });
    h.app.run_until_parked();
    assert_eq!(fake.checks(), 1);
}

#[test]
fn with_no_configuration_folder_the_daily_check_does_not_run() {
    let fake = Fake::new();
    let mut app = TestApp::new();
    let updates = app.update(|cx| {
        ActivityLog::install(cx);
        Updates::install_with(None, fake.clone(), cx)
    });
    app.update(|cx| updates.update(cx, |u, cx| u.daily_check(true, cx)));
    app.run_until_parked();
    assert_eq!(fake.checks(), 0);
}
