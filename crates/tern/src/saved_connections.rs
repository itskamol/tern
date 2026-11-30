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
//!
//! App-owned: one entity in an app global, beside the Agent coordinator, so the catalog exists
//! with no window. The window reaches it through `Shell`'s forwarding accessors.

use std::io;
use std::path::PathBuf;

use gpui::{App, AppContext as _, Entity, Global};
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

struct GlobalSavedConnections(Entity<SavedConnections>);
impl Global for GlobalSavedConnections {}

impl SavedConnections {
    /// Installs the single app-global catalog, loaded from `dir`.
    pub fn install(dir: Option<PathBuf>, cx: &mut App) -> Entity<Self> {
        let entity = cx.new(|_| Self::load(dir));
        cx.set_global(GlobalSavedConnections(entity.clone()));
        entity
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

    fn commit(&mut self, next: Vec<Connection>, what: String) -> Change {
        let hosts_changed = self.connections != next;
        let before = std::mem::replace(&mut self.connections, next);
        self.history
            .record(before, self.connections.clone(), what.clone());
        self.hosts = derive_hosts(&self.connections);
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
        Ok(self.commit(next, what))
    }

    /// Removes `connections[ix]`. Returns `Ok(None)` when `ix` is out of bounds.
    ///
    /// # Errors
    /// Returns [`CatalogError::Unreadable`] when `store_error` is set, or [`CatalogError::Io`]
    /// if writing `hosts.json` fails.
    pub fn remove(&mut self, ix: usize) -> Result<Option<(String, Change)>, CatalogError> {
        self.guard_writable()?;
        if ix >= self.connections.len() {
            return Ok(None);
        }
        let mut next = self.connections.clone();
        let removed = next.remove(ix);
        self.write_disk(&next)?;
        let what = format!("Remove {}", removed.name);
        let change = self.commit(next, what);
        Ok(Some((removed.name, change)))
    }

    /// Moves `connections[from]` to `to`. Returns `Ok(None)` when nothing would move.
    ///
    /// # Errors
    /// Returns [`CatalogError::Unreadable`] when `store_error` is set, or [`CatalogError::Io`]
    /// if writing `hosts.json` fails.
    pub fn move_to(&mut self, from: usize, to: &Spot) -> Result<Option<Change>, CatalogError> {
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
        Ok(Some(self.commit(next, what)))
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
        Ok(Some(self.commit(next, what)))
    }

    /// Sets `clipboard_always = true` on the Saved connection named `alias`, recording Undo.
    /// Returns `Ok(None)` when `alias` is not saved or already allowed.
    ///
    /// # Errors
    /// Returns [`CatalogError::Unreadable`] when `store_error` is set, or [`CatalogError::Io`]
    /// if writing `hosts.json` fails.
    pub fn set_clipboard_always(&mut self, alias: &str) -> Result<Option<Change>, CatalogError> {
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
        Ok(Some(
            self.commit(next, format!("Allow clipboard for {alias}")),
        ))
    }

    /// Undoes the last edit. Returns `Ok(None)` when there is nothing to undo.
    ///
    /// # Errors
    /// Returns [`CatalogError::Unreadable`] or [`CatalogError::Io`] if writing `hosts.json` fails
    /// (clearing history on write failure).
    pub fn undo(&mut self) -> Result<Option<Change>, CatalogError> {
        self.guard_writable()?;
        let Some((list, what)) = self.history.undo(&self.connections) else {
            return Ok(None);
        };
        if let Err(err) = self.write_disk(&list) {
            self.history.clear();
            return Err(err);
        }
        let hosts_changed = self.connections != list;
        self.connections = list;
        self.hosts = derive_hosts(&self.connections);
        Ok(Some(Change {
            what,
            hosts_changed,
        }))
    }

    /// Redoes the last undone edit. Returns `Ok(None)` when there is nothing to redo.
    ///
    /// # Errors
    /// Returns [`CatalogError::Unreadable`] or [`CatalogError::Io`] if writing `hosts.json` fails
    /// (clearing history on write failure).
    pub fn redo(&mut self) -> Result<Option<Change>, CatalogError> {
        self.guard_writable()?;
        let Some((list, what)) = self.history.redo(&self.connections) else {
            return Ok(None);
        };
        if let Err(err) = self.write_disk(&list) {
            self.history.clear();
            return Err(err);
        }
        let hosts_changed = self.connections != list;
        self.connections = list;
        self.hosts = derive_hosts(&self.connections);
        Ok(Some(Change {
            what,
            hosts_changed,
        }))
    }

    /// Re-reads `hosts.json` from disk (after a sync pull) and clears Undo history because
    /// the history's "before" snapshots no longer match disk.
    pub fn reload(&mut self) -> Change {
        self.history.clear();
        let hosts_changed = match self.dir.as_deref().map(connections::load) {
            Some(Ok(list)) => {
                let changed = self.connections != list;
                self.connections = list;
                self.hosts = derive_hosts(&self.connections);
                self.store_error = None;
                changed
            }
            Some(Err(e)) => {
                self.store_error = Some(e.to_string());
                false
            }
            None => false,
        };
        Change {
            what: "Reload saved connections".into(),
            hosts_changed,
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

    #[test]
    fn unreadable_hosts_json_refuses_every_mutation_and_leaves_bytes_intact() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hosts.json");
        let corrupt = b"{ not valid json !!!";
        std::fs::write(&path, corrupt).unwrap();

        let mut cat = SavedConnections::load(Some(dir.path().to_path_buf()));
        assert!(cat.store_error().is_some());

        assert!(matches!(
            cat.save(None, conn("a"), Origin::Local),
            Err(CatalogError::Unreadable(_))
        ));
        assert!(matches!(cat.remove(0), Err(CatalogError::Unreadable(_))));
        assert!(matches!(
            cat.move_to(0, &Spot::At(1)),
            Err(CatalogError::Unreadable(_))
        ));
        assert!(matches!(
            cat.import(vec![conn("b")], Origin::Local),
            Err(CatalogError::Unreadable(_))
        ));
        assert!(matches!(
            cat.set_clipboard_always("a"),
            Err(CatalogError::Unreadable(_))
        ));
        assert!(matches!(cat.undo(), Err(CatalogError::Unreadable(_))));
        assert!(matches!(cat.redo(), Err(CatalogError::Unreadable(_))));
        assert_eq!(std::fs::read(&path).unwrap(), corrupt);
    }

    #[test]
    fn import_then_undo_restores_previous_list_and_redo_reapplies() {
        let dir = tempfile::tempdir().unwrap();
        let mut cat = SavedConnections::load(Some(dir.path().to_path_buf()));
        cat.save(None, conn("a"), Origin::Local).unwrap();

        let change = cat
            .import(vec![conn("b"), conn("c")], Origin::Local)
            .unwrap()
            .unwrap();
        assert_eq!(change.what, "Import 2 hosts");
        assert_eq!(cat.list().len(), 3);
        assert_eq!(cat.hosts().len(), 3);

        let undone = cat.undo().unwrap().unwrap();
        assert_eq!(undone.what, "Import 2 hosts");
        assert_eq!(cat.list().len(), 1);
        assert_eq!(cat.list()[0].name, "a");

        let redone = cat.redo().unwrap().unwrap();
        assert_eq!(redone.what, "Import 2 hosts");
        assert_eq!(cat.list().len(), 3);
    }

    #[test]
    fn set_clipboard_always_then_undo_turns_flag_off() {
        let dir = tempfile::tempdir().unwrap();
        let mut cat = SavedConnections::load(Some(dir.path().to_path_buf()));
        cat.save(None, conn("web"), Origin::Local).unwrap();
        assert!(!cat.list()[0].clipboard_always);

        let change = cat.set_clipboard_always("web").unwrap().unwrap();
        assert_eq!(change.what, "Allow clipboard for web");
        assert!(cat.list()[0].clipboard_always);
        assert!(connections::load(dir.path()).unwrap()[0].clipboard_always);

        let undone = cat.undo().unwrap().unwrap();
        assert_eq!(undone.what, "Allow clipboard for web");
        assert!(!cat.list()[0].clipboard_always);
        assert!(!connections::load(dir.path()).unwrap()[0].clipboard_always);
    }

    #[test]
    fn move_delete_and_save_record_history_steps_with_right_labels() {
        let dir = tempfile::tempdir().unwrap();
        let mut cat = SavedConnections::load(Some(dir.path().to_path_buf()));

        let c1 = cat.save(None, conn("alpha"), Origin::Local).unwrap();
        assert_eq!(c1.what, "Add alpha");
        let c2 = cat.save(None, conn("beta"), Origin::Local).unwrap();
        assert_eq!(c2.what, "Add beta");

        let mut alpha_edit = conn("alpha");
        alpha_edit.host = "10.0.0.9".into();
        let c3 = cat.save(Some(0), alpha_edit, Origin::Local).unwrap();
        assert_eq!(c3.what, "Edit alpha");

        let c4 = cat.move_to(1, &Spot::At(0)).unwrap().unwrap();
        assert_eq!(c4.what, "Move beta");
        assert_eq!(cat.list()[0].name, "beta");

        let (removed, c5) = cat.remove(0).unwrap().unwrap();
        assert_eq!(removed, "beta");
        assert_eq!(c5.what, "Remove beta");
        assert_eq!(cat.list().len(), 1);

        assert_eq!(cat.undo().unwrap().unwrap().what, "Remove beta");
        assert_eq!(cat.undo().unwrap().unwrap().what, "Move beta");
        assert_eq!(cat.undo().unwrap().unwrap().what, "Edit alpha");
        assert_eq!(cat.undo().unwrap().unwrap().what, "Add beta");
        assert_eq!(cat.undo().unwrap().unwrap().what, "Add alpha");
        assert!(cat.list().is_empty());
        assert!(cat.undo().unwrap().is_none());
    }

    #[test]
    fn reload_after_external_write_picks_up_change_and_clears_history() {
        let dir = tempfile::tempdir().unwrap();
        let mut cat = SavedConnections::load(Some(dir.path().to_path_buf()));
        cat.save(None, conn("local"), Origin::Local).unwrap();

        connections::save(dir.path(), &[conn("synced-host")]).unwrap();
        let change = cat.reload();
        assert!(change.hosts_changed);
        assert_eq!(cat.list().len(), 1);
        assert_eq!(cat.list()[0].name, "synced-host");
        assert_eq!(cat.hosts()[0].alias, "synced-host");
        assert!(
            cat.undo().unwrap().is_none(),
            "reload must clear undo history"
        );
    }

    #[test]
    fn password_command_approval_is_only_granted_for_local_origin() {
        let dir = tempfile::tempdir().unwrap();
        let mut cat = SavedConnections::load(Some(dir.path().to_path_buf()));

        let mut synced = conn("from-sync");
        synced.password_command = Some("pass synced".into());
        cat.save(None, synced, Origin::Synced).unwrap();
        assert!(
            !Approved::load(dir.path()).contains("pass synced"),
            "Origin::Synced must never approve commands"
        );

        let mut local = conn("from-local");
        local.password_command = Some("pass local".into());
        cat.save(None, local, Origin::Local).unwrap();
        assert!(
            Approved::load(dir.path()).contains("pass local"),
            "Origin::Local approves commands written locally"
        );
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
