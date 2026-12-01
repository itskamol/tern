//! The shell's side of the Files tab: opening it, telling it how to reach a host, and what has to
//! be answered wherever the person is, because copies outlive the tab: a name that is taken, a
//! batch that ended, and quitting while copies run.

use crate::theme::surface::{Ground, Surface, Text};

use gpui::{
    AnyElement, App, AppContext, Context, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, anchored, deferred, div, point, px,
};
use tern_ssh::ConnectSpec;

use super::{Alert, Content, Pane, Shell};
use crate::files_tab::{FilesView, HostAccess};
use crate::host_live::session_panes;
use crate::messages::Work;
use crate::shell::connections_ui::button;
use crate::statusline;
use crate::tab_set::{Paned, TabSet};
use crate::transfers::{self, Finished};

/// The first live Session handle for `host` among all Panes of all Tabs, found by the Host's name,
/// with the spec that Session dialled.
fn live_session_for<P: Paned, T>(
    tabs: &TabSet<P>,
    host: &str,
    handle: impl Fn(&P) -> Option<(ConnectSpec, T)>,
) -> Option<(ConnectSpec, T)> {
    session_panes(tabs, host).find_map(|(_, pane)| handle(pane))
}

/// How the Files tab reaches a Host: the spec, the label that names it in the queue, and the
/// Session's connection when there is one.
#[derive(Debug)]
struct Reach<T> {
    spec: ConnectSpec,
    label: String,
    session: Option<T>,
}

/// The Host's live Session when it has one, with the address that Session dialled: identity is
/// the name, so a Saved connection edited while connected still reaches the Session it names,
/// and nothing is labelled with an address it did not dial. With no live Session, the address
/// `saved` reads now. `None` when there is neither.
fn reach<T>(
    live: Option<(ConnectSpec, T)>,
    saved: impl FnOnce() -> tern_ssh::Result<ConnectSpec>,
) -> Option<Reach<T>> {
    let (spec, session) = match live {
        Some((spec, handle)) => (spec, Some(handle)),
        None => (saved().ok()?, None),
    };
    let label = statusline::dialled_address(&spec.user, &spec.host, spec.port);
    Some(Reach {
        spec,
        label,
        session,
    })
}

/// The Files tab's name in the strip.
const FILES_ALIAS: &str = "Files";

impl Shell {
    /// ⌘⇧O: the Files tab, which opens with the Mac on the left and the host of tab `from` (the
    /// tab in front when none is named) on the right. One is enough: a second request brings
    /// the first to the front.
    pub(crate) fn open_files_tab(
        &mut self,
        from: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.tabs.iter().position(|t| !t.is_session()) {
            return self.show_tab(ix, window, cx);
        }
        let from = from.unwrap_or(self.tabs.active());
        let right = self
            .tabs
            .get(from)
            .filter(|t| t.is_session())
            .map(|t| t.front().host().to_owned())
            .and_then(|alias| {
                let access = self.host_access(&alias, cx)?;
                Some((alias, access))
            });
        let (hosts, transfers, theme) = (
            Self::saved(cx).hosts().to_vec(),
            self.transfers.clone(),
            self.theme,
        );
        let shell = cx.weak_entity();
        let view = cx.new(|cx| FilesView::new(hosts, right, transfers, shell, theme, cx));
        let pane = Pane {
            id: self.tabs.new_pane_id(),
            host: FILES_ALIAS.into(),
            content: Content::Files(view),
        };
        self.tabs.open(pane);
        self.error = None;
        self.go_route(crate::main_area::Route::ActiveTab, cx);
        self.front_tab_changed(window, cx);
    }

