#![allow(clippy::unwrap_used)]
//! The Agent unlock card, in the main window: it draws the unlock attempt's answer and hands
//! back what was typed, and an Agent's request never reads the Keychain (ADR 0003). The keeper
//! sits over an in-memory credential store, so the real Keychain is never reached.

use std::sync::Arc;
use std::time::Duration;

use tern_ssh::SecretString;
use tern_vault::Vault;

use super::*;
use crate::decisions::PendingDecision;
use crate::keeper_store::{CredentialStore, MemoryStore};
use crate::keeper_unlock::Why;
use crate::shell::testing::TestShell;
use crate::vault_pin::WIPED;

fn secret(text: &str) -> SecretString {
    SecretString::from(text.to_owned())
}

/// The window over a saved, locked vault (passphrase `p`), with an Agent waiting on it and the
/// card prepared, as when the Decision reaches the front.
fn waiting(
    keychain: bool,
    store: &Arc<MemoryStore>,
) -> (TestShell, tempfile::TempDir, PendingDecision) {
    waiting_with(keychain, store, |_| {})
}

/// [`waiting`], after `before` has set the vault up (unlocking it would wake the Agent).
fn waiting_with(
    keychain: bool,
    store: &Arc<MemoryStore>,
    before: impl FnOnce(&mut TestShell),
) -> (TestShell, tempfile::TempDir, PendingDecision) {
    let dir = tempfile::tempdir().unwrap();
    Vault::new(secret("p"))
        .save(&dir.path().join("vault.age"))
        .unwrap();
    let mut shell = TestShell::open_with_keeper(
        dir.path(),
        keychain,
        Arc::clone(store) as Arc<dyn CredentialStore>,
    );
    before(&mut shell);
    let pending = shell.update(|s, _, cx| {
        let decisions = DecisionCenter::global(cx);
        let pending = decisions.update(cx, |d, cx| {
            d.enqueue_agent_vault_unlock("Claude Code", "staging", Duration::from_secs(60), cx)
                .unwrap()
        });
        s.prepare_agent_vault_prompt(cx);
        pending
    });
    (shell, dir, pending)
}

/// Sets PIN `1234` from the open vault and locks it again.
fn with_pin_set(shell: &mut TestShell) {
    shell.update(|_, _, cx| {
        Keeper::put(Vault::new(secret("p")), cx);
        let task = Keeper::set_pin("1234".into(), cx).unwrap();
        cx.spawn(async move |_, _| task.await.unwrap()).detach();
    });
    shell.update(|_, _, cx| {
        Keeper::lock(cx);
    });
}

/// Types `text` into the card's field that is asked now and presses Enter.
fn type_and_enter(shell: &mut TestShell, text: &str) {
    shell.update(|s, _, cx| {
        let ui = s.agents.vault_prompt.as_ref().unwrap();
        let (_, input) = ui.fields.selected(cx);
        input.update(cx, |i, cx| i.set_text(text.to_owned(), cx));
        s.submit_agent_vault_unlock(false, cx);
    });
}

fn click_unlock(shell: &mut TestShell) {
    shell.update(|s, _, cx| s.submit_agent_vault_unlock(true, cx));
}

fn drawn(shell: &mut TestShell) {
    shell.update(|s, window, cx| {
        let position = QueuePosition {
            current: 1,
            total: 1,
        };
        assert!(
            s.render_agent_vault_unlock_card("Claude Code", "staging", position, None, window, cx)
                .is_some()
        );
    });
}

fn asked(shell: &TestShell) -> (Ask, Option<String>) {
    shell.read(|s, cx| {
        let ui = s.agents.vault_prompt.as_ref().unwrap();
        (ui.fields.selected(cx).0, ui.error.clone())
    })
}

fn locked(shell: &TestShell) -> bool {
    shell.read(|_, cx| Keeper::locked(cx))
}

#[test]
fn an_agent_request_never_reads_the_keychain_and_only_a_click_does() {
    let store = Arc::new(MemoryStore::holding("p"));
    let (mut shell, _dir, _pending) = waiting(true, &store);
    drawn(&mut shell);
    // Enter is not a click: the card waits for one.
    shell.update(|s, _, cx| s.submit_agent_vault_unlock(false, cx));
    drawn(&mut shell);
    assert_eq!(store.reads(), 0);
    assert!(locked(&shell));

    click_unlock(&mut shell);
    assert_eq!(store.reads(), 1);
    assert!(!locked(&shell));
}

#[test]
fn typing_into_the_card_does_not_read_the_keychain_either() {
    let store = Arc::new(MemoryStore::holding("p"));
    let (mut shell, _dir, _pending) = waiting(true, &store);
    shell.update(|s, _, _| s.agents.vault_prompt.as_mut().unwrap().manual = true);
    type_and_enter(&mut shell, "p");
    assert_eq!(store.reads(), 0);
    assert!(!locked(&shell));
}

