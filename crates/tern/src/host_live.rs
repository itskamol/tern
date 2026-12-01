//! Host live state: for every Host, the Sessions it has, the state it shows, the Pane that
//! state comes from and whether the keyboard is on it, worked out from the tab set and each
//! Pane's state alone. Generic over the Pane, so it is tested with stand-ins and no window.

use std::collections::{BTreeMap, BTreeSet};

use crate::indicator::Dot;
use crate::split::PaneId;
use crate::tab_set::{Paned, Tab, TabId, TabSet};

/// Where a Pane is: its Tab and its id there.
pub type PaneAt = (TabId, PaneId);

/// What one Host shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostState {
    /// Each Session on the Host, in strip order and each Tab's reading order, with its state.
    sessions: Vec<(PaneAt, Dot)>,
    keyboard: bool,
    /// The Active tab and its Focused pane: where a choice among equal Sessions starts.
    front: Option<PaneAt>,
}

/// A Host no Pane is on.
static NONE: HostState = HostState {
    sessions: Vec::new(),
    keyboard: false,
    front: None,
};

impl HostState {
    /// Each Session on the Host with its state, in strip order and each Tab's reading order.
    pub fn sessions(&self) -> &[(PaneAt, Dot)] {
        &self.sessions
    }

    /// The Session the Host's state comes from: one in the state that comes first. Of several
    /// in it, the Active tab's Focused pane if it is one, else the first in reading order in
    /// the Active tab, else the first in reading order in the last Tab of the strip that has
    /// one. The row's dot and the connect action both read this.
    pub fn source(&self) -> Option<(PaneAt, Dot)> {
        let top = self.sessions().iter().map(|(_, dot)| rank(*dot)).min()?;
        let shown = || {
            self.sessions()
                .iter()
                .filter(move |(_, dot)| rank(*dot) == top)
        };
        let active = self.front.map(|(tab, _)| tab);
        let last = shown().next_back().map(|((tab, _), _)| *tab);
        shown()
            .find(|(at, _)| Some(*at) == self.front)
            .or_else(|| shown().find(|((tab, _), _)| Some(*tab) == active))
            .or_else(|| shown().find(|((tab, _), _)| Some(*tab) == last))
            .copied()
    }

    /// The Host's state; none when it has no Session.
    pub fn dot(&self) -> Option<Dot> {
        self.source().map(|(_, dot)| dot)
    }

    /// The Active tab's Focused pane is on this Host: the keyboard goes to it.
    pub fn has_keyboard(&self) -> bool {
        self.keyboard
    }
}

/// A Host's Session Panes with the id of their Tab, in strip order and each Tab's reading order.
/// A Pane that is not a Session (the Files tab's) is on no Host.
pub fn session_panes<'a, P: Paned>(
    tabs: &'a TabSet<P>,
    host: &'a str,
) -> impl Iterator<Item = (TabId, &'a P)> {
    tabs.iter().flat_map(move |tab| {
        tab.in_reading_order()
            .into_iter()
            .filter(move |pane| pane.is_session() && pane.host() == host)
            .map(move |pane| (tab.id, pane))
    })
}

impl HostState {
    /// What the Host `host` shows, `state` being a Pane's state.
    pub fn of<P: Paned>(tabs: &TabSet<P>, host: &str, state: impl Fn(&P) -> Option<Dot>) -> Self {
        let sessions = session_panes(tabs, host)
            .filter_map(|(tab, pane)| Some(((tab, pane.pane_id()), state(pane)?)))
            .collect();
        let front = tabs.active_tab().map(|tab| (tab.id, tab.front().pane_id()));
        let keyboard = tabs
            .active_tab()
            .is_some_and(|tab| tab.front().is_session() && tab.front().host() == host);
        Self {
            sessions,
            keyboard,
            front,
        }
    }
}

/// Every Host's live state, keyed by the name a Pane carries.
#[derive(Debug, Default)]
pub struct HostLive {
    hosts: BTreeMap<String, HostState>,
}

