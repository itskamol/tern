//! What the chrome lists: the value the window works out outside drawing, and drawing reads, so
//! a test asserts what a person sees listed without drawing.

use crate::connections::Connection;
use crate::host_description::HostDescription;
use crate::host_live::HostLive;
use crate::indicator::Dot;
use crate::prod_mark;
use crate::sidebar;
use crate::start_page::StartPage;
use crate::sync_module::{SyncOutcome, SyncState};
use crate::tab_set::Paned;

#[derive(Debug, Clone, PartialEq)]
pub struct ChromeList {
    /// Each Saved connection in saved order, described with its Host live state.
    pub hosts: Vec<HostDescription>,
    /// What the sidebar lists: order, group headers, folded groups, and each row's description,
    /// fill, width and fitted texts.
    pub sidebar: SidebarList,
    /// The sidebar footer's Sync pill.
    pub sync_pill: SyncPill,
    /// What the Main area lists when no Tab is open; none while one is.
    pub start_page: Option<StartPage>,
}

/// Inputs that shape the sidebar's list outside drawing.
#[derive(Debug, Clone, Copy)]
pub struct SidebarInput<'a> {
    pub query: &'a str,
    pub folded: &'a [String],
    /// Position in the sidebar's visible rows reached by ↑/↓ while the search box has focus.
    pub cursor: Option<usize>,
    pub width: f32,
    pub low_dpi: bool,
}

/// What the sidebar lists, decided once outside drawing. Both drawing and ↑/↓ read this.
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarList {
    /// True when a non-blank search query produced a flat ranked list (folded groups ignored).
    pub searching: bool,
    /// Trailing address text size for the display density this list was fitted for.
    pub meta_size: f32,
    /// Rows at the top: search matches when `searching`, else ungrouped hosts in saved order.
    pub ungrouped: Vec<HostRow>,
    /// Groups in case-insensitive name order (empty when `searching`). A folded group keeps its
    /// header and host count, with `rows` empty.
    pub groups: Vec<SidebarGroup>,
}

/// One group in the sidebar: its header, its host count, whether it is folded, and its visible
/// rows (empty while folded).
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarGroup {
    pub name: String,
    /// Total hosts in this group (shown in the header even while folded).
    pub count: usize,
    pub folded: bool,
    pub rows: Vec<HostRow>,
}

/// The sidebar footer's Sync pill: its optional status marker, and its hover tip / VoiceOver
/// label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncPill {
    /// The 6 pt marker drawn after "Sync", or none when the last sync went well or sync was
    /// never run. A wait for the vault draws none of its own and keeps a failure's.
    pub dot: Option<Dot>,
    /// Hover tip and VoiceOver accessibility label.
    pub tip: String,
}

impl SyncPill {
    /// First matching state wins: running (accent, breathing), waiting for a choice (still warning
    /// ring), failed (danger); anything else draws no marker.
    #[must_use]
    pub(crate) fn of(running: bool, state: &SyncState) -> Self {
        let dot = if running {
            Some(Dot::Connecting)
        } else {
            match &state.last {
                SyncOutcome::WaitingForChoice => Some(Dot::WaitingForInput),
                SyncOutcome::Failed(_) => Some(Dot::Closed),
                SyncOutcome::None
                | SyncOutcome::UpToDate
                | SyncOutcome::Uploaded
                | SyncOutcome::Downloaded
                | SyncOutcome::Merged => None,
            }
        };
        let tip = match state.sentence() {
            Some(sentence) => format!("Sync, {sentence}"),
            None => "Sync".to_owned(),
        };
        Self { dot, tip }
    }
}

/// One visible sidebar row.
#[derive(Debug, Clone, PartialEq)]
pub struct HostRow {
    /// Index into the Saved connections list (`ChromeList::hosts[ix]`).
    pub ix: usize,
    pub host: HostDescription,
    pub fill: Fill,
    /// Inner width this row has to lay out (reduced by the group indent for a grouped row).
    pub width: f32,
    /// Row name, shortened once in the middle to what fits beside `address` (at most 26).
    pub name: String,
    /// Trailing address text: `short_address`, else bare `host`, else `None`; never cut.
    pub address: Option<String>,
    /// Hover tip: the full `user@host[:port]` whenever the row does not show `short_address` whole.
    pub tip: Option<String>,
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
    pub(crate) fn of(
        connections: &[Connection],
        live: &HostLive,
        sidebar: &SidebarInput<'_>,
        sync_pill: SyncPill,
        start_page: Option<StartPage>,
    ) -> Self {
        let hosts: Vec<HostDescription> = connections
            .iter()
            .map(|c| HostDescription::saved(c, live.host(&c.name).dot()))
            .collect();
        let sidebar = SidebarList::of(connections, &hosts, live, sidebar);
        Self {
            hosts,
            sidebar,
            sync_pill,
            start_page,
        }
    }
}