    /// What a host panel needs to open a connection to `alias`: how to dial it and log in, and
    /// the connection of the Host's live Session when there is one (found by name, see
    /// [`live_session_for`]). With none, the Saved connection of that name; else the address the
    /// first Pane of that name with a Session dialled, live or not (its Saved connection renamed
    /// or removed while it was open); else the name read as an address.
    pub(crate) fn host_access(&self, alias: &str, cx: &App) -> Option<HostAccess> {
        let live = live_session_for(&self.tabs, alias, |p| {
            let session = p.session()?.read(cx);
            Some((session.spec().clone(), session.ssh_handle()?))
        });
        let not_live = || match self.host_named(alias, cx) {
            Some((_, host)) => ConnectSpec::from_host_entry(&host),
            None => match session_panes(&self.tabs, alias)
                .find_map(|(_, p)| Some(p.session()?.read(cx).spec().clone()))
            {
                Some(dialled) => Ok(dialled),
                None => (self.outside.read_address)(alias),
            },
        };
        let Reach {
            spec,
            label,
            session,
        } = reach(live, not_live)?;
        Some(HostAccess {
            auth: self.auth_for(alias, cx),
            spec: self.dialled(spec),
            session,
            label,
        })
    }

    /// The Files tabs and open Files panel follow the theme.
    pub(super) fn retheme_files(&self, cx: &mut Context<Self>) {
        let theme = self.theme;
        for pane in self.tabs.iter().flat_map(|t| t.panes()) {
            if let Content::Files(view) = &pane.content {
                view.update(cx, |v, cx| v.set_theme(theme, cx));
            }
        }
        if let Some(panel) = self.panels.files.clone() {
            panel.update(cx, |p, cx| p.set_theme(theme, cx));
        }
    }

    /// A batch ended, in view or not.
    pub(super) fn on_transfer_finished(&mut self, done: &Finished, cx: &mut Context<Self>) {
        let (ok, text) = transfers::outcome(&done.label, done.moving, &done.summary);
        tracing::info!(
            copied = done.summary.copied,
            failed = done.summary.failed.len(),
            cancelled = done.summary.cancelled,
            "transfer_finished"
        );
        if ok {
            self.activity(text, cx);
        } else {
            self.alert(Alert::failure(text), cx);
        }
    }

    /// Running copies show as one progress Activity, updated in place until the last ends.
    /// Also repaints when no transfer list is in view so the modal conflict sheet tracks changes.
    pub(super) fn on_transfers_changed(&mut self, cx: &mut Context<Self>) {
        match crate::transfers::progress_line(self.transfers.read(cx).rows()) {
            Some(line) => self.progress_activity(Work::Copies, line, cx),
            None => self.end_progress_activity(Work::Copies, cx),
        }
        if !self.transfer_rows_in_view() {
            cx.notify();
        }
    }

    /// Copies are running or waiting.
    pub(super) fn copies_running(&self, cx: &App) -> bool {
        self.transfers.read(cx).busy()
    }

    /// Quit (⌘Q): asks first when copies would be cut off.
    pub(crate) fn request_quit(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.copies_running(cx) {
            self.open_overlay(crate::main_area::Overlay::QuitAsk, cx);
            if window.is_window_active() {
                cx.notify();
            } else {
                super::show_main_window(window, cx);
            }
        } else {
            cx.quit();
        }
    }

    /// The window's close button: the same question, and the window stays until it is answered.
    pub(crate) fn close_allowed(&mut self, cx: &mut Context<Self>) -> bool {
        if self.copies_running(cx) {
            self.open_overlay(crate::main_area::Overlay::QuitAsk, cx);
            cx.notify();
            return false;
        }
        true
    }

