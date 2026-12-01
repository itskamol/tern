//! When the vault locks by itself, decided in the keeper from three facts it is told: the lock
//! rule (Settings -> Vault), the moment of the person's last input to a tern window, and the
//! `now` of the question. The questions take that `now`, so a test moves time by passing a
//! later one; the keeper's own check reads the app's clock, which a test moves too.
//!
//! The keeper asks itself, with no window needed: one timer, set for the moment the vault is
//! due, and only while a vault is open and the rule has an idle time. A key press moves the
//! last input and starts nothing: the timer, when it fires, sees the input and sets itself
//! again for what is left.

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
}

impl Default for IdleWatch {
    fn default() -> Self {
        Self {
            rule: LockRule::default(),
            last_input: Instant::now(),
            check: None,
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
        cx.global_mut::<Self>().idle.rule = rule;
        Self::set_idle_check(cx);
    }

    /// The person pressed a key or the mouse at `now`, in a tern window.
    pub fn person_was_active(now: Instant, cx: &mut App) {
        cx.global_mut::<Self>().idle.last_input = now;
    }

    /// Whether the open vault is due to lock for idleness at `now`.
    pub fn idle_due(now: Instant, cx: &App) -> bool {
        let k = cx.global::<Self>();
        k.open.is_some()
            && idle_expired(
                now.saturating_duration_since(k.idle.last_input),
                k.idle.rule.minutes,
            )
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

impl Keeper {
    /// Sets the timer that asks when the vault is due, in place of the one there is: called
    /// when a vault opens and when the rule changes, so a new idle time applies at once. With no
    /// open vault or no idle time there is no timer at all.
    pub(super) fn set_idle_check(cx: &mut App) {
        let k = cx.global_mut::<Self>();
        k.idle.check = None;
        if k.open.is_none() || k.idle.rule.minutes == 0 {
            return;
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
        let limit = Duration::from_secs(u64::from(k.idle.rule.minutes) * 60);
        Look::Wait(limit.saturating_sub(now.saturating_duration_since(k.idle.last_input)))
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

/// Whether a vault idle for `idle` should lock; `minutes` is the setting, 0 meaning never.
fn idle_expired(idle: Duration, minutes: u32) -> bool {
    minutes > 0 && idle >= Duration::from_secs(u64::from(minutes) * 60)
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
