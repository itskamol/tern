//! What one Files tab panel shows, apart from the window: where it stands, which folder, the
//! rows, the sort, what is picked, the notice, and which answer from the host is still wanted.
//!
//! The model is told what the person did and what the host answered; it says what to ask the
//! host next ([`Ask`]) and starts nothing. Every ask carries a [`Ticket`]; an answer with an
//! older ticket than the last ask is ignored, so a slow listing never shows a folder the person
//! left. File sources, the path field and the login stay with the window.

use tern_ssh::{FileEntry, FileError};

pub use crate::directory_pane::{DirectoryPane, Ticket};
use crate::files_model::SortKey;

/// What a panel shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Mac,
    /// A host by its name in tern (or the `user@host` it was opened by).
    Host(String),
}

impl Target {
    pub fn label(&self) -> String {
        match self {
            Self::Mac => "This Mac".to_owned(),
            Self::Host(alias) => alias.clone(),
        }
    }
}

/// Why a panel could not show a host's files, worded in one place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// The host stopped answering while the panel was open.
    Gone,
    /// The panel was asked for a name tern has no host for.
    Unknown(String),
    /// The host went away after the login; what it said, if anything.
    Lost(String),
    /// A host's or the login's own message, as it came.
    Said(String),
}

impl Reason {
    pub fn text(&self) -> String {
        match self {
            Self::Gone => "The host stopped answering.".to_owned(),
            Self::Unknown(alias) => format!("{alias}: not a host tern knows"),
            Self::Lost(why) if why.is_empty() => "The host went away.".to_owned(),
            Self::Lost(why) => format!("The host went away: {why}"),
            Self::Said(text) => text.clone(),
        }
    }
}

impl From<&FileError> for Reason {
    fn from(e: &FileError) -> Self {
        match e {
            FileError::Closed => Self::Gone,
            other => Self::Said(other.to_string()),
        }
    }
}

/// Where a panel stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Opening the connection, or answering its login questions.
    Connecting,
    Loading,
    Ready,
    /// Could not connect or list; Retry tries again.
    Failed(Reason),
    /// The host was there and went away; Reconnect starts over.
    Dropped(Reason),
}

/// What the panel needs from its file source next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    Home(Ticket),
    List(Ticket, String),
}

#[derive(Debug)]
pub struct PanelModel {
    pub target: Target,
    pub state: State,
    pub pane: DirectoryPane,
}

impl std::ops::Deref for PanelModel {
    type Target = DirectoryPane;

    fn deref(&self) -> &DirectoryPane {
        &self.pane
    }
}

impl PanelModel {
    pub fn new(target: Target) -> Self {
        Self {
            target,
            state: State::Connecting,
            pane: DirectoryPane::new(true),
        }
    }

    /// Starts over on the current target, dropping everything still pending for the last one.
    pub fn start(&mut self) {
        self.pane.reset();
        self.state = State::Connecting;
    }

    /// Shows `target` from its start.
    pub fn switch_to(&mut self, target: Target) {
        self.target = target;
        self.start();
    }

    /// A name tern has no host for.
    pub fn unknown_host(&mut self, alias: &str) {
        self.state = State::Failed(Reason::Unknown(alias.to_owned()));
    }

    /// The connection is up and the files are being opened on it.
    pub fn opening(&mut self) -> Ticket {
        self.state = State::Loading;
        self.pane.mark_busy()
    }

    /// The panel's files are open: ask for the host's home folder. The Mac's are open at once.
    pub fn files_open(&mut self) -> Ask {
        Ask::Home(self.pane.mark_busy())
    }

    /// The person asked for the home folder again.
    pub fn go_home(&mut self) -> Ask {
        Ask::Home(self.pane.begin_request())
    }

    /// The answer to [`Self::opening`].
    pub fn opened(&mut self, ticket: Ticket, answer: Result<(), Reason>) -> Option<Ask> {
        if !self.pane.is_wanted(ticket) {
            return None;
        }
        match answer {
            Ok(()) => Some(self.files_open()),
            Err(why) => {
                self.pane.finish_pending(ticket);
                self.state = State::Failed(why);
                None
            }
        }
    }

    /// The answer to [`Ask::Home`]: the panel starts in that folder.
    pub fn home(&mut self, ticket: Ticket, answer: Result<String, Reason>) -> Option<Ask> {
        if !self.pane.is_wanted(ticket) {
            return None;
        }
        match answer {
            Ok(home) => Some(self.open(home)),
            Err(why) => {
                self.pane.finish_pending(ticket);
                self.failed(why);
                None
            }
        }
    }

    /// The person opened `path` (or the folder shown is listed again). The old rows stay on
    /// screen until it is listed, so a slow host does not flash an empty list.
    pub fn open(&mut self, path: String) -> Ask {
        let ticket = self.pane.begin_request();
        if self.pane.entries.is_empty() {
            self.state = State::Loading;
        }
        Ask::List(ticket, path)
    }

    /// The answer to [`Ask::List`] for `path`. True when the folder shown changed, so the path
    /// field should show it.
    pub fn listed(
        &mut self,
        ticket: Ticket,
        path: &str,
        answer: Result<Vec<FileEntry>, Reason>,
    ) -> bool {
        if !self.pane.is_wanted(ticket) {
            return false;
        }
        match answer {
            Ok(entries) => {
                self.pane.accept_list(ticket, path, entries);
                self.state = State::Ready;
                true
            }
            Err(why) => {
                self.pane.finish_pending(ticket);
                self.listing_failed(why);
                false
            }
        }
    }

    /// The host went away while the panel's login owned the connection.
    pub fn dropped(&mut self, why: String) {
        self.pane.cancel_pending();
        self.state = State::Dropped(Reason::Lost(why));
    }

    /// True while an ask of the host is unanswered.
    #[cfg(test)]
    pub fn pending(&self) -> bool {
        self.pane.busy()
    }

    /// Words for the notice line, until the next folder is opened.
    pub fn set_notice(&mut self, text: String) {
        self.pane.set_notice(text);
    }

    /// Re-orders the rows by `key`; the choice applies to every listing after.
    pub fn sort_by(&mut self, key: SortKey) {
        self.pane.sort_by(key);
    }

    pub fn click_row(&mut self, ix: usize, command: bool, shift: bool) {
        self.pane.click_row(ix, command, shift);
    }

    /// Up and down keys: move the pick by `delta` rows from the last one clicked.
    pub fn step(&mut self, delta: isize) {
        self.pane.step(delta);
    }

    pub fn unpick(&mut self) {
        self.pane.unpick();
    }

    /// A gone connection is its own state; anything else stays a notice when there is a folder
    /// to stay in, and a failure with Retry when there is not.
    fn listing_failed(&mut self, why: Reason) {
        if self.pane.cwd.is_empty() {
            return self.failed(why);
        }
        self.pane.set_notice(why.text());
        self.state = if why == Reason::Gone {
            State::Dropped(Reason::Gone)
        } else {
            State::Ready
        };
    }

    fn failed(&mut self, why: Reason) {
        self.state = if why == Reason::Gone {
            State::Dropped(why)
        } else {
            State::Failed(why)
        };
    }
}

#[cfg(test)]
#[path = "files_tab_model_tests.rs"]
mod tests;
