//! Tab editing on the strip: renaming a title in place and dragging a tab to a new slot.

use gpui::{AppContext, Context, Entity, KeyDownEvent, Pixels, Point, Window, point, px};

use super::Shell;
use crate::session::Launch;
use crate::tab_set::TabId;
use crate::tabs_store::{SavedKind, SavedTabs};
use crate::text_input::TextInput;

/// A title being edited: which tab (by stable [`TabId`]), and the field holding the text.
pub(super) struct Rename {
    pub id: TabId,
    pub input: Entity<TextInput>,
}

/// The margin a popover keeps from the window's edges.
pub(super) const POPOVER_MARGIN: f32 = 8.0;

impl Shell {
    pub(crate) fn is_renaming(&self, ix: usize) -> bool {
        self.tabs
            .get(ix)
            .is_some_and(|tab| self.main_area.renaming() == Some(tab.id))
    }

    /// Swaps the tab's title for a field holding it, selected for typing over.
    pub(crate) fn start_rename(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(ix) else {
            return;
        };
        let id = tab.id;
        let current = tab.heading().text;
        let t = self.theme;
        // A Tab renamed from its menu need not be the one in front.
        let on = if ix == self.tabs.active() {
            crate::theme::Surface::TAB_FIELD
        } else {
            crate::theme::Surface::WINDOW
        };
        let colors = t.input_colors_on(on);
        let input = cx.new(|cx| {
            let mut input = TextInput::new(tab.untitled().to_owned(), false, colors, cx);
            input.set_text(current, cx);
            input.select_everything(cx);
            input
        });
        window.focus(&gpui::Focusable::focus_handle(input.read(cx), cx), cx);
        self.main_area.start_rename(id);
        self.renaming = Some(Rename { id, input });
        self.tab_scroll.reveal(ix);
        cx.notify();
    }

    /// Saves the field. An empty title, or what the tab is called anyway, clears the custom title.
    pub(crate) fn commit_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.main_area.finish_rename();
        let Some(rename) = self.renaming.take() else {
            return;
        };
        let typed = rename.input.read(cx).text().trim().to_owned();
        if let Some(ix) = self.tabs.iter().position(|t| t.id == rename.id) {
            let title = custom_title(&typed, self.tabs[ix].untitled());
            self.tabs.set_title(ix, title);
        }
        self.restore_focus(window, cx);
    }

    pub(crate) fn cancel_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.main_area.finish_rename();
        if self.renaming.take().is_some() {
            self.restore_focus(window, cx);
        }
    }

    /// Drops an active rename when its tab was closed.
    pub(super) fn on_tab_closed(&mut self, id: TabId) {
        if self.main_area.tab_closed(id) {
            self.renaming = None;
        }
    }

    /// Enter saves and Escape drops the edit; true when the key was for the field.
    pub(super) fn on_rename_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.renaming.is_none() {
            return false;
        }
        match event.keystroke.key.as_str() {
            "enter" => self.commit_rename(window, cx),
            "escape" => self.cancel_rename(window, cx),
            _ => return false,
        }
        true
    }

    /// A tab was dropped on slot `to`; the tab in front stays in front.
    pub(crate) fn move_tab(
        &mut self,
        from: usize,
        to: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.main_area.finish_rename();
        self.renaming = None;
        self.tabs.reorder(from, to);
        self.front_tab_changed(window, cx);
    }
}

impl Shell {
    /// The Active tab's index when a Tab with a Session is in front in the Main area: none with
    /// no Tab, a Files tab in front, or Settings open.
    pub(super) fn active_session_tab(&self) -> Option<usize> {
        if self.in_settings() {
            return None;
        }
        self.tabs
            .active_tab()
            .is_some_and(|tab| tab.session().is_some())
            .then(|| self.tabs.active())
    }

