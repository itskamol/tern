//! When the vault locks by itself, decided in the keeper from three facts it is told: the lock
//! rule (Settings -> Vault), the moment of the person's last input to a tern window, and the
//! `now` of the question. No caller reads a clock for it, so a test moves time by passing a
//! later `now`.

use std::time::{Duration, Instant};

use gpui::App;

use super::Keeper;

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

/// The rule and the last input it counts from.
#[derive(Debug)]
pub(super) struct IdleWatch {
    rule: LockRule,
    last_input: Instant,
}

impl Default for IdleWatch {
    fn default() -> Self {
        Self {
            rule: LockRule::default(),
            last_input: Instant::now(),
        }
    }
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
