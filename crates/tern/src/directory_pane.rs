//! Shared directory-browsing state machine for both the Files tab (`FilesView`) and the Files
//! panel (`FilesPanel`).
//!
//! Owns driving a listing: [`DirectoryPane::ask`] names what to ask a file source, [`Ask::run`]
//! asks it, and [`DirectoryPane::accept`] takes the answer or drops it when the person has moved
//! on. Owns the changes too (New folder, rename, delete: `directory_pane_change.rs`): the name
//! rules, the run on the source, the failure wording, and listing the folder again after a change
//! that worked and after one that failed. Also owns sorting, dotfile filtering, selection
//! retention across same-folder listings (`Picked::keep_only`) and the notice line. A row number
//! at its interface counts the rows shown, never the dotfiles hidden above them. Where the asking
//! is spawned and where a failure is shown stay with each view.

use std::sync::Arc;

use tern_ssh::{FileEntry, FileError, FileSource};

use crate::files_model::{Sort, SortKey, order};
use crate::files_pick::Picked;

#[path = "directory_pane_change.rs"]
mod change;
pub use change::{Change, Done};

/// Monotonic token naming one in-flight request to a [`FileSource`].
///
/// Any response arriving with an older ticket than the pane's current one is dropped so a slow
/// listing for folder A never overwrites folder B.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket(u64);

/// A folder to list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Path(String),
    /// Wherever the host says home is; only the connection knows.
    Home,
}

/// One request to a file source: what to list, and the ticket its answer must still carry to
/// be wanted. Made by [`DirectoryPane::ask`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    ticket: Ticket,
    place: Place,
}

impl Ask {
    #[cfg(test)]
    #[must_use]
    pub fn ticket(&self) -> Ticket {
        self.ticket
    }

    #[cfg(test)]
    #[must_use]
    pub fn place(&self) -> &Place {
        &self.place
    }

    /// Lists the folder on `source` on the runtime `rt`. A listing that never comes back reads
    /// as the host having stopped answering.
    pub async fn run(self, rt: &tokio::runtime::Handle, source: Arc<dyn FileSource>) -> Answer {
        let Self { ticket, place } = self;
        let found = rt
            .spawn(async move {
                let path = match place {
                    Place::Path(path) => path,
                    Place::Home => source.home().await?,
                };
                let entries = source.list(&path).await?;
                Ok((path, entries))
            })
            .await
            .unwrap_or(Err(FileError::Closed));
        Answer { ticket, found }
    }
}

/// What a file source said to an [`Ask`], for [`DirectoryPane::accept`].
#[derive(Debug)]
pub struct Answer {
    ticket: Ticket,
    found: Result<(String, Vec<FileEntry>), FileError>,
}

#[cfg(test)]
impl Answer {
    /// What a source says to the ask `ticket` names when it lists `path`.
    pub fn listed(ticket: Ticket, path: &str, entries: Vec<FileEntry>) -> Self {
        Self {
            ticket,
            found: Ok((path.to_owned(), entries)),
        }
    }

    pub fn failed(ticket: Ticket, error: FileError) -> Self {
        Self {
            ticket,
            found: Err(error),
        }
    }
}

/// What [`DirectoryPane::accept`] did with an [`Answer`].
#[derive(Debug)]
pub enum Outcome {
    /// The person asked for something else since; nothing changed.
    Stale,
    /// The folder is listed. `moved` when it is not the folder listed before.
    Listed {
        moved: bool,
    },
    Failed(FileError),
}

/// Reusable directory-listing state shared by every file-browsing pane.
#[derive(Debug)]
pub struct DirectoryPane {
    /// The folder currently listed; empty until the first listing succeeds.
    pub cwd: String,
    /// All entries returned by the source for `cwd`, always ordered by `sort`.
    entries: Vec<FileEntry>,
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

    /// Asks for `place`: older asks stop being wanted, the pane is busy, and the notice goes.
    /// The rows stay until the answer is accepted.
    pub fn ask(&mut self, place: Place) -> Ask {
        self.wanted = self.wanted.wrapping_add(1);
        self.busy = true;
        self.notice = None;
        Ask {
            ticket: Ticket(self.wanted),
            place,
        }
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

    /// Takes the answer to an [`Ask`] unless a later ask made it stale.
    ///
    /// A listing sorts by `sort`, shows rows by `show_hidden`, and keeps the picked rows still
    /// there when it is the same folder again; a new folder starts with none picked.
    pub fn accept(&mut self, answer: Answer) -> Outcome {
        if !self.is_wanted(answer.ticket) {
            return Outcome::Stale;
        }
        self.busy = false;
        match answer.found {
            Ok((path, mut entries)) => {
                tracing::info!(count = entries.len(), "files_listed");
                order(&mut entries, self.sort);
                let moved = self.cwd != path;
                self.cwd = path;
                self.entries = entries;
                self.rebuild_visible();
                if moved {
                    self.selection.clear();
                } else {
                    self.selection.keep_only(&self.paths());
                }
                Outcome::Listed { moved }
            }
            Err(e) => {
                tracing::warn!(error = %e, "files_list_failed");
                Outcome::Failed(e)
            }
        }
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

    #[must_use]
    pub fn show_hidden(&self) -> bool {
        self.show_hidden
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
    pub fn show_hidden(&self) -> bool {
        self.show_hidden
    }

    #[must_use]
    pub fn visible_len(&self) -> usize {
        self.visible.len()
    }

    /// The entry on row `ix` of the rows shown.
    #[must_use]
    pub fn row(&self, ix: usize) -> Option<&FileEntry> {
        self.entries.get(*self.visible.get(ix)?)
    }

    /// The rows shown, top to bottom.
    pub fn rows(&self) -> impl Iterator<Item = &FileEntry> {
        self.visible.iter().filter_map(|&ix| self.entries.get(ix))
    }

    /// Whether the folder listed has any entry, shown or hidden.
    #[must_use]
    pub fn has_entries(&self) -> bool {
        !self.entries.is_empty()
    }

    /// Paths of the currently visible rows, top to bottom.
    #[must_use]
    pub fn paths(&self) -> Vec<String> {
        self.rows().map(|e| e.path.clone()).collect()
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
        self.rows()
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

#[cfg(test)]
#[path = "directory_pane_tests.rs"]
mod tests;
