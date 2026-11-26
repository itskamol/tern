//! Pure tests for [`LoginDriver`] and its inner ladder — no SSH server, no GPUI, no Keychain.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;
use std::path::PathBuf;

use tern_ssh::{ConnectSpec, ExposeSecret, Prompt, SecretString, oneshot};
use tern_vault::Key;

use super::*;
use crate::keeper::{Ask as VaultAsk, Opening, Tried};
use crate::password_command::{Approvals, Auth, Failure, Purpose};

const HOST: &str = "demo";
const PORT: u16 = 22;

#[derive(Default)]
struct FakeVault {
    exists: bool,
    locked: bool,
    entries: HashMap<Key, SecretString>,
}

impl FakeVault {
    fn open_with(entries: Vec<(Key, &str)>) -> Self {
        Self {
            exists: true,
            locked: false,
            entries: entries.into_iter().map(|(k, v)| (k, secret(v))).collect(),
        }
    }

    fn locked_with(entries: Vec<(Key, &str)>) -> Self {
        Self {
            exists: true,
            locked: true,
            entries: entries.into_iter().map(|(k, v)| (k, secret(v))).collect(),
        }
    }

    fn absent() -> Self {
        Self::default()
    }
}

impl VaultRead for FakeVault {
    fn exists(&self) -> bool {
        self.exists
    }

    fn locked(&self) -> bool {
        self.locked
    }

    fn lookup(&self, key: &Key) -> Option<SecretString> {
        if self.locked {
            None
        } else {
            self.entries.get(key).cloned()
        }
    }
}

fn secret(text: &str) -> SecretString {
    SecretString::from(text.to_owned())
}

fn spec() -> ConnectSpec {
    ConnectSpec {
        host: HOST.into(),
        port: PORT,
        user: "test".into(),
        ..Default::default()
    }
}

fn pw_key() -> Key {
    Key::Password {
        user: "test".into(),
        host: HOST.into(),
        port: PORT,
    }
}

fn password() -> (Prompt, oneshot::Receiver<Option<SecretString>>) {
    let (reply, rx) = oneshot::channel();
    (
        Prompt::Password {
            user: "test".into(),
            host: HOST.into(),
            reply,
        },
        rx,
    )
}

fn passphrase() -> (Prompt, oneshot::Receiver<Option<SecretString>>) {
    let (reply, rx) = oneshot::channel();
    (
        Prompt::KeyPassphrase {
            path: PathBuf::from("/k/id"),
            reply,
        },
        rx,
    )
}

fn host_key() -> Prompt {
    let (reply, _) = oneshot::channel();
    Prompt::UnknownHostKey {
        host: HOST.into(),
        port: PORT,
        algorithm: "ssh-ed25519".into(),
        fingerprint_sha256: "SHA256:x".into(),
        reply,
    }
}

fn driver_with(auth: Auth, approved_commands: &[&str]) -> LoginDriver {
    let mut approvals = Approvals::in_dir(None);
    for cmd in approved_commands {
        if let Some(q) = approvals.ask(Purpose::Login, cmd) {
            approvals.answer(q, true);
        }
    }
    LoginDriver::new(spec(), auth, approvals)
}

#[test]
fn unapproved_proxy_command_asks_then_dials_on_yes_or_stops_on_no() {
    let auth = Auth {
        proxy_command: Some("ssh -W %h:%p bastion".into()),
        ..Auth::default()
    };
    let vault = FakeVault::absent();

    let mut d = driver_with(auth.clone(), &[]);
    let out = d.pre_dial(&vault);
    assert!(matches!(out.step, Step::ApproveCommand(ref q) if q.purpose() == Purpose::Proxy));
    let out = d.on_approval(true, &vault);
    assert!(matches!(out.step, Step::Dial(ref s) if s.host == HOST));

    // Refusing stops without dialling.
    let mut d2 = driver_with(auth, &[]);
    assert!(matches!(d2.pre_dial(&vault).step, Step::ApproveCommand(_)));
    assert!(matches!(
        d2.on_approval(false, &vault).step,
        Step::ProxyRefused
    ));
}

#[test]
fn vault_ssh_keys_unlock_before_dial_and_attach_memory_keys() {
    let auth = Auth {
        vault_keys: vec!["prod".into()],
        ..Auth::default()
    };
    let mut vault = FakeVault::locked_with(vec![(
        Key::SshKey {
            name: "prod".into(),
        },
        "OPENSSH-KEY",
    )]);
    let mut d = driver_with(auth, &[]);

    let out = d.pre_dial(&vault);
    assert!(matches!(out.step, Step::NeedVault));

    let out = d.on_vault_opening(Opening::Ask(VaultAsk::Passphrase), &vault);
    assert!(matches!(
        out.step,
        Step::AskVault {
            ask: VaultAsk::Passphrase,
            skippable: true
        }
    ));

    // Unlock succeeds -> attaches memory key and dials.
    vault.locked = false;
    let out = d.on_vault_tried(Tried::Opened, &vault);
    match out.step {
        Step::Dial(dial) => {
            assert_eq!(dial.memory_keys.len(), 1);
            assert_eq!(dial.memory_keys[0].name, "prod");
            assert_eq!(dial.memory_keys[0].openssh.expose_secret(), "OPENSSH-KEY");
        }
        _ => panic!("expected Step::Dial"),
    }
}

