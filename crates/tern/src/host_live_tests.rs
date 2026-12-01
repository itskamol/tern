//! Host live state over stand-in panes: which Host a Pane counts for, and what a Host with
//! several Sessions shows.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::split::{Direction, Floor};
use crate::tab_set::TabStore;
use crate::tab_set::tests::P;
use crate::tabs_store::SavedTabs;

struct Nowhere;

impl TabStore for Nowhere {
    fn save(&self, _: &SavedTabs) {}
}

fn tabs() -> TabSet<P> {
    TabSet::new(Box::new(Nowhere), false)
}

fn live(tabs: &TabSet<P>) -> HostLive {
    HostLive::of(tabs, |p| Some(p.state))
}

#[test]
fn an_open_files_tab_does_not_light_a_saved_connection_named_files() {
    let mut tabs = tabs();
    tabs.open("web".into(), P(1, "web").at(Dot::Connected));
    tabs.open("Files".into(), P(1000, "Files"));
    let files = live(&tabs);
    assert_eq!(
        (
            files.host("Files").dot(),
            files.host("Files").has_keyboard()
        ),
        (None, false),
        "the Files tab is in front"
    );
}

#[test]
fn a_files_pane_with_the_keyboard_counts_for_no_host() {
    let mut tabs = tabs();
    tabs.open("Files".into(), P(1, "Files").at(Dot::Connected));
    tabs.open("Files".into(), P(1000, "Files").at(Dot::Connected));
    let files = live(&tabs);
    assert_eq!(
        files.host("Files").sessions(),
        [((1, 1), Dot::Connected)],
        "only the session pane counts"
    );
    assert!(!files.host("Files").has_keyboard());
}

#[test]
fn a_host_only_inside_another_hosts_tab_shows_its_state() {
    let mut tabs = tabs();
    tabs.open("web".into(), P(1, "web").at(Dot::Idle));
    tabs.split(
        1,
        Direction::Down,
        P(2, "db").at(Dot::Connected),
        Floor::cells(100.0, 20.0),
    )
    .unwrap();
    tabs.focus_pane(1);
    let db = live(&tabs);
    assert_eq!(db.host("db").source(), Some(((1, 2), Dot::Connected)));
    assert!(!db.host("db").has_keyboard());
    assert!(db.host("web").has_keyboard());
}

#[test]
fn a_host_with_no_session_shows_no_dot() {
    let mut tabs = tabs();
    tabs.open("web".into(), P(1, "web").at(Dot::Connected));
    let none = live(&tabs);
    assert_eq!(none.host("db").dot(), None);
    assert!(!none.host("db").has_keyboard());
}

/// The state shown by a Host whose Sessions are, in strip order, in `states`.
fn shown(states: &[Dot]) -> Option<Dot> {
    let mut tabs = tabs();
    for (n, dot) in states.iter().enumerate() {
        tabs.open("web".into(), P(n as PaneId + 1, "web").at(*dot));
    }
    live(&tabs).host("web").dot()
}

#[test]
fn several_sessions_show_a_question_first_then_connecting_connected_closed_idle() {
    use Dot::*;
    let order = [WaitingForInput, Connecting, Connected, Closed, Idle];
    for pair in order.windows(2) {
        let (first, then) = (pair[0], pair[1]);
        assert_eq!(
            shown(&[first, then]),
            Some(first),
            "{first:?} before {then:?}"
        );
        assert_eq!(
            shown(&[then, first]),
            Some(first),
            "{first:?} after {then:?}"
        );
    }
}

#[test]
fn a_question_is_shown_before_a_live_session_and_a_live_one_before_a_closed_one() {
    assert_eq!(
        shown(&[Dot::Connected, Dot::WaitingForInput]),
        Some(Dot::WaitingForInput)
    );
    assert_eq!(shown(&[Dot::Closed, Dot::Connected]), Some(Dot::Connected));
    assert_eq!(shown(&[Dot::Closed, Dot::Idle]), Some(Dot::Closed));
}