#[test]
fn a_click_reads_the_keychain_again_after_the_one_try_of_the_run_is_spent() {
    let store = Arc::new(MemoryStore::holding("p"));
    store.refuse_reads();
    let (mut shell, _dir, _pending) = waiting(true, &store);
    click_unlock(&mut shell);
    assert_eq!(store.reads(), 1);
    // The person gave the Keychain access this time: a second click tries it again.
    store.allow_reads();
    click_unlock(&mut shell);
    assert_eq!(store.reads(), 2);
    assert!(!locked(&shell));
}

/// Whether the card still offers the Keychain button (the person has not moved to typing).
fn offers_the_keychain(shell: &TestShell) -> bool {
    shell.read(|s, cx| {
        Keeper::click_can_recover(cx) && !s.agents.vault_prompt.as_ref().unwrap().manual
    })
}

#[test]
fn a_refused_keychain_says_so_and_the_button_can_be_clicked_again() {
    let store = Arc::new(MemoryStore::holding("p"));
    store.refuse_reads();
    let (mut shell, _dir, _pending) = waiting(true, &store);
    click_unlock(&mut shell);
    let error = asked(&shell).1;
    assert_eq!(
        error.as_deref(),
        Some(
            "Keychain access was cancelled or unavailable. Retry or enter your vault credentials."
        )
    );
    assert_eq!(
        error,
        Answer::AskPassphrase {
            why: Some(Why::ClickRefused)
        }
        .message()
    );
    assert!(locked(&shell) && offers_the_keychain(&shell));
}

#[test]
fn a_keychain_without_a_usable_passphrase_says_so_and_the_person_can_type() {
    for store in [
        MemoryStore::default(),
        MemoryStore::holding("changed elsewhere"),
    ] {
        let store = Arc::new(store);
        let (mut shell, _dir, _pending) = waiting(true, &store);
        click_unlock(&mut shell);
        assert_eq!(
            asked(&shell).1.as_deref(),
            Some("No usable vault passphrase in Keychain. Enter your vault credentials.")
        );
        assert!(locked(&shell));
        // "Use passphrase" moves the card to the field; what is typed opens the vault.
        shell.update(|s, _, _| s.agents.vault_prompt.as_mut().unwrap().manual = true);
        type_and_enter(&mut shell, "p");
        assert!(!locked(&shell));
    }
}

#[test]
fn a_click_with_a_pin_set_still_says_what_the_keychain_did() {
    let store = Arc::new(MemoryStore::default());
    let (mut shell, _dir, _pending) = waiting_with(true, &store, with_pin_set);
    store.refuse_reads();
    click_unlock(&mut shell);
    assert_eq!(
        asked(&shell).1,
        Answer::AskPassphrase {
            why: Some(Why::ClickRefused)
        }
        .message()
    );
    assert!(offers_the_keychain(&shell));
}

#[test]
fn the_pin_is_tried_by_the_attempts_rule_and_the_passphrase_comes_when_it_is_used_up() {
    let store = Arc::new(MemoryStore::default());
    let (mut shell, _dir, _pending) = waiting_with(false, &store, with_pin_set);
    assert_eq!(asked(&shell), (Ask::Pin, None));

    type_and_enter(&mut shell, "0000");
    assert_eq!(
        asked(&shell),
        (
            Ask::Pin,
            Answer::AskPin {
                left: 4,
                wrong: true
            }
            .message()
        )
    );
    for _ in 0..3 {
        type_and_enter(&mut shell, "0000");
    }
    type_and_enter(&mut shell, "0000");
    assert_eq!(asked(&shell), (Ask::Passphrase, Some(WIPED.into())));
    assert!(locked(&shell));

    type_and_enter(&mut shell, "p");
    assert!(!locked(&shell));
}

#[test]
fn a_right_pin_opens_the_vault_and_wakes_the_waiting_request() {
    let store = Arc::new(MemoryStore::default());
    let (mut shell, _dir, _pending) = waiting_with(false, &store, with_pin_set);
    type_and_enter(&mut shell, "1234");
    assert!(!locked(&shell));
    assert!(!shell.read(|_, cx| {
        DecisionCenter::global(cx)
            .read(cx)
            .has_agent_vault_unlocks()
    }));
}

#[test]
fn an_old_unlock_answer_leaves_the_replacement_card_busy_and_without_an_error() {
    gpui::TestApp::new().update(|cx| {
        let colors = crate::theme::Theme::zeron_dark().input_colors();
        let previous = VaultUnlockFields::new(colors, cx);
        let mut current = AgentVaultPromptUi {
            fields: VaultUnlockFields::new(colors, cx),
            manual: true,
            busy: true,
            error: None,
            focused_for_active: false,
            _repaint: Vec::new(),
        };

        let old_card = previous.pin.entity_id();
        assert!(!current.finish(old_card, &Answer::CannotOpen("Old failure".into())));
        assert!(!current.finish(old_card, &Answer::Opened));
        assert!(current.busy);
        assert!(current.error.is_none());

        let card = current.fields.pin.entity_id();
        assert!(current.finish(card, &Answer::Opened));
        assert!(!current.busy);
    });
}