#[test]
fn password_command_fail_falls_to_locked_vault_pin_wrong_passphrase_skip_person_and_save_offer() {
    let auth = Auth {
        password_command: Some("pass show demo".into()),
        ..Auth::default()
    };
    let vault = FakeVault::locked_with(vec![(pw_key(), "from-vault")]);
    let mut d = driver_with(auth, &["pass show demo"]);

    // 1. Approved password command runs first.
    let (p, _rx) = password();
    let out = d.on_prompt(p, &vault);
    assert!(matches!(out.step, Step::RunCommand(ref c) if c == "pass show demo"));

    // 2. Command fails -> notes failure and falls through to locked vault.
    let out = d.on_command_done(
        Err(Failure::Exit {
            code: 1,
            stderr: "nope".into(),
        }),
        &vault,
    );
    assert!(matches!(
        out.notes.first(),
        Some(Note::CommandFailed(msg)) if msg.contains("exit 1")
    ));
    assert!(matches!(out.step, Step::NeedVault));

    // 3. Keychain asks for PIN.
    let out = d.on_vault_opening(Opening::Ask(VaultAsk::Pin), &vault);
    assert!(matches!(
        out.step,
        Step::AskVault {
            ask: VaultAsk::Pin,
            skippable: true
        }
    ));

    // 4. Wrong PIN falls back to passphrase with note.
    let out = d.on_vault_tried(
        Tried::Again {
            ask: VaultAsk::Passphrase,
            message: "Wrong PIN.".into(),
        },
        &vault,
    );
    assert_eq!(out.notes, vec![Note::Text("Wrong PIN.".into())]);
    assert!(matches!(
        out.step,
        Step::AskVault {
            ask: VaultAsk::Passphrase,
            skippable: true
        }
    ));

    // 5. Person skips passphrase -> asks the person directly (and remembers vault_skipped).
    let out = d.on_vault_skipped(VaultAsk::Passphrase, &vault);
    assert!(matches!(out.step, Step::AskPrompt { refused: false, .. }));

    // 6. Person types password, connects -> save offer appears.
    d.on_prompt_answered(Some(secret("typed-pw")));
    assert!(d.on_connected());
    assert_eq!(
        d.save_offer_description().as_deref(),
        Some("the password for test@demo")
    );

    // 7. Saying yes to save with locked vault asks to unlock (not skippable).
    let out = d.answer_save_offer(true, &vault);
    assert!(matches!(out.step, Step::NeedVault));
    let out = d.on_vault_opening(Opening::Ask(VaultAsk::Passphrase), &vault);
    assert!(matches!(
        out.step,
        Step::AskVault {
            ask: VaultAsk::Passphrase,
            skippable: false
        }
    ));

    // 8. Re-attempting after skipping vault does not ask for vault again.
    let (p2, _rx2) = password();
    let out = d.on_prompt(p2, &vault);
    assert!(matches!(out.step, Step::AskPrompt { .. }));
}

#[test]
fn from_vault_followed_by_same_prompt_asks_person_without_looping() {
    let vault = FakeVault::open_with(vec![(pw_key(), "stale-pw")]);
    let mut d = driver_with(Auth::default(), &[]);

    let (p1, mut rx1) = password();
    let out = d.on_prompt(p1, &vault);
    assert!(matches!(out.step, Step::Done));
    assert_eq!(out.notes, vec![Note::FromVault(pw_key())]);
    assert_eq!(
        rx1.try_recv().unwrap().unwrap().unwrap().expose_secret(),
        "stale-pw"
    );

    // Server rejected stale-pw and sends the same prompt again -> asks person, not vault.
    let (p2, _rx2) = password();
    let out = d.on_prompt(p2, &vault);
    assert!(out.notes.is_empty());
    assert!(matches!(out.step, Step::AskPrompt { refused: false, .. }));

    // A third prompt for the same secret reports refused = true.
    let (p3, _rx3) = password();
    let out = d.on_prompt(p3, &vault);
    assert!(matches!(out.step, Step::AskPrompt { refused: true, .. }));
}

