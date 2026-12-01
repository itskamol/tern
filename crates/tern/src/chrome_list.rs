//! What the chrome lists: the value the window works out outside drawing, and drawing reads, so
//! a test asserts what a person sees listed without drawing. For now the sidebar's rows, one per
//! Saved connection in saved order, each described with its Host live state.

use crate::connections::Connection;
use crate::host_description::HostDescription;
use crate::host_live::HostLive;
use crate::start_page::StartPage;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeList {
    /// `rows[i]` is the row of the window's `hosts[i]`, the Saved connection `connections[i]`.
    pub rows: Vec<HostRow>,
    /// What the Main area lists when no Tab is open; none while one is.
    pub start_page: Option<StartPage>,
}

/// One sidebar row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostRow {
    pub host: HostDescription,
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
    /// `selected` is the index into `connections` that ↑/↓ reached.
    pub fn of(
        connections: &[Connection],
        live: &HostLive,
        selected: Option<usize>,
        start_page: Option<StartPage>,
    ) -> Self {
        let rows = connections
            .iter()
            .enumerate()
            .map(|(ix, c)| {
                let state = live.host(&c.name);
                HostRow {
                    host: HostDescription::saved(c, state.dot()),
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
        Self { rows, start_page }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::indicator::Dot;
    use crate::tab_set::tests::P;
    use crate::tab_set::{TabSet, TabStore};
    use crate::tabs_store::SavedTabs;

    struct Nowhere;

    impl TabStore for Nowhere {
        fn save(&self, _: &SavedTabs) {}
    }

    /// A Saved connection named `name`; every one of them is on the same address.
    fn saved(name: &str) -> Connection {
        Connection {
            name: name.into(),
            host: "10.0.0.1".into(),
            port: 22,
            user: "deploy".into(),
            ..Connection::default()
        }
    }

    fn lit(panes: Vec<P>, selected: Option<usize>) -> Vec<(Option<Dot>, Fill)> {
        let mut tabs = TabSet::new(Box::new(Nowhere), false);
        for pane in panes {
            tabs.open(String::new(), pane);
        }
        let live = HostLive::of(&tabs, |p| Some(p.state));
        ChromeList::of(&[saved("web"), saved("db")], &live, selected, None)
            .rows
            .into_iter()
            .map(|row| (row.host.state, row.fill))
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
