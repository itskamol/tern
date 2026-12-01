//! What the chrome lists: the value the window works out outside drawing, and drawing reads, so
//! a test asserts what a person sees listed without drawing. For now the sidebar's rows, one per
//! Saved connection in saved order, each lit from Host live state.

use tern_ssh::HostEntry;

use crate::host_live::HostLive;
use crate::indicator::Dot;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeList {
    /// `rows[i]` is the row of the window's `hosts[i]`.
    pub rows: Vec<HostRow>,
}

/// One sidebar row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostRow {
    pub name: String,
    /// The Host's state; none when it has no Session.
    pub dot: Option<Dot>,
    pub fill: Fill,
}

/// Why a row is drawn filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    None,
    /// The Host has the keyboard: the Active tab's Focused pane is on it.
    Keyboard,
    /// ↑/↓ in the sidebar's search reached it.
    Selected,
}

impl ChromeList {
    /// `selected` is the index into `hosts` that ↑/↓ reached.
    pub fn of(hosts: &[HostEntry], live: &HostLive, selected: Option<usize>) -> Self {
        let rows = hosts
            .iter()
            .enumerate()
            .map(|(ix, host)| {
                let state = live.host(&host.alias);
                HostRow {
                    name: host.alias.clone(),
                    dot: state.dot(),
                    fill: if state.has_keyboard() {
                        Fill::Keyboard
                    } else if selected == Some(ix) {
                        Fill::Selected
                    } else {
                        Fill::None
                    },
                }
            })
            .collect();
        Self { rows }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::tab_set::tests::P;
    use crate::tab_set::{TabSet, TabStore};
    use crate::tabs_store::SavedTabs;

    struct Nowhere;

    impl TabStore for Nowhere {
        fn save(&self, _: &SavedTabs) {}
    }

    /// A Saved connection named `name`; every one of them is on the same address.
    fn saved(name: &str) -> HostEntry {
        HostEntry {
            alias: name.into(),
            host_name: "10.0.0.1".into(),
            port: 22,
            user: Some("deploy".into()),
            ..Default::default()
        }
    }

    fn lit(panes: Vec<P>, selected: Option<usize>) -> Vec<(Option<Dot>, Fill)> {
        let mut tabs = TabSet::new(Box::new(Nowhere), false);
        for pane in panes {
            tabs.open(String::new(), pane);
        }
        let live = HostLive::of(&tabs, |p| Some(p.state));
        ChromeList::of(&[saved("web"), saved("db")], &live, selected)
            .rows
            .into_iter()
            .map(|row| (row.dot, row.fill))
            .collect()
    }

    #[test]
    fn two_saved_connections_on_one_address_stay_apart() {
        assert_eq!(
            lit(vec![P(1, "web").at(Dot::Connected)], None),
            [(Some(Dot::Connected), Fill::Keyboard), (None, Fill::None)]
        );
    }

    #[test]
    fn a_pane_opened_from_a_typed_address_lights_no_row() {
        assert_eq!(
            lit(vec![P(1, "deploy@10.0.0.1").at(Dot::Connected)], None),
            [(None, Fill::None), (None, Fill::None)]
        );
    }

    #[test]
    fn the_row_up_and_down_reached_is_filled_and_the_keyboard_s_row_stays_so() {
        assert_eq!(
            lit(vec![P(1, "web").at(Dot::Connected)], Some(1)),
            [
                (Some(Dot::Connected), Fill::Keyboard),
                (None, Fill::Selected)
            ]
        );
        assert_eq!(
            lit(vec![P(1, "web").at(Dot::Connected)], Some(0)),
            [(Some(Dot::Connected), Fill::Keyboard), (None, Fill::None)]
        );
    }
}