impl ChromeList {
    /// Whether `pane` is a Session on a prod Host. A Pane whose name is no Saved connection's
    /// has no group and no tags, so it never is; nor is a Pane that is no Session (the Files
    /// tab), whatever Saved connection shares its name.
    pub fn is_prod(&self, pane: &impl Paned) -> bool {
        pane.is_session() && self.hosts.iter().any(|h| h.name == pane.host() && h.prod)
    }
}

impl SidebarList {
    fn of(
        connections: &[Connection],
        hosts: &[HostDescription],
        live: &HostLive,
        input: &SidebarInput<'_>,
    ) -> Self {
        let meta_size = sidebar::meta_size(input.low_dpi);
        let make_row = |ix: usize, pos: usize, grouped: bool| {
            let host = hosts[ix].clone();
            let state = live.host(&host.name);
            let fill = if state.has_keyboard() {
                Fill::Keyboard
            } else if input.cursor == Some(pos) {
                Fill::Selected
            } else {
                Fill::None
            };
            let width = sidebar::row_inner_width(input.width, grouped);
            // The mark is fitted first: what it takes is not there for the address or the name.
            let beside = if host.prod {
                (width - prod_mark::room()).max(0.)
            } else {
                width
            };
            let address = sidebar::fit_meta(&host, beside, meta_size);
            let name = sidebar::fit_name(&host.name, beside, address.as_deref(), meta_size);
            let tip = sidebar::tip(&host, address.as_deref()).map(str::to_owned);
            HostRow {
                ix,
                host,
                fill,
                width,
                name,
                address,
                tip,
            }
        };

        if !input.query.trim().is_empty() {
            let found = sidebar::search(input.query, connections);
            let ungrouped = found
                .into_iter()
                .enumerate()
                .map(|(pos, ix)| make_row(ix, pos, false))
                .collect();
            return Self {
                searching: true,
                meta_size,
                ungrouped,
                groups: Vec::new(),
            };
        }

        let layout = sidebar::layout(connections);
        let mut pos = 0;
        let mut ungrouped = Vec::with_capacity(layout.ungrouped.len());
        for ix in layout.ungrouped {
            ungrouped.push(make_row(ix, pos, false));
            pos += 1;
        }
        let mut groups = Vec::with_capacity(layout.groups.len());
        for (name, indices) in layout.groups {
            let folded = input.folded.contains(&name);
            let count = indices.len();
            let rows = if folded {
                Vec::new()
            } else {
                indices
                    .into_iter()
                    .map(|ix| {
                        let row = make_row(ix, pos, true);
                        pos += 1;
                        row
                    })
                    .collect()
            };
            groups.push(SidebarGroup {
                name,
                count,
                folded,
                rows,
            });
        }
        Self {
            searching: false,
            meta_size,
            ungrouped,
            groups,
        }
    }

    /// The visible rows in screen order, top to bottom (folded groups omitted).
    pub fn rows(&self) -> impl Iterator<Item = &HostRow> {
        self.ungrouped
            .iter()
            .chain(self.groups.iter().flat_map(|g| g.rows.iter()))
    }

    /// Indices into the Saved connections list in screen order (folded groups omitted), for ↑/↓.
    pub fn visible_order(&self) -> Vec<usize> {
        self.rows().map(|r| r.ix).collect()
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

    fn lit(panes: Vec<P>, cursor: Option<usize>) -> Vec<(Option<Dot>, Fill)> {
        let mut tabs = TabSet::new(Box::new(Nowhere), false);
        for pane in panes {
            tabs.open(pane);
        }
        let live = HostLive::of(&tabs, |p| Some(p.state));
        let input = SidebarInput {
            query: "",
            folded: &[],
            cursor,
            width: crate::settings::SIDEBAR_DEFAULT,
            low_dpi: false,
        };
        ChromeList::of(
            &[saved("web"), saved("db")],
            &live,
            &input,
            SyncPill::of(false, &crate::sync_module::SyncState::default()),
            None,
        )
        .sidebar
        .rows()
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