impl HostLive {
    /// `state` is a Pane's state. A Pane is on the Host whose name it carries; a Pane that is
    /// not a Session (the Files tab's) is on none.
    pub fn of<P: Paned>(tabs: &TabSet<P>, state: impl Fn(&P) -> Option<Dot>) -> Self {
        let names: BTreeSet<&str> = tabs
            .iter()
            .flat_map(Tab::panes)
            .filter(|pane| pane.is_session())
            .map(Paned::host)
            .collect();
        let hosts = names
            .into_iter()
            .map(|name| (name.to_owned(), HostState::of(tabs, name, &state)))
            .collect();
        Self { hosts }
    }

    /// The state of the Host named `name`.
    pub fn host(&self, name: &str) -> &HostState {
        self.hosts.get(name).unwrap_or(&NONE)
    }
}

/// Which state a Host with several Sessions shows: a question first, and a live Session before
/// one that closed.
fn rank(dot: Dot) -> u8 {
    match dot {
        Dot::WaitingForInput => 0,
        Dot::Connecting => 1,
        Dot::Connected => 2,
        Dot::Closed => 3,
        Dot::Idle => 4,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    //! Host live state over stand-in panes: which Host a Pane counts for, and what a Host with
    //! several Sessions shows.

    use super::*;
    use crate::split::{Direction, Floor};
    use crate::tab_set::stand_in::{StandIn, live_of, stand_in, tab_set as tabs};

    #[test]
    fn an_open_files_tab_does_not_light_a_saved_connection_named_files() {
        let mut tabs = tabs();
        tabs.open(stand_in(1, "web").at(Dot::Connected));
        tabs.open(stand_in(1000, "Files"));
        let files = live_of(&tabs);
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
    fn a_hosts_session_panes_are_in_strip_order_then_reading_order_and_no_files_pane() {
        let mut tabs = tabs();
        open_split(
            &mut tabs,
            &[
                (1, "web", Dot::Idle),
                (2, "db", Dot::Idle),
                (3, "web", Dot::Idle),
            ],
        );
        tabs.open(stand_in(1000, "web"));
        tabs.open(stand_in(4, "web"));

        let found: Vec<_> = session_panes(&tabs, "web")
            .map(|(tab, pane)| (tab, pane.pane_id()))
            .collect();

        assert_eq!(found, [(1, 1), (1, 3), (3, 4)]);
    }

    #[test]
    fn a_files_pane_with_the_keyboard_counts_for_no_host() {
        let mut tabs = tabs();
        tabs.open(stand_in(1, "Files").at(Dot::Connected));
        tabs.open(stand_in(1000, "Files").at(Dot::Connected));
        let files = live_of(&tabs);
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
        tabs.open(stand_in(1, "web").at(Dot::Idle));
        tabs.split(
            1,
            Direction::Down,
            stand_in(2, "db").at(Dot::Connected),
            Floor::cells(100.0, 20.0),
        )
        .unwrap();
        tabs.focus_pane(1);
        let db = live_of(&tabs);
        assert_eq!(db.host("db").source(), Some(((1, 2), Dot::Connected)));
        assert!(!db.host("db").has_keyboard());
        assert!(db.host("web").has_keyboard());
    }

    #[test]
    fn a_host_with_no_session_shows_no_dot() {
        let mut tabs = tabs();
        tabs.open(stand_in(1, "web").at(Dot::Connected));
        let none = live_of(&tabs);
        assert_eq!(none.host("db").dot(), None);
        assert!(!none.host("db").has_keyboard());
    }

    /// The state shown by a Host whose Sessions are, in strip order, in `states`.
    fn shown(states: &[Dot]) -> Option<Dot> {
        let mut tabs = tabs();
        for (n, dot) in states.iter().enumerate() {
            tabs.open(stand_in(n as PaneId + 1, "web").at(*dot));
        }
        live_of(&tabs).host("web").dot()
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
    fn a_question_is_shown_before_a_live_session() {
        assert_eq!(
            shown(&[Dot::Connected, Dot::WaitingForInput]),
            Some(Dot::WaitingForInput)
        );
    }

    #[test]
    fn the_keyboard_is_on_the_host_of_the_active_tab_s_focused_pane() {
        let mut tabs = tabs();
        tabs.open(stand_in(1, "web").at(Dot::Connected));
        tabs.open(stand_in(2, "db").at(Dot::Connected));
        tabs.activate(0);
        let front = live_of(&tabs);
        assert_eq!(
            [
                front.host("web").has_keyboard(),
                front.host("db").has_keyboard()
            ],
            [true, false]
        );
    }

    /// A Tab with `panes` in a row, each split off the one before it.
    fn open_split(tabs: &mut TabSet<StandIn>, panes: &[(PaneId, &'static str, Dot)]) {
        let (id, name, dot) = panes[0];
        tabs.open(stand_in(id, name).at(dot));
        for pair in panes.windows(2) {
            let ((before, _, _), (id, name, dot)) = (pair[0], pair[1]);
            tabs.split(
                before,
                Direction::Right,
                stand_in(id, name).at(dot),
                Floor::cells(100.0, 20.0),
            )
            .unwrap();
        }
    }

    /// A Tab where reading order is not the order its Panes were made in: the second is split
    /// down off the first, then the third right off the first, so they read first, third,
    /// second.
    fn open_out_of_order(tabs: &mut TabSet<StandIn>, panes: [(PaneId, &'static str, Dot); 3]) {
        let [
            (first, name, dot),
            (second, below, down),
            (third, beside, right),
        ] = panes;
        tabs.open(stand_in(first, name).at(dot));
        for (id, name, dot, direction) in [
            (second, below, down, Direction::Down),
            (third, beside, right, Direction::Right),
        ] {
            tabs.split(
                first,
                direction,
                stand_in(id, name).at(dot),
                Floor::cells(100.0, 20.0),
            )
            .unwrap();
        }
    }

    #[test]
    fn a_hosts_session_panes_follow_reading_order_not_the_order_they_were_made_in() {
        let mut tabs = tabs();
        open_out_of_order(
            &mut tabs,
            [
                (1, "web", Dot::Idle),
                (2, "web", Dot::Idle),
                (3, "web", Dot::Idle),
            ],
        );

        let found: Vec<_> = session_panes(&tabs, "web")
            .map(|(tab, pane)| (tab, pane.pane_id()))
            .collect();

        assert_eq!(found, [(1, 1), (1, 3), (1, 2)]);
    }

    #[test]
    fn the_first_pane_of_the_host_in_the_active_tab_is_the_first_in_reading_order() {
        let mut tabs = tabs();
        open_out_of_order(
            &mut tabs,
            [
                (1, "db", Dot::Connected),
                (2, "web", Dot::Connected),
                (3, "web", Dot::Connected),
            ],
        );
        tabs.focus_pane(1);
        assert_eq!(
            live_of(&tabs).host("web").source(),
            Some(((1, 3), Dot::Connected)),
            "pane 3, beside the focused one, reads before pane 2 below it"
        );
    }

    #[test]
    fn the_first_pane_of_the_host_in_the_last_tab_is_the_first_in_reading_order() {
        let mut tabs = tabs();
        open_out_of_order(
            &mut tabs,
            [
                (1, "db", Dot::Connected),
                (2, "web", Dot::Connected),
                (3, "web", Dot::Connected),
            ],
        );
        tabs.open(stand_in(4, "api").at(Dot::Connected));
        assert_eq!(
            live_of(&tabs).host("web").source(),
            Some(((1, 3), Dot::Connected)),
            "pane 3 reads before pane 2 in the last Tab with a web Pane"
        );
    }

    #[test]
    fn connecting_to_a_host_goes_to_the_pane_its_state_comes_from() {
        let mut tabs = tabs();
        tabs.open(stand_in(1, "web").at(Dot::Closed));
        tabs.open(stand_in(2, "db").at(Dot::Connected));
        tabs.open(stand_in(3, "web").at(Dot::Connected));
        tabs.activate(1);
        let web = live_of(&tabs);
        assert_eq!(
            web.host("web").source(),
            Some(((3, 3), Dot::Connected)),
            "a live Pane before a closed one, in another Tab"
        );
    }

    #[test]
    fn connecting_to_a_host_with_no_pane_finds_none() {
        let mut tabs = tabs();
        tabs.open(stand_in(1, "web").at(Dot::Connected));
        assert_eq!(live_of(&tabs).host("db").source(), None);
    }

    #[test]
    fn of_several_panes_in_the_top_state_the_focused_pane_of_the_active_tab_is_picked() {
        let mut tabs = tabs();
        tabs.open(stand_in(1, "web").at(Dot::Connected));
        open_split(
            &mut tabs,
            &[(2, "web", Dot::Connected), (3, "web", Dot::Connected)],
        );
        // Tab 2 holds panes 2 and 3; the keyboard is in pane 3, tab 1 comes first in the strip.
        let web = live_of(&tabs);
        assert_eq!(web.host("web").source(), Some(((2, 3), Dot::Connected)));
    }

    #[test]
    fn the_focused_pane_is_picked_only_when_it_is_in_the_top_state() {
        let mut tabs = tabs();
        open_split(
            &mut tabs,
            &[
                (1, "web", Dot::Connected),
                (2, "web", Dot::Connected),
                (3, "web", Dot::Closed),
            ],
        );
        tabs.focus_pane(3);
        assert_eq!(
            live_of(&tabs).host("web").source(),
            Some(((1, 1), Dot::Connected)),
            "the focused pane is closed: the first in reading order in the Active tab"
        );
    }

    #[test]
    fn a_pane_in_the_active_tab_is_picked_over_one_in_a_later_tab_when_neither_has_the_keyboard() {
        let mut tabs = tabs();
        open_split(
            &mut tabs,
            &[(1, "web", Dot::Connected), (2, "db", Dot::Connected)],
        );
        tabs.open(stand_in(3, "web").at(Dot::Connected));
        tabs.activate(0);
        assert_eq!(tabs.active_tab().unwrap().front().host(), "db");
        assert_eq!(
            live_of(&tabs).host("web").source(),
            Some(((1, 1), Dot::Connected)),
            "the Active tab's web Pane, though its keyboard is on db and a later Tab has a web Pane"
        );
    }

    #[test]
    fn when_the_focused_pane_is_on_another_host_the_first_pane_of_the_host_in_the_active_tab_is_picked()
     {
        let mut tabs = tabs();
        tabs.open(stand_in(1, "web").at(Dot::Connected));
        open_split(
            &mut tabs,
            &[
                (2, "db", Dot::Connected),
                (3, "web", Dot::Connected),
                (4, "web", Dot::Connected),
            ],
        );
        tabs.focus_pane(2);
        assert_eq!(
            live_of(&tabs).host("web").source(),
            Some(((2, 3), Dot::Connected)),
            "the Active tab's first web Pane, not tab 1's"
        );
    }

    #[test]
    fn when_the_active_tab_has_none_the_first_in_the_last_tab_that_has_one_is_picked() {
        let mut tabs = tabs();
        tabs.open(stand_in(1, "web").at(Dot::Connected));
        open_split(
            &mut tabs,
            &[
                (2, "db", Dot::Connected),
                (3, "web", Dot::Connected),
                (4, "web", Dot::Connected),
            ],
        );
        tabs.open(stand_in(5, "api").at(Dot::Connected));
        assert_eq!(
            live_of(&tabs).host("web").source(),
            Some(((2, 3), Dot::Connected)),
            "the last Tab with a web Pane, its first in reading order"
        );
    }
}
