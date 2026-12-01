//! The status dot where a person sees it: the sidebar, a Tab and the status line, drawn in the
//! main window opened on a folder the test passes in.
#![allow(clippy::unwrap_used)]

use crate::connections::{self, Connection};
use crate::indicator::Dot;
use crate::settings::Settings;
use crate::shell::testing::TestShell;
use crate::status_dot::Look;
use crate::tabs_store::{SavedKind, SavedTab, SavedTabs};
use crate::theme::surface::{Fill, Ground, Surface, Text};
use crate::theme::{Theme, contrast_ratio, flatten};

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

fn rgb_of(c: gpui::Hsla) -> u32 {
    let c = gpui::Rgba::from(c);
    let ch = |v: f32| (v * 255.0).round() as u32;
    ch(c.r) << 16 | ch(c.g) << 8 | ch(c.b)
}

/// Both palettes, plain and strengthened.
fn palettes() -> Vec<Theme> {
    [Theme::zeron_dark(), Theme::zeron_light()]
        .into_iter()
        .flat_map(|t| [t, t.with_increased_contrast()])
        .collect()
}

#[test]
fn an_idle_dot_is_the_faint_colour_at_full_strength() {
    for t in palettes() {
        assert_eq!(
            Look::of(Dot::Idle, &t).color,
            t.text_on(Text::Mark, Surface::WINDOW)
        );
    }
}

#[test]
fn an_idle_dot_holds_three_to_one_on_every_surface_a_dot_is_drawn_on() {
    for t in palettes() {
        let dot = Look::of(Dot::Idle, &t).color;
        // A sidebar row is on the shell, or on the fill of the Host with the keyboard; a Tab's
        // dots are on the shell, the hover fill under the pointer or the active fill; the
        // status line's dot is on the terminal background.
        for (what, surface) in [
            ("the shell", t.shell),
            (
                "a filled row",
                t.fill(Surface::on(Ground::Window, Fill::Filled)),
            ),
            (
                "a Tab under the pointer",
                t.fill(Surface::on(Ground::Window, Fill::Hover)),
            ),
            (
                "the active Tab",
                t.fill(Surface::on(Ground::Window, Fill::Active)),
            ),
            ("the status line", t.fill(Surface::TERMINAL)),
        ] {
            let ratio = contrast_ratio(rgb_of(flatten(dot, surface)), rgb_of(surface));
            assert!(ratio >= 3.0, "light {} on {what}: {ratio}", t.light);
        }
    }
}

#[test]
fn every_state_is_drawn_at_full_strength_with_the_ring_and_breathing_of_the_state() {
    let t = Theme::zeron_dark();
    for dot in [
        Dot::Idle,
        Dot::Connecting,
        Dot::WaitingForInput,
        Dot::Connected,
        Dot::Closed,
    ] {
        let look = Look::of(dot, &t);
        assert_eq!(look.color, dot.color(&t));
        assert_eq!(look.color.a, 1.0, "{dot:?}");
        assert_eq!(look.ring, dot == Dot::WaitingForInput, "{dot:?}");
        assert_eq!(look.breathes, dot == Dot::Connecting, "{dot:?}");
    }
}
