//! The status dot: one drawing for the sidebar, a Tab and the status line. What a dot shows
//! comes from its state alone (tone, ring, breathing); only the size differs by place.

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Animation, AnimationExt as _, AnyElement, Div, ElementId, Hsla, IntoElement as _, Styled, div,
    pulsating_between, px,
};

use crate::indicator::Dot;

/// zeron's `zeron-pulse` loader: 2.4 s, opacity 0.08 → 1.
const PULSE: Duration = Duration::from_millis(2400);

/// A Tab's and the status line's dot, in points: zeron's status dot.
pub const SIZE: f32 = 6.0;

/// A `size` pt dot for `dot`, in `color` (the dot's own, `Dot::color` on the surface it is
/// drawn on). gpui holds a breathing dot still under `App::reduce_motion`, and keeps every
/// breathing dot in step, so a Host's dots in the sidebar, on its Tab and in the status line
/// breathe together. `id` tells this dot's animation from the others on screen.
pub fn draw(id: impl Into<ElementId>, dot: Dot, size: f32, color: Hsla) -> AnyElement {
    breathe(id, dot, disc(dot, size, color))
}

/// The dot still: a filled disc, or a ring while it waits for the person.
pub fn disc(dot: Dot, size: f32, color: Hsla) -> Div {
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .when(dot.hollow(), |d| d.border_1())
        .map(|d| paint(d, dot, color))
}

/// `style` with `dot` drawn in `color`: the disc's fill, or the ring's edge.
pub fn paint<S: Styled>(style: S, dot: Dot, color: Hsla) -> S {
    if dot.hollow() {
        style.border_color(color)
    } else {
        style.bg(color)
    }
}

/// `disc` breathing while `dot` pulses.
pub fn breathe(id: impl Into<ElementId>, dot: Dot, disc: Div) -> AnyElement {
    if dot.pulses() {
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
#[allow(clippy::unwrap_used)]
mod tests {
    //! The status dot where a person sees it: the sidebar, a Tab and the status line, drawn in the
    //! main window opened on a folder the test passes in. The contrast tests draw nothing: they
    //! ask the palettes for the colours.

    use crate::connections::{self, Connection};
    use crate::indicator::Dot;
    use crate::settings::Settings;
    use crate::shell::testing::TestShell;
    use crate::tabs_store::{SavedKind, SavedTab, SavedTabs};
    use crate::theme::surface::{Fill, Ground, Surface};
    use crate::theme::tests::{every_look, rgb_u32};
    use crate::theme::{contrast_ratio, flatten};

    /// A window with one Saved connection, `web`, open in a Tab, its Session not yet dialled.
    fn window_on_web(dir: &std::path::Path) -> TestShell {
        connections::save(
            dir,
            &[Connection {
                name: "web".into(),
                host: "10.0.0.1".into(),
                port: 22,
                user: "deploy".into(),
                ..Connection::default()
            }],
        )
        .unwrap();
        SavedTabs {
            tabs: vec![SavedTab {
                kind: SavedKind::Ssh {
                    alias: "web".into(),
                },
                title: None,
            }],
            active: 0,
        }
        .save(dir)
        .unwrap();
        TestShell::open(dir)
    }

    fn start_dialling(shell: &mut TestShell) {
        let session = shell.active_session();
        shell.update(|_, _, cx| session.update(cx, |sess, cx| sess.connecting_for_test(cx)));
    }

    /// How many animation frames the window asks for with `web` dialling.
    fn frames_while_dialling(dir: &std::path::Path) -> usize {
        let mut shell = window_on_web(dir);
        start_dialling(&mut shell);
        // The first frame of a window asks for one more on its own account.
        shell.frames_asked();
        shell.frames_asked()
    }

    #[test]
    fn a_connecting_host_breathes_in_the_sidebar_on_its_tab_and_in_the_status_line() {
        let with_line = tempfile::tempdir().unwrap();
        let without_line = tempfile::tempdir().unwrap();
        Settings {
            show_status_line: false,
            ..Settings::default()
        }
        .save(without_line.path())
        .unwrap();
        let everywhere = frames_while_dialling(with_line.path());
        // What the status line's dot asks for by itself is what one dot asks for.
        let one_dot = everywhere - frames_while_dialling(without_line.path());

        assert!(one_dot > 0, "the status line's dot breathes");
        assert_eq!(
            everywhere,
            3 * one_dot,
            "the sidebar, the Tab and the status line"
        );
    }

    #[test]
    fn under_reduce_motion_no_dot_breathes() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = window_on_web(dir.path());
        start_dialling(&mut shell);
        shell.update(|_, _, cx| cx.set_reduce_motion(true));
        shell.frames_asked();
        assert_eq!(shell.frames_asked(), 0);
    }

    #[test]
    fn nothing_ticks_while_no_dot_is_connecting() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = window_on_web(dir.path());
        shell.frames_asked();
        assert_eq!(shell.frames_asked(), 0);
    }

    #[test]
    fn a_dot_is_drawn_at_full_strength() {
        for t in every_look() {
            for dot in DOTS {
                assert_eq!(dot.color(&t, Surface::WINDOW).a, 1.0, "{:?}", t.look());
            }
        }
    }

    const DOTS: [Dot; 5] = [
        Dot::Idle,
        Dot::Connecting,
        Dot::WaitingForInput,
        Dot::Connected,
        Dot::Closed,
    ];

    #[test]
    fn every_dot_holds_three_to_one_on_every_surface_a_dot_is_drawn_on() {
        // A sidebar row is on the window colour, or on the fill of the Host with the keyboard; a
        // Tab's dots are on the window colour, the hover fill under the pointer, the active
        // fill, or the accent of a drop target while a drag is over the Tab; the Sync pill's on
        // the window colour or its hover fill; the status line's on the terminal background.
        let on = |fill| Surface::on(Ground::Window, fill);
        for t in every_look() {
            for surface in [
                Surface::WINDOW,
                on(Fill::Filled),
                on(Fill::Hover),
                on(Fill::Active),
                on(Fill::DropTarget),
                on(Fill::SyncHover),
                Surface::TERMINAL,
            ] {
                let under = t.fill(surface);
                for dot in DOTS {
                    let c = dot.color(&t, surface);
                    let ratio = contrast_ratio(rgb_u32(flatten(c, under)), rgb_u32(under));
                    assert!(
                        ratio >= 3.0,
                        "{:?} {dot:?} on {surface:?}: {ratio:.2}",
                        t.look()
                    );
                }
            }
        }
    }

    #[test]
    fn an_idle_dot_on_a_drop_target_takes_the_icon_colour() {
        for t in every_look() {
            let drop = Surface::on(Ground::Window, Fill::DropTarget);
            assert_eq!(
                rgb_u32(Dot::Idle.color(&t, drop)),
                rgb_u32(t.muted),
                "{:?}",
                t.look()
            );
        }
    }
}
