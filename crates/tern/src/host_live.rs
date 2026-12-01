//! Host live state: for every Host, the Sessions it has, the state it shows, the Pane that
//! state comes from and whether the keyboard is on it, worked out from the tab set and each
//! Pane's state alone. Generic over the Pane, so it is tested with stand-ins and no window.

use std::collections::BTreeMap;

use crate::indicator::Dot;
use crate::split::PaneId;
use crate::tab_set::{Paned, TabId, TabSet};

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

/// Every Host's live state, keyed by the name a Pane carries.
#[derive(Debug, Default)]
pub struct HostLive {
    hosts: BTreeMap<String, HostState>,
}

impl HostLive {
    /// `state` is a Pane's state. A Pane is on the Host whose name it carries; a Pane that is
    /// not a Session (the Files tab's) is on none.
    pub fn of<P: Paned>(tabs: &TabSet<P>, state: impl Fn(&P) -> Option<Dot>) -> Self {
        let mut hosts: BTreeMap<String, HostState> = BTreeMap::new();
        for tab in tabs {
            for pane in tab.in_reading_order() {
                let Some(dot) = state(pane).filter(|_| pane.is_session()) else {
                    continue;
                };
                hosts
                    .entry(pane.host().to_owned())
                    .or_insert_with(|| NONE.clone())
                    .sessions
                    .push(((tab.id, pane.pane_id()), dot));
            }
        }
        if let Some(tab) = tabs.active_tab() {
            let front = tab.front();
            let at = (tab.id, front.pane_id());
            for host in hosts.values_mut() {
                host.front = Some(at);
            }
            if let Some(host) = hosts.get_mut(front.host()) {
                host.keyboard = front.is_session();
            }
        }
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
#[path = "host_live_tests.rs"]
mod tests;
