//! The **Login ladder** driver: one state machine shared by interactive Sessions, the Files tab
//! (`PanelLogin`), and headless Agent exec.
//!
//! Order for every login:
//! 1. Pre-dial: approve a saved `ProxyCommand` if unapproved, unlock the vault if the connection
//!    names vault SSH keys and the vault is locked, attach vault `MemoryKey`s, and dial.
//! 2. Prompt loop: for a password prompt, run the saved `password_command` (asking approval if
//!    unapproved on this Mac, at most once per connection); then check the vault (opening it once
//!    if locked and not skipped); then ask the person. A refused vault secret never loops back to
//!    the vault.
//! 3. Post-login: offer to save a secret the person typed (never one from a command or the vault).
//!
//! The driver is synchronous and returns [`Outcome`] (`notes` + next [`Step`]). Async work
//! (running a password command via [`spawn_command`], unlocking or saving the vault) stays with
//! the adapter, which feeds the result back.

use std::time::Duration;

use tern_ssh::{ConnectSpec, ExposeSecret, MemoryKey, Prompt, SecretString};
use tern_vault::Key;

use crate::keeper::{Ask as VaultAsk, Keeper, Opening, Tried, declined};
use crate::password_command::{self as pc, Approvals, Auth, Purpose, Question};

/// Read-only view of the vault. Implementations must never touch macOS Keychain.
pub trait VaultRead {
    fn exists(&self) -> bool;
    fn locked(&self) -> bool;
    fn lookup(&self, key: &Key) -> Option<SecretString>;
}

/// Real GPUI-backed read-only view of [`Keeper`].
pub struct KeeperVault<'a>(pub &'a gpui::App);

impl VaultRead for KeeperVault<'_> {
    fn exists(&self) -> bool {
        Keeper::exists(self.0)
    }

    fn locked(&self) -> bool {
        Keeper::locked(self.0)
    }

    fn lookup(&self, key: &Key) -> Option<SecretString> {
        Keeper::lookup(key, self.0)
    }
}

/// Runs a local command (`password_command` or `sudo_command`) off the UI thread.
///
/// This is the single runner shared by Sessions, the Files tab, Fill, and headless Agent exec.
pub fn spawn_command(
    command: String,
    timeout: Duration,
    executor: &gpui::BackgroundExecutor,
) -> gpui::Task<Result<SecretString, pc::Failure>> {
    executor.spawn(async move { pc::run(&command, timeout) })
}

/// Informational note produced alongside a [`Step`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// Answered automatically from the vault (`From the vault: …`).
    FromVault(Key),
    /// Answered automatically by the password command (`From the command: …`).
    FromCommand,
    /// A password command failed (`password command failed (…): …`).
    CommandFailed(String),
    /// Plain informational or status text ("Wrong vault passphrase.", "Not saved.", …).
    Text(String),
}

/// What the adapter should do next.
pub enum Step {
    /// Nothing more to wait on right now.
    Done,
    /// Pre-dial checks passed: dial with this spec (vault `MemoryKey`s already attached).
    Dial(ConnectSpec),
    /// Ask the person Yes/No to run a local command (`Purpose::Proxy` or `Purpose::Login`), then
    /// call [`LoginDriver::on_approval`].
    ApproveCommand(Question),
    /// Run this approved password command off-thread via [`spawn_command`], then call
    /// [`LoginDriver::on_command_done`].
    RunCommand(String),
    /// Ask the vault its first question (`Keeper::ask_first`), then call
    /// [`LoginDriver::on_vault_opening`] with it as an [`Opening`].
    NeedVault,
    /// Ask the person for the vault PIN or passphrase. Submit calls `Keeper::attempt` and
    /// feeds [`LoginDriver::on_vault_tried`] its answer as a [`Tried`]; empty/cancel calls
    /// [`LoginDriver::on_vault_skipped`].
    AskVault { ask: VaultAsk, skippable: bool },
    /// Ask the person the server's own prompt. When answered (or cancelled), call
    /// [`LoginDriver::on_prompt_answered`].
    AskPrompt { prompt: Prompt, refused: bool },
    /// The person refused the `ProxyCommand` before dialling.
    ProxyRefused,
    /// Ask the person for a new vault passphrase (`repeat: false`) or to repeat it
    /// (`repeat: true`), then call [`LoginDriver::on_new_vault_passphrase`].
    AskNewVaultPassphrase { repeat: bool },
    /// Adopt a new vault initialized with `passphrase` and store `(key, secret)` in it.
    AdoptAndStore {
        passphrase: SecretString,
        key: Key,
        secret: SecretString,
    },
    /// Store `(key, secret)` in the already-open vault.
    StoreInVault { key: Key, secret: SecretString },
}

