//! The Files tab's changes to a panel's folder: new folder, rename and delete, each asked in a
//! dialog and run on the panel's source.

use std::sync::Arc;

use gpui::{AppContext, Context, Entity, Focusable, Window};

use crate::directory_pane::Change;
use crate::files_tab::{Dialog, FilesView, State};
use crate::text_input::TextInput;

impl FilesView {
    pub fn start_new_folder(&mut self, side: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.panels[side].state != State::Ready {
            return;
        }
        let input = self.dialog_input("New folder", String::new(), cx);
        window.focus(&input.read(cx).focus_handle(cx), cx);
        self.dialog = Some(Dialog::NewFolder { side, input });
        cx.notify();
    }

    pub fn start_rename(&mut self, side: usize, window: &mut Window, cx: &mut Context<Self>) {
        let mut picked = self.picked(side);
        if picked.len() != 1 {
            return;
        }
        let entry = picked.remove(0);
        let input = self.dialog_input("Name", entry.name.clone(), cx);
        input.update(cx, |i, cx| i.select_everything(cx));
        window.focus(&input.read(cx).focus_handle(cx), cx);
        self.dialog = Some(Dialog::Rename { side, entry, input });
        cx.notify();
    }

    pub fn start_delete(&mut self, side: usize, cx: &mut Context<Self>) {
        let entries = self.picked(side);
        if !entries.is_empty() {
            self.dialog = Some(Dialog::Delete { side, entries });
            cx.notify();
        }
    }

    fn dialog_input(
        &mut self,
        placeholder: &'static str,
        text: String,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        let colors = self
            .theme
            .input_colors_on(crate::theme::Surface::POPUP_FIELD);
        let input = cx.new(|cx| {
            let mut input = TextInput::new(placeholder, false, colors, cx);
            input.set_text(text, cx);
            input
        });
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        input
    }

    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    /// Enter or the confirm button.
    pub fn confirm_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        window.focus(&self.focus, cx);
        match dialog {
            Dialog::NewFolder { side, input } => {
                let name = input.read(cx).text().to_owned();
                self.change(side, Change::NewFolder { name }, cx);
            }
            Dialog::Rename { side, entry, input } => {
                let name = input.read(cx).text().to_owned();
                let from = entry.path;
                self.change(side, Change::Rename { from, name }, cx);
            }
            Dialog::Delete { side, entries } => {
                let paths = entries.into_iter().map(|e| e.path).collect();
                self.change(side, Change::Delete { paths }, cx);
            }
        }
        cx.notify();
    }

    /// Runs one change on panel `side`'s source through its directory pane, which lists the
    /// folder again; a failure is the panel's notice line, and an Alert.
    fn change(&mut self, side: usize, change: Change, cx: &mut Context<Self>) {
        let Some(source) = self.panels[side].source.clone() else {
            return;
        };
        let run = match self.panels[side].model.pane.change(change) {
            Ok(Some(run)) => run,
            Ok(None) => return,
            Err(text) => return self.panels[side].model.set_notice(text),
        };
        let rt = self.rt.clone();
        let ran_on = source.clone();
        cx.spawn(async move |this, cx| {
            let done = run.run(&rt, source).await;
            let _ = this.update(cx, |this, cx| {
                // A panel that moved to another source meanwhile lists afresh by itself.
                let p = &mut this.panels[side];
                let same = p.source.as_ref().is_some_and(|s| Arc::ptr_eq(s, &ran_on));
                if same && !p.cwd.is_empty() {
                    let ask = p.model.changed(&done);
                    this.relist(side, ask, cx);
                }
                if let Some(text) = done.failure() {
                    crate::activity_log::ActivityLog::global(cx)
                        .update(cx, |log, cx| log.alert_failed(text, cx));
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic, clippy::disallowed_methods)]
    use super::*;
    use crate::files_tab::State;
    use crate::files_tab_tests::Tab;
    use crate::messages::Kind;

    #[test]
    fn a_change_that_ends_after_the_panel_moved_to_another_source_does_not_disturb_the_new_listing()
    {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().to_string_lossy().into_owned();
        let mut tab = Tab::new();
        tab.update(|v, cx| v.go(0, cwd.clone(), cx));
        tab.settle(|v| v.panels[0].state == State::Ready && v.panels[0].cwd == cwd);
        tab.update(|v, cx| {
            v.change(
                0,
                Change::NewFolder {
                    name: "made".into(),
                },
                cx,
            );
            // The panel moves to a new source before the change has ended.
            v.set_target(0, crate::files_tab_model::Target::Mac, cx);
        });
        // craft: allow(real-home): "This Mac" lists the home folder; the test reads only its path.
        let home = std::env::home_dir().unwrap().to_string_lossy().into_owned();
        // The change ends meanwhile; the new source's home folder is still the one listed.
        tab.settle(|v| v.panels[0].state == State::Ready && v.panels[0].cwd == home);
        std::thread::sleep(std::time::Duration::from_millis(200));
        tab.app.run_until_parked();
        let (state, shown) = tab.read(|v| (v.panels[0].state.clone(), v.panels[0].cwd.clone()));
        assert_eq!((state, shown), (State::Ready, home));
    }

    #[test]
    fn a_failed_change_stays_in_the_notice_line_after_the_folder_is_listed_again() {
        let dir = tempfile::tempdir().unwrap();
        let taken = dir.path().join("taken");
        std::fs::create_dir(&taken).unwrap();
        let cwd = dir.path().to_string_lossy().into_owned();
        let mut tab = Tab::new();
        tab.update(|v, cx| v.go(0, cwd.clone(), cx));
        tab.settle(|v| v.panels[0].state == State::Ready && v.panels[0].cwd == cwd);
        tab.update(|v, cx| {
            v.change(
                0,
                Change::NewFolder {
                    name: "taken".into(),
                },
                cx,
            );
        });
        // The notice is set once the change has failed and the folder is asked for again; the
        // listing that follows must not clear it.
        tab.settle(|v| v.panels[0].notice.is_some() && !v.panels[0].pending());
        let notice = tab.read(|v| v.panels[0].notice.clone());
        assert!(
            notice.is_some_and(|n| n.starts_with("Could not make the folder: ")),
            "the failure is shown"
        );
        let raised = tab.raised();
        assert!(
            matches!(raised.as_slice(), [(Kind::Alert, text, true)] if text.starts_with("Could not make the folder: ")),
            "and kept as an Alert in the Activity list: {raised:?}"
        );
    }
}