#[test]
fn the_keyboard_is_on_the_host_of_the_active_tab_s_focused_pane() {
    let mut tabs = tabs();
    tabs.open("web".into(), P(1, "web").at(Dot::Connected));
    tabs.open("db".into(), P(2, "db").at(Dot::Connected));
    tabs.activate(0);
    let front = live(&tabs);
    assert_eq!(
        [
            front.host("web").has_keyboard(),
            front.host("db").has_keyboard()
        ],
        [true, false]
    );
}

/// A Tab with a Pane for each of `hosts` in a row, ids from `first_id` up.
fn open_split(tabs: &mut TabSet<P>, first_id: PaneId, hosts: &[(&'static str, Dot)]) {
    let (name, dot) = hosts[0];
    tabs.open(name.into(), P(first_id, name).at(dot));
    for (n, (name, dot)) in hosts.iter().enumerate().skip(1) {
        tabs.split(
            first_id + n as PaneId - 1,
            Direction::Right,
            P(first_id + n as PaneId, name).at(*dot),
            Floor::cells(100.0, 20.0),
        )
        .unwrap();
    }
}

#[test]
fn connecting_to_a_host_goes_to_the_pane_its_state_comes_from() {
    let mut tabs = tabs();
    tabs.open("web".into(), P(1, "web").at(Dot::Closed));
    tabs.open("db".into(), P(2, "db").at(Dot::Connected));
    tabs.open("web".into(), P(3, "web").at(Dot::Connected));
    tabs.activate(1);
    let web = live(&tabs);
    assert_eq!(
        web.host("web").source(),
        Some(((3, 3), Dot::Connected)),
        "a live Pane before a closed one, in another Tab"
    );
}

#[test]
fn connecting_to_a_host_with_no_pane_finds_none() {
    let mut tabs = tabs();
    tabs.open("web".into(), P(1, "web").at(Dot::Connected));
    assert_eq!(live(&tabs).host("db").source(), None);
}

#[test]
fn of_several_panes_in_the_top_state_the_focused_pane_of_the_active_tab_is_picked() {
    let mut tabs = tabs();
    tabs.open("web".into(), P(1, "web").at(Dot::Connected));
    open_split(
        &mut tabs,
        2,
        &[("web", Dot::Connected), ("web", Dot::Connected)],
    );
    // Tab 2 holds panes 2 and 3; the keyboard is in pane 3, tab 1 comes first in the strip.
    let web = live(&tabs);
    assert_eq!(web.host("web").source(), Some(((2, 3), Dot::Connected)));
}

#[test]
fn the_focused_pane_is_picked_only_when_it_is_in_the_top_state() {
    let mut tabs = tabs();
    open_split(
        &mut tabs,
        1,
        &[
            ("web", Dot::Connected),
            ("web", Dot::Connected),
            ("web", Dot::Closed),
        ],
    );
    tabs.focus_pane(3);
    assert_eq!(
        live(&tabs).host("web").source(),
        Some(((1, 1), Dot::Connected)),
        "the focused pane is closed: the first in reading order in the Active tab"
    );
}

#[test]
fn when_the_focused_pane_is_not_in_the_top_state_the_first_in_the_active_tab_is_picked() {
    let mut tabs = tabs();
    tabs.open("web".into(), P(1, "web").at(Dot::Connected));
    open_split(
        &mut tabs,
        2,
        &[
            ("db", Dot::Connected),
            ("web", Dot::Connected),
            ("web", Dot::Connected),
        ],
    );
    tabs.focus_pane(2);
    assert_eq!(
        live(&tabs).host("web").source(),
        Some(((2, 3), Dot::Connected)),
        "the Active tab's first web Pane, not tab 1's"
    );
}

#[test]
fn when_the_active_tab_has_none_the_first_in_the_last_tab_that_has_one_is_picked() {
    let mut tabs = tabs();
    tabs.open("web".into(), P(1, "web").at(Dot::Connected));
    open_split(
        &mut tabs,
        2,
        &[
            ("db", Dot::Connected),
            ("web", Dot::Connected),
            ("web", Dot::Connected),
        ],
    );
    tabs.open("api".into(), P(5, "api").at(Dot::Connected));
    assert_eq!(
        live(&tabs).host("web").source(),
        Some(((2, 3), Dot::Connected)),
        "the last Tab with a web Pane, its first in reading order"
    );
}
