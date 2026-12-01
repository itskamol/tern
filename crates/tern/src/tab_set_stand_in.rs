//! What tests of the Tab set and of what is worked out from it share: a stand-in Pane, a store
//! that keeps nothing, and the Host live state over stand-ins.

use super::{Paned, TabSet, TabStore};
use crate::host_live::HostLive;
use crate::indicator::Dot;
use crate::split::PaneId;
use crate::tabs_store::SavedTabs;

/// A stand-in Pane: an id, the Host it names and its state. Ids from 1000 up stand for a
/// Files tab's Pane.
#[derive(Debug)]
pub(crate) struct StandIn {
    id: PaneId,
    host: &'static str,
    pub(crate) state: Dot,
}

/// An Idle stand-in Pane `id` on `host`.
pub(crate) fn stand_in(id: PaneId, host: &'static str) -> StandIn {
    StandIn {
        id,
        host,
        state: Dot::Idle,
    }
}

impl StandIn {
    pub(crate) fn at(self, state: Dot) -> StandIn {
        StandIn { state, ..self }
    }
}

impl PartialEq for StandIn {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Paned for StandIn {
    fn pane_id(&self) -> PaneId {
        self.id
    }

    fn host(&self) -> &str {
        self.host
    }

    fn is_session(&self) -> bool {
        self.id < 1000
    }
}

/// A store that keeps nothing.
#[derive(Debug)]
struct Nowhere;

impl TabStore for Nowhere {
    fn save(&self, _: &SavedTabs) {}
}

/// An empty Tab set that saves nothing.
pub(crate) fn tab_set<P: Paned>() -> TabSet<P> {
    TabSet::new(Box::new(Nowhere), false)
}

/// A Tab for each of `panes`, in order.
pub(crate) fn tabs_of(panes: impl IntoIterator<Item = StandIn>) -> TabSet<StandIn> {
    let mut tabs = tab_set();
    for pane in panes {
        tabs.open(pane);
    }
    tabs
}

/// The Host live state of `tabs`, each Pane in the state it was given.
pub(crate) fn live_of(tabs: &TabSet<StandIn>) -> HostLive {
    HostLive::of(tabs, |p| Some(p.state))
}
