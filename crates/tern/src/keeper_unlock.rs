//! The unlock attempt: what opening the locked vault asks next, the same wherever it is asked.
//! A place that opens the vault draws the [`Answer`] its own way and hands back what the person
//! typed. The order of questions (the PIN while one is set, then the passphrase) and the words for
//! each outcome are decided here and nowhere else.

use gpui::{Context, Task};
use tern_vault::Vault;

use crate::keeper_gate::Ask;
use crate::vault_pin::{Outcome, WIPED};

/// Said while the Keychain is being asked, wherever the unlock attempt runs.
pub const ASKING_KEYCHAIN: &str = "Asking the Keychain…";

/// Said while what the person typed is being tried against the vault.
pub const UNLOCKING: &str = "Unlocking the vault…";

/// What an unlock attempt came to, and so what to ask or say next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Opened,
    /// Ask for the PIN. `wrong` is true when the PIN just tried was wrong.
    AskPin {
        left: u32,
        wrong: bool,
    },
    /// Ask for the passphrase, `why` being what led here (none: it is simply the question).
    AskPassphrase {
        why: Option<Why>,
    },
    /// Nothing more to ask: the vault is unreadable, or was locked while the attempt ran.
    CannotOpen(String),
}

/// What led to asking for the passphrase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The last wrong PIN used up the tries.
    PinUsedUp,
    /// The sealed copy is gone, or no longer opens the vault: PIN unlock is off.
    PinOff,
    WrongPassphrase,
    /// The Keychain would not hand the passphrase over.
    KeychainRefused,
    /// A person's click on the Keychain button: the Keychain refused, and a click can try again.
    ClickRefused,
    /// A person's click on the Keychain button: it has no passphrase that opens the vault.
    ClickFoundNothing,
}

impl Answer {
    /// The question that comes next; `None` when the vault opened or cannot be.
    pub fn ask(&self) -> Option<Ask> {
        match self {
            Self::AskPin { .. } => Some(Ask::Pin),
            Self::AskPassphrase { .. } => Some(Ask::Passphrase),
            Self::Opened | Self::CannotOpen(_) => None,
        }
    }

    /// The Keychain read a person's click started came to nothing, so the click can be made
    /// again, as well as typing.
    pub fn retry_by_click(&self) -> bool {
        matches!(
            self,
            Self::AskPassphrase {
                why: Some(Why::ClickRefused | Why::ClickFoundNothing)
            }
        )
    }

    /// What to tell the person before asking; `None` when there is nothing to say.
    pub fn message(&self) -> Option<String> {
        match self {
            Self::Opened
            | Self::AskPin { wrong: false, .. }
            | Self::AskPassphrase { why: None } => None,
            Self::AskPin { left, .. } => Some(format!(
                "Wrong PIN, {left} {} left.",
                if *left == 1 { "try" } else { "tries" }
            )),
            Self::AskPassphrase { why: Some(why) } => Some(why.text()),
            Self::CannotOpen(reason) => Some(reason.clone()),
        }
    }
}

impl Why {
    fn text(self) -> String {
        match self {
            Self::PinUsedUp => WIPED.into(),
            Self::PinOff => "PIN unlock is off; use your passphrase.".into(),
            Self::WrongPassphrase => "Wrong vault passphrase.".into(),
            Self::KeychainRefused => format!(
                "{} access was cancelled or unavailable.",
                crate::keeper::keychain::STORE_NAME
            ),
            Self::ClickRefused => format!(
                "{} access was cancelled or unavailable. Retry or enter your vault credentials.",
                crate::keeper::keychain::STORE_NAME
            ),
            Self::ClickFoundNothing => format!(
                "No usable vault passphrase in {}. Enter your vault credentials.",
                crate::keeper::keychain::STORE_NAME
            ),
        }
    }
}

/// What to ask after the person declined `ask` (Enter on nothing, or cancel): the passphrase
/// where a PIN was asked, and nothing more where the passphrase was. One rule for a login, Fill
/// and the file panels' logins.
pub fn declined(ask: Ask) -> Option<Ask> {
    match ask {
        Ask::Pin => Some(Ask::Passphrase),
        Ask::Passphrase => None,
    }
}

/// The answer to an unlock attempt with nothing typed yet, which is known now unless the
/// Keychain is being read.
pub enum Asked {
    Now(Answer),
    Later(Task<Answer>),
}

impl Asked {
    /// The answer as a task, for a caller that waits either way.
    pub fn task(self) -> Task<Answer> {
        match self {
            Self::Now(answer) => Task::ready(answer),
            Self::Later(task) => task,
        }
    }

    /// Calls `then` with the answer: at once when it is known, else when the Keychain has
    /// answered, after `waiting` has said that it is being asked.
    pub fn then<V: 'static>(
        self,
        view: &mut V,
        cx: &mut Context<V>,
        waiting: impl FnOnce(&mut V, &mut Context<V>),
        then: impl FnOnce(&mut V, Answer, &mut Context<V>) + 'static,
    ) {
        match self {
            Self::Now(answer) => then(view, answer, cx),
            Self::Later(task) => {
                waiting(view, cx);
                cx.spawn(async move |this, cx| {
                    let answer = task.await;
                    let _ = this.update(cx, |view, cx| then(view, answer, cx));
                })
                .detach();
            }
        }
    }
}

/// What to say when the person asked to unlock with nothing typed.
pub fn nothing_typed(ask: Ask) -> &'static str {
    match ask {
        Ask::Pin => "Enter the vault PIN.",
        Ask::Passphrase => "Enter the vault passphrase.",
    }
}

/// The answer to what was typed, and the vault to keep, if any. `stale` is true when the vault
/// was locked after the attempt began: the vault opened is dropped, which wipes it.
pub(crate) fn typed(outcome: Outcome, stale: bool) -> (Answer, Option<Vault>) {
    let passphrase = |why| Answer::AskPassphrase { why: Some(why) };
    match outcome {
        Outcome::Opened(_) if stale => (
            Answer::CannotOpen("The vault was locked meanwhile; try again.".into()),
            None,
        ),
        Outcome::Opened(vault) => (Answer::Opened, Some(vault)),
        Outcome::Wrong { left } => (Answer::AskPin { left, wrong: true }, None),
        Outcome::Wiped => (passphrase(Why::PinUsedUp), None),
        Outcome::Gone => (passphrase(Why::PinOff), None),
        Outcome::WrongPassphrase => (passphrase(Why::WrongPassphrase), None),
        Outcome::Refused => (passphrase(Why::KeychainRefused), None),
        Outcome::Failed(reason) => (Answer::CannotOpen(reason), None),
    }
}

/// The answer with nothing typed yet. `pin_left` is the tries left while a PIN is set;
/// `refused` is that the Keychain refused the passphrase in this run.
pub(crate) fn asking(open: bool, pin_left: Option<u32>, refused: bool) -> Answer {
    match pin_left {
        _ if open => Answer::Opened,
        Some(left) => Answer::AskPin { left, wrong: false },
        None => Answer::AskPassphrase {
            why: refused.then_some(Why::KeychainRefused),
        },
    }
}

/// The answer to a person's click on the Keychain button, once its read is over: `refused` is
/// what that read came to, not what an earlier one did.
pub(crate) fn after_click(open: bool, refused: bool) -> Answer {
    if open {
        return Answer::Opened;
    }
    let why = if refused {
        Why::ClickRefused
    } else {
        Why::ClickFoundNothing
    };
    Answer::AskPassphrase { why: Some(why) }
}
