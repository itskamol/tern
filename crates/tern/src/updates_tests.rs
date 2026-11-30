//! The update sequence in a test app with no window: the feed, the download and the install
//! are fakes, so nothing touches the network or the disk beyond the temporary folder.
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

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

    /// The window tells the module whether "Check for updates" is on.
    fn tell_daily_check(&mut self, on: bool) {
        self.act(|u, cx| u.set_daily_check(on, cx));
    }

    /// Time goes by on the timers and on the clock the module reads.
    fn pass(&mut self, fake: &Fake, by: Duration) {
        fake.pass(by);
        self.app.advance_clock(by);
        self.app.run_until_parked();
    }

    fn act(&mut self, f: impl FnOnce(&mut Updates, &mut Context<Updates>)) {
        self.app.update(|cx| self.updates.update(cx, f));
        self.app.run_until_parked();
    }

    /// tern quits: the app runs its quit handlers, with no window left.
    fn quit(&mut self) {
        self.app.update(|cx| cx.shutdown());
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
fn a_staged_update_is_installed_when_tern_quits_with_no_window() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    fake.offer("0.9.0");
    let mut h = harness(dir.path(), &fake);
    h.check_now();
    assert_eq!(fake.installs(), 0, "nothing is installed before tern quits");
    h.quit();
    assert_eq!(fake.installs(), 1);
}

#[test]
fn quitting_after_restart_now_does_not_install_again() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    fake.offer("0.9.0");
    let mut h = harness(dir.path(), &fake);
    h.check_now();
    assert_eq!(h.install_staged(), Ok(true), "Restart now");
    h.quit();
    assert_eq!(fake.installs(), 1);
}

#[test]
fn nothing_is_installed_at_quit_when_nothing_is_staged() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    let mut h = harness(dir.path(), &fake);
    h.check_now();
    h.quit();
    assert_eq!(fake.installs(), 0);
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

const HOUR: Duration = Duration::from_secs(60 * 60);

#[test]
fn with_only_the_menu_bar_item_left_the_daily_check_keeps_its_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    let mut h = harness(dir.path(), &fake);
    h.tell_daily_check(true);
    assert_eq!(fake.checks(), 1, "one is due at launch");
    for _ in 0..23 {
        h.pass(&fake, HOUR);
    }
    assert_eq!(fake.checks(), 1, "nothing before a day has passed");
    h.pass(&fake, HOUR);
    assert_eq!(fake.checks(), 2, "a day after the last");
    for _ in 0..48 {
        h.pass(&fake, HOUR);
    }
    assert_eq!(fake.checks(), 4, "and a check a day after that, no more");
}

#[test]
fn the_daily_schedule_wakes_the_module_about_once_a_day_and_no_more_often() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    let mut h = harness(dir.path(), &fake);
    h.tell_daily_check(true);
    for _ in 0..72 {
        h.pass(&fake, HOUR);
    }
    // Four wakes in three days (launch, then one a day), a few looks at the clock each.
    assert!(fake.clock_looks() < 24, "{} looks", fake.clock_looks());
}

#[test]
fn a_check_made_by_hand_moves_the_next_daily_check_a_day_on() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    let mut h = harness(dir.path(), &fake);
    h.tell_daily_check(true);
    h.pass(&fake, 10 * HOUR);
    h.check_now();
    assert_eq!(fake.checks(), 2);
    h.pass(&fake, 14 * HOUR);
    assert_eq!(
        fake.checks(),
        2,
        "a day after the first is not a day after the last"
    );
    h.pass(&fake, 10 * HOUR);
    assert_eq!(fake.checks(), 3, "a day after the one made by hand");
}

#[test]
fn telling_the_module_again_does_not_start_a_second_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    let mut h = harness(dir.path(), &fake);
    h.tell_daily_check(true);
    h.tell_daily_check(true);
    h.pass(&fake, 24 * HOUR);
    assert_eq!(fake.checks(), 2, "one at launch, one a day later");
}

#[test]
fn with_the_setting_off_no_daily_check_runs_and_turning_it_on_starts_the_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    let mut h = harness(dir.path(), &fake);
    h.tell_daily_check(false);
    h.pass(&fake, 72 * HOUR);
    assert_eq!(fake.checks(), 0);
    h.tell_daily_check(true);
    assert_eq!(fake.checks(), 1);
    h.tell_daily_check(false);
    h.pass(&fake, 72 * HOUR);
    assert_eq!(fake.checks(), 1, "turned off again: the timer is gone");
}

#[test]
fn a_build_that_never_checks_on_its_own_does_not_even_with_the_setting_on() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::without_daily_check();
    let mut h = harness(dir.path(), &fake);
    h.tell_daily_check(true);
    h.pass(&fake, 72 * HOUR);
    assert_eq!(fake.checks(), 0);
}

#[test]
fn a_waiting_update_is_not_announced_again_by_the_daily_check() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new();
    fake.offer("0.9.0");
    let mut h = harness(dir.path(), &fake);
    h.tell_daily_check(true);
    h.pass(&fake, 48 * HOUR);
    assert_eq!(fake.checks(), 1);
    assert_eq!(h.list(), [(Kind::Alert, READY.to_owned())]);
}
