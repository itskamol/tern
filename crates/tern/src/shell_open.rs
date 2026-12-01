//! Opening, switching and closing tabs: a host becomes a tab with one or more panes, each its
//! own SSH session.
//!
//! Splits: a tab holds one or more panes laid out as a tree (see `split.rs`; the verbs that make
//! them are in `shell_split.rs`). ⌘W closes a pane before it closes the tab.

use crate::host_live::HostLive;
use crate::split::{Direction, PaneId};
use crate::tab_set::TabId;
use gpui::{Context, Window};
use tern_ssh::{ConnectSpec, HostEntry};

use super::*;

/// Where a Session's Pane is: its Tab's slot and id, its own id and its Host's name.
struct PaneAt {
    slot: usize,
    tab: TabId,
    pane: PaneId,
    host: String,
}

impl Shell {
    /// Goes to the Pane the host's row takes its state from: its Tab is brought to the front, the
    /// Pane is focused and a Session that is closed or idle is dialled again. A host with no Pane
    /// opens a new tab.
    pub fn connect_host(&mut self, host: &HostEntry, window: &mut Window, cx: &mut Context<Self>) {
        self.record_recent(&host.alias);
        let live = HostLive::of(&self.tabs, |p| p.session().map(|s| s.read(cx).dot()));
        if let Some(((tab, pane), _)) = live.host(&host.alias).source()
            && let Some(ix) = self.tabs.iter().position(|t| t.id == tab)
        {
            let session = self
                .tabs
                .get(ix)
                .and_then(|t| t.pane(pane)?.session().cloned());
            if let Some(session) = session {
                session.update(cx, |s, cx| {
                    if s.status().is_dormant() {
                        s.reconnect(cx);
                    }
                });
            }
            self.show_tab(ix, window, cx);
            return self.focus_pane(pane, window, cx);
        }
        match ConnectSpec::from_host_entry(host) {
            Ok(spec) => self.open_tab(Launch::Ssh(spec), &host.alias, window, cx),
            Err(e) => self.fail(e.to_string(), cx),
        }
    }

    /// `tern <target>`: a `~/.ssh/config` alias or `user@host:port`.
    pub fn connect_target(&mut self, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.connect_target_with(target, self.read_address, window, cx)
    }

    /// [`Self::connect_target`] with the way a name that is no Saved connection's is read
    /// given. It stays for tests: a reader that captures (the spec of another Host, say) can be
    /// handed in here, where `Shell::read_address`, a plain `fn`, cannot hold one.
    pub(super) fn connect_target_with(
        &mut self,
        target: &str,
        parse: impl FnOnce(&str) -> tern_ssh::Result<ConnectSpec>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A saved connection's name wins, so `tern web-01` and the picker's typed name open the
        // same host (with its password command, jump host and group) as clicking it does.
        if let Some(host) = Self::saved(cx)
            .hosts()
            .iter()
            .find(|h| h.alias == target)
            .cloned()
        {
            return self.connect_host(&host, window, cx);
        }
        match parse(target) {
            Ok(spec) => self.open_tab(Launch::Ssh(spec), target, window, cx),
            Err(e) => self.fail(e.to_string(), cx),
        }
    }

    pub(super) fn open_tab(
        &mut self,
        launch: Launch,
        alias: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = self.make_pane(launch, alias, window, cx);
        self.tabs.open(pane);
        self.error = None;
        self.go_route(Route::ActiveTab, cx);
        self.front_tab_changed(window, cx);
    }