/// Notes to show plus the next [`Step`] for the adapter to execute.
pub struct Outcome {
    pub notes: Vec<Note>,
    pub step: Step,
}

impl Outcome {
    fn step(step: Step) -> Self {
        Self {
            notes: Vec::new(),
            step,
        }
    }

    fn with_note(mut self, note: Note) -> Self {
        self.notes.insert(0, note);
        self
    }
}

enum Pending {
    ApproveProxy(Question),
    VaultBeforeDial,
    ApprovePasswordCommand(Question, Prompt),
    RunningCommand(Prompt),
    VaultForPrompt(Prompt),
    VaultForSave(Key, SecretString),
    NewVaultPassphrase(Key, SecretString),
    RepeatVaultPassphrase(Key, SecretString, SecretString),
}

impl Pending {
    fn skippable_vault(&self) -> bool {
        !matches!(self, Pending::VaultForSave(..))
    }
}

/// Stateful synchronous driver for one connection's full login lifecycle.
pub struct LoginDriver {
    spec: ConnectSpec,
    auth: Auth,
    approvals: Approvals,
    /// Outlives individual connection attempts within the same tab/panel so an automatic
    /// reconnect does not ask for the vault again after the person skipped it.
    vault_skipped: bool,
    ladder: Ladder,
    pending: Option<Pending>,
    offer: Option<(Key, SecretString)>,
}

impl LoginDriver {
    pub fn new(spec: ConnectSpec, auth: Auth, approvals: Approvals) -> Self {
        Self {
            spec,
            auth,
            approvals,
            vault_skipped: false,
            ladder: Ladder::default(),
            pending: None,
            offer: None,
        }
    }

    #[must_use]
    pub fn spec(&self) -> &ConnectSpec {
        &self.spec
    }

    pub fn spec_mut(&mut self) -> &mut ConnectSpec {
        &mut self.spec
    }

    #[must_use]
    pub fn auth(&self) -> &Auth {
        &self.auth
    }

    pub fn approvals_mut(&mut self) -> &mut Approvals {
        &mut self.approvals
    }

    /// Drops any in-flight attempt state (e.g. when a connection closes) while keeping
    /// `vault_skipped` across retries in the same tab/panel.
    pub fn abort_pending(&mut self) {
        self.ladder.reset();
        self.pending = None;
        self.offer = None;
    }

    /// Clears only the current pending interactive step without resetting the attempt's tried
    /// vault/command memory (used by headless mode when declining a single skipped-key prompt).
    pub fn clear_pending(&mut self) {
        self.pending = None;
    }

    /// Starts a login attempt: approves a saved `ProxyCommand` if needed, unlocks the vault if
    /// vault keys are configured and the vault is locked, attaches vault keys, and dials.
    pub fn pre_dial(&mut self, vault: &dyn VaultRead) -> Outcome {
        self.abort_pending();
        if let Some(command) = self.auth.proxy_command.as_deref()
            && let Some(question) = self.approvals.ask(Purpose::Proxy, command)
        {
            self.pending = Some(Pending::ApproveProxy(question.clone()));
            return Outcome::step(Step::ApproveCommand(question));
        }
        self.advance_pre_dial(vault)
    }

    fn advance_pre_dial(&mut self, vault: &dyn VaultRead) -> Outcome {
        if !self.auth.vault_keys.is_empty() && vault.locked() && !self.vault_skipped {
            self.pending = Some(Pending::VaultBeforeDial);
            return Outcome::step(Step::NeedVault);
        }
        Outcome::step(Step::Dial(self.build_dial_spec(vault)))
    }

    fn build_dial_spec(&self, vault: &dyn VaultRead) -> ConnectSpec {
        let mut dial = self.spec.clone();
        for name in &self.auth.vault_keys {
            let key = Key::SshKey { name: name.clone() };
            if let Some(openssh) = vault.lookup(&key) {
                dial.memory_keys.push(MemoryKey {
                    name: name.clone(),
                    openssh,
                });
            }
        }
        dial
    }