    /// Where a popover opened from the menu bar or a chord is anchored: the Main area's top-left
    /// corner, a popover margin in from its edges. The popover snaps to the window's own margin
    /// where it is drawn.
    pub(super) fn main_area_popover_origin(&self) -> Point<Pixels> {
        let x = if self.settings.sidebar_collapsed {
            POPOVER_MARGIN
        } else {
            self.settings.sidebar_width + POPOVER_MARGIN
        };
        point(px(x), px(crate::theme::TITLEBAR_HEIGHT + POPOVER_MARGIN))
    }

    pub(super) fn rename_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            return;
        }
        self.start_rename(self.tabs.active(), window, cx);
    }

    pub(super) fn toggle_active_logging(&mut self, cx: &mut Context<Self>) {
        let Some(ix) = self.active_session_tab() else {
            return;
        };
        let logging = self.tabs[ix]
            .session()
            .is_some_and(|session| session.read(cx).is_logging());
        if logging {
            self.stop_logging(ix, cx);
        } else {
            self.start_logging(ix, cx);
        }
    }

    /// The folder "log every session" writes to when a Session opens now: the window's, while the
    /// setting is on. With no folder to write in it says so in the log and writes nothing.
    pub(super) fn auto_log_in(&self) -> Option<std::path::PathBuf> {
        if !self.settings.log_sessions {
            return None;
        }
        if self.outside.session_logs.is_none() {
            tracing::warn!(
                reason = "no home directory for the log",
                "session_log_start_failed"
            );
        }
        self.outside.session_logs.clone()
    }

    pub(crate) fn start_logging(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(session) = self.tabs.get(ix).and_then(|t| t.session().cloned()) else {
            return;
        };
        let dir = self.outside.session_logs.clone();
        let result = session.update(cx, |s, cx| {
            cx.notify();
            match dir {
                Some(dir) => s.start_logging_in(&dir),
                None => Err(std::io::Error::other("no home directory for the log")),
            }
        });
        match result {
            // The file name, not the full path (it ran past the Alert), and a way to find it.
            Ok(path) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.alert(
                    super::Alert::new(format!("Logging to {name}"))
                        .action(crate::platform::REVEAL_LABEL, move |_, _, cx| {
                            cx.reveal_path(&path)
                        }),
                    cx,
                );
            }
            Err(e) => self.alert_failed(format!("Could not start the log: {e}"), cx),
        }
    }

    pub(crate) fn stop_logging(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(session) = self.tabs.get(ix).and_then(|t| t.session().cloned()) else {
            return;
        };
        let path = session.update(cx, |s, cx| {
            cx.notify();
            s.stop_logging()
        });
        if let Some(path) = path {
            self.activity(format!("Log saved to {}", path.display()), cx);
        }
    }

    /// Reopens the last run's tabs: connections wait for Enter. A host that is gone from the
    /// lists is reopened at its name read as an address, and skipped when it does not read as one.
    pub(crate) fn restore_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings.reopen_tabs {
            return;
        }
        let Some(saved) = self.config_dir.as_deref().and_then(SavedTabs::load) else {
            return;
        };
        let mut reopened = Vec::new();
        for saved_tab in &saved.tabs {
            let SavedKind::Ssh { alias } = &saved_tab.kind else {
                continue;
            };
            match self.spec_for(alias, cx) {
                Ok(spec) => {
                    let pane = self.make_pane(Launch::SshIdle(spec), alias, window, cx);
                    reopened.push((saved_tab.title.clone(), pane));
                }
                Err(e) => tracing::warn!(alias, error = %e, "tab_restore_skipped"),
            }
        }
        self.tabs.restore(reopened, saved.active_slot());
        if !self.tabs.is_empty() {
            self.front_tab_changed(window, cx);
        }
    }
}

/// What a typed title means: nothing, or the name the tab has anyway, is no custom title.
fn custom_title(typed: &str, untitled: &str) -> Option<String> {
    (!typed.is_empty() && typed != untitled).then(|| typed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::custom_title;

    #[test]
    fn empty_or_unchanged_titles_are_not_custom() {
        assert_eq!(custom_title("", "prod"), None);
        assert_eq!(custom_title("prod", "prod"), None);
        assert_eq!(custom_title("prod db", "prod"), Some("prod db".into()));
    }
}
