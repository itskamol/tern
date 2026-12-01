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
use crate::host_live::HostLive;
use crate::indicator::Dot;
use crate::messages::Work;
use crate::shell::connections_ui::button;
use crate::statusline;
use crate::tab_set::{Paned, TabSet};
use crate::transfers::{self, Finished};

/// Where a Session dials, compared as values so a label's spelling never decides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Address {
    pub(super) user: String,
    pub(super) host: String,
    pub(super) port: u16,
}

impl Address {
    fn of(spec: &ConnectSpec) -> Self {
        Self {
            user: spec.user.clone(),
            host: spec.host.clone(),
            port: spec.port,
        }
    }
}

/// The first live Session handle for `host` among all Panes of all Tabs, found by the Host's name
/// through [`HostLive`], and only from a Session that dialled `at`: a Saved connection edited
/// while connected keeps its name, and its old dial is not the server it names now.
fn live_session_for<P: Paned, T>(
    tabs: &TabSet<P>,
    host: &str,
    at: &Address,
    state: impl Fn(&P) -> Option<Dot>,
    handle: impl Fn(&P) -> Option<(Address, T)>,
) -> Option<T> {
    let live = HostLive::of(tabs, state);
    live.host(host)
        .sessions()
        .iter()
        .find_map(|((tab_id, pane_id), _)| {
            tabs.iter()
                .find(|t| t.id == *tab_id)
                .and_then(|t| t.pane(*pane_id))
                .and_then(&handle)
                .and_then(|(dialled, h)| (dialled == *at).then_some(h))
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
    /// the connection of an open session to the same host when there is one.
    pub(crate) fn host_access(&self, alias: &str, cx: &App) -> Option<HostAccess> {
        let spec = match Self::saved(cx).hosts().iter().find(|h| h.alias == alias) {
            Some(host) => ConnectSpec::from_host_entry(host),
            None => (self.read_address)(alias),
        }
        .ok()?;
        let label = statusline::host_label(&spec.user, &spec.host, spec.port);
        let session = live_session_for(
            &self.tabs,
            alias,
            &Address::of(&spec),
            |p| p.session().map(|s| s.read(cx).dot()),
            |p| {
                let session = p.session()?.read(cx);
                Some((Address::of(session.spec()), session.ssh_handle()?))
            },
        );
        Some(HostAccess {
            auth: self.auth_for(alias, cx),
            spec,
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
#[path = "shell_files_tests.rs"]
mod tests;