    /// Feeds the person's Yes/No answer to [`Step::ApproveCommand`].
    pub fn on_approval(&mut self, yes: bool, vault: &dyn VaultRead) -> Outcome {
        match self.pending.take() {
            Some(Pending::ApproveProxy(question)) => match self.approvals.answer(question, yes) {
                Some(_) => self.advance_pre_dial(vault),
                None => Outcome::step(Step::ProxyRefused),
            },
            Some(Pending::ApprovePasswordCommand(question, prompt)) => {
                match self.approvals.answer(question, yes) {
                    Some(command) => {
                        self.pending = Some(Pending::RunningCommand(prompt));
                        Outcome::step(Step::RunCommand(command))
                    }
                    None => self.on_prompt(prompt, vault),
                }
            }
            other => {
                self.pending = other;
                Outcome::step(Step::Done)
            }
        }
    }

    /// Decides what happens next when the SSH server asks `prompt`.
    pub fn on_prompt(&mut self, prompt: Prompt, vault: &dyn VaultRead) -> Outcome {
        let command = self.auth.password_command.as_deref();
        let facts = Facts {
            host: &self.spec.host,
            port: self.spec.port,
            command,
            approval: command.and_then(|c| self.approvals.ask(Purpose::Login, c)),
            vault_skipped: self.vault_skipped,
        };
        let next = self
            .ladder
            .next(&prompt, facts, |key| match vault.lookup(key) {
                Some(secret) => InVault::Secret(secret),
                None if vault.locked() => InVault::Locked,
                None => InVault::Nothing,
            });
        match next {
            Next::ApproveCommand(question) => {
                self.pending = Some(Pending::ApprovePasswordCommand(question.clone(), prompt));
                Outcome::step(Step::ApproveCommand(question))
            }
            Next::RunCommand(command) => {
                self.pending = Some(Pending::RunningCommand(prompt));
                Outcome::step(Step::RunCommand(command))
            }
            Next::FromVault(key, secret) => {
                let note = Note::FromVault(key);
                match crate::login::answer(prompt, secret) {
                    None => Outcome::step(Step::Done).with_note(note),
                    Some(other) => self.ask_user(other).with_note(note),
                }
            }
            Next::OpenVault => {
                self.pending = Some(Pending::VaultForPrompt(prompt));
                Outcome::step(Step::NeedVault)
            }
            Next::Ask { refused } => Outcome::step(Step::AskPrompt { prompt, refused }),
        }
    }

    /// Feeds the result of [`Step::RunCommand`].
    pub fn on_command_done(
        &mut self,
        result: Result<SecretString, pc::Failure>,
        vault: &dyn VaultRead,
    ) -> Outcome {
        let Some(Pending::RunningCommand(prompt)) = self.pending.take() else {
            return Outcome::step(Step::Done);
        };
        match result {
            Ok(secret) => {
                // Answered straight to the server, never through `typed`, so it is not offered
                // for saving in the vault.
                match crate::login::answer(prompt, secret) {
                    None => Outcome::step(Step::Done).with_note(Note::FromCommand),
                    Some(other) => self.on_prompt(other, vault).with_note(Note::FromCommand),
                }
            }
            Err(failure) => self
                .on_prompt(prompt, vault)
                .with_note(Note::CommandFailed(failure.line())),
        }
    }

    /// Feeds the first question of the unlock attempt after [`Step::NeedVault`].
    pub fn on_vault_opening(&mut self, opening: Opening, vault: &dyn VaultRead) -> Outcome {
        match opening {
            Opening::Open => self.resume_after_vault(true, false, vault),
            Opening::Ask(ask) => {
                let skippable = self.pending.as_ref().is_none_or(Pending::skippable_vault);
                Outcome::step(Step::AskVault { ask, skippable })
            }
        }
    }

    /// Feeds what the unlock attempt came to after [`Step::AskVault`].
    pub fn on_vault_tried(&mut self, tried: Tried, vault: &dyn VaultRead) -> Outcome {
        match tried {
            Tried::Opened => self.resume_after_vault(true, false, vault),
            Tried::Again { ask, message } => {
                let skippable = self.pending.as_ref().is_none_or(Pending::skippable_vault);
                Outcome::step(Step::AskVault { ask, skippable }).with_note(Note::Text(message))
            }
            Tried::Failed(message) => self
                .resume_after_vault(false, false, vault)
                .with_note(Note::Text(message)),
        }
    }

