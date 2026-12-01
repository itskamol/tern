//! What the chrome lists: the value the window works out outside drawing, and drawing reads, so
//! a test asserts what a person sees listed without drawing.

use crate::connections::Connection;
use crate::host_description::{HostDescription, shorten};
use crate::host_live::HostLive;
use crate::indicator::Dot;
use crate::keymap::Keymap;
use crate::prod_mark;
use crate::sidebar;
use crate::start_page::StartPage;
use crate::sync_module::{SyncOutcome, SyncState};
use crate::tab_set::Paned;

#[derive(Debug, Clone, PartialEq)]
pub struct ChromeList {
    /// Each Saved connection in saved order, described with its Host live state.
    pub hosts: Vec<HostDescription>,
    /// What the sidebar lists: order, group headers, folded groups, and each row's fill and
    /// fitted texts (its description is `hosts[ix]`).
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

/// What the Start page is worked out from, beside the Host descriptions the list holds.
#[derive(Clone, Copy)]
pub struct StartInput<'a> {
    /// The recent Hosts' names, newest first.
    pub recent: &'a [&'a str],
    pub keymap: &'a Keymap,
    /// The Main area's height, in points.
    pub height: f32,
    /// Why an open failed, which the heading gives.
    pub error: Option<&'a str>,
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
    /// Index into the Saved connections list (`ChromeList::hosts[ix]`), which describes the Host.
    pub ix: usize,
    pub fill: RowFill,
    /// Row name, shortened once in the middle to what fits beside `address`, at most
    /// [`NAME_MAX`] characters; the room left under five characters leaves it whole.
    pub name: String,
    /// Trailing address text: `short_address`, else bare `host`, else `None`; never cut.
    pub address: Option<String>,
    /// Hover tip: the full `user@host[:port]` whenever the row does not show `short_address` whole.
    pub tip: Option<String>,
}

/// Why a row is drawn filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowFill {
    None,
    /// The Host has the keyboard: the Active tab's Focused pane is on it.
    Keyboard,
    /// ↑/↓ in the sidebar's search reached it.
    Selected,
}

impl ChromeList {
    /// The chrome list of `connections` over `live`; the Start page is worked out from the
    /// descriptions it lists when `start` says it shows.
    pub(crate) fn of(
        connections: &[Connection],
        live: &HostLive,
        sidebar: &SidebarInput<'_>,
        sync_pill: SyncPill,
        start: Option<StartInput<'_>>,
    ) -> Self {
        let hosts: Vec<HostDescription> = connections
            .iter()
            .map(|c| HostDescription::saved(c, live.host(&c.name).dot()))
            .collect();
        let sidebar = SidebarList::of(connections, &hosts, live, sidebar);
        let start_page =
            start.map(|s| StartPage::of(&hosts, s.recent, s.keymap, s.height, s.error));
        Self {
            hosts,
            sidebar,
            sync_pill,
            start_page,
        }
    }

