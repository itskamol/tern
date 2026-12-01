//! What the chrome lists: the value the window works out outside drawing, and drawing reads, so
//! a test asserts what a person sees listed without drawing. For now the sidebar's rows, one per
//! Saved connection in saved order, each described with its Host live state, and the sidebar
//! footer's Sync pill.

use crate::connections::Connection;
use crate::host_description::HostDescription;
use crate::host_live::HostLive;
use crate::indicator::Dot;
use crate::start_page::StartPage;
use crate::sync_module::SyncOutcome;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeList {
    /// `rows[i]` is the row of the window's `hosts[i]`, the Saved connection `connections[i]`.
    pub rows: Vec<HostRow>,
    /// The sidebar footer's Sync pill.
    pub sync_pill: SyncPill,
    /// What the Main area lists when no Tab is open; none while one is.
    pub start_page: Option<StartPage>,
}

/// The sidebar footer's Sync pill: its optional status marker, and its hover tip / VoiceOver
/// label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncPill {
    /// The 6 pt marker drawn after "Sync", or none when the last sync went well, is waiting for
    /// the vault, or sync was never run.
    pub dot: Option<Dot>,
    /// Hover tip and VoiceOver accessibility label.
    pub tip: String,
}

impl SyncPill {
    /// First matching state wins: running (accent, breathing), waiting for a choice (still warning
    /// ring), failed (danger); anything else draws no marker.
    #[must_use]
    pub(crate) fn of(running: bool, outcome: &SyncOutcome) -> Self {
        let dot = if running {
            Some(Dot::Connecting)
        } else {
            match outcome {
                SyncOutcome::WaitingForChoice => Some(Dot::WaitingForInput),
                SyncOutcome::Failed(_) => Some(Dot::Closed),
                SyncOutcome::None
                | SyncOutcome::UpToDate
                | SyncOutcome::Uploaded
                | SyncOutcome::Downloaded
                | SyncOutcome::Merged
                | SyncOutcome::WaitingForVault => None,
            }
        };
        let tip = match outcome.sentence() {
            Some(sentence) => format!("Sync, {sentence}"),
            None => "Sync".to_owned(),
        };
        Self { dot, tip }
    }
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
    pub(crate) fn of(
        connections: &[Connection],
        live: &HostLive,
        selected: Option<usize>,
        sync_pill: SyncPill,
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
        Self {
            rows,
            sync_pill,
            start_page,
        }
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
            tabs.open(pane);
        }
        let live = HostLive::of(&tabs, |p| Some(p.state));
        ChromeList::of(
            &[saved("web"), saved("db")],
            &live,
            selected,
            SyncPill::of(false, &SyncOutcome::None),
            None,
        )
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

#[cfg(test)]
#[path = "sync_pill_tests.rs"]
mod sync_pill_tests;