    /// The person pressed Enter on an empty PIN/passphrase field or cancelled [`Step::AskVault`].
    pub fn on_vault_skipped(&mut self, ask: VaultAsk, vault: &dyn VaultRead) -> Outcome {
        if let Some(ask) = declined(ask) {
            let skippable = self.pending.as_ref().is_none_or(Pending::skippable_vault);
            return Outcome::step(Step::AskVault { ask, skippable });
        }
        if matches!(
            self.pending,
            Some(Pending::VaultBeforeDial | Pending::VaultForPrompt(_))
        ) {
            self.vault_skipped = true;
        }
        self.resume_after_vault(false, true, vault)
    }

    fn resume_after_vault(
        &mut self,
        opened: bool,
        skipped: bool,
        vault: &dyn VaultRead,
    ) -> Outcome {
        match self.pending.take() {
            Some(Pending::VaultBeforeDial) => {
                Outcome::step(Step::Dial(self.build_dial_spec(vault)))
            }
            Some(Pending::VaultForPrompt(prompt)) => {
                if opened {
                    self.on_prompt(prompt, vault)
                } else {
                    self.ask_user(prompt)
                }
            }
            Some(Pending::VaultForSave(key, secret)) => {
                if opened {
                    Outcome::step(Step::StoreInVault { key, secret })
                } else if skipped {
                    Outcome::step(Step::Done).with_note(Note::Text("Not saved.".into()))
                } else {
                    Outcome::step(Step::Done)
                }
            }
            other => {
                self.pending = other;
                Outcome::step(Step::Done)
            }
        }
    }

    /// The server's question, put straight to the person without re-entering the ladder.
    fn ask_user(&mut self, prompt: Prompt) -> Outcome {
        let refused = self.ladder.ask(&prompt, &self.spec.host, self.spec.port);
        Outcome::step(Step::AskPrompt { prompt, refused })
    }

    /// Records the person's answer to [`Step::AskPrompt`] (`None` after Ctrl-C / cancel).
    pub fn on_prompt_answered(&mut self, answer: Option<SecretString>) {
        let non_empty = answer.filter(|s| !s.expose_secret().is_empty());
        self.ladder.answered(non_empty);
    }

    /// Called once the connection succeeds. Moves any secret the person typed into the save
    /// offer and returns whether one is ready to offer.
    pub fn on_connected(&mut self) -> bool {
        self.offer = self.ladder.take_typed();
        self.offer.is_some()
    }

    /// Human-readable description of the secret waiting to be saved ("the password for u@h").
    #[must_use]
    pub fn save_offer_description(&self) -> Option<String> {
        self.offer
            .as_ref()
            .map(|(key, _)| crate::login::describe(key))
    }

    /// Feeds the person's Yes/No answer to the save offer.
    pub fn answer_save_offer(&mut self, save: bool, vault: &dyn VaultRead) -> Outcome {
        let Some((key, secret)) = self.offer.take() else {
            return Outcome::step(Step::Done);
        };
        if !save {
            return Outcome::step(Step::Done);
        }
        if !vault.exists() {
            self.pending = Some(Pending::NewVaultPassphrase(key, secret));
            Outcome::step(Step::AskNewVaultPassphrase { repeat: false })
        } else if vault.locked() {
            self.pending = Some(Pending::VaultForSave(key, secret));
            Outcome::step(Step::NeedVault)
        } else {
            Outcome::step(Step::StoreInVault { key, secret })
        }
    }

    /// Feeds the person's typed passphrase for [`Step::AskNewVaultPassphrase`] (`None` or empty
    /// cancels saving).
    pub fn on_new_vault_passphrase(&mut self, typed: Option<SecretString>) -> Outcome {
        let typed = typed.filter(|s| !s.expose_secret().is_empty());
        match self.pending.take() {
            Some(Pending::NewVaultPassphrase(key, secret)) => match typed {
                Some(first) => {
                    self.pending = Some(Pending::RepeatVaultPassphrase(key, secret, first));
                    Outcome::step(Step::AskNewVaultPassphrase { repeat: true })
                }
                None => Outcome::step(Step::Done).with_note(Note::Text("Not saved.".into())),
            },
            Some(Pending::RepeatVaultPassphrase(key, secret, first)) => match typed {
                Some(again) if again.expose_secret() == first.expose_secret() => {
                    Outcome::step(Step::AdoptAndStore {
                        passphrase: first,
                        key,
                        secret,
                    })
                }
                Some(_) => Outcome::step(Step::Done)
                    .with_note(Note::Text("Passphrases differ; not saved.".into())),
                None => Outcome::step(Step::Done).with_note(Note::Text("Not saved.".into())),
            },
            other => {
                self.pending = other;
                Outcome::step(Step::Done)
            }
        }
    }
}

