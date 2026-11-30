//! The Files panel: the pane in view's folder, listed over that pane's own connection.
//!
//! [`FilesPanelModel`] tracks each pane's Shell folder and browsing mode, while [`DirectoryPane`]
//! owns the shared ticketed listing, sorting, dotfile filter, and selection-retention state.
//! Updates are strictly event-driven: the shell pushes pane/focus changes, and this panel observes
//! each tracked `Session` for status and OSC 7 folder changes — never syncing during render.
//!
//! A pane that is not connected is never dialled here. The panel says it is waiting, or offers
//! Reconnect, which is the session's own.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::{ClipboardItem, Context, Entity, FocusHandle, Subscription, WeakEntity};
use tern_ssh::{FileEntry, FileError, FileSource, SftpFiles};

use crate::activity_log::ActivityLog;
use crate::directory_pane::{Answer, DirectoryPane, Outcome};
use crate::files_model::SortKey;
use crate::files_panel_clip::Carried;
use crate::files_panel_model::{FilesPanelModel, Link, Place, SNIPPET, Shown};
use crate::files_panel_send::{SendMenu, SendTo};
use crate::session::Session;
use crate::split::PaneId;
use crate::text_input::TextInput;
use crate::theme::Theme;
use crate::transfers::{Finished, Transfers};

/// One pane of the tab group, as the shell tells the panel about it.
pub struct PaneInfo {
    pub id: PaneId,
    /// What the header calls the host: the tab's name for it.
    pub name: String,
    pub session: Entity<Session>,
}

pub(crate) struct Pane {
    pub(crate) session: WeakEntity<Session>,
    pub(crate) name: String,
    _sub: Subscription,
}

/// How far a pane's listing has got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Load {
    Loading,
    Ready,
    Failed(String),
}

/// Per-pane listing progress beside the pane's [`DirectoryPane`] in [`FilesPanelModel`].
struct PaneLoad {
    /// The connection and folder last asked for, so the same ask is not made twice.
    asked: Option<(u64, Place)>,
    load: Load,
}

impl Default for PaneLoad {
    fn default() -> Self {
        Self {
            asked: None,
            load: Load::Loading,
        }
    }
}

pub struct FilesPanel {
    pub(crate) model: FilesPanelModel,
    pub(crate) panes: BTreeMap<PaneId, Pane>,
    /// The SFTP channel of each pane's connection, tagged with the connection it belongs to.
    pub(crate) sources: BTreeMap<PaneId, (u64, Arc<dyn FileSource>)>,
    opening: Option<(PaneId, u64)>,
    loads: BTreeMap<PaneId, PaneLoad>,
    pub(crate) theme: Theme,
    /// The panel's width, which decides how many columns fit.
    pub(crate) width: f32,
    pub(crate) transfers: Entity<Transfers>,
    pub(crate) rt: tokio::runtime::Handle,
    /// Where F2, ⌘⌫, Enter and Escape go once a row has been clicked.
    pub(crate) focus: FocusHandle,
    /// The name being typed while a row is renamed.
    pub(crate) rename_input: Option<Entity<TextInput>>,
    /// The Send to… menu, while it is open.
    pub(crate) send_menu: Option<SendMenu>,
    /// tern's clipboard: rows taken with ⌘C, for ⌘V in another pane's panel.
    pub(crate) clip: Option<Arc<Carried>>,
    /// Transfer completion & live progress observers.
    _transfer_subs: Vec<Subscription>,
}

