//! The shell's side of Command history: opening the overlay entity over the focused session,
//! putting a chosen line at its prompt, and Settings → Command history.

use crate::theme::surface::{Fill, Ground, Status, Surface, Text};

use gpui::prelude::FluentBuilder;
use gpui::{
    App, BorrowAppContext as _, Context, Entity, FocusHandle, Focusable as _, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Window, actions, div, px,
};

use super::Shell;
use super::overlay_ui::Mounted;
use crate::command_history::{CommandHistory, Scope};
use crate::command_history_window::{CommandHistoryWindow, HistoryWindowEvent};
use crate::session::Put;
use crate::settings_widgets as w;

actions!(tern, [ToggleCommandHistory]);

#[derive(Default)]
pub(super) struct HistoryUi {
    window: Option<Mounted<CommandHistoryWindow>>,
    /// The clear button waiting for a second press, in Settings.
    confirm: Option<Clear>,
}

impl HistoryUi {
    pub(super) fn clear_window(&mut self) {
        self.window = None;
    }

    pub(super) fn window_focus(&self, cx: &App) -> Option<FocusHandle> {
        self.window.as_ref().map(|m| m.entity.focus_handle(cx))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Clear {
    Host(String),
    All,
}

impl Shell {
    pub(super) fn toggle_command_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_overlay_open(crate::main_area::Overlay::History) {
            return self.close_command_history(window, cx);
        }
        let session = self
            .tabs
            .active_tab()
            .and_then(|tab| tab.session())
            .filter(|_| !self.in_settings());
        let Some(session) = session else {
            return self.activity("Open a session to see its command history", cx);
        };
        let alias = session.read(cx).alias().to_owned();
        let theme = self.theme;
        self.mount_overlay(
            crate::main_area::Overlay::History,
            window,
            cx,
            |cx| CommandHistoryWindow::new(alias, theme, cx),
            Self::on_history_event,
            |shell, mounted| shell.history.window = Some(mounted),
        );
    }

    pub(super) fn history_window(&self) -> Option<Entity<CommandHistoryWindow>> {
        self.history.window.as_ref().map(|m| m.entity.clone())
    }

    pub(super) fn retheme_history(&self, cx: &mut Context<Self>) {
        if let Some(window) = self.history_window() {
            let theme = self.theme;
            window.update(cx, |w, cx| w.set_theme(theme, cx));
        }
    }

    fn close_command_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history.window.take().is_some() {
            self.close_overlay(crate::main_area::Overlay::History);
            self.apply_focus(window, cx);
        }
    }

    fn on_history_event(
        &mut self,
        event: &HistoryWindowEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            HistoryWindowEvent::Close => self.close_command_history(window, cx),
            HistoryWindowEvent::Put { line, run } => {
                self.put_history_line(line, *run, window, cx);
            }
            HistoryWindowEvent::DeleteFailed => {
                self.alert_failed("Could not delete that line", cx);
            }
        }
    }

    /// Types `line` at the focused pane's prompt, and presses Enter when `run`.
    fn put_history_line(
        &mut self,
        line: &str,
        run: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_command_history(window, cx);
        let Some(session) = self
            .tabs
            .active_tab()
            .and_then(|tab| tab.session())
            .cloned()
        else {
            return;
        };
        let why = match session.update(cx, |s, cx| s.put_at_prompt(line, run, cx)) {
            Put::Typed => return,
            Put::NotConnected => "The session is not connected, so nothing was typed",
            Put::FullScreen => "A full-screen program is open, so nothing was typed",
            Put::PasswordPrompt => "The session is asking for a password, so nothing was typed",
        };
        self.alert_failed(why, cx);
    }

    pub(super) fn history_page(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme;
        let hosts = if cx.has_global::<CommandHistory>() {
            cx.global::<CommandHistory>().hosts()
        } else {
            Vec::new()
        };
        let combo = crate::keymap::badge(
            cx.global::<crate::keymap::Keymap>()
                .combo(crate::keymap::ShortcutId::CommandHistory),
        );
        let mut list = w::card(&t);
        for (ix, host) in hosts.iter().enumerate() {
            let which = Clear::Host(host.clone());
            list = list.child(w::row(
                &t,
                ix == 0,
                host.clone(),
                None,
                self.clear_button(("history-clear", ix), &which, cx),
            ));
        }
        w::page_column()
            .child(w::page_header(&t, "Command history"))
            .child(w::page_subtitle(
                &t,
                format!(
                    "{combo} opens it over a session. The commands you run on each host are kept \
                     on this Mac only and never synced. Lines that look like secrets, and lines \
                     that start with a space, are left out."
                ),
            ))
            .child(if hosts.is_empty() {
                div()
                    .mt(px(32.))
                    .px(px(8.))
                    .text_size(px(13.))
                    .text_color(t.text_on(Text::Muted, Surface::WINDOW))
                    .child("No commands kept yet.")
                    .into_any_element()
            } else {
                div()
                    .child(w::section(&t, "Hosts", list))
                    .child(w::section(
                        &t,
                        "Everything",
                        w::card(&t).child(w::row(
                            &t,
                            true,
                            "All hosts",
                            Some("Forgets every command on this Mac.".into()),
                            self.clear_button("history-clear-all", &Clear::All, cx),
                        )),
                    ))
                    .into_any_element()
            })
    }

    /// A button that clears on its second press.
    fn clear_button(
        &self,
        id: impl Into<gpui::ElementId>,
        which: &Clear,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let t = self.theme;
        let confirming = self.history.confirm.as_ref() == Some(which);
        let which = which.clone();
        w::button(&t, id, if confirming { "Clear?" } else { "Clear" })
            .when(confirming, |el| {
                el.text_color(t.text_on(
                    Text::Plain(Status::Danger),
                    Surface::on(Ground::Window, Fill::Button),
                ))
            })
            .on_click(cx.listener(move |s, _, _, cx| s.clear_history(&which, cx)))
    }

    fn clear_history(&mut self, which: &Clear, cx: &mut Context<Self>) {
        if self.history.confirm.as_ref() != Some(which) {
            self.history.confirm = Some(which.clone());
            return cx.notify();
        }
        self.history.confirm = None;
        let result = cx.update_global(|h: &mut CommandHistory, _| match which {
            Clear::Host(host) => h.clear(Scope::Host(host)),
            Clear::All => h.clear(Scope::All),
        });
        if let Err(e) = result {
            tracing::warn!(error = %e, "command_history_clear_failed");
            self.alert_failed("Could not clear the history", cx);
        }
        cx.notify();
    }
}