/// What the vault has for a question, as the caller found out.
enum InVault {
    Secret(SecretString),
    /// It may hold the answer but is shut.
    Locked,
    Nothing,
}

/// What the caller knows that the ladder must not look up itself.
#[derive(Debug)]
struct Facts<'a> {
    host: &'a str,
    port: u16,
    command: Option<&'a str>,
    /// The question to put before the command first runs; `None` once this Mac approved it.
    approval: Option<Question>,
    vault_skipped: bool,
}

/// What happens next for a question.
#[derive(Debug)]
enum Next {
    /// Ask whether the password command may run. Yes runs it; no goes on down the ladder.
    ApproveCommand(Question),
    RunCommand(String),
    FromVault(Key, SecretString),
    /// Ask to open the vault; the question is put again once it is open, or answered by the
    /// person if it stays shut.
    OpenVault,
    /// The person answers. `refused` when the same secret was asked for before.
    Ask {
        refused: bool,
    },
}

/// One connection's login memory.
#[derive(Default)]
struct Ladder {
    /// Entries already answered from the vault.
    tried: Vec<Key>,
    /// The password command already had its turn.
    command_tried: bool,
    /// Secrets the person was already asked for.
    asked: Vec<Key>,
    /// The entry the open question would answer.
    asking: Option<Key>,
    /// What the person typed for a question, offered for saving once connected.
    typed: Option<(Key, SecretString)>,
}

impl Ladder {
    /// Decides what happens next for `prompt`. `vault` is asked at most once, and only for an
    /// entry not yet answered from it.
    fn next(
        &mut self,
        prompt: &Prompt,
        facts: Facts<'_>,
        vault: impl FnOnce(&Key) -> InVault,
    ) -> Next {
        if matches!(prompt, Prompt::Password { .. }) {
            match pc::plan(facts.command, self.command_tried, facts.approval.is_none()) {
                pc::Step::Approve => {
                    if let Some(question) = facts.approval {
                        // Yes runs the command and no refuses it: either way the turn is spent.
                        self.command_tried = true;
                        return Next::ApproveCommand(question);
                    }
                }
                pc::Step::Run => {
                    if let Some(command) = facts.command {
                        self.command_tried = true;
                        return Next::RunCommand(command.to_owned());
                    }
                }
                pc::Step::Skip => {}
            }
        }
        let key = crate::login::key_for(prompt, facts.host, facts.port);
        if let Some(key) = key.filter(|k| !self.tried.contains(k)) {
            match vault(&key) {
                InVault::Secret(secret) => {
                    self.tried.push(key.clone());
                    return Next::FromVault(key, secret);
                }
                InVault::Locked if !facts.vault_skipped => return Next::OpenVault,
                InVault::Locked | InVault::Nothing => {}
            }
        }
        Next::Ask {
            refused: self.ask(prompt, facts.host, facts.port),
        }
    }

    /// The person is about to be asked `prompt`. Says whether the last answer to it was refused.
    fn ask(&mut self, prompt: &Prompt, host: &str, port: u16) -> bool {
        self.asking = crate::login::key_for(prompt, host, port);
        match &self.asking {
            Some(key) if self.asked.contains(key) => true,
            Some(key) => {
                self.asked.push(key.clone());
                false
            }
            None => false,
        }
    }

    /// The person answered the question put by [`Ladder::ask`]; `None` after Ctrl-C.
    fn answered(&mut self, answer: Option<SecretString>) {
        if let (Some(key), Some(secret)) = (self.asking.take(), answer) {
            self.typed = Some((key, secret));
        }
    }

    /// What was typed, to offer for saving. Secrets from the vault or a command never are here.
    fn take_typed(&mut self) -> Option<(Key, SecretString)> {
        self.typed.take()
    }

    /// A new connection starts from nothing.
    fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
#[path = "login_ladder_tests.rs"]
mod tests;
