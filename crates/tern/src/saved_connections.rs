//! The **Saved connections** catalog (`hosts.json`): owns the list of [`Connection`]s, their
//! derived [`HostEntry`] views, any unreadable-file [`store_error`](SavedConnections::store_error),
//! and the ⌘Z/⇧⌘Z Undo history.
//!
//! Every write passes through one gate:
//! 1. Refuse to overwrite an unreadable `hosts.json` (`CatalogError::Unreadable`).
//! 2. Approve `password_command` / `sudo_password_command` / `proxy_command` on this Mac only
//!    for [`Origin::Local`] writes, never for [`Origin::Synced`].
//! 3. Write `hosts.json` atomically.
//! 4. Record an Undo step with its human-readable Activity label.
//! 5. Rebuild derived [`HostEntry`]s.
//! 6. Send one [`CatalogChanged`] when the list differs from before, so no caller has a follow-up
//!    to remember: subscribers (the window, the Agent coordinator) do what each needs.
//!
//! App-owned: one entity in an app global, beside the Agent coordinator, so the catalog exists
//! with no window. The window reaches it through `Shell`'s forwarding accessors.

use std::io;
use std::path::PathBuf;

use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Global};
use tern_ssh::HostEntry;

use crate::connections::{self, Connection, Spot, StoreError};
use crate::password_command;

/// Edits kept in Undo history; a host list is small, so this is a few kilobytes at most.
const HISTORY_CAP: usize = 20;

/// Where a write originated. Only [`Origin::Local`] approves commands on this Mac.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Local,
    #[cfg_attr(not(test), allow(dead_code))]
    Synced,
}

/// Summary of a catalog mutation or reload returned to the caller for Activity / refresh hooks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub what: String,
    pub hosts_changed: bool,
}

/// Sent once for each change to the list of Saved connections: save, delete, move, import,
/// Undo, Redo, and reload after a sync. Subscribers read the new list from the catalog.
#[derive(Debug, Clone)]
pub struct CatalogChanged {
    /// The list as it was before the change.
    pub before: Vec<Connection>,
}

/// Why a catalog mutation was refused or failed.
#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    /// `hosts.json` could not be read on disk, so tern refuses to overwrite it.
    #[error("{0}")]
    Unreadable(String),
    #[error("{0}")]
    Io(#[from] io::Error),
}

impl From<StoreError> for CatalogError {
    fn from(err: StoreError) -> Self {
        match err {
            StoreError::Unreadable(msg) => Self::Unreadable(msg),
            StoreError::Io(e) => Self::Io(e),
        }
    }
}

#[derive(Debug, Clone)]
struct Edit {
    before: Vec<Connection>,
    after: Vec<Connection>,
    what: String,
}

/// Undo and redo stack for the host list (⌘Z, ⇧⌘Z).
#[derive(Debug, Default)]
struct HostHistory {
    undo: Vec<Edit>,
    redo: Vec<Edit>,
}