    /// The Host a sidebar row lists.
    pub fn host(&self, row: &HostRow) -> &HostDescription {
        &self.hosts[row.ix]
    }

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
        let meta_size = meta_size(input.low_dpi);
        let make_row = |ix: usize, pos: usize, grouped: bool| {
            let host = &hosts[ix];
            let state = live.host(&host.name);
            let fill = if state.has_keyboard() {
                RowFill::Keyboard
            } else if input.cursor == Some(pos) {
                RowFill::Selected
            } else {
                RowFill::None
            };
            let width = row_inner_width(input.width, grouped);
            // The mark is fitted first: what it takes is not there for the address or the name.
            let beside = if host.prod {
                (width - prod_mark::room()).max(0.)
            } else {
                width
            };
            let address = fit_meta(host, beside, meta_size);
            let name = fit_name(&host.name, beside, address.as_deref(), meta_size);
            let tip = tip(host, address.as_deref()).map(str::to_owned);
            HostRow {
                ix,
                fill,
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

/// Layout numbers the sidebar draws a row with and [`row_inner_width`] counts, so the width
/// budget matches the row.
pub(crate) const LIST_PAD_X: f32 = 8.;
pub(crate) const GROUP_INDENT: f32 = 12.;
pub(crate) const ROW_PAD_X: f32 = 8.;
pub(crate) const DOT_SLOT: f32 = 13.;
pub(crate) const ROW_GAP: f32 = 8.;
/// What a character of a row takes, as a share of its size: in Geist (`assets/fonts/Geist.ttf`)
/// lower case averages 0.53 em and a digit runs to 0.66, so a row's texts are counted at 0.6.
/// A name whose glyphs run wider ends in an ellipsis.
const CHAR_EM: f32 = 0.6;
/// The most characters a row's name keeps: the sidebar row's 26 from before the chrome list.
pub(crate) const NAME_MAX: usize = 26;

/// Trailing address text size for the current display density.
fn meta_size(low_dpi: bool) -> f32 {
    if low_dpi { 12. } else { 11. }
}

/// What a row has to lay out: the sidebar less list padding, optional group indent, row padding,
/// the status dot slot and the two gaps around the name.
fn row_inner_width(sidebar_width: f32, grouped: bool) -> f32 {
    let indent = if grouped { GROUP_INDENT } else { 0. };
    (sidebar_width - 2. * LIST_PAD_X - indent - 2. * ROW_PAD_X - DOT_SLOT - 2. * ROW_GAP).max(0.)
}

/// The widest the trailing meta may be, as a share of the row's inner width.
const META_SHARE: f32 = 0.55;

/// The meta that fits in a row `inner` px wide at `size` px text: the address, else the host
/// without its port, else nothing. An address is never cut, so an IP never loses an octet; the
/// full text stays in the row's hover tip.
fn fit_meta(host: &HostDescription, inner: f32, size: f32) -> Option<String> {
    let budget = inner * META_SHARE;
    let fits = |s: &str| s.chars().count() as f32 * size * CHAR_EM <= budget;
    let full = &host.short_address;
    if full.is_empty() {
        return None;
    }
    if fits(full) {
        return Some(full.clone());
    }
    (host.host != host.name && fits(&host.host)).then(|| host.host.clone())
}

/// The sidebar row name's text size, in points.
pub(crate) const NAME_SIZE: f32 = 13.;

/// A row's name, shortened once in the middle to what the row has left beside `meta`, and to
/// [`NAME_MAX`] at most. The room is estimated as `fit_meta` estimates it, at [`CHAR_EM`] a
/// character, so a name of glyphs wider than that can still overflow its box: the row's `truncate`
/// then ends it in an ellipsis, which is the one case where a shortened name is cut again. A room
/// under five characters leaves the name whole (see [`shorten`]).
fn fit_name(name: &str, inner: f32, meta: Option<&str>, meta_size: f32) -> String {
    let beside = meta.map_or(0., |m| m.chars().count() as f32 * meta_size * CHAR_EM);
    let room = ((inner - beside) / (NAME_SIZE * CHAR_EM)).max(0.) as usize;
    shorten(name, room.min(NAME_MAX))
}

/// The row's hover tip: the full address, whenever the row does not show its address whole.
fn tip<'a>(host: &'a HostDescription, meta: Option<&str>) -> Option<&'a str> {
    (meta != Some(host.short_address.as_str())).then_some(host.address.as_str())
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::host_live::tests::live_of;
    use crate::indicator::Dot;
    use crate::shell::testing::TestShell;
    use crate::sync_module::SyncModule;
    use crate::tab_set::stand_in::{StandIn, stand_in, tabs_of};

    /// The chrome list of `connections` over `live`, its sidebar as `input` says, no sync run
    /// and no Start page.
    pub(crate) fn chrome_list(
        connections: &[Connection],
        live: &HostLive,
        input: &SidebarInput<'_>,
    ) -> ChromeList {
        ChromeList::of(
            connections,
            live,
            input,
            SyncPill::of(false, &crate::sync_module::SyncState::default()),
            None,
        )
    }

    fn entry(name: &str, host: &str, port: u16) -> HostDescription {
        HostDescription::unsaved(name, Some("deploy"), host, port, None)
    }

    #[test]
    fn meta_is_dropped_to_the_host_and_then_to_nothing_never_cut() {
        let ip = entry("prod", "103.50.205.106", 2022);
        // Wide row: the whole address.
        assert_eq!(
            fit_meta(&ip, 400., 12.).as_deref(),
            Some("103.50.205.106:2022")
        );
        // The default 256 sidebar: the port goes first.
        assert_eq!(
            fit_meta(&ip, 256. - 61., 12.).as_deref(),
            Some("103.50.205.106")
        );
        // Too narrow for even the host.
        assert_eq!(fit_meta(&ip, 120., 12.), None);
        // Nothing to say when the host only repeats the name.
        assert_eq!(fit_meta(&entry("web", "web", 22), 400., 12.), None);
    }

    #[test]
    fn the_hover_tip_gives_the_full_address_whenever_the_row_does_not_show_it_whole() {
        let ip = entry("prod", "103.50.205.106", 2022);
        let tip_at = |inner: f32| tip(&ip, fit_meta(&ip, inner, 12.).as_deref());
        assert_eq!(tip_at(400.), None, "the whole address is on the row");
        assert_eq!(tip_at(256. - 61.), Some("deploy@103.50.205.106:2022"));
        assert_eq!(tip_at(120.), Some("deploy@103.50.205.106:2022"));
        let web = entry("web", "web", 22);
        assert_eq!(
            tip(&web, fit_meta(&web, 400., 12.).as_deref()),
            Some("deploy@web")
        );
    }

    #[test]
    fn a_long_name_is_shortened_once_to_what_the_row_has_beside_its_address() {
        let name = "production-database-replica-01";
        // A wide row: the 26 a row keeps at most.
        assert_eq!(
            fit_name(name, 400., Some("10.0.0.5"), 11.),
            "producti…tabase-replica-01"
        );
        // The default sidebar, beside an address: (195 - 8 x 6.6) / 7.8 = 18 characters. The
        // gap before the address is already out of the inner width.
        assert_eq!(
            fit_name(name, 256. - 61., Some("10.0.0.5"), 11.),
            "produ…e-replica-01"
        );
        // With no address it takes the whole row.
        assert_eq!(fit_name(name, 256. - 61., None, 11.).chars().count(), 25);
        // A name that fits is left whole.
        assert_eq!(fit_name("web", 120., Some("10.0.0.5"), 11.), "web");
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

    fn lit(panes: Vec<StandIn>, cursor: Option<usize>) -> Vec<(Option<Dot>, RowFill)> {
        let live = live_of(&tabs_of(panes));
        let input = SidebarInput {
            query: "",
            folded: &[],
            cursor,
            width: crate::settings::SIDEBAR_DEFAULT,
            low_dpi: false,
        };
        let list = chrome_list(&[saved("web"), saved("db")], &live, &input);
        list.sidebar
            .rows()
            .map(|row| (list.host(row).state, row.fill))
            .collect()
    }

    #[test]
    fn two_saved_connections_on_one_address_stay_apart() {
        assert_eq!(
            lit(vec![stand_in(1, "web").at(Dot::Connected)], None),
            [
                (Some(Dot::Connected), RowFill::Keyboard),
                (None, RowFill::None)
            ]
        );
    }

    #[test]
    fn a_pane_opened_from_a_typed_address_lights_no_row() {
        assert_eq!(
            lit(
                vec![stand_in(1, "deploy@10.0.0.1").at(Dot::Connected)],
                None
            ),
            [(None, RowFill::None), (None, RowFill::None)]
        );
    }

    #[test]
    fn the_row_up_and_down_reached_is_filled_and_the_keyboard_s_row_stays_so() {
        assert_eq!(
            lit(vec![stand_in(1, "web").at(Dot::Connected)], Some(1)),
            [
                (Some(Dot::Connected), RowFill::Keyboard),
                (None, RowFill::Selected)
            ]
        );
        assert_eq!(
            lit(vec![stand_in(1, "web").at(Dot::Connected)], Some(0)),
            [
                (Some(Dot::Connected), RowFill::Keyboard),
                (None, RowFill::None)
            ]
        );
    }

    fn last(outcome: SyncOutcome) -> SyncState {
        SyncState {
            last: outcome,
            waiting_for_vault: false,
        }
    }

    fn waiting(outcome: SyncOutcome) -> SyncState {
        SyncState {
            last: outcome,
            waiting_for_vault: true,
        }
    }

    #[test]
    fn idle_sync_pill_shows_a_marker_only_when_waiting_for_a_choice_or_failed() {
        let cases = [
            (SyncOutcome::None, None, "Sync"),
            (SyncOutcome::UpToDate, None, "Sync, Up to date"),
            (
                SyncOutcome::Uploaded,
                None,
                "Sync, Uploaded this Mac's changes",
            ),
            (
                SyncOutcome::Downloaded,
                None,
                "Sync, Downloaded the remote's changes",
            ),
            (
                SyncOutcome::Merged,
                None,
                "Sync, Merged this Mac with the remote",
            ),
            (
                SyncOutcome::WaitingForChoice,
                Some(Dot::WaitingForInput),
                "Sync, Waiting for your choice",
            ),
            (
                SyncOutcome::Failed("unreachable".into()),
                Some(Dot::Closed),
                "Sync, Last sync failed: unreachable",
            ),
        ];

        for (outcome, expected_dot, expected_tip) in cases {
            let pill = SyncPill::of(false, &last(outcome.clone()));
            assert_eq!(pill.dot, expected_dot, "{outcome:?}");
            assert_eq!(pill.tip, expected_tip, "{outcome:?}");
        }
    }

    #[test]
    fn a_running_sync_wins_the_marker_over_every_outcome_while_keeping_the_last_sync_tip() {
        let cases = [
            (SyncOutcome::None, "Sync"),
            (SyncOutcome::UpToDate, "Sync, Up to date"),
            (SyncOutcome::Uploaded, "Sync, Uploaded this Mac's changes"),
            (
                SyncOutcome::Downloaded,
                "Sync, Downloaded the remote's changes",
            ),
            (SyncOutcome::Merged, "Sync, Merged this Mac with the remote"),
            (
                SyncOutcome::WaitingForChoice,
                "Sync, Waiting for your choice",
            ),
            (
                SyncOutcome::Failed("unreachable".into()),
                "Sync, Last sync failed: unreachable",
            ),
        ];

        for (outcome, expected_tip) in cases {
            let pill = SyncPill::of(true, &last(outcome.clone()));
            assert_eq!(pill.dot, Some(Dot::Connecting), "{outcome:?}");
            assert_eq!(pill.tip, expected_tip, "{outcome:?}");
        }
    }

    #[test]
    fn a_wait_for_the_vault_is_said_in_the_tip_and_keeps_the_last_outcomes_marker() {
        let tip = "Sync, Automatic sync is waiting for the vault to be unlocked";
        let cases = [
            (SyncOutcome::None, None),
            (SyncOutcome::UpToDate, None),
            (SyncOutcome::Failed("unreachable".into()), Some(Dot::Closed)),
        ];
        for (outcome, expected_dot) in cases {
            let pill = SyncPill::of(false, &waiting(outcome.clone()));
            assert_eq!(pill.dot, expected_dot, "{outcome:?}");
            assert_eq!(pill.tip, tip, "{outcome:?}");
        }
    }

    fn set_sync(shell: &mut TestShell, busy: bool, state: SyncState) {
        shell.update(|_, _, cx| {
            SyncModule::global(cx).update(cx, |m, cx| m.set_state_for_test(busy, state, cx));
        });
    }

    /// Automatic sync turned on with a remote while the vault is locked, and one poll of the
    /// watcher: the module waits for the vault, as it does for a person.
    pub(crate) fn wait_for_the_vault(shell: &mut TestShell) {
        shell.update(|_, _, cx| {
            SyncModule::global(cx).update(cx, |m, cx| {
                m.configure(true, Some("git@example.test:tern.git".into()), cx);
            });
        });
        shell.advance_clock(crate::sync_module::WATCH_POLL);
        assert!(
            shell.read(|_, cx| SyncModule::global(cx).read(cx).state().waiting_for_vault),
            "set up: the module is waiting for the vault"
        );
    }

    #[test]
    fn the_sync_pill_breathes_only_while_a_sync_runs_and_stops_under_reduce_motion() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = TestShell::open(dir.path());
        // The first frame of a window asks for one more on its own account.
        shell.frames_asked();
        assert_eq!(shell.frames_asked(), 0, "idle on open");

        for outcome in [
            last(SyncOutcome::UpToDate),
            last(SyncOutcome::WaitingForChoice),
            last(SyncOutcome::Failed("unreachable".into())),
        ] {
            set_sync(&mut shell, false, outcome.clone());
            shell.frames_asked();
            assert_eq!(
                shell.frames_asked(),
                0,
                "nothing ticks while idle ({outcome:?})"
            );
        }
        wait_for_the_vault(&mut shell);
        shell.frames_asked();
        assert_eq!(
            shell.frames_asked(),
            0,
            "nothing ticks while waiting for the vault"
        );

        set_sync(&mut shell, true, SyncState::default());
        shell.frames_asked();
        assert!(shell.frames_asked() > 0, "breathes while a sync runs");

        shell.update(|_, _, cx| cx.set_reduce_motion(true));
        shell.frames_asked();
        assert_eq!(shell.frames_asked(), 0, "still under Reduce motion");
    }
}