#[test]
fn password_command_approval_refusal_and_single_turn_semantics() {
    let auth = Auth {
        password_command: Some("pass demo".into()),
        ..Auth::default()
    };
    let vault = FakeVault::open_with(vec![(pw_key(), "vault-pw")]);

    // Unapproved -> asks approval; refusing falls through to vault.
    let mut d = driver_with(auth.clone(), &[]);
    let (p1, mut rx1) = password();
    assert!(matches!(
        d.on_prompt(p1, &vault).step,
        Step::ApproveCommand(ref q) if q.purpose() == Purpose::Login
    ));
    let out = d.on_approval(false, &vault);
    assert!(matches!(out.step, Step::Done));
    assert_eq!(out.notes, vec![Note::FromVault(pw_key())]);
    assert_eq!(
        rx1.try_recv().unwrap().unwrap().unwrap().expose_secret(),
        "vault-pw"
    );

    // Approved -> runs command once; succeeding answers server and is NOT offered for saving.
    let mut d2 = driver_with(auth, &[]);
    let (p2, mut rx2) = password();
    assert!(matches!(
        d2.on_prompt(p2, &vault).step,
        Step::ApproveCommand(_)
    ));
    let out = d2.on_approval(true, &vault);
    assert!(matches!(out.step, Step::RunCommand(ref c) if c == "pass demo"));
    let out = d2.on_command_done(Ok(secret("cmd-pw")), &vault);
    assert!(matches!(out.step, Step::Done));
    assert_eq!(out.notes, vec![Note::FromCommand]);
    assert_eq!(
        rx2.try_recv().unwrap().unwrap().unwrap().expose_secret(),
        "cmd-pw"
    );
    assert!(
        !d2.on_connected(),
        "command secret is never offered to save"
    );

    // Second password prompt in same attempt does NOT re-run command -> goes to vault.
    let (p3, _rx3) = password();
    let out = d2.on_prompt(p3, &vault);
    assert!(matches!(out.step, Step::Done));
    assert_eq!(out.notes, vec![Note::FromVault(pw_key())]);
}

#[test]
fn command_only_answers_password_and_host_key_always_reaches_person() {
    let auth = Auth {
        password_command: Some("pass demo".into()),
        ..Auth::default()
    };
    let vault = FakeVault::open_with(vec![(pw_key(), "v")]);
    let mut d = driver_with(auth, &["pass demo"]);

    let (pp, _rx) = passphrase();
    assert!(matches!(
        d.on_prompt(pp, &vault).step,
        Step::AskPrompt { refused: false, .. }
    ));
    assert!(matches!(
        d.on_prompt(host_key(), &vault).step,
        Step::AskPrompt { refused: false, .. }
    ));
}

#[test]
fn new_vault_creation_on_save_offer_and_mismatch_handling() {
    let vault = FakeVault::absent();
    let mut d = driver_with(Auth::default(), &[]);

    let (p, _rx) = password();
    assert!(matches!(
        d.on_prompt(p, &vault).step,
        Step::AskPrompt { .. }
    ));
    d.on_prompt_answered(Some(secret("pw1")));
    assert!(d.on_connected());

    let out = d.answer_save_offer(true, &vault);
    assert!(matches!(
        out.step,
        Step::AskNewVaultPassphrase { repeat: false }
    ));

    let out = d.on_new_vault_passphrase(Some(secret("vp9")));
    assert!(matches!(
        out.step,
        Step::AskNewVaultPassphrase { repeat: true }
    ));

    let out = d.on_new_vault_passphrase(Some(secret("vp9")));
    match out.step {
        Step::AdoptAndStore {
            passphrase,
            key,
            secret: s,
        } => {
            assert_eq!(passphrase.expose_secret(), "vp9");
            assert_eq!(key, pw_key());
            assert_eq!(s.expose_secret(), "pw1");
        }
        _ => panic!("expected AdoptAndStore"),
    }

    // Mismatch reports note and does not store.
    let (p2, _rx2) = password();
    let _ = d.on_prompt(p2, &vault);
    d.on_prompt_answered(Some(secret("pw2")));
    assert!(d.on_connected());
    assert!(matches!(
        d.answer_save_offer(true, &vault).step,
        Step::AskNewVaultPassphrase { repeat: false }
    ));
    assert!(matches!(
        d.on_new_vault_passphrase(Some(secret("a"))).step,
        Step::AskNewVaultPassphrase { repeat: true }
    ));
    let out = d.on_new_vault_passphrase(Some(secret("b")));
    assert!(matches!(out.step, Step::Done));
    assert_eq!(
        out.notes,
        vec![Note::Text("Passphrases differ; not saved.".into())]
    );
}

#[test]
fn wrong_passphrase_failure_falls_straight_to_person_without_setting_vault_skipped() {
    let vault = FakeVault::locked_with(vec![(pw_key(), "v")]);
    let mut d = driver_with(Auth::default(), &[]);
    let (p, _rx) = password();
    assert!(matches!(d.on_prompt(p, &vault).step, Step::NeedVault));
    let out = d.on_vault_tried(Tried::Failed("Wrong vault passphrase.".into()), &vault);
    assert_eq!(
        out.notes,
        vec![Note::Text("Wrong vault passphrase.".into())]
    );
    assert!(matches!(out.step, Step::AskPrompt { refused: false, .. }));
}

#[test]
fn ctrl_c_on_prompt_leaves_nothing_to_save() {
    let vault = FakeVault::absent();
    let mut d = driver_with(Auth::default(), &[]);
    let (p, _rx) = password();
    let _ = d.on_prompt(p, &vault);
    d.on_prompt_answered(None);
    assert!(!d.on_connected());
}