    /// Cancels the copies and quits once they have taken their `.part` files away (a second or
    /// two at most), so quitting leaves no half-written file behind.
    fn quit_after_stopping(&mut self, cx: &mut Context<Self>) {
        self.transfers.update(cx, |t, _| t.cancel_all());
        cx.spawn(async move |this, cx| {
            for _ in 0..60 {
                let busy = this
                    .update(cx, |s, cx| s.copies_running(cx))
                    .unwrap_or(false);
                if !busy {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(50))
                    .await;
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    }

    fn sheet(&self, window: &Window, card: impl IntoElement) -> AnyElement {
        let t = self.theme;
        let viewport = window.viewport_size();
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .occlude()
                    .w(viewport.width)
                    .h(viewport.height)
                    .bg(t.scrim(0.35))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(card),
            ),
        )
        .priority(3)
        .into_any_element()
    }

    /// A transfer list is on screen (the Files tab, or the Files panel beside a session), so a
    /// name that is taken is asked in its row.
    fn transfer_rows_in_view(&self) -> bool {
        !self.in_settings()
            && self
                .tabs
                .active_tab()
                .is_some_and(|t| !t.is_session() || self.panels.files.is_some())
    }

    /// A name that is taken while no transfer list is on screen: reuses the transfer list's
    /// [`crate::transfer_rows::conflict_prompt`] inside a modal sheet so a copy never waits on a
    /// question nobody can see.
    pub(super) fn render_conflict_sheet(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.transfer_rows_in_view() {
            return None;
        }
        let t = self.theme;
        let transfers = self.transfers.read(cx);
        let (question, row) = transfers.question()?;
        let label = row.label.clone();
        let prompt =
            crate::transfer_rows::conflict_prompt(&self.transfers, row, question, t, Ground::Popup);
        let card = div()
            .id("conflict-sheet")
            .w(px(420.))
            .p(px(18.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .rounded(px(14.))
            .border_1()
            .border_color(t.border)
            .bg(t.popup)
            .text_color(t.text_on(Text::Main, Surface::POPUP))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(t.text_on(Text::Muted, Surface::POPUP))
                    .child(SharedString::from(label)),
            )
            .child(prompt);
        Some(self.sheet(window, card))
    }

    /// Quitting while copies run.
    pub(super) fn render_quit_sheet(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.is_overlay_open(crate::main_area::Overlay::QuitAsk) {
            return None;
        }
        let t = self.theme;
        let card = div()
            .id("quit-sheet")
            .w(px(420.))
            .p(px(18.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .rounded(px(14.))
            .border_1()
            .border_color(t.border)
            .bg(t.popup)
            .text_color(t.text_on(Text::Main, Surface::POPUP))
            .child(div().text_size(px(14.)).child("Files are still being copied"))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(t.text_on(Text::Muted, Surface::POPUP))
                    .child("Quitting now stops the copies. Files copied so far stay where they are; the one in progress is removed."),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(button("quit-stay", "Keep copying", true, &t).on_click(
                        cx.listener(|s, _, window, cx| {
                            s.close_overlay(crate::main_area::Overlay::QuitAsk);
                            s.apply_focus(window, cx);
                        }),
                    ))
                    .child(button("quit-go", "Quit", false, &t).on_click(
                        cx.listener(|s, _, _, cx| s.quit_after_stopping(cx)),
                    )),
            );
        Some(self.sheet(window, card))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::disallowed_methods)]
mod tests {
    //! The Files tab follows the Pane's Host: it opens beside the Focused pane's Host, and it finds
    //! a Host's live Session by the Host's name among all Panes through
    //! `host_live::session_panes`.

    use std::path::Path;

    use tern_ssh::ConnectSpec;

    use super::super::testing::TestShell;
    use super::super::{Content, Launch};
    use super::{live_session_for, reach};
    use crate::connections::{self, Connection};
    use crate::files_tab::Target;
    use crate::indicator::Dot;
    use crate::shell::testing::spec;
    use crate::split::{Direction, Floor, PaneId};
    use crate::tab_set::stand_in::{StandIn, stand_in, tab_set};
    use crate::tab_set::{Paned, TabSet};
    use crate::tabs_store::{SavedKind, SavedTab, SavedTabs};

    const FIRST: &str = "web-01";
    const SECOND: &str = "db-01";

    /// A Host nothing answers at: a Session opened on it fails at once.
    fn host(name: &str) -> Connection {
        Connection {
            name: name.into(),
            host: "127.0.0.1".into(),
            port: 1,
            user: "deploy".into(),
            ..Connection::default()
        }
    }

    fn seed(dir: &Path, names: &[&str]) {
        let hosts: Vec<_> = names.iter().map(|n| host(n)).collect();
        connections::save(dir, &hosts).unwrap();
        SavedTabs {
            tabs: vec![SavedTab {
                kind: SavedKind::Ssh {
                    alias: names[0].to_owned(),
                },
                title: None,
            }],
            active: 0,
        }
        .save(dir)
        .unwrap();
    }

    fn spec_of(shell: &TestShell, name: &str) -> ConnectSpec {
        shell.read(|s, cx| {
            let host = s.hosts(cx).iter().find(|h| h.alias == name).cloned();
            ConnectSpec::from_host_entry(&host.unwrap()).unwrap()
        })
    }

    fn split_across_two_hosts(dir: &Path) -> TestShell {
        seed(dir, &[FIRST, SECOND]);
        let mut shell = TestShell::open(dir);
        let spec = spec_of(&shell, SECOND);
        shell.update(|s, window, cx| {
            let pane = s.focused_pane().unwrap();
            s.split_with(
                pane,
                Direction::Right,
                Launch::SshIdle(spec),
                SECOND,
                window,
                cx,
            );
        });
        assert_eq!(
            shell.read(|s, _| s.tabs.active_tab().unwrap().front().host().to_owned()),
            SECOND,
            "the second Pane has the keyboard"
        );
        shell
    }

    /// How the Files tab's right panel logs in.
    fn right_login(shell: &TestShell) -> ConnectSpec {
        shell.read(|s, cx| {
            let Content::Files(view) = &s.tabs.active_tab().unwrap().front().content else {
                panic!("expected the Files tab in front");
            };
            let login = view.read(cx).panels[1].login.clone();
            let login = login.unwrap_or_else(|| {
                panic!("a Host with no live Session is logged in to by the panel")
            });
            login.read(cx).spec().clone()
        })
    }

    fn right_target(shell: &TestShell) -> Target {
        shell.read(|s, cx| {
            let Content::Files(view) = &s.tabs.active_tab().unwrap().front().content else {
                panic!("expected the Files tab in front");
            };
            view.read(cx).panels[1].target.clone()
        })
    }

    #[test]
    fn opened_from_a_split_tab_the_files_tab_opens_beside_the_focused_panes_host() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = split_across_two_hosts(dir.path());

        shell.update(|s, window, cx| s.open_files_tab(None, window, cx));

        assert_eq!(right_target(&shell), Target::Host(SECOND.into()));
    }

    #[test]
    fn the_files_tabs_login_looks_servers_up_in_the_windows_own_folder() {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path(), &[FIRST]);
        let mut shell = TestShell::open(dir.path());

        shell.update(|s, window, cx| s.open_files_tab(None, window, cx));

        let known_hosts = right_login(&shell).known_hosts;
        assert_eq!(known_hosts, Some(dir.path().join("known_hosts")));
    }

    /// The spec every stand-in dials.
    fn here() -> ConnectSpec {
        spec("deploy@127.0.0.1")
    }

    /// The live Session `host` has among `tabs`' stand-ins: a connected one has a handle, which
    /// is its Pane's id.
    fn find_live(tabs: &TabSet<StandIn>, host: &str) -> Option<PaneId> {
        live_session_for(tabs, host, |p| {
            (p.state == Dot::Connected).then(|| (here(), p.pane_id()))
        })
        .map(|(_, handle)| handle)
    }

    #[test]
    fn a_saved_connection_edited_while_connected_still_reaches_its_live_session_by_its_name() {
        let edited = || Ok(spec("root@10.0.0.9:2222"));

        let reached = reach(Some((here(), 7)), edited).unwrap();

        assert_eq!(reached.session, Some(7), "the Session's own connection");
        assert_eq!(
            reached.label, "deploy@127.0.0.1",
            "named by the address the Session dialled"
        );
        assert_eq!(reached.spec, here());
    }

    #[test]
    fn a_host_with_no_live_session_is_dialled_at_the_address_its_saved_connection_has_now() {
        let reached = reach::<u32>(None, || Ok(spec("root@10.0.0.9:2222"))).unwrap();

        assert_eq!(reached.session, None);
        assert_eq!(reached.label, "root@10.0.0.9:2222");
        assert_eq!(reached.spec, spec("root@10.0.0.9:2222"));
    }

    #[test]
    fn a_host_with_no_live_session_and_no_readable_address_is_not_reached() {
        let unreadable = || Err(tern_ssh::Error::EmptyTarget);

        assert!(reach::<u32>(None, unreadable).is_none());
    }

    #[test]
    fn a_host_whose_live_session_is_in_an_unfocused_pane_is_found() {
        let mut tabs = tab_set();
        tabs.open(stand_in(1, FIRST).at(Dot::Connected));
        tabs.split(
            1,
            Direction::Right,
            stand_in(2, SECOND).at(Dot::Connected),
            Floor::cells(100.0, 20.0),
        )
        .unwrap();
        // The new Pane has the keyboard; give it back to the first so the second is not focused.
        tabs.focus_pane(1);
        assert_eq!(tabs.active_tab().unwrap().front().host(), FIRST);

        assert_eq!(find_live(&tabs, SECOND), Some(2));
    }

    #[test]
    fn two_saved_connections_on_one_address_never_share_a_session() {
        let mut tabs = tab_set();
        // Both Saved connections dial `here()`, each Pane with a Session of its own.
        tabs.open(stand_in(1, "prod-a").at(Dot::Connected));
        tabs.open(stand_in(2, "prod-b").at(Dot::Connected));

        assert_eq!(find_live(&tabs, "prod-a"), Some(1));
        assert_eq!(find_live(&tabs, "prod-b"), Some(2));
    }

    #[test]
    fn the_files_tabs_own_pane_is_never_taken_for_a_session() {
        let mut tabs = tab_set();
        tabs.open(stand_in(1000, "Files").at(Dot::Connected));
        assert_eq!(find_live(&tabs, "Files"), None);

        // Even alongside a real Session on a Saved connection named "Files", only the Session counts.
        tabs.open(stand_in(1, "Files").at(Dot::Connected));
        assert_eq!(find_live(&tabs, "Files"), Some(1));
    }

    #[test]
    fn a_closed_session_in_an_earlier_tab_does_not_hide_a_live_session_in_a_later_tab() {
        let mut tabs = tab_set();
        tabs.open(stand_in(1, FIRST).at(Dot::Closed));
        tabs.open(stand_in(2, SECOND).at(Dot::Connected));
        tabs.open(stand_in(3, FIRST).at(Dot::Connected));

        assert_eq!(find_live(&tabs, FIRST), Some(3));
        assert_eq!(find_live(&tabs, "cache-01"), None);
    }

    #[test]
    fn opened_from_a_pane_with_no_saved_connection_the_files_tab_dials_what_its_session_dialled() {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path(), &[FIRST]);
        // Its name, read as an address, is port 2 here: nothing is looked up by name.
        let mut shell = TestShell::open_reading(dir.path(), |_| {
            ConnectSpec::parse_without_config("deploy@127.0.0.1:2")
        });
        let renamed = "web-01-old";
        let spec = spec_of(&shell, FIRST);
        shell.update(|s, window, cx| {
            let pane = s.focused_pane().unwrap();
            s.split_with(
                pane,
                Direction::Right,
                Launch::SshIdle(spec),
                renamed,
                window,
                cx,
            );
        });

        shell.update(|s, window, cx| s.open_files_tab(None, window, cx));

        assert_eq!(right_target(&shell), Target::Host(renamed.into()));
        let login = right_login(&shell);
        assert_eq!(
            (login.user.as_str(), login.host.as_str(), login.port),
            ("deploy", "127.0.0.1", 1),
            "the address the Pane's Session dialled, not its name read as one"
        );
    }
}