impl HostHistory {
    fn record(&mut self, before: Vec<Connection>, after: Vec<Connection>, what: String) {
        if before == after {
            return;
        }
        self.undo.push(Edit {
            before,
            after,
            what,
        });
        if self.undo.len() > HISTORY_CAP {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn undo(&mut self, now: &[Connection]) -> Option<(Vec<Connection>, String)> {
        let edit = self.undo.pop()?;
        if edit.after != now {
            self.clear();
            return None;
        }
        let back = (edit.before.clone(), edit.what.clone());
        self.redo.push(edit);
        Some(back)
    }

    fn redo(&mut self, now: &[Connection]) -> Option<(Vec<Connection>, String)> {
        let edit = self.redo.pop()?;
        if edit.before != now {
            self.clear();
            return None;
        }
        let back = (edit.after.clone(), edit.what.clone());
        self.undo.push(edit);
        Some(back)
    }

    fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

/// Single owner of `hosts.json` state, derived [`HostEntry`]s, `store_error`, and Undo history.
#[derive(Debug)]
pub struct SavedConnections {
    dir: Option<PathBuf>,
    connections: Vec<Connection>,
    hosts: Vec<HostEntry>,
    store_error: Option<String>,
    history: HostHistory,
}

impl EventEmitter<CatalogChanged> for SavedConnections {}

struct GlobalSavedConnections(Entity<SavedConnections>);
impl Global for GlobalSavedConnections {}

impl SavedConnections {
    /// Installs the single app-global catalog, loaded from `dir`.
    pub fn install(dir: Option<PathBuf>, cx: &mut App) -> Entity<Self> {
        let entity = cx.new(|_| Self::load(dir));
        cx.set_global(GlobalSavedConnections(entity.clone()));
        entity
    }

    /// Installs the catalog over a folder that holds exactly `seed`.
    #[cfg(test)]
    #[allow(clippy::expect_used)]
    pub(crate) fn install_seeded(
        dir: &std::path::Path,
        seed: &[Connection],
        cx: &mut App,
    ) -> Entity<Self> {
        connections::save(dir, seed).expect("seed hosts.json");
        Self::install(Some(dir.to_path_buf()), cx)
    }

    #[must_use]
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalSavedConnections>().0.clone()
    }

    /// Loads `hosts.json` from `dir`. Never fails: a parse/read error is held in `store_error`
    /// so every subsequent write refuses to overwrite the broken file.
    #[must_use]
    pub fn load(dir: Option<PathBuf>) -> Self {
        let (connections, store_error) = match dir.as_deref().map(connections::load) {
            Some(Ok(list)) => (list, None),
            Some(Err(e)) => {
                tracing::warn!(error = %e, "hosts_json_unreadable");
                (Vec::new(), Some(e.to_string()))
            }
            None => (Vec::new(), None),
        };
        let hosts = derive_hosts(&connections);
        Self {
            dir,
            connections,
            hosts,
            store_error,
            history: HostHistory::default(),
        }
    }

    #[must_use]
    pub fn list(&self) -> &[Connection] {
        &self.connections
    }

    #[must_use]
    pub fn hosts(&self) -> &[HostEntry] {
        &self.hosts
    }

    #[must_use]
    pub fn store_error(&self) -> Option<&str> {
        self.store_error.as_deref()
    }

    fn guard_writable(&self) -> Result<(), CatalogError> {
        if let Some(err) = &self.store_error {
            return Err(CatalogError::Unreadable(err.clone()));
        }
        Ok(())
    }

    fn write_disk(&self, next: &[Connection]) -> Result<(), CatalogError> {
        self.guard_writable()?;
        if let Some(dir) = &self.dir {
            connections::save(dir, next)?;
        }
        Ok(())
    }

    fn approve_if_local(&self, conn: &Connection, origin: Origin) {
        if origin == Origin::Local
            && let Some(dir) = &self.dir
        {
            password_command::approve_saved_in(dir, conn);
        }
    }

    fn commit(&mut self, next: Vec<Connection>, what: String, cx: &mut Context<Self>) -> Change {
        let before = std::mem::replace(&mut self.connections, next);
        self.history
            .record(before.clone(), self.connections.clone(), what.clone());
        self.replaced(before, what, cx)
    }

    /// Rebuilds the derived hosts after `self.connections` replaced `before`, and sends the one
    /// change notification when the list differs.
    fn replaced(
        &mut self,
        before: Vec<Connection>,
        what: String,
        cx: &mut Context<Self>,
    ) -> Change {
        let hosts_changed = self.connections != before;
        self.hosts = derive_hosts(&self.connections);
        if hosts_changed {
            cx.emit(CatalogChanged { before });
        }
        cx.notify();
        Change {
            what,
            hosts_changed,
        }
    }

    /// Adds a new connection (`ix == None`) or replaces `connections[ix]`.
    ///
    /// # Errors
    /// Returns [`CatalogError::Unreadable`] when `store_error` is set, or [`CatalogError::Io`]
    /// if writing `hosts.json` fails.
    pub fn save(
        &mut self,
        ix: Option<usize>,
        connection: Connection,
        origin: Origin,
        cx: &mut Context<Self>,
    ) -> Result<Change, CatalogError> {
        self.guard_writable()?;
        let mut next = self.connections.clone();
        let (what, target_ix) = match ix.filter(|&i| i < next.len()) {
            Some(i) => {
                let what = format!("Edit {}", connection.name);
                next[i] = connection;
                (what, i)
            }
            None => {
                let what = format!("Add {}", connection.name);
                next.push(connection);
                (what, next.len() - 1)
            }
        };
        self.write_disk(&next)?;
        self.approve_if_local(&next[target_ix], origin);
        Ok(self.commit(next, what, cx))
    }

    /// Removes `connections[ix]`. Returns `Ok(None)` when `ix` is out of bounds.
    ///
    /// # Errors
    /// Returns [`CatalogError::Unreadable`] when `store_error` is set, or [`CatalogError::Io`]
    /// if writing `hosts.json` fails.
    pub fn remove(
        &mut self,
        ix: usize,
        cx: &mut Context<Self>,
    ) -> Result<Option<(String, Change)>, CatalogError> {
        self.guard_writable()?;
        if ix >= self.connections.len() {
            return Ok(None);
        }
        let mut next = self.connections.clone();
        let removed = next.remove(ix);
        self.write_disk(&next)?;
        let what = format!("Remove {}", removed.name);
        let change = self.commit(next, what, cx);
        Ok(Some((removed.name, change)))
    }

    /// Moves `connections[from]` to `to`. Returns `Ok(None)` when nothing would move.
    ///
    /// # Errors
    /// Returns [`CatalogError::Unreadable`] when `store_error` is set, or [`CatalogError::Io`]
    /// if writing `hosts.json` fails.
    pub fn move_to(
        &mut self,
        from: usize,
        to: &Spot,
        cx: &mut Context<Self>,
    ) -> Result<Option<Change>, CatalogError> {
        self.guard_writable()?;
        let mut next = self.connections.clone();
        if !connections::move_to(&mut next, from, to) {
            return Ok(None);
        }
        self.write_disk(&next)?;
        let moved = self
            .connections
            .get(from)
            .map_or("host", |c| c.name.as_str());
        let what = format!("Move {moved}");
        Ok(Some(self.commit(next, what, cx)))
    }

    /// Appends `fresh` connections (e.g. imported from `~/.ssh/config`) as one Undo step.
    ///
    /// # Errors
    /// Returns [`CatalogError::Unreadable`] when `store_error` is set, or [`CatalogError::Io`]
    /// if writing `hosts.json` fails.
    pub fn import(
        &mut self,
        fresh: Vec<Connection>,
        origin: Origin,
        cx: &mut Context<Self>,
    ) -> Result<Option<Change>, CatalogError> {
        self.guard_writable()?;
        if fresh.is_empty() {
            return Ok(None);
        }
        let start = self.connections.len();
        let count = fresh.len();
        let mut next = self.connections.clone();
        next.extend(fresh);
        self.write_disk(&next)?;
        for conn in &next[start..] {
            self.approve_if_local(conn, origin);
        }
        let plural = if count == 1 { "" } else { "s" };
        let what = format!("Import {count} host{plural}");
        Ok(Some(self.commit(next, what, cx)))
    }

    /// Sets `clipboard_always = true` on the Saved connection named `alias`, recording Undo.
    /// Returns `Ok(None)` when `alias` is not saved or already allowed.
    ///
    /// # Errors
    /// Returns [`CatalogError::Unreadable`] when `store_error` is set, or [`CatalogError::Io`]
    /// if writing `hosts.json` fails.
    pub fn set_clipboard_always(
        &mut self,
        alias: &str,
        cx: &mut Context<Self>,
    ) -> Result<Option<Change>, CatalogError> {
        self.guard_writable()?;
        let Some(ix) = self.connections.iter().position(|c| c.name == alias) else {
            return Ok(None);
        };
        if self.connections[ix].clipboard_always {
            return Ok(None);
        }
        let mut next = self.connections.clone();
        next[ix].clipboard_always = true;
        self.write_disk(&next)?;
        Ok(Some(self.commit(
            next,
            format!("Allow clipboard for {alias}"),
            cx,
        )))
    }

    /// Undoes the last edit. Returns `Ok(None)` when there is nothing to undo.
    ///
    /// # Errors
    /// Returns [`CatalogError::Unreadable`] or [`CatalogError::Io`] if writing `hosts.json` fails
    /// (clearing history on write failure).
    pub fn undo(&mut self, cx: &mut Context<Self>) -> Result<Option<Change>, CatalogError> {
        self.guard_writable()?;
        let Some((list, what)) = self.history.undo(&self.connections) else {
            return Ok(None);
        };
        if let Err(err) = self.write_disk(&list) {
            self.history.clear();
            return Err(err);
        }
        let before = std::mem::replace(&mut self.connections, list);
        Ok(Some(self.replaced(before, what, cx)))
    }

    /// Redoes the last undone edit. Returns `Ok(None)` when there is nothing to redo.
    ///
    /// # Errors
    /// Returns [`CatalogError::Unreadable`] or [`CatalogError::Io`] if writing `hosts.json` fails
    /// (clearing history on write failure).
    pub fn redo(&mut self, cx: &mut Context<Self>) -> Result<Option<Change>, CatalogError> {
        self.guard_writable()?;
        let Some((list, what)) = self.history.redo(&self.connections) else {
            return Ok(None);
        };
        if let Err(err) = self.write_disk(&list) {
            self.history.clear();
            return Err(err);
        }
        let before = std::mem::replace(&mut self.connections, list);
        Ok(Some(self.replaced(before, what, cx)))
    }

    /// Re-reads `hosts.json` from disk (after a sync pull) and clears Undo history because
    /// the history's "before" snapshots no longer match disk.
    pub fn reload(&mut self, cx: &mut Context<Self>) -> Change {
        self.history.clear();
        let what = String::from("Reload saved connections");
        match self.dir.as_deref().map(connections::load) {
            Some(Ok(list)) => {
                self.store_error = None;
                let before = std::mem::replace(&mut self.connections, list);
                self.replaced(before, what, cx)
            }
            Some(Err(e)) => {
                self.store_error = Some(e.to_string());
                cx.notify();
                Change {
                    what,
                    hosts_changed: false,
                }
            }
            None => Change {
                what,
                hosts_changed: false,
            },
        }
    }
}

fn derive_hosts(connections: &[Connection]) -> Vec<HostEntry> {
    connections
        .iter()
        .map(|c| c.entry_in(connections))
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;
    use crate::password_command::Approved;

    fn conn(name: &str) -> Connection {
        Connection {
            name: name.into(),
            host: "10.0.0.1".into(),
            port: 22,
            user: "deploy".into(),
            ..Connection::default()
        }
    }

    /// The catalog installed in a test app with no window, and every [`CatalogChanged`] it sent.
    struct Rig {
        app: gpui::TestApp,
        catalog: Entity<SavedConnections>,
        heard: Rc<RefCell<Vec<Vec<Connection>>>>,
    }

    impl Rig {
        fn new(dir: &std::path::Path) -> Self {
            let mut app = gpui::TestApp::new();
            let heard = Rc::new(RefCell::new(Vec::new()));
            let catalog = app.update(|cx| {
                let catalog = SavedConnections::install(Some(dir.to_path_buf()), cx);
                let sink = Rc::clone(&heard);
                cx.subscribe(&catalog, move |_, changed: &CatalogChanged, _| {
                    sink.borrow_mut().push(changed.before.clone());
                })
                .detach();
                catalog
            });
            Self {
                app,
                catalog,
                heard,
            }
        }

        fn edit<R>(
            &mut self,
            f: impl FnOnce(&mut SavedConnections, &mut Context<SavedConnections>) -> R,
        ) -> R {
            let out = self.app.update(|cx| self.catalog.update(cx, f));
            self.app.run_until_parked();
            out
        }

        fn read<R>(&self, f: impl FnOnce(&SavedConnections) -> R) -> R {
            self.app.read(|cx| f(self.catalog.read(cx)))
        }

        fn names(&self) -> Vec<String> {
            self.read(|c| c.list().iter().map(|c| c.name.clone()).collect())
        }

        /// How many change notifications arrived since the last call.
        fn notifications(&self) -> usize {
            self.heard.borrow_mut().drain(..).count()
        }
    }

    #[test]
    fn unreadable_hosts_json_refuses_every_mutation_and_leaves_bytes_intact() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hosts.json");
        let corrupt = b"{ not valid json !!!";
        std::fs::write(&path, corrupt).unwrap();

        let mut rig = Rig::new(dir.path());
        assert!(rig.read(|c| c.store_error().is_some()));

        rig.edit(|cat, cx| {
            assert!(matches!(
                cat.save(None, conn("a"), Origin::Local, cx),
                Err(CatalogError::Unreadable(_))
            ));
            assert!(matches!(
                cat.remove(0, cx),
                Err(CatalogError::Unreadable(_))
            ));
            assert!(matches!(
                cat.move_to(0, &Spot::At(1), cx),
                Err(CatalogError::Unreadable(_))
            ));
            assert!(matches!(
                cat.import(vec![conn("b")], Origin::Local, cx),
                Err(CatalogError::Unreadable(_))
            ));
            assert!(matches!(
                cat.set_clipboard_always("a", cx),
                Err(CatalogError::Unreadable(_))
            ));
            assert!(matches!(cat.undo(cx), Err(CatalogError::Unreadable(_))));
            assert!(matches!(cat.redo(cx), Err(CatalogError::Unreadable(_))));
        });
        assert_eq!(std::fs::read(&path).unwrap(), corrupt);
        assert_eq!(rig.notifications(), 0);
    }

    #[test]
    fn import_then_undo_restores_previous_list_and_redo_reapplies() {
        let dir = tempfile::tempdir().unwrap();
        let mut rig = Rig::new(dir.path());
        rig.edit(|cat, cx| cat.save(None, conn("a"), Origin::Local, cx).unwrap());

        let change = rig.edit(|cat, cx| {
            cat.import(vec![conn("b"), conn("c")], Origin::Local, cx)
                .unwrap()
                .unwrap()
        });
        assert_eq!(change.what, "Import 2 hosts");
        assert_eq!(rig.names(), ["a", "b", "c"]);
        assert_eq!(rig.read(|c| c.hosts().len()), 3);

        let undone = rig.edit(|cat, cx| cat.undo(cx).unwrap().unwrap());
        assert_eq!(undone.what, "Import 2 hosts");
        assert_eq!(rig.names(), ["a"]);

        let redone = rig.edit(|cat, cx| cat.redo(cx).unwrap().unwrap());
        assert_eq!(redone.what, "Import 2 hosts");
        assert_eq!(rig.names(), ["a", "b", "c"]);
    }

    #[test]
    fn set_clipboard_always_then_undo_turns_flag_off() {
        let dir = tempfile::tempdir().unwrap();
        let mut rig = Rig::new(dir.path());
        rig.edit(|cat, cx| cat.save(None, conn("web"), Origin::Local, cx).unwrap());
        assert!(!rig.read(|c| c.list()[0].clipboard_always));

        let change = rig.edit(|cat, cx| cat.set_clipboard_always("web", cx).unwrap().unwrap());
        assert_eq!(change.what, "Allow clipboard for web");
        assert!(rig.read(|c| c.list()[0].clipboard_always));
        assert!(connections::load(dir.path()).unwrap()[0].clipboard_always);

        let undone = rig.edit(|cat, cx| cat.undo(cx).unwrap().unwrap());
        assert_eq!(undone.what, "Allow clipboard for web");
        assert!(!rig.read(|c| c.list()[0].clipboard_always));
        assert!(!connections::load(dir.path()).unwrap()[0].clipboard_always);
    }

    #[test]
    fn move_delete_and_save_record_history_steps_with_right_labels() {
        let dir = tempfile::tempdir().unwrap();
        let mut rig = Rig::new(dir.path());

        let c1 = rig.edit(|cat, cx| cat.save(None, conn("alpha"), Origin::Local, cx).unwrap());
        assert_eq!(c1.what, "Add alpha");
        let c2 = rig.edit(|cat, cx| cat.save(None, conn("beta"), Origin::Local, cx).unwrap());
        assert_eq!(c2.what, "Add beta");

        let mut alpha_edit = conn("alpha");
        alpha_edit.host = "10.0.0.9".into();
        let c3 = rig.edit(|cat, cx| cat.save(Some(0), alpha_edit, Origin::Local, cx).unwrap());
        assert_eq!(c3.what, "Edit alpha");

        let c4 = rig.edit(|cat, cx| cat.move_to(1, &Spot::At(0), cx).unwrap().unwrap());
        assert_eq!(c4.what, "Move beta");
        assert_eq!(rig.names()[0], "beta");

        let (removed, c5) = rig.edit(|cat, cx| cat.remove(0, cx).unwrap().unwrap());
        assert_eq!(removed, "beta");
        assert_eq!(c5.what, "Remove beta");
        assert_eq!(rig.names().len(), 1);

        let mut undo = || rig.edit(|cat, cx| cat.undo(cx).unwrap().unwrap().what);
        assert_eq!(undo(), "Remove beta");
        assert_eq!(undo(), "Move beta");
        assert_eq!(undo(), "Edit alpha");
        assert_eq!(undo(), "Add beta");
        assert_eq!(undo(), "Add alpha");
        assert!(rig.names().is_empty());
        assert!(rig.edit(|cat, cx| cat.undo(cx).unwrap().is_none()));
    }

    #[test]
    fn reload_after_external_write_picks_up_change_and_clears_history() {
        let dir = tempfile::tempdir().unwrap();
        let mut rig = Rig::new(dir.path());
        rig.edit(|cat, cx| cat.save(None, conn("local"), Origin::Local, cx).unwrap());

        connections::save(dir.path(), &[conn("synced-host")]).unwrap();
        let change = rig.edit(|cat, cx| cat.reload(cx));
        assert!(change.hosts_changed);
        assert_eq!(rig.names(), ["synced-host"]);
        assert_eq!(rig.read(|c| c.hosts()[0].alias.clone()), "synced-host");
        assert!(
            rig.edit(|cat, cx| cat.undo(cx).unwrap().is_none()),
            "reload must clear undo history"
        );
    }

    #[test]
    fn password_command_approval_is_only_granted_for_local_origin() {
        let dir = tempfile::tempdir().unwrap();
        let mut rig = Rig::new(dir.path());

        let mut synced = conn("from-sync");
        synced.password_command = Some("pass synced".into());
        rig.edit(|cat, cx| cat.save(None, synced, Origin::Synced, cx).unwrap());
        assert!(
            !Approved::load(dir.path()).contains("pass synced"),
            "Origin::Synced must never approve commands"
        );

        let mut local = conn("from-local");
        local.password_command = Some("pass local".into());
        rig.edit(|cat, cx| cat.save(None, local, Origin::Local, cx).unwrap());
        assert!(
            Approved::load(dir.path()).contains("pass local"),
            "Origin::Local approves commands written locally"
        );
    }

    #[test]
    fn each_change_sends_one_notification_and_a_no_op_sends_none() {
        let dir = tempfile::tempdir().unwrap();
        let mut rig = Rig::new(dir.path());

        rig.edit(|cat, cx| cat.save(None, conn("a"), Origin::Local, cx).unwrap());
        assert_eq!(rig.notifications(), 1, "save");
        rig.edit(|cat, cx| cat.save(None, conn("b"), Origin::Local, cx).unwrap());
        assert_eq!(rig.notifications(), 1, "second save");
        let before_edit = rig.read(|c| c.list().to_vec());
        let mut edited = conn("a");
        edited.host = "10.9.9.9".into();
        rig.edit(|cat, cx| cat.save(Some(0), edited, Origin::Local, cx).unwrap());
        assert_eq!(
            rig.heard.borrow().as_slice(),
            [before_edit],
            "carries the list before"
        );
        assert_eq!(rig.notifications(), 1, "edit");

        rig.edit(|cat, cx| cat.move_to(1, &Spot::At(0), cx).unwrap().unwrap());
        assert_eq!(rig.notifications(), 1, "move");
        rig.edit(|cat, cx| cat.move_to(0, &Spot::At(0), cx).unwrap());
        assert_eq!(rig.notifications(), 0, "a move to the same place");
        rig.edit(|cat, cx| cat.import(vec![conn("c")], Origin::Local, cx).unwrap());
        assert_eq!(rig.notifications(), 1, "import");
        rig.edit(|cat, cx| cat.import(Vec::new(), Origin::Local, cx).unwrap());
        assert_eq!(rig.notifications(), 0, "an import of nothing");
        rig.edit(|cat, cx| cat.set_clipboard_always("c", cx).unwrap());
        assert_eq!(rig.notifications(), 1, "clipboard flag");
        rig.edit(|cat, cx| cat.set_clipboard_always("c", cx).unwrap());
        assert_eq!(rig.notifications(), 0, "flag already set");
        rig.edit(|cat, cx| cat.remove(2, cx).unwrap().unwrap());
        assert_eq!(rig.notifications(), 1, "remove");
        rig.edit(|cat, cx| cat.remove(9, cx).unwrap());
        assert_eq!(rig.notifications(), 0, "remove out of range");

        rig.edit(|cat, cx| cat.undo(cx).unwrap().unwrap());
        assert_eq!(rig.notifications(), 1, "undo");
        rig.edit(|cat, cx| cat.redo(cx).unwrap().unwrap());
        assert_eq!(rig.notifications(), 1, "redo");
        rig.edit(|cat, cx| cat.redo(cx).unwrap());
        assert_eq!(rig.notifications(), 0, "nothing to redo");

        rig.edit(|cat, cx| cat.reload(cx));
        assert_eq!(rig.notifications(), 0, "reload of an unchanged file");
        connections::save(dir.path(), &[conn("synced")]).unwrap();
        rig.edit(|cat, cx| cat.reload(cx));
        assert_eq!(rig.notifications(), 1, "reload after a sync");
    }

    #[test]
    fn catalog_installed_with_no_window_lists_the_seeded_folder() {
        let dir = tempfile::tempdir().unwrap();
        connections::save(dir.path(), &[conn("alpha"), conn("beta")]).unwrap();

        let mut app = gpui::TestApp::new();
        app.update(|cx| {
            SavedConnections::install(Some(dir.path().to_path_buf()), cx);
        });

        let (names, aliases) = app.read(|cx| {
            let catalog = SavedConnections::global(cx).read(cx);
            let names: Vec<_> = catalog.list().iter().map(|c| c.name.clone()).collect();
            let aliases: Vec<_> = catalog.hosts().iter().map(|h| h.alias.clone()).collect();
            (names, aliases)
        });
        assert_eq!(names, ["alpha", "beta"]);
        assert_eq!(aliases, ["alpha", "beta"]);
    }

    #[test]
    fn history_keeps_only_newest_edits_and_drops_on_external_divergence() {
        let mut h = HostHistory::default();
        let list = |names: &[&str]| -> Vec<Connection> { names.iter().map(|n| conn(n)).collect() };
        h.record(list(&["a"]), list(&["a", "b"]), "Add b".into());
        assert_eq!(h.undo(&list(&["b", "synced"])), None);

        let names: Vec<String> = (0..=HISTORY_CAP + 1).map(|i| i.to_string()).collect();
        for pair in names.windows(2) {
            h.record(list(&[&pair[0]]), list(&[&pair[1]]), pair[1].clone());
        }
        let mut undone = 0;
        let mut now = list(&[&names[HISTORY_CAP + 1]]);
        while let Some((back, _)) = h.undo(&now) {
            now = back;
            undone += 1;
        }
        assert_eq!(undone, HISTORY_CAP);
    }
}
