//! The unlock attempt as the keeper runs it: what the person typed is tried against the vault,
//! and with nothing typed yet the answer is what comes next, the Keychain having had its try.
//! The words and the order of the questions are in `keeper_unlock.rs`.

use gpui::{App, Task};
use tern_ssh::oneshot;

use super::{Keeper, Typed};
use crate::keeper_gate::{Waiter, open_typed};
use crate::keeper_unlock::{self, Answer, Asked};
use crate::vault_pin;

/// Who asks the first question of an unlock attempt.
#[derive(Clone, Copy)]
enum Asker {
    /// A login, a fill, a Settings page: the Keychain has one try a run.
    Attempt,
    /// The person's own click on the Keychain button: a spent try is given again (ADR 0003).
    Click,
}

impl Keeper {
    /// The unlock attempt: opens the vault with what the person typed, or with nothing typed
    /// yet asks what comes next (the Keychain gets its one try this run first). Scrypt runs off
    /// the UI thread. The vault it opens is kept, unless one is open already (it may hold edits)
    /// or a lock came since. A PIN that was wiped or is gone is forgotten, so the passphrase is
    /// asked next.
    pub fn attempt(typed: Option<Typed>, cx: &mut App) -> Task<Answer> {
        let Some(typed) = typed else {
            return Self::first_question(Asker::Attempt, cx).task();
        };
        Self::person_is_here(cx);
        let (since, work) =
            Self::open_off_thread(cx, move |store, path| open_typed(typed, path, store));
        cx.spawn(async move |cx| {
            let outcome = work.await;
            cx.update(|cx| Self::unlock_done(outcome, since, cx))
        })
    }

    /// [`Keeper::attempt`] as the keeper's older tests call it; no caller in the app is left.
    #[cfg(test)]
    pub fn try_unlock(typed: Typed, cx: &mut App) -> Task<crate::keeper_gate::Tried> {
        let answer = Self::attempt(Some(typed), cx);
        cx.spawn(async move |_| crate::keeper_gate::Tried::from(answer.await))
    }

    /// The first question of an unlock attempt: the Keychain gets its one try this run, and
    /// the answer comes back at once when it is not being asked, so a caller keeps its
    /// synchronous steps.
    pub fn ask_first(cx: &mut App) -> Asked {
        Self::first_question(Asker::Attempt, cx)
    }

    /// [`Keeper::attempt`] with nothing typed, for a person's own click on "Unlock with the
    /// Keychain": a spent try is given again, so the Keychain is read once more, and the answer
    /// says what that read came to. Only an action of the person's may call it (ADR 0003); an
    /// Agent's request never does.
    pub fn attempt_by_click(cx: &mut App) -> Task<Answer> {
        Self::first_question(Asker::Click, cx).task()
    }

    fn first_question(asker: Asker, cx: &mut App) -> Asked {
        let (tell, told) = oneshot::channel();
        let ask: Waiter = Box::new(move |cx, refused| {
            let _ = tell.send(match asker {
                Asker::Attempt => Self::question(cx, refused),
                Asker::Click => keeper_unlock::after_click(Self::is_open(cx), refused),
            });
        });
        let waiting = match asker {
            Asker::Attempt => Self::keychain_then(cx, ask),
            Asker::Click => Self::unlock_with_keychain(cx, ask),
        };
        if !waiting {
            let refused = cx.global::<Self>().gate.refused;
            return Asked::Now(Self::question(cx, refused));
        }
        // The gate always runs what waits on it; tern's own question is the safe answer if not.
        Asked::Later(
            cx.spawn(async move |_| told.await.unwrap_or(Answer::AskPassphrase { why: None })),
        )
    }

    fn is_open(cx: &App) -> bool {
        cx.global::<Self>().open.is_some()
    }

    /// What is asked of a person who has typed nothing yet, without reading the Keychain.
    /// `refused` is what the Keychain read that came before this question came to.
    fn question(cx: &App, refused: bool) -> Answer {
        let k = cx.global::<Self>();
        let left =
            Self::pin_set(cx).then(|| k.dir().map_or(vault_pin::MAX_WRONG, vault_pin::tries_left));
        keeper_unlock::asking(k.open.is_some(), left, refused)
    }

    pub(super) fn unlock_done(outcome: vault_pin::Outcome, since: u64, cx: &mut App) -> Answer {
        if matches!(
            outcome,
            vault_pin::Outcome::Wiped | vault_pin::Outcome::Gone
        ) {
            cx.global_mut::<Self>().pin = false;
        }
        let (answer, vault) = keeper_unlock::typed(outcome, cx.global::<Self>().locks != since);
        if let Some(vault) = vault {
            Self::adopt(vault, cx);
        }
        answer
    }
}
