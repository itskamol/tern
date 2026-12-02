// Adapted from zeron crates/ui/src/popover.rs (popover_card, menu_row) (MIT).
//! "Port forwards…" on a tab: the forwards running on that session, each with Stop, and a line
//! to add another (`-L 8080:db:5432`, `-R …`, `-D 1080`) while connected.

use crate::theme::surface::{Fill, Ground, Status as TextStatus, Surface, Text};

use gpui::actions;
use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Pixels, Point, SharedString, StatefulInteractiveElement, Styled,
    Window, anchored, deferred, div, px,
};
use tern_ssh::Forward;

use super::Shell;
use super::broadcast_ui::TabId;
use crate::forward_spec;
use crate::keymap::{self, Keymap, ShortcutId};
use crate::session::Status;
use crate::session::{Session, SessionNote};
use crate::tab_set::FillTarget;
use crate::text_input::TextInput;

actions!(tern, [FillPassword, ClearTerminal]);

/// The popovers and side panels a tab can have open.
#[derive(Default)]
pub(super) struct Panels {
    pub forwards: Option<ForwardsPanel>,
    /// The Files panel, while it is open.
    pub files: Option<Entity<crate::files_panel::FilesPanel>>,
}

pub(super) struct ForwardsPanel {
    tab: TabId,
    position: Point<Pixels>,
    input: Entity<TextInput>,
    error: Option<String>,
}

/// What a running forward is shown as: its spec, and the port it really got when that was
/// asked to be chosen (`-R 0:…`).
fn describe(forward: &Forward, bound_port: u16) -> String {
    let asked = match forward {
        Forward::Local { bind_port, .. }
        | Forward::Remote { bind_port, .. }
        | Forward::Dynamic { bind_port, .. } => *bind_port,
    };
    if asked == bound_port {
        forward.to_string()
    } else {
        format!("{forward}  (port {bound_port})")
    }
}

impl Shell {
    pub(super) fn open_active_forwards_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.active_session_tab() else {
            return;
        };
        let position = self.main_area_popover_origin();
        self.open_forwards_panel(ix, position, window, cx);
    }

    pub(crate) fn open_forwards_panel(
        &mut self,
        ix: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(ix).map(|t| t.id) else {
            return;
        };
        let t = self.theme;
        let colors = t.input_colors_on(crate::theme::Surface::POPUP_FIELD);
        let input = cx.new(|cx| {
            TextInput::new(
                "-L 8080:db:5432  (-R, -D too)".to_owned(),
                false,
                colors,
                cx,
            )
        });
        // The panel re-renders as the person types so a bad spec's message can clear.
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        window.focus(&input.focus_handle(cx), cx);
        self.panels.forwards = Some(ForwardsPanel {
            tab,
            position,
            input,
            error: None,
        });
        cx.notify();
    }

    pub(super) fn close_forwards_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panels.forwards.take().is_some() {
            self.restore_focus(window, cx);
        }
    }

    fn add_panel_forward(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.panels.forwards.as_mut() else {
            return;
        };
        let text = panel.input.read(cx).text().to_owned();
        if text.trim().is_empty() {
            return;
        }
        let forward = match forward_spec::parse(&text) {
            Ok(f) => f,
            Err(e) => {
                panel.error = Some(e);
                return cx.notify();
            }
        };
        let Some(session) = self
            .tabs
            .iter()
            .find(|t| t.id == panel.tab)
            .and_then(|t| t.session().cloned())
        else {
            return;
        };
        if session.read(cx).status() != Status::Connected {
            panel.error = Some("Not connected.".into());
            return cx.notify();
        }
        panel.error = None;
        panel
            .input
            .update(cx, |i, cx| i.set_text(SharedString::default(), cx));
        session.update(cx, |s, cx| s.add_forward(forward, cx));
    }

    fn on_forwards_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "escape" => self.close_forwards_panel(window, cx),
            "enter" => self.add_panel_forward(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn render_panels(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.render_forwards_panel(cx).into_iter().collect()
    }

    /// The Tab the open port forwards popover is drawn for: none when it is closed, or its Tab
    /// is gone or has no Session.
    pub(super) fn forwards_tab(&self) -> Option<&super::Tab> {
        let panel = self.panels.forwards.as_ref()?;
        let tab = self.tabs.iter().find(|tab| tab.id == panel.tab)?;
        tab.session()?;
        Some(tab)
    }

    /// Title shown at the top of the port forwards popover drawn for `tab`.
    pub(super) fn forwards_title(tab: &super::Tab) -> String {
        format!("Port forwards on {}", tab.heading().text)
    }

    fn render_forwards_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panel = self.panels.forwards.as_ref()?;
        let t = self.theme;
        let tab = self.forwards_tab()?;
        let session = tab.session()?.clone();
        let title = Self::forwards_title(tab);
        let running = session.read(cx).active_forwards();
        let mut card = div()
            .id("forwards-panel")
            .occlude()
            .w(px(340.))
            .p(px(6.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .rounded(px(12.))
            .border_1()
            .border_color(t.border)
            .bg(t.popup)
            .shadow_lg()
            .text_size(px(13.))
            .text_color(t.text_on(Text::Main, Surface::POPUP))
            .on_key_down(cx.listener(Self::on_forwards_key))
            .on_mouse_down_out(cx.listener(|s, _, w, cx| s.close_forwards_panel(w, cx)))
            .child(
                div()
                    .px(px(8.))
                    .py(px(4.))
                    .text_size(px(11.))
                    .text_color(t.text_on(Text::Muted, Surface::POPUP))
                    .child(SharedString::from(title)),
            );
        if running.is_empty() {
            card = card.child(
                div()
                    .px(px(8.))
                    .py(px(6.))
                    .text_color(t.text_on(Text::Muted, Surface::POPUP))
                    .child("None running"),
            );
        }
        for (ix, info) in running.iter().enumerate() {
            let id = info.id;
            let session = session.clone();
            card = card.child(
                div()
                    .id(("forward-row", ix))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(describe(&info.forward, info.bound_port))),
                    )
                    .child(
                        div()
                            .id(("forward-stop", ix))
                            .flex_none()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_color(t.text_on(
                                Text::Plain(TextStatus::Danger),
                                Surface::on(Ground::Popup, Fill::Active),
                            ))
                            .hover(|s| s.bg(t.layer(Fill::Active)))
                            .on_click(move |_, _, cx| {
                                session.update(cx, |s, cx| s.stop_forward(id, cx))
                            })
                            .child("Stop"),
                    ),
            );
        }
        card = card.child(
            div()
                .mt(px(4.))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(30.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(t.border)
                        .bg(t.row_hover)
                        .overflow_hidden()
                        .child(panel.input.clone()),
                )
                .child(
                    super::connections_ui::button("forward-add", "Add", true, &t)
                        .on_click(cx.listener(|s, _, _, cx| s.add_panel_forward(cx))),
                ),
        );
        if let Some(e) = &panel.error {
            card = card.child(
                div()
                    .px(px(8.))
                    .text_size(px(11.))
                    .text_color(t.text_on(Text::Plain(TextStatus::Danger), Surface::POPUP))
                    .child(SharedString::from(e.clone())),
            );
        }
        Some(
            deferred(
                anchored()
                    .position(panel.position)
                    .snap_to_window_with_margin(px(super::tabs_ui::POPOVER_MARGIN))
                    .child(card),
            )
            .priority(2)
            .into_any_element(),
        )
    }
}

