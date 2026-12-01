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
}

/// A Host no Pane is on.
static NONE: HostState = HostState {
    sessions: Vec::new(),
    keyboard: false,
};

impl HostState {
    pub fn sessions(&self) -> &[(PaneAt, Dot)] {
        &self.sessions
    }

    /// The Session the Host's state comes from: the first in the state that comes first.
    pub fn source(&self) -> Option<(PaneAt, Dot)> {
        self.sessions()
            .iter()
            .min_by_key(|(_, dot)| rank(*dot))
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
        if let Some(front) = tabs.active_tab().map(|tab| tab.front())
            && let Some(host) = hosts.get_mut(front.host())
        {
            host.keyboard = front.is_session();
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
