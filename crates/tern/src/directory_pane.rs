//! Shared directory-browsing state machine for both the Files tab (`FilesView`) and the Files
//! panel (`FilesPanel`).
//!
//! Owns ticketed listing generation (dropping stale out-of-order responses), sorting, dotfile
//! filtering, selection retention across same-folder refreshes (`Picked::keep_only`), and inline
//! notice state. Keeps I/O out of the core state so every transition is pure and unit-testable,
//! alongside async [`list_dir`] and file-mutation helpers over [`tern_ssh::FileSource`].

use std::sync::Arc;

use tern_ssh::{FileEntry, FileError, FileSource};

use crate::files_model::{Sort, SortKey, order};
use crate::files_pick::Picked;

/// Monotonic token naming one in-flight request to a [`FileSource`].
///
/// Any response arriving with an older ticket than the pane's current one is dropped so a slow
/// listing for folder A never overwrites folder B.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket(u64);

/// Reusable directory-listing state shared by every file-browsing pane.
#[derive(Debug)]
pub struct DirectoryPane {
    /// The folder currently listed; empty until the first listing succeeds.
    pub cwd: String,
    /// All entries returned by the source for `cwd`, always ordered by `sort`.
    pub entries: Vec<FileEntry>,
    /// Indexes into `entries` that pass the `show_hidden` filter, in display order.
    visible: Vec<usize>,
    pub sort: Sort,
    show_hidden: bool,
    pub selection: Picked,
    pub notice: Option<String>,
    wanted: u64,
    busy: bool,
}

impl DirectoryPane {
    #[must_use]
    pub fn new(show_hidden: bool) -> Self {
        Self {
            cwd: String::new(),
            entries: Vec::new(),
            visible: Vec::new(),
            sort: Sort::default(),
            show_hidden,
            selection: Picked::default(),
            notice: None,
            wanted: 0,
            busy: false,
        }
    }

    /// Invalidates all in-flight tickets and clears folder, rows, selection, and notice.
    pub fn reset(&mut self) -> Ticket {
        self.wanted = self.wanted.wrapping_add(1);
        self.busy = false;
        self.cwd.clear();
        self.entries.clear();
        self.visible.clear();
        self.selection.clear();
        self.notice = None;
        Ticket(self.wanted)
    }

    /// Returns the current ticket without advancing it, marking the pane busy (e.g. while opening
    /// SFTP or asking for the home folder right after [`Self::reset`]).
    pub fn mark_busy(&mut self) -> Ticket {
        self.busy = true;
        Ticket(self.wanted)
    }

    /// Advances the ticket, marks the pane busy, and clears any stale notice before a new ask.
    pub fn begin_request(&mut self) -> Ticket {
        self.wanted = self.wanted.wrapping_add(1);
        self.busy = true;
        self.notice = None;
        Ticket(self.wanted)
    }

    /// Advances the ticket and clears `busy` (for example when a connection drops).
    pub fn cancel_pending(&mut self) {
        self.wanted = self.wanted.wrapping_add(1);
        self.busy = false;
    }

    /// Clears `busy` when `ticket` is still current. Returns whether `ticket` matched.
    pub fn finish_pending(&mut self, ticket: Ticket) -> bool {
        if !self.is_wanted(ticket) {
            return false;
        }
        self.busy = false;
        true
    }

    #[must_use]
    pub fn is_wanted(&self, ticket: Ticket) -> bool {
        ticket.0 == self.wanted
    }

    #[cfg(test)]
    #[must_use]
    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Applies a successful listing for `path` if `ticket` is still current.
    ///
    /// Sorts entries by `self.sort`, rebuilds visible rows according to `show_hidden`, and retains
    /// surviving selected paths when refreshing the same folder (`Picked::keep_only`).
    pub fn accept_list(&mut self, ticket: Ticket, path: &str, mut entries: Vec<FileEntry>) -> bool {
        if !self.is_wanted(ticket) {
            return false;
        }
        self.busy = false;
        order(&mut entries, self.sort);
        let same_folder = self.cwd == path;
        path.clone_into(&mut self.cwd);
        self.entries = entries;
        self.rebuild_visible();
        if same_folder {
            let visible_paths = self.paths();
            self.selection.keep_only(&visible_paths);
        } else {
            self.selection.clear();
        }
        true
    }

    /// Records a notice message until the next request starts.
    pub fn set_notice(&mut self, text: String) {
        self.notice = Some(text);
    }

    /// Re-orders entries by `key` (toggling direction if `key` is already active) and updates
    /// visible row indexes while preserving selection.
    pub fn sort_by(&mut self, key: SortKey) {
        self.sort = self.sort.click(key);
        order(&mut self.entries, self.sort);
        self.rebuild_visible();
    }

    /// Shows or hides dotfiles and trims any newly hidden rows out of the current selection.
    pub fn set_show_hidden(&mut self, on: bool) {
        if self.show_hidden == on {
            return;
        }
        self.show_hidden = on;
        self.rebuild_visible();
        let visible_paths = self.paths();
        self.selection.keep_only(&visible_paths);
    }