impl FilesPanel {
    pub fn new(
        transfers: Entity<Transfers>,
        theme: Theme,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Self {
        let finished = cx.subscribe(&transfers, |this: &mut Self, _, done: &Finished, cx| {
            this.copy_finished(done, cx)
        });
        let progress = cx.observe(&transfers, |_, _, cx| cx.notify());
        Self {
            model: FilesPanelModel::default(),
            panes: BTreeMap::new(),
            sources: BTreeMap::new(),
            opening: None,
            loads: BTreeMap::new(),
            theme,
            width,
            transfers,
            rt: crate::platform::SshRuntime::handle(cx),
            focus: cx.focus_handle(),
            rename_input: None,
            send_menu: None,
            clip: None,
            _transfer_subs: vec![finished, progress],
        }
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    pub fn set_width(&mut self, width: f32, cx: &mut Context<Self>) {
        if (self.width - width).abs() > f32::EPSILON {
            self.width = width;
            cx.notify();
        }
    }

    /// Updates the tracked panes and focused pane in response to shell tab/pane events (never
    /// called from render). Subscribes once per live session to follow status & OSC 7 changes.
    pub fn set_panes(
        &mut self,
        panes: Vec<PaneInfo>,
        focused: Option<PaneId>,
        cx: &mut Context<Self>,
    ) {
        let live: Vec<PaneId> = panes.iter().map(|p| p.id).collect();
        self.model.keep_only(&live);
        self.sources.retain(|id, _| live.contains(id));
        self.loads.retain(|id, _| live.contains(id));

        let mut next = BTreeMap::new();
        for p in panes {
            let id = p.id;
            let prev_epoch = self.model.epoch(id);
            let s = p.session.read(cx);
            self.model
                .pane(id, s.host(), Link::of(&s.status()), s.shell_folder());
            if self.model.epoch(id) != prev_epoch {
                self.sources.remove(&id);
                self.loads.remove(&id);
            }
            let entry = if let Some(mut existing) = self.panes.remove(&id) {
                existing.name = p.name;
                existing
            } else {
                let sub = cx.observe(&p.session, move |this, session, cx| {
                    this.on_session_changed(id, &session, cx);
                });
                Pane {
                    session: p.session.downgrade(),
                    name: p.name,
                    _sub: sub,
                }
            };
            next.insert(id, entry);
        }
        self.panes = next;
        self.keep_clip();
        if self.model.focused() != focused {
            self.send_menu = None;
        }
        self.model.focus(focused);
        self.update_listing(cx);
        cx.notify();
    }

    fn on_session_changed(
        &mut self,
        id: PaneId,
        session: &Entity<Session>,
        cx: &mut Context<Self>,
    ) {
        let prev_epoch = self.model.epoch(id);
        let s = session.read(cx);
        self.model
            .pane(id, s.host(), Link::of(&s.status()), s.shell_folder());
        if self.model.epoch(id) != prev_epoch {
            self.sources.remove(&id);
            self.loads.remove(&id);
        }
        self.keep_clip();
        if self.model.focused() == Some(id) {
            self.update_listing(cx);
            cx.notify();
        } else if self.send_menu.is_some() {
            cx.notify();
        }
    }

    /// The host name the header shows.
    pub(crate) fn name(&self) -> String {
        self.model
            .focused()
            .and_then(|id| self.panes.get(&id))
            .map(|p| p.name.clone())
            .unwrap_or_default()
    }

    /// How far the listing of the pane in view has got.
    pub(crate) fn load(&self) -> Load {
        self.model
            .focused()
            .and_then(|id| self.loads.get(&id))
            .map_or(Load::Loading, |l| l.load.clone())
    }

    /// Lists what the model says is shown, unless that is already what was asked.
    fn update_listing(&mut self, cx: &mut Context<Self>) {
        let Some(pane) = self.model.focused() else {
            return;
        };
        let Some(Shown::Folder { place, .. }) = self.model.shown_for(pane) else {
            return;
        };
        let epoch = self.model.epoch(pane);
        if self
            .loads
            .get(&pane)
            .is_some_and(|l| l.asked.as_ref() == Some(&(epoch, place.clone())))
        {
            return;
        }
        match self.sources.get(&pane) {
            Some((e, source)) if *e == epoch => {
                let source = source.clone();
                self.list(pane, epoch, place, source, cx);
            }
            _ => self.open_source(pane, epoch, place, cx),
        }
    }

    /// Opens SFTP on the pane's own connection. The connection rides along with its source, so
    /// a download in progress keeps it open even if the pane is closed.
    fn open_source(&mut self, pane: PaneId, epoch: u64, place: Place, cx: &mut Context<Self>) {
        if self.opening == Some((pane, epoch)) {
            return;
        }
        let session = self.panes.get(&pane).and_then(|p| p.session.upgrade());
        let Some((handle, label)) = session.and_then(|s| {
            let s = s.read(cx);
            Some((s.ssh_handle()?, s.label()))
        }) else {
            return self.fail(pane, epoch, place, "The host stopped answering.".into(), cx);
        };
        self.opening = Some((pane, epoch));
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let opened = rt.spawn(SftpFiles::open(label, handle)).await;
            let _ = this.update(cx, |this, cx| {
                if this.opening == Some((pane, epoch)) {
                    this.opening = None;
                }
                if this.model.epoch(pane) != epoch {
                    return this.update_listing(cx);
                }
                match opened {
                    Ok(Ok(files)) => {
                        this.sources.insert(pane, (epoch, Arc::new(files)));
                        this.update_listing(cx);
                    }
                    Ok(Err(e)) => {
                        tracing::warn!(error = %e, "files_panel_sftp_open_failed");
                        this.fail(pane, epoch, place, e.to_string(), cx);
                    }
                    Err(_) => {
                        this.fail(pane, epoch, place, "The host stopped answering.".into(), cx)
                    }
                }
            });
        })
        .detach();
    }