// "Fill password": the shortcut and the toasts sessions raise about it; what it does is in
// `session_fill.rs`.

impl Shell {
    /// ⌘\ (by default): fills the password where one is asked. The focused pane comes first; if
    /// it is not at a prompt, the one pane that is gets the focus and the password. Two such
    /// panes are not guessed between. One press types once, and nothing types without it.
    pub(super) fn fill_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // An overlay or the Settings page has the keyboard; the pane behind it is not the target.
        if self.in_settings() || self.has_overlay() {
            return;
        }
        let target = self.tabs.fill_target(|pane| pane.waiting_for_fill(cx));
        if target == FillTarget::Several {
            return self.activity(
                "Two panes are asking for a password: click the one to fill",
                cx,
            );
        }
        if let FillTarget::Pane(id) = target {
            self.focus_pane(id, window, cx);
        }
        // With no pane waiting, the focused pane's own answer says why nothing is typed.
        let Some(tab) = self.tabs.active_tab() else {
            return;
        };
        let Some(session) = tab.session().cloned() else {
            return;
        };
        session.update(cx, |s, cx| s.fill_password(cx));
    }

    /// A pane asked for a password that could be filled: the message naming the shortcut, and the
    /// pane's host when it is not the focused one. Only the front tab gets it, and only when
    /// that pane is where the shortcut would fill.
    fn hint_fill(&mut self, session: &Entity<Session>, cx: &mut Context<Self>) {
        let combo = cx.global::<Keymap>().combo(ShortcutId::FillPassword);
        // Unbound, there is no shortcut to name.
        if self.in_settings() || combo.is_empty() {
            return;
        }
        let Some(tab) = self.tabs.active_tab() else {
            return;
        };
        let Some(pane) = tab.panes().iter().find(|p| p.session() == Some(session)) else {
            return;
        };
        let target = self.tabs.fill_target(|p| p.waiting_for_fill(cx));
        if target != FillTarget::Pane(pane.id) {
            return;
        }
        let key = keymap::badge(combo);
        let text = if tab.focused() == pane.id {
            format!("{key} fills the password")
        } else {
            format!("{key} fills the password for {}", pane.host)
        };
        self.activity(text, cx);
    }

    /// ⌘K: clears the focused pane's scrollback and screen, keeping the prompt line.
    pub(super) fn clear_terminal(&mut self, cx: &mut Context<Self>) {
        if self.in_settings() || self.has_overlay() {
            return;
        }
        let Some(tab) = self.tabs.active_tab() else {
            return;
        };
        let Some(session) = tab.session() else {
            return;
        };
        let terminal = session.read(cx).view.read(cx).terminal().clone();
        terminal.update(cx, |t, cx| {
            t.clear();
            cx.notify();
        });
    }

    /// What a session reports on its own: a forward that could not start, a password prompt
    /// worth a hint, or a line about a fill.
    pub(super) fn on_session_note(
        &mut self,
        session: &Entity<Session>,
        note: &SessionNote,
        cx: &mut Context<Self>,
    ) {
        match note {
            SessionNote::ForwardFailed { forward, error } => {
                self.alert_failed(format!("Port forward {forward} failed: {error}"), cx)
            }
            SessionNote::PasswordPrompt => self.hint_fill(session, cx),
            SessionNote::Message(text) => self.activity(text.clone(), cx),
            SessionNote::Problem(text) => self.alert_failed(text.clone(), cx),
            SessionNote::ClipboardWritten(chars) => {
                let who = session.read(cx).label();
                self.activity(crate::clipboard::note(&who, *chars, true), cx);
            }
            SessionNote::ClipboardRefused => {
                let who = session.read(cx).label();
                self.activity(crate::clipboard::note(&who, 0, false), cx);
            }
            SessionNote::ClipboardAsk(chars) => self.ask_clipboard(session, *chars, cx),
            SessionNote::ClipboardAlways => self.keep_clipboard_always(session, cx),
        }
    }
}
