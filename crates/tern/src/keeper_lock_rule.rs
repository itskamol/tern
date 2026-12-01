//! When the vault locks by itself, decided in the keeper from three facts it is told: the lock
//! rule (Settings -> Vault), the moment of the person's last input to a tern window, and the
//! `now` of the question. The questions take that `now`, so a test moves time by passing a
//! later one; the keeper's own check reads the app's clock, which a test moves too.
//!
//! The keeper asks itself, with no window needed: one timer, set for the moment the vault is
//! due, and only while a vault is open and the rule has an idle time. A key press moves the
//! last input and starts nothing: the timer, when it fires, sees the input and sets itself
//! again for what is left.
//!
//! Nothing but the person's input counts, and that includes what opens the vault. A passphrase
//! or PIN they type and a click on the Keychain button are their input. The automatic Keychain
//! read needs nobody at the Mac, so it is not made once the idle time has passed since the
//! last input: the person is asked. An Agent's request never opens the vault.

use std::time::{Duration, Instant};

use gpui::{App, Task};

use super::Keeper;
use crate::activity_log::ActivityLog;
use crate::settings::Settings;

/// The person's choices about when the vault locks (Settings -> Vault).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockRule {
    /// Lock after this many idle minutes; 0 means never.
    pub minutes: u32,
    /// Lock when the Mac sleeps, the screen locks or the session switches.
    pub on_sleep: bool,
}

impl Default for LockRule {
    fn default() -> Self {
        Self {
            minutes: 0,
            on_sleep: true,
        }
    }
}

impl From<&Settings> for LockRule {
    fn from(settings: &Settings) -> Self {
        Self {
            minutes: settings.vault_lock_minutes,
            on_sleep: settings.vault_lock_on_sleep,
        }
    }
}

/// The rule, the last input it counts from, and the timer that asks when the vault is due.
pub(super) struct IdleWatch {
    rule: LockRule,
    last_input: Instant,
    /// The one timer: set while a vault is open and the rule has an idle time, dropped when the
    /// vault locks or the rule turns the idle lock off.
    check: Option<Task<()>>,
    /// How many timers were set, for a test to see that a key press sets none.
    #[cfg(test)]
    timers_set: u32,
}

impl Default for IdleWatch {
    fn default() -> Self {
        Self {
            rule: LockRule::default(),
            last_input: Instant::now(),
            check: None,
            #[cfg(test)]
            timers_set: 0,
        }
    }
}

/// What the keeper's timer does after looking.
enum Look {
    /// Nothing to wait for: the vault is locked, or the idle lock is off, or it just locked.
    Done,
    /// Not due yet: look again in this long.
    Wait(Duration),
}

impl Keeper {
    /// The lock rule the keeper holds.
    pub fn lock_rule(cx: &App) -> LockRule {
        cx.global::<Self>().idle.rule
    }

    /// Tells the keeper the lock rule: when a window is built, when Settings changes it, and
    /// after a sync changed the settings. A new idle time counts from the last input.
    pub fn set_lock_rule(rule: LockRule, cx: &mut App) {
        let k = cx.global_mut::<Self>();
        // The rule it has already: the timer set for it stands.
        if k.idle.rule == rule {
            return;
        }
        k.idle.rule = rule;
        Self::set_idle_check(cx);
    }

    /// The person pressed a key or the mouse at `now`, in a tern window.
    pub fn person_was_active(now: Instant, cx: &mut App) {
        cx.global_mut::<Self>().idle.last_input = now;
    }

    /// Whether the open vault is due to lock for idleness at `now`.
    pub fn idle_due(now: Instant, cx: &App) -> bool {
        let k = cx.global::<Self>();
        k.open.is_some() && k.idle.rule.minutes > 0 && k.idle.left(now).is_none()
    }

    /// Locks the vault if it is due at `now`; says after how many idle minutes it did.
    pub fn lock_if_idle(now: Instant, cx: &mut App) -> Option<u32> {
        if !Self::idle_due(now, cx) {
            return None;
        }
        let minutes = cx.global::<Self>().idle.rule.minutes;
        Self::lock(cx).then_some(minutes)
    }
}

