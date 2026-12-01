//! A login and Fill when the vault has a PIN: the questions a person meets at the terminal, in
//! order, and what an empty answer or a wrong one leads to. The scenes are the ones of
//! `session_scenario_tests.rs`; the keeper here is over an in-memory credential store.
#![allow(clippy::unwrap_used, clippy::panic, clippy::disallowed_methods)]

use std::sync::Arc;

use tern_ssh::SecretString;

use super::{PASSWORD, PROMPT, SUDO_PROMPT, Scene, scene};
use crate::keeper::{Keeper, Typed};
use crate::keeper_store::{CredentialStore, MemoryStore};

const PIN_QUESTION: &str = "Vault PIN (Enter to use the passphrase):";
const PASSPHRASE_QUESTION: &str = "Vault passphrase (Enter to skip):";

/// A scene whose vault (passphrase `vp1`) has PIN `1234` set, and is locked.
fn pin_scene() -> Scene {
    let mut s = scene();
    let path = s._dir.path().join("vault.age");
    let store: Arc<dyn CredentialStore> = Arc::new(MemoryStore::default());
    s.app
        .update(|cx| Keeper::install_at_with_store(path, false, store, cx));
    s.app.update(|cx| {
        Keeper::attempt(
            Some(Typed::Passphrase(SecretString::from("vp1".to_owned()))),
            cx,
        )
        .detach();
    });
    s.app.run_until_parked();
    s.app.update(|cx| {
        let task = Keeper::set_pin("1234".into(), cx).unwrap();
        cx.spawn(async move |_| task.await.unwrap()).detach();
    });
    s.app.run_until_parked();
    s.app.update(Keeper::lock);
    s
}

/// Past the host key, to the first question tern asks about the vault.
fn to_the_vault_question(s: &mut Scene, question: &str) {
    s.wait_for("continue connecting (yes/no)?");
    s.type_line("yes");
    s.wait_for(question);
}

#[test]
fn a_wrong_pin_is_asked_again_and_the_right_one_answers_the_server() {
    let mut s = pin_scene();
    to_the_vault_question(&mut s, PIN_QUESTION);
    s.type_line("0000");
    s.wait_for("Wrong PIN, 4 tries left.");
    s.type_line("1234");
    s.wait_for("[From the vault: the password for ");
    s.wait_for(PROMPT.trim_end());
}

#[test]
fn enter_at_the_pin_asks_for_the_passphrase_and_enter_there_skips_the_vault() {
    let mut s = pin_scene();
    to_the_vault_question(&mut s, PIN_QUESTION);
    s.type_line("");
    s.wait_for(PASSPHRASE_QUESTION);
    s.type_line("");
    s.wait_for("test@127.0.0.1's password:");
    s.type_line(PASSWORD);
    s.wait_for(PROMPT.trim_end());
    assert!(
        s.screen().matches(PIN_QUESTION).count() == 1,
        "skipping is remembered for this login: the vault is not asked again"
    );
}

/// Logs in with the PIN, locks the vault, and waits at a sudo prompt that Fill could answer.
fn at_a_sudo_prompt_with_the_vault_locked() -> Scene {
    let mut s = pin_scene();
    to_the_vault_question(&mut s, PIN_QUESTION);
    s.type_line("1234");
    s.wait_for(PROMPT.trim_end());
    s.app.update(Keeper::lock);
    s.type_line("sudo true");
    s.wait_for(SUDO_PROMPT);
    s
}

#[test]
fn fill_with_a_locked_vault_asks_the_pin_first_and_a_wrong_one_again() {
    let mut s = at_a_sudo_prompt_with_the_vault_locked();
    s.fill();
    s.wait_for(PIN_QUESTION);
    s.type_line("0000");
    s.wait_for("Wrong PIN, 4 tries left.");
    assert_eq!(s.typed.lines(), ["sudo true"], "nothing typed while locked");
    s.type_line("1234");
    s.wait_for_row("ok");
    assert_eq!(s.typed.lines(), ["sudo true", PASSWORD]);
}

#[test]
fn fill_goes_from_the_pin_to_the_passphrase_and_gives_up_when_that_is_declined_too() {
    let mut s = at_a_sudo_prompt_with_the_vault_locked();
    s.fill();
    s.wait_for(PIN_QUESTION);
    s.type_line("");
    s.wait_for(PASSPHRASE_QUESTION);
    s.type_line("");
    s.wait_for("Not filled.");
    assert_eq!(s.typed.lines(), ["sudo true"], "nothing typed");
}

#[test]
fn fill_stops_at_a_wrong_passphrase_where_a_login_would_go_on() {
    let mut s = at_a_sudo_prompt_with_the_vault_locked();
    s.fill();
    s.wait_for(PIN_QUESTION);
    s.type_line("");
    s.wait_for(PASSPHRASE_QUESTION);
    s.type_line("not-it");
    s.wait_for("Wrong vault passphrase.");
    assert_eq!(s.typed.lines(), ["sudo true"], "nothing typed");
}
