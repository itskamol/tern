//! The status dot: one drawing for the sidebar, a Tab and the status line. What a dot shows
//! comes from its state alone (tone, ring, breathing); only the size differs by place.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, ElementId, Hsla, IntoElement as _, Styled as _, div,
    pulsating_between, px,
};

use crate::indicator::Dot;
use crate::theme::Theme;

/// zeron's `zeron-pulse` loader: 2.4 s, opacity 0.08 → 1.
const PULSE: Duration = Duration::from_millis(2400);

/// A Tab's and the status line's dot, in points: zeron's status dot.
pub const SIZE: f32 = 6.0;

/// How a state is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// The state's colour at full strength.
    pub color: Hsla,
    /// An outline instead of a filled disc.
    pub ring: bool,
    /// The dot breathes, unless the person asked for Reduce motion.
    pub breathes: bool,
}

impl Look {
    pub fn of(dot: Dot, t: &Theme) -> Self {
        Self {
            color: dot.color(t),
            ring: dot.hollow(),
            breathes: dot.pulses(),
        }
    }
}

/// A `size` pt dot for `dot`. gpui holds a breathing dot still under `App::reduce_motion`, and
/// keeps every breathing dot in step, so a Host's dots in the sidebar, on its Tab and in the
/// status line breathe together. `id` tells this dot's animation from the others on screen.
pub fn draw(id: impl Into<ElementId>, dot: Dot, size: f32, t: &Theme) -> AnyElement {
    let look = Look::of(dot, t);
    let disc = div().flex_none().size(px(size)).rounded_full();
    let disc = if look.ring {
        disc.border_1().border_color(look.color)
    } else {
        disc.bg(look.color)
    };
    if look.breathes {
        disc.with_animation(
            id,
            Animation::new(PULSE)
                .repeat_synced()
                .with_easing(pulsating_between(0.08, 1.0)),
            |disc, alpha| disc.opacity(alpha),
        )
        .into_any_element()
    } else {
        disc.into_any_element()
    }
}

#[cfg(test)]
#[path = "status_dot_tests.rs"]
mod tests;