impl IdleWatch {
    /// How long the vault still has at `now` before it is due: `None` when its time is up. The
    /// one statement of the rule: "is it due" and "how long does the timer wait" both ask it,
    /// so the timer never waits for nothing. Only asked while the rule has an idle time.
    fn left(&self, now: Instant) -> Option<Duration> {
        time_left(
            now.saturating_duration_since(self.last_input),
            self.rule.minutes,
        )
    }
}

impl Keeper {
    /// The person did something only they can do, just now: typed what opens the vault, or
    /// clicked the Keychain button.
    pub(super) fn person_is_here(cx: &mut App) {
        let now = cx.background_executor().now();
        Self::person_was_active(now, cx);
    }

    /// Whether the idle time has passed since the person's last input, with a vault open or
    /// not. While it has, the keeper opens nothing on its own. Never with the idle lock off.
    pub(super) fn person_is_away(cx: &App) -> bool {
        let now = cx.background_executor().now();
        let k = cx.global::<Self>();
        k.idle.rule.minutes > 0 && k.idle.left(now).is_none()
    }

    /// Sets the timer that asks when the vault is due, in place of the one there is: called
    /// when a vault opens and when the rule changes, so a new idle time applies at once. With no
    /// open vault or no idle time there is no timer at all.
    pub(super) fn set_idle_check(cx: &mut App) {
        let k = cx.global_mut::<Self>();
        k.idle.check = None;
        if k.open.is_none() || k.idle.rule.minutes == 0 {
            return;
        }
        #[cfg(test)]
        {
            k.idle.timers_set += 1;
        }
        let task = cx.spawn(async move |cx| {
            loop {
                match cx.update(Self::look_at_idle) {
                    Look::Done => break,
                    Look::Wait(wait) => cx.background_executor().timer(wait).await,
                }
            }
        });
        cx.global_mut::<Self>().idle.check = Some(task);
    }

    /// Stops the timer: the vault locked.
    pub(super) fn end_idle_check(cx: &mut App) {
        cx.global_mut::<Self>().idle.check = None;
    }

    /// One look at the clock: locks the vault if it is due, saying so in the Activity list
    /// (the app's, so it is there with no window), else says how long until it will be.
    fn look_at_idle(cx: &mut App) -> Look {
        let now = cx.background_executor().now();
        if let Some(minutes) = Self::lock_if_idle(now, cx) {
            ActivityLog::raise(cx, |log, cx| {
                log.activity(format!("Vault locked after {minutes} minutes idle"), cx);
            });
            return Look::Done;
        }
        let k = cx.global::<Self>();
        if k.open.is_none() || k.idle.rule.minutes == 0 {
            return Look::Done;
        }
        // Not due, so there is time left; with none there would be nothing to wait for.
        k.idle.left(now).map_or(Look::Done, Look::Wait)
    }

    /// How many timers were set so far: a test of "a key press sets none".
    #[cfg(test)]
    pub(crate) fn idle_timers_set(cx: &App) -> u32 {
        cx.global::<Self>().idle.timers_set
    }

    /// Whether the timer is set: a test of "no timer while locked or with the idle lock off".
    #[cfg(test)]
    pub(crate) fn idle_check_running(cx: &App) -> bool {
        cx.global::<Self>()
            .idle
            .check
            .as_ref()
            .is_some_and(|t| !t.is_ready())
    }
}

/// How long a vault idle for `idle` still has under an idle time of `minutes`: `None` once the
/// whole time has passed, to the moment.
fn time_left(idle: Duration, minutes: u32) -> Option<Duration> {
    Duration::from_secs(u64::from(minutes) * 60)
        .checked_sub(idle)
        .filter(|left| !left.is_zero())
}

/// Whether a vault idle for `idle` should lock; `minutes` is the setting, 0 meaning never.
#[cfg(test)]
fn idle_expired(idle: Duration, minutes: u32) -> bool {
    minutes > 0 && time_left(idle, minutes).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_only_after_the_whole_idle_period_and_never_when_off() {
        let m = |n: u64| Duration::from_secs(n * 60);
        assert!(!idle_expired(m(14), 15));
        assert!(idle_expired(m(15), 15));
        assert!(idle_expired(m(90), 5));
        assert!(!idle_expired(m(10_000), 0));
        assert!(!idle_expired(Duration::ZERO, 5));
    }
}