    #[must_use]
    pub fn visible_len(&self) -> usize {
        self.visible.len()
    }

    #[must_use]
    pub fn row(&self, ix: usize) -> Option<&FileEntry> {
        self.entries.get(*self.visible.get(ix)?)
    }

    /// Paths of the currently visible rows, top to bottom.
    #[must_use]
    pub fn paths(&self) -> Vec<String> {
        self.visible
            .iter()
            .filter_map(|&ix| self.entries.get(ix))
            .map(|e| e.path.clone())
            .collect()
    }

    /// The visible row index last plainly clicked, if it is still visible.
    #[must_use]
    pub fn anchor_row(&self) -> Option<usize> {
        let anchor = self.selection.anchor()?;
        self.visible
            .iter()
            .position(|&ix| self.entries.get(ix).is_some_and(|e| e.path == anchor))
    }

    pub fn click_row(&mut self, ix: usize, command: bool, shift: bool) {
        self.selection.click(&self.paths(), ix, command, shift);
    }

    /// Up and down keys: move selection by `delta` visible rows from the anchor.
    pub fn step(&mut self, delta: isize) {
        if let Some(next) = crate::files_text::step(self.anchor_row(), delta, self.visible.len()) {
            self.selection.only(&self.paths(), next);
        }
    }

    pub fn unpick(&mut self) {
        self.selection.clear();
    }

    /// Currently picked visible entries in display order.
    #[must_use]
    pub fn picked(&self) -> Vec<FileEntry> {
        self.visible
            .iter()
            .filter_map(|&ix| self.entries.get(ix))
            .filter(|e| self.selection.contains(&e.path))
            .cloned()
            .collect()
    }

    fn rebuild_visible(&mut self) {
        let show = self.show_hidden;
        self.visible = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| show || !e.name.starts_with('.'))
            .map(|(ix, _)| ix)
            .collect();
    }
}