    /// Lists `place` and shows it once the source answers; the old rows stay until then, so a
    /// slow host does not flash an empty list.
    fn list(
        &mut self,
        pane: PaneId,
        epoch: u64,
        place: Place,
        source: Arc<dyn FileSource>,
        cx: &mut Context<Self>,
    ) {
        let Some(ask) = self.model.ask(pane, place.clone()) else {
            return;
        };
        let has_entries = self
            .model
            .dir_for(pane)
            .is_some_and(DirectoryPane::has_entries);
        let entry = self.loads.entry(pane).or_default();
        entry.asked = Some((epoch, place));
        if !has_entries {
            entry.load = Load::Loading;
        }
        cx.notify();
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let answer = ask.run(&rt, source).await;
            let _ = this.update(cx, |this, cx| this.listed(pane, answer, cx));
        })
        .detach();
    }

    fn listed(&mut self, pane: PaneId, answer: Answer, cx: &mut Context<Self>) {
        let Some(outcome) = self.model.accept(pane, answer) else {
            return;
        };
        match outcome {
            Outcome::Stale => return,
            Outcome::Listed { .. } => {
                self.loads.entry(pane).or_default().load = Load::Ready;
            }
            Outcome::Failed(e) => {
                self.loads.entry(pane).or_default().load = Load::Failed(match e {
                    FileError::Closed => "The host stopped answering.".to_owned(),
                    other => other.to_string(),
                });
            }
        }
        if self.model.focused() == Some(pane) {
            cx.notify();
        }
    }

    /// The pane could not be listed: say why, and do not ask again until the person retries.
    fn fail(
        &mut self,
        pane: PaneId,
        epoch: u64,
        place: Place,
        why: String,
        cx: &mut Context<Self>,
    ) {
        if self.model.dir_for(pane).is_some() {
            let entry = self.loads.entry(pane).or_default();
            entry.asked = Some((epoch, place));
            entry.load = Load::Failed(why);
        }
        if self.model.focused() == Some(pane) {
            cx.notify();
        }
    }

    /// Opens a folder by hand: the panel stops following the shell.
    pub fn open_path(&mut self, path: &str, cx: &mut Context<Self>) {
        self.model.open_folder(path);
        self.update_listing(cx);
        cx.notify();
    }

    /// The folder above the one shown.
    pub fn up(&mut self, cx: &mut Context<Self>) {
        let Some(cwd) = self.model.dir().map(|d| d.cwd.clone()) else {
            return;
        };
        if !cwd.is_empty() {
            self.open_path(&tern_ssh::parent(&cwd), cx);
        }
    }

    pub fn back_to_shell(&mut self, cx: &mut Context<Self>) {
        self.model.back_to_shell();
        self.update_listing(cx);
        cx.notify();
    }

    pub fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        self.model.toggle_hidden();
        cx.notify();
    }

    pub fn sort_by(&mut self, key: SortKey, cx: &mut Context<Self>) {
        self.model.sort_by(key);
        cx.notify();
    }

    /// Lists the folder again, over a fresh channel when the last attempt failed to open one.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Some(pane) = self.model.focused() {
            if matches!(
                self.loads.get(&pane).map(|l| &l.load),
                Some(Load::Failed(_))
            ) {
                self.sources.remove(&pane);
            }
            if let Some(l) = self.loads.get_mut(&pane) {
                l.asked = None;
            }
        }
        self.update_listing(cx);
        cx.notify();
    }

    pub fn click_row(&mut self, ix: usize, command: bool, shift: bool, cx: &mut Context<Self>) {
        self.model.click_row(ix, command, shift);
        cx.notify();
    }

    /// Double click: a folder opens; a file is left alone (Download it).
    pub fn open_row(&mut self, ix: usize, cx: &mut Context<Self>) {
        let dir = self
            .model
            .dir()
            .and_then(|d| d.row(ix))
            .filter(|e| e.is_dir)
            .map(|e| e.path.clone());
        if let Some(path) = dir {
            self.open_path(&path, cx);
        }
    }

    /// Reconnect on the pane's own session; the panel waits while it logs in again.
    pub fn reconnect(&mut self, cx: &mut Context<Self>) {
        let session = self
            .model
            .focused()
            .and_then(|id| self.panes.get(&id))
            .and_then(|p| p.session.upgrade());
        if let Some(session) = session {
            session.update(cx, |s, cx| s.reconnect(cx));
        }
    }

    pub fn copy_snippet(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(SNIPPET.to_owned()));
        self.activity("Copied the line for your shell's rc file".into(), cx);
    }

    /// What is picked, as entries.
    pub(crate) fn picked_entries(&self) -> Vec<FileEntry> {
        self.model
            .dir()
            .map(DirectoryPane::picked)
            .unwrap_or_default()
    }

    /// Download: the picked items go to `~/Downloads` through the shell's transfer queue, which
    /// shows the progress as Activity and asks about a name that is taken.
    pub fn download(&mut self, cx: &mut Context<Self>) {
        self.send(SendTo::Mac, false, cx);
    }

    /// The pane in view's file source, when it has one open.
    pub(crate) fn source(&self) -> Option<Arc<dyn FileSource>> {
        self.model
            .focused()
            .and_then(|id| self.sources.get(&id))
            .map(|(_, s)| s.clone())
    }

    /// A quiet message (ADR 0002), raised through the app-owned Activity log.
    pub(crate) fn activity(&self, text: String, cx: &mut Context<Self>) {
        ActivityLog::global(cx).update(cx, |log, cx| log.activity(text, cx));
    }

    pub(crate) fn alert(&self, text: &str, cx: &mut Context<Self>) {
        ActivityLog::global(cx).update(cx, |log, cx| log.alert_failed(text, cx));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::disallowed_methods)]
