//! A change to the folder a directory pane shows (New folder, rename, delete): the name rules,
//! the run on the file source and the failure wording, then listing the folder again.
//!
//! [`DirectoryPane::change`] checks the names and makes a [`Run`]; [`Run::run`] does it on a
//! source; [`DirectoryPane::after`] takes the [`Done`] and asks for the folder again, whether the
//! change worked or not. Where a failure is shown stays with each view.

use std::sync::Arc;

use tern_ssh::{FileError, FileSource};

use super::{Ask, DirectoryPane, Place};

/// What the person asked to change, with the names as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A folder called `name` in the folder shown.
    NewFolder {
        name: String,
    },
    /// The entry at `from` gets the name `name`, in the folder it is in.
    Rename {
        from: String,
        name: String,
    },
    Delete {
        paths: Vec<String>,
    },
}

/// A change whose names passed, ready to run on a source.
#[derive(Debug)]
pub struct Run {
    op: Op,
}

#[derive(Debug)]
enum Op {
    NewFolder(String),
    Rename { from: String, to: String },
    Delete(Vec<String>),
}

impl Op {
    fn what(&self) -> &'static str {
        match self {
            Self::NewFolder(_) => "make the folder",
            Self::Rename { .. } => "rename",
            Self::Delete(_) => "delete",
        }
    }

    async fn apply(self, source: &dyn FileSource) -> Result<(), FileError> {
        match self {
            Self::NewFolder(path) => source.mkdir(&path).await,
            Self::Rename { from, to } => source.rename(&from, &to).await,
            Self::Delete(paths) => {
                for path in &paths {
                    source.delete(path).await?;
                }
                Ok(())
            }
        }
    }
}

impl Run {
    /// Makes the change on `source` on the runtime `rt`.
    pub async fn run(self, rt: &tokio::runtime::Handle, source: Arc<dyn FileSource>) -> Done {
        let what = self.op.what();
        let failure = match rt.spawn(async move { self.op.apply(&*source).await }).await {
            Ok(Ok(())) => None,
            Ok(Err(e)) => {
                tracing::warn!(error = %e, what, "files_change_failed");
                Some(format!("Could not {what}: {e}"))
            }
            Err(_) => Some(format!("Could not {what}")),
        };
        Done { failure }
    }
}

/// How a [`Run`] ended, for [`DirectoryPane::after`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    failure: Option<String>,
}

impl Done {
    /// Why the change did not work, if it did not.
    #[must_use]
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }
}

/// A name for something in a folder: no empty names, no paths.
fn plain_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\0'])
}

impl DirectoryPane {
    /// Checks the names in `change`. `Err` is the words for a name that is not one; `Ok(None)` is
    /// a rename to the name the entry already has, which changes nothing.
    pub fn change(&self, change: Change) -> Result<Option<Run>, String> {
        let op = match change {
            Change::NewFolder { name } => {
                let name = name.trim();
                if !plain_name(name) {
                    return Err(format!("{name:?} is not a folder name"));
                }
                Op::NewFolder(tern_ssh::join(&self.cwd, name))
            }
            Change::Rename { from, name } => {
                let name = name.trim();
                if !plain_name(name) {
                    return Err(format!("{name:?} is not a name"));
                }
                if name == tern_ssh::file_name(&from) {
                    return Ok(None);
                }
                let to = tern_ssh::join(&tern_ssh::parent(&from), name);
                Op::Rename { from, to }
            }
            Change::Delete { paths } => Op::Delete(paths),
        };
        Ok(Some(Run { op }))
    }

    /// Lists the folder again after a change, whether it worked or not. The notice line then
    /// says why it did not, if so: the ask clears it, so it is set after.
    pub fn after(&mut self, done: &Done) -> Ask {
        let ask = self.ask(Place::Path(self.cwd.clone()));
        self.notice.clone_from(&done.failure);
        ask
    }
}