/// Resolves `path` (or the source's home folder when `None`) and lists its entries.
///
/// # Errors
/// Propagates any [`FileError`] from `home()` or `list()`.
pub async fn list_dir(
    source: Arc<dyn FileSource>,
    path: Option<String>,
) -> Result<(String, Vec<FileEntry>), FileError> {
    let resolved = match path {
        Some(p) => p,
        None => source.home().await?,
    };
    let entries = source.list(&resolved).await?;
    Ok((resolved, entries))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Mutex;
    use std::time::{Duration, SystemTime};

    use tern_ssh::{Call, LocalFs, Reader, Writer};

    use super::*;

    fn file(name: &str, size: u64, secs: u64) -> FileEntry {
        FileEntry {
            name: name.into(),
            path: format!("/dir/{name}"),
            is_dir: false,
            is_symlink: false,
            size,
            modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs)),
        }
    }

    #[derive(Debug)]
    struct SlowFakeSource {
        id: &'static str,
        delay_for_a: Duration,
        entries_a: Mutex<Vec<FileEntry>>,
        entries_b: Mutex<Vec<FileEntry>>,
    }

    impl FileSource for SlowFakeSource {
        fn id(&self) -> &str {
            self.id
        }

        fn home(&self) -> Call<'_, String> {
            Box::pin(async { Ok("/a".to_owned()) })
        }

        fn list<'a>(&'a self, path: &'a str) -> Call<'a, Vec<FileEntry>> {
            Box::pin(async move {
                if path == "/a" {
                    tokio::time::sleep(self.delay_for_a).await;
                    Ok(self.entries_a.lock().unwrap().clone())
                } else {
                    Ok(self.entries_b.lock().unwrap().clone())
                }
            })
        }

        fn read<'a>(&'a self, _: &'a str) -> Call<'a, Reader> {
            Box::pin(async { Err(FileError::Other("unused".into())) })
        }

        fn write<'a>(&'a self, _: &'a str) -> Call<'a, Writer> {
            Box::pin(async { Err(FileError::Other("unused".into())) })
        }

        fn rename<'a>(&'a self, _: &'a str, _: &'a str) -> Call<'a, ()> {
            Box::pin(async { Err(FileError::PermissionDenied("rename".into())) })
        }

        fn mkdir<'a>(&'a self, _: &'a str) -> Call<'a, ()> {
            Box::pin(async { Ok(()) })
        }

        fn delete<'a>(&'a self, _: &'a str) -> Call<'a, ()> {
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn slow_listing_for_folder_a_is_dropped_after_cd_to_b() {
        let src: Arc<dyn FileSource> = Arc::new(SlowFakeSource {
            id: "fake",
            delay_for_a: Duration::from_millis(60),
            entries_a: Mutex::new(vec![file("from_a.txt", 10, 10)]),
            entries_b: Mutex::new(vec![file("from_b.txt", 20, 20)]),
        });

        let mut pane = DirectoryPane::new(false);
        let t_a = pane.begin_request();
        let fut_a = tokio::spawn(list_dir(Arc::clone(&src), Some("/a".into())));

        let t_b = pane.begin_request();
        let (path_b, entries_b) = list_dir(Arc::clone(&src), Some("/b".into())).await.unwrap();
        assert!(pane.accept_list(t_b, &path_b, entries_b));
        assert_eq!(pane.cwd, "/b");
        assert_eq!(pane.row(0).unwrap().name, "from_b.txt");

        let (path_a, entries_a) = fut_a.await.unwrap().unwrap();
        assert!(!pane.accept_list(t_a, &path_a, entries_a));
        assert_eq!(pane.cwd, "/b");
        assert_eq!(pane.row(0).unwrap().name, "from_b.txt");
    }

    #[tokio::test]
    async fn refresh_keeps_surviving_picked_rows_and_filters_dotfiles_and_sorts() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".env"), b"secret").unwrap();
        std::fs::write(dir.path().join("alpha.txt"), b"123456").unwrap();
        std::fs::write(dir.path().join("beta.txt"), b"12").unwrap();
        let cwd = dir.path().to_string_lossy().into_owned();
        let src: Arc<dyn FileSource> = Arc::new(LocalFs::new());

        let mut pane = DirectoryPane::new(false);
        let t1 = pane.begin_request();
        let (path, entries) = list_dir(Arc::clone(&src), Some(cwd.clone())).await.unwrap();
        assert!(pane.accept_list(t1, &path, entries));
        assert_eq!(pane.visible_len(), 2, "hidden .env filtered out when off");

        // Pick both alpha.txt and beta.txt, then add gamma.txt and delete beta.txt.
        pane.click_row(0, false, false);
        pane.click_row(1, true, false);
        assert_eq!(pane.picked().len(), 2);

        std::fs::remove_file(dir.path().join("beta.txt")).unwrap();
        std::fs::write(dir.path().join("gamma.txt"), b"1").unwrap();
        let t2 = pane.begin_request();
        let (path, entries) = list_dir(Arc::clone(&src), Some(cwd.clone())).await.unwrap();
        assert!(pane.accept_list(t2, &path, entries));
        let picked = pane.picked();
        let picked_names: Vec<&str> = picked.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            picked_names,
            vec!["alpha.txt"],
            "refresh retains surviving selection and drops removed files"
        );

        // Toggle dotfiles on -> .env becomes visible; sort by size orders smallest first.
        pane.set_show_hidden(true);
        assert_eq!(pane.visible_len(), 3);
        pane.sort_by(SortKey::Size);
        let names: Vec<&str> = (0..pane.visible_len())
            .map(|i| pane.row(i).unwrap().name.as_str())
            .collect();
        assert_eq!(names, vec!["gamma.txt", ".env", "alpha.txt"]);

        // Hiding dotfiles trims a picked dotfile out of selection.
        let env_ix = names.iter().position(|&n| n == ".env").unwrap();
        pane.click_row(env_ix, false, false);
        assert_eq!(pane.picked().len(), 1);
        pane.set_show_hidden(false);
        assert!(pane.picked().is_empty());
    }

    #[tokio::test]
    async fn failed_rename_reports_error_and_relists_current_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("keep.txt"), b"ok").unwrap();
        let cwd = dir.path().to_string_lossy().into_owned();
        let src: Arc<dyn FileSource> = Arc::new(LocalFs::new());

        let mut pane = DirectoryPane::new(true);
        let t1 = pane.begin_request();
        let (path, entries) = list_dir(Arc::clone(&src), Some(cwd.clone())).await.unwrap();
        assert!(pane.accept_list(t1, &path, entries));

        let missing = dir.path().join("nope.txt").to_string_lossy().into_owned();
        let target = dir.path().join("moved.txt").to_string_lossy().into_owned();
        let mut reported = None;
        crate::files_change::change_then(
            &tokio::runtime::Handle::current(),
            Arc::clone(&src),
            "rename",
            move |s| Box::pin(async move { s.rename(&missing, &target).await }),
            |err| reported = err,
        )
        .await;
        assert!(
            reported
                .as_deref()
                .is_some_and(|e| e.starts_with("Could not rename: "))
        );

        let t2 = pane.begin_request();
        let (path, entries) = list_dir(src, Some(cwd)).await.unwrap();
        assert!(pane.accept_list(t2, &path, entries));
        assert_eq!(pane.visible_len(), 1);
        assert_eq!(pane.row(0).unwrap().name, "keep.txt");
    }

    #[test]
    fn sort_by_name_size_and_modified_is_stable() {
        let mut pane = DirectoryPane::new(true);
        let t = pane.begin_request();
        pane.accept_list(
            t,
            "/dir",
            vec![
                file("b.txt", 200, 100),
                file("a.txt", 100, 300),
                file("c.txt", 150, 200),
            ],
        );
        fn names(p: &DirectoryPane) -> Vec<&str> {
            (0..p.visible_len())
                .map(|i| p.row(i).unwrap().name.as_str())
                .collect()
        }
        assert_eq!(names(&pane), vec!["a.txt", "b.txt", "c.txt"]);
        pane.sort_by(SortKey::Size);
        assert_eq!(names(&pane), vec!["a.txt", "c.txt", "b.txt"]);
        pane.sort_by(SortKey::Modified);
        assert_eq!(names(&pane), vec!["b.txt", "c.txt", "a.txt"]);
    }
}