    /// A session with the settings applied, and an eye on it for the day it drops.
    pub(super) fn make_pane(
        &mut self,
        launch: Launch,
        alias: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Pane {
        // Debug builds: keep scripted logins out of the real known_hosts file.
        #[cfg(debug_assertions)]
        let launch = match launch {
            Launch::Ssh(spec) => Launch::Ssh(with_dev_known_hosts(spec)),
            Launch::SshIdle(spec) => Launch::SshIdle(with_dev_known_hosts(spec)),
        };
        let theme = self.terminal_theme(alias);
        let auth = self.auth_for(alias, cx);
        let session = Session::open(
            launch,
            auth,
            alias.to_owned(),
            self.settings.log_sessions,
            theme,
            window,
            cx,
        );
        let always = Self::saved(cx)
            .list()
            .iter()
            .any(|c| c.name == alias && c.clipboard_always);
        let policy = self.settings.clipboard;
        session.update(cx, |s, _| {
            s.set_clipboard_policy(policy);
            if always {
                s.allow_clipboard_always();
            }
        });
        let meta = self.settings.option_as_meta;
        let view = session.read(cx).view.clone();
        let options = self.terminal_options();
        view.update(cx, |v, cx| {
            v.set_option_as_meta(meta);
            v.set_options(options, cx);
        });
        let bell = self.on_bell(&session, window, cx);
        // A tab that is not in front can drop without anyone seeing its terminal; say so, with
        // a way to get to it.
        let mut last = Status::Connecting;
        let repaint = cx.observe(&session, move |shell, session, cx| {
            let status = session.read(cx).status();
            if status == Status::Closed && last != Status::Closed {
                let found = shell.tabs.iter().enumerate().find_map(|(slot, tab)| {
                    let pane = tab.panes().iter().find(|p| p.session() == Some(&session))?;
                    Some(PaneAt {
                        slot,
                        tab: tab.id,
                        pane: pane.id,
                        host: pane.host.clone(),
                    })
                });
                if let Some(PaneAt {
                    tab: tab_id,
                    pane: pane_id,
                    host,
                    ..
                }) = found.filter(|at| at.slot != shell.tabs.active() || shell.in_settings())
                {
                    shell.alert(
                        Alert::failure(format!("{host} disconnected")).action(
                            "Show",
                            move |s, window, cx| {
                                if let Some(ix) = s.tabs.iter().position(|t| t.id == tab_id) {
                                    s.show_tab(ix, window, cx);
                                    s.focus_pane(pane_id, window, cx);
                                }
                            },
                        ),
                        cx,
                    );
                }
            }
            last = status;
            cx.notify();
        });
        let notes = cx.subscribe(
            &session,
            |shell, session, note: &crate::session::SessionNote, cx| {
                shell.on_session_note(&session, note, cx)
            },
        );
        Pane {
            id: self.tabs.new_pane_id(),
            host: alias.to_owned(),
            content: Content::Session(TermPane {
                session,
                _repaint: repaint,
                _bell: bell,
                _notes: notes,
            }),
        }
    }

    /// The tab in front changed, or what it is: keep it in view in the strip, hand focus
    /// through [`MainArea::focus_target`], update any open Files panel, and point a broadcast at
    /// it.
    pub(super) fn front_tab_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_files_panel(cx);
        if self.tabs.active_tab().is_some() {
            self.tab_scroll.reveal(self.tabs.active());
            self.apply_broadcast(cx);
        }
        self.apply_focus(window, cx);
    }

    /// Shows tab `ix` because the user asked for that session, so Settings closes.
    pub fn show_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let was_in_settings = self.in_settings();
        self.go_route(Route::ActiveTab, cx);
        if !self.tabs.activate(ix) {
            if was_in_settings {
                self.apply_focus(window, cx);
            }
            return;
        }
        self.front_tab_changed(window, cx);
    }

    /// Closing a tab drops its session, which ends the connection.
    pub fn close_tab_at(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(closed) = self.tabs.close(ix) else {
            return;
        };
        self.on_tab_closed(closed.id);
        self.sync_broadcast(cx);
        self.front_tab_changed(window, cx);
    }
}

/// 1320×880; debug builds take `TERN_DEV_WINDOW=900x600` so a scripted check can open the
/// window at its minimum.
fn start_size() -> (f32, f32) {
    #[cfg(debug_assertions)]
    if let Some((w, h)) = std::env::var("TERN_DEV_WINDOW")
        .ok()
        .and_then(|v| v.split_once('x').map(|(w, h)| (w.parse(), h.parse())))
        .and_then(|(w, h)| Some((w.ok()?, h.ok()?)))
    {
        return (w, h);
    }
    (1320., 880.)
}

/// Centred on the main display; debug builds take `TERN_DEV_WINDOW_AT=x,y` to place it, e.g. on
/// a 1× external display.
pub(super) fn start_bounds(cx: &gpui::App) -> gpui::Bounds<gpui::Pixels> {
    let (w, h) = start_size();
    #[allow(unused_mut)]
    let mut bounds = gpui::Bounds::centered(None, gpui::size(gpui::px(w), gpui::px(h)), cx);
    #[cfg(debug_assertions)]
    if let Some((x, y)) = std::env::var("TERN_DEV_WINDOW_AT")
        .ok()
        .and_then(|v| v.split_once(',').map(|(x, y)| (x.parse(), y.parse())))
        .and_then(|(x, y)| Some((x.ok()?, y.ok()?)))
    {
        bounds.origin = gpui::point(gpui::px(x), gpui::px(y));
    }
    bounds
}

impl Shell {
    /// ⌘W: a split tab loses the focused pane (its session ends, and the pane before it takes
    /// the keyboard); a tab with one pane closes.
    pub(crate) fn close_pane_or_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.close_pane().is_some() {
            self.focus_front_pane(window, cx);
        } else if !self.tabs.is_empty() {
            self.close_tab_at(self.tabs.active(), window, cx);
        }
    }

    pub(crate) fn focus_pane(&mut self, id: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.focus_pane(id) {
            self.focus_front_pane(window, cx);
        }
    }

    pub(crate) fn move_pane_focus(
        &mut self,
        dir: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(to) = self.tabs.neighbour(dir) {
            self.focus_pane(to, window, cx);
        }
    }

    /// Gives the keyboard to the focused pane of the front tab (when the main area route and
    /// overlay allow it), updates any open Files panel, and points a broadcast at it.
    pub(super) fn focus_front_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_files_panel(cx);
        self.apply_broadcast(cx);
        self.apply_focus(window, cx);
    }
}