mod tests {
    use std::time::{Duration, Instant};

    use gpui::AppContext as _;
    use tern_ssh::LocalFs;
    use tern_term::ShellFolder;

    use super::*;

    fn settle(
        app: &mut gpui::TestApp,
        panel: &Entity<FilesPanel>,
        ready: impl Fn(&FilesPanel) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            app.run_until_parked();
            if app.read(|cx| ready(panel.read(cx))) {
                return;
            }
            assert!(Instant::now() < deadline, "files panel test timed out");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn focus_change_follows_other_pane_shell_folder_and_refresh_keeps_selection() {
        let dir_a = tempfile::tempdir().unwrap();
        let dir_b = tempfile::tempdir().unwrap();
        std::fs::write(dir_a.path().join("keep.txt"), b"hello world").unwrap();
        std::fs::write(dir_a.path().join("gone.txt"), b"bye").unwrap();
        std::fs::write(dir_b.path().join("small.txt"), b"1").unwrap();
        std::fs::write(dir_b.path().join("large.txt"), b"1234567890").unwrap();
        let path_a = dir_a.path().to_string_lossy().into_owned();
        let path_b = dir_b.path().to_string_lossy().into_owned();

        let mut app = gpui::TestApp::new();
        let panel = app.update(|cx| {
            crate::platform::SshRuntime::install(cx).unwrap();
            let rt = crate::platform::SshRuntime::handle(cx);
            let transfers = cx.new(|cx| Transfers::new(rt, cx));
            cx.new(|cx| FilesPanel::new(transfers, Theme::zeron_dark(), 300.0, cx))
        });

        let folder_a = ShellFolder {
            host: "web".into(),
            path: path_a.clone(),
        };
        let folder_b = ShellFolder {
            host: "db".into(),
            path: path_b.clone(),
        };
        app.update(|cx| {
            panel.update(cx, |p, cx| {
                p.model.pane(1, "web", Link::Connected, Some(&folder_a));
                p.model.pane(2, "db", Link::Connected, Some(&folder_b));
                let e1 = p.model.epoch(1);
                let e2 = p.model.epoch(2);
                p.sources.insert(1, (e1, Arc::new(LocalFs::new())));
                p.sources.insert(2, (e2, Arc::new(LocalFs::new())));
                p.model.focus(Some(1));
                p.update_listing(cx);
            });
        });

        settle(&mut app, &panel, |p| {
            p.load() == Load::Ready && p.model.dir().is_some_and(|d| d.cwd == path_a)
        });

        // Pick both rows, remove `gone.txt`, refresh: `keep.txt` stays picked!
        app.update(|cx| {
            panel.update(cx, |p, cx| {
                p.click_row(0, false, false, cx);
                p.click_row(1, true, false, cx);
                assert_eq!(p.model.picked().len(), 2);
                std::fs::remove_file(dir_a.path().join("gone.txt")).unwrap();
                p.refresh(cx);
            });
        });
        settle(&mut app, &panel, |p| {
            p.load() == Load::Ready && p.model.dir().is_some_and(|d| d.visible_len() == 1)
        });
        let picked_names: Vec<String> = app.read(|cx| {
            panel
                .read(cx)
                .picked_entries()
                .into_iter()
                .map(|e| e.name)
                .collect()
        });
        assert_eq!(picked_names, vec!["keep.txt"]);

        // Switching focus to pane 2 follows pane 2's Shell folder and supports column sorting.
        app.update(|cx| {
            panel.update(cx, |p, cx| {
                p.model.focus(Some(2));
                p.update_listing(cx);
            });
        });
        settle(&mut app, &panel, |p| {
            p.load() == Load::Ready && p.model.dir().is_some_and(|d| d.cwd == path_b)
        });
        app.update(|cx| {
            panel.update(cx, |p, cx| p.sort_by(SortKey::Size, cx));
        });
        let sorted_names: Vec<String> = app.read(|cx| {
            let d = panel.read(cx).model.dir().unwrap();
            (0..d.visible_len())
                .map(|i| d.row(i).unwrap().name.clone())
                .collect()
        });
        assert_eq!(sorted_names, vec!["small.txt", "large.txt"]);
    }

    #[test]
    fn focus_change_keeps_folder_sort_dotfiles_and_picked_rows_without_relisting() {
        let dir_a = tempfile::tempdir().unwrap();
        let dir_b = tempfile::tempdir().unwrap();
        std::fs::write(dir_a.path().join(".env"), b"12").unwrap();
        std::fs::write(dir_a.path().join("small.txt"), b"1").unwrap();
        std::fs::write(dir_a.path().join("large.txt"), b"1234567890").unwrap();
        std::fs::write(dir_b.path().join("other.txt"), b"hello").unwrap();
        let path_a = dir_a.path().to_string_lossy().into_owned();
        let path_b = dir_b.path().to_string_lossy().into_owned();

        let mut app = gpui::TestApp::new();
        let panel = app.update(|cx| {
            crate::platform::SshRuntime::install(cx).unwrap();
            let rt = crate::platform::SshRuntime::handle(cx);
            let transfers = cx.new(|cx| Transfers::new(rt, cx));
            cx.new(|cx| FilesPanel::new(transfers, Theme::zeron_dark(), 300.0, cx))
        });

        let folder_a = ShellFolder {
            host: "web".into(),
            path: path_a.clone(),
        };
        let folder_b = ShellFolder {
            host: "db".into(),
            path: path_b.clone(),
        };
        app.update(|cx| {
            panel.update(cx, |p, cx| {
                p.model.pane(1, "web", Link::Connected, Some(&folder_a));
                p.model.pane(2, "db", Link::Connected, Some(&folder_b));
                let e1 = p.model.epoch(1);
                let e2 = p.model.epoch(2);
                p.sources.insert(1, (e1, Arc::new(LocalFs::new())));
                p.sources.insert(2, (e2, Arc::new(LocalFs::new())));
                p.model.focus(Some(1));
                p.update_listing(cx);
            });
        });

        settle(&mut app, &panel, |p| {
            p.load() == Load::Ready && p.model.dir().is_some_and(|d| d.cwd == path_a)
        });

        // Show dotfiles, sort by size, and pick two rows in pane 1.
        app.update(|cx| {
            panel.update(cx, |p, cx| {
                p.toggle_hidden(cx);
                p.sort_by(SortKey::Size, cx);
                p.click_row(0, false, false, cx);
                p.click_row(1, true, false, cx);
            });
        });

        // Switch focus to pane 2 and wait for its listing.
        app.update(|cx| {
            panel.update(cx, |p, cx| {
                p.model.focus(Some(2));
                p.update_listing(cx);
            });
        });
        settle(&mut app, &panel, |p| {
            p.load() == Load::Ready && p.model.dir().is_some_and(|d| d.cwd == path_b)
        });
        app.read(|cx| {
            let p = panel.read(cx);
            let d = p.model.dir().unwrap();
            assert_eq!(d.sort.key, SortKey::Name);
            assert!(!d.show_hidden());
            assert!(p.picked_entries().is_empty());
        });

        // Come back to pane 1: its directory pane is kept intact immediately without re-listing.
        app.update(|cx| {
            panel.update(cx, |p, cx| {
                p.model.focus(Some(1));
                p.update_listing(cx);
            });
        });
        app.read(|cx| {
            let p = panel.read(cx);
            assert_eq!(p.load(), Load::Ready);
            let d = p.model.dir().unwrap();
            assert_eq!(d.cwd, path_a);
            assert_eq!(d.sort.key, SortKey::Size);
            assert!(d.show_hidden());
            let names: Vec<&str> = (0..d.visible_len())
                .map(|i| d.row(i).unwrap().name.as_str())
                .collect();
            assert_eq!(names, vec!["small.txt", ".env", "large.txt"]);
            let picked: Vec<String> = p.picked_entries().into_iter().map(|e| e.name).collect();
            assert_eq!(picked, vec!["small.txt", ".env"]);
        });

        // Closing pane 1 drops its directory pane and load state.
        app.update(|cx| {
            panel.update(cx, |p, cx| {
                p.model.keep_only(&[2]);
                p.loads.retain(|id, _| *id == 2);
                p.model.focus(Some(2));
                p.update_listing(cx);
            });
        });
        app.read(|cx| {
            let p = panel.read(cx);
            assert!(p.model.dir_for(1).is_none());
            assert!(p.model.dir_for(2).is_some());
        });
    }
}
