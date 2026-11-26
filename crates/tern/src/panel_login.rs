//! A host panel's own connection, driving the shared [`LoginDriver`] and showing its questions
//! inside the panel card instead of a terminal. A changed host key is a hard stop here too: the
//! connection ends with the reason and nothing offers to go on.

use std::collections::VecDeque;

use gpui::{AppContext, Context, Entity, EventEmitter, Task};
use tern_ssh::oneshot::Sender;
use tern_ssh::{
    ChallengePrompt, ConnectSpec, Disconnect, Prompt, SecretString, SessionEvent, SessionHandle,
};
use tern_vault::{Key, Vault};

use crate::keeper::{Ask as VaultAsk, Keeper, Opening, Pending, Typed};
use crate::login_ladder::{self, KeeperVault, LoginDriver, Note, Outcome, Step as DriverStep};
use crate::password_command::{self as pc, Approvals, Auth};
use crate::platform::SshRuntime;
use crate::text_input::{InputColors, TextInput};

/// Where the login stands.
pub enum Step {
    Connecting,
    /// Waiting for the person.
    Asking(Question),
    Connected,
    /// Ended without a connection; retry starts over.
    Failed(String),
}

/// A question shown in the panel: some lines, and either a field or Yes and No.
pub struct Question {
    pub lines: Vec<String>,
    pub input: Option<Entity<TextInput>>,
    /// Buttons Yes and No instead of a field.
    pub yes_no: bool,
    /// Enter on an empty field skips (the vault passphrase).
    pub skippable: bool,
    kind: Kind,
}

enum Kind {
    HostKey(Option<Sender<bool>>),
    Secret(Option<Sender<Option<SecretString>>>),
    Challenge {
        pending: VecDeque<ChallengePrompt>,
        answers: Vec<SecretString>,
        reply: Option<Sender<Option<Vec<SecretString>>>>,
    },
    /// The vault passphrase or PIN, handled by [`LoginDriver`].
    Vault(VaultAsk),
    /// Run this command here? Handled by [`LoginDriver`].
    Approve,
    /// A first vault's passphrase, then again, handled by [`LoginDriver`].
    NewVault,
}

/// What a panel hears from its login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginEvent {
    Connected,
    /// The connection ended after it was up.
    Dropped(String),
}

pub struct PanelLogin {
    driver: LoginDriver,
    /// The connection is up, so a question asked now returns to [`Step::Connected`].
    up: bool,
    colors: InputColors,
    step: Step,
    handle: Option<SessionHandle>,
    note: Option<String>,
    _events: Task<()>,
}

impl EventEmitter<LoginEvent> for PanelLogin {}

impl PanelLogin {
    /// Starts connecting. Nothing is dialled before the saved ProxyCommand, if there is one, is
    /// approved on this Mac; the panel asks.
    pub fn start(
        spec: ConnectSpec,
        auth: Auth,
        colors: InputColors,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::start_with(spec, auth, Approvals::here(), colors, cx)
    }

    /// [`Self::start`] with the commands this Mac approved given, for tests.
    pub fn start_with(
        spec: ConnectSpec,
        auth: Auth,
        approvals: Approvals,
        colors: InputColors,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            driver: LoginDriver::new(spec, auth, approvals),
            up: false,
            colors,
            step: Step::Connecting,
            handle: None,
            note: None,
            _events: Task::ready(()),
        };
        this.begin(cx);
        this
    }

    pub fn step(&self) -> &Step {
        &self.step
    }

    /// The connection, once there is one.
    pub fn handle(&self) -> Option<SessionHandle> {
        self.handle.clone()
    }

    /// What the vault or command did, for the line under the panel ("Wrong vault passphrase.").
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// The panel moved on to another folder: what the login said is old news.
    pub fn clear_note(&mut self, cx: &mut Context<Self>) {
        if self.note.take().is_some() {
            cx.notify();
        }
    }

    /// The offer to save a typed password, once connected and while it stands.
    pub fn save_offer(&self) -> Option<String> {
        self.driver.save_offer_description()
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        self.step = Step::Connecting;
        self.up = false;
        self.note = None;
        let outcome = self.driver.pre_dial(&KeeperVault(cx));
        self.drive(outcome, cx);
    }

    /// What shows when nothing is being asked: connecting, or the connection up.
    fn between(&self) -> Step {
        if self.up {
            Step::Connected
        } else {
            Step::Connecting
        }
    }

    fn drive(&mut self, outcome: Outcome, cx: &mut Context<Self>) {
        for note in outcome.notes {
            self.note = Some(match note {
                Note::FromVault(key) => format!("{}.", crate::login::from_vault(&key)),
                Note::FromCommand => format!("{}.", crate::login::FROM_COMMAND),
                Note::CommandFailed(line) | Note::Text(line) => line,
            });
        }
        match outcome.step {
            DriverStep::Done => {}
            DriverStep::Dial(dial) => self.dial(dial, cx),
            DriverStep::ApproveCommand(question) => {
                let text = question.text();
                let line = text.trim().trim_end_matches("(yes/no)").trim_end();
                self.step = Step::Asking(Question {
                    lines: vec![line.to_owned()],
                    input: None,
                    yes_no: true,
                    skippable: false,
                    kind: Kind::Approve,
                });
            }
            DriverStep::RunCommand(command) => self.run_command(command, cx),
            DriverStep::NeedVault => self.need_vault(cx),
            DriverStep::AskVault { ask, skippable } => self.ask_vault(ask, skippable, cx),
            DriverStep::AskPrompt { prompt, refused } => self.put_question(prompt, refused, cx),
            DriverStep::ProxyRefused => {
                self.step = Step::Failed(
                    "Not connected: the proxy command was not run. Retry asks again.".into(),
                );
            }
            DriverStep::AskNewVaultPassphrase { repeat } => {
                let line = if repeat {
                    "Repeat vault passphrase"
                } else {
                    "New vault passphrase"
                };
                self.step = Step::Asking(Question {
                    lines: vec![line.to_owned()],
                    input: Some(self.field(true, cx)),
                    yes_no: false,
                    skippable: false,
                    kind: Kind::NewVault,
                });
            }
            DriverStep::AdoptAndStore {
                passphrase,
                key,
                secret,
            } => {
                Keeper::adopt(Vault::new(passphrase), cx);
                self.store(key, secret, cx);
            }
            DriverStep::StoreInVault { key, secret } => self.store(key, secret, cx),
        }
        cx.notify();
    }

    fn run_command(&mut self, command: String, cx: &mut Context<Self>) {
        self.step = self.between();
        self.note = None;
        let work = login_ladder::spawn_command(command, pc::TIMEOUT, cx.background_executor());
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |s, cx| {
                let outcome = s.driver.on_command_done(result, &KeeperVault(cx));
                s.drive(outcome, cx);
            });
        })
        .detach();
    }

    fn need_vault(&mut self, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let need = Keeper::need_vault(cx, (), move |opening, (), cx| {
            let _ = this.update(cx, |s, cx| s.vault_resolved(opening, cx));
        });
        match need {
            Pending::Waiting => {
                self.step = self.between();
                self.note = Some("Asking the Keychain…".into());
            }
            Pending::Now(opening, ()) => self.vault_resolved(opening, cx),
        }
    }

    fn vault_resolved(&mut self, opening: Opening, cx: &mut Context<Self>) {
        self.note = None;
        let outcome = self.driver.on_vault_opening(opening, &KeeperVault(cx));
        self.drive(outcome, cx);
    }

    fn ask_vault(&mut self, ask: VaultAsk, skippable: bool, cx: &mut Context<Self>) {
        let (title, skippable) = match (ask, skippable) {
            (VaultAsk::Pin, _) => ("Vault PIN (Enter to use the passphrase)", true),
            (VaultAsk::Passphrase, false) => ("Vault passphrase", false),
            (VaultAsk::Passphrase, true) => ("Vault passphrase (Enter to skip)", true),
        };
        self.step = Step::Asking(Question {
            lines: vec![title.to_owned()],
            input: Some(self.field(true, cx)),
            yes_no: false,
            skippable,
            kind: Kind::Vault(ask),
        });
    }

    fn store(&mut self, key: Key, secret: SecretString, cx: &mut Context<Self>) {
        let Some(task) = Keeper::store(key, secret, cx) else {
            self.note = Some("Not saved: the vault is locked.".into());
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                s.note = Some(match result {
                    Ok(()) => "Saved in the vault.".to_owned(),
                    Err(e) => format!("Could not save the vault: {e}"),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn dial(&mut self, dial: ConnectSpec, cx: &mut Context<Self>) {
        tracing::info!(host = %dial.host, port = dial.port, "panel_connect");
        let rt = SshRuntime::handle(cx);
        // No shell and no agent forwarding: the panel only needs the connection.
        let (handle, events) = tern_ssh::connect_files(dial, &rt);
        self.handle = Some(handle);
        // The connection may outlive this login (a copy still using it): its events are read
        // on the runtime until it ends, and passed on only while somebody listens.
        let (tx, forwarded) = async_channel::bounded(64);
        rt.spawn(async move {
            while let Ok(event) = events.recv().await {
                let last = matches!(event, SessionEvent::Closed { .. });
                if !tx.is_closed() {
                    let _ = tx.send(event).await;
                }
                if last {
                    break;
                }
            }
        });
        self._events = cx.spawn(async move |this, cx| {
            while let Ok(event) = forwarded.recv().await {
                if this.update(cx, |s, cx| s.on_event(event, cx)).is_err() {
                    break;
                }
            }
        });
    }

    fn on_event(&mut self, event: SessionEvent, cx: &mut Context<Self>) {
        match event {
            SessionEvent::Data(_) | SessionEvent::Latency(_) => {}
            SessionEvent::Prompt(prompt) => {
                let outcome = self.driver.on_prompt(prompt, &KeeperVault(cx));
                self.drive(outcome, cx);
            }
            SessionEvent::Connected => {
                self.step = Step::Connected;
                self.up = true;
                self.driver.on_connected();
                cx.emit(LoginEvent::Connected);
                cx.notify();
            }
            SessionEvent::Closed {
                error,
                exit_status,
                reason,
            } => {
                let why = closed_reason(error, exit_status, &reason, self.driver.spec());
                self.handle = None;
                self.driver.abort_pending();
                let was_up = std::mem::replace(&mut self.up, false);
                if was_up {
                    self.step = Step::Failed(why.clone());
                    cx.emit(LoginEvent::Dropped(why));
                } else {
                    self.step = Step::Failed(why);
                }
                cx.notify();
            }
        }
    }

    fn field(&self, masked: bool, cx: &mut Context<Self>) -> Entity<TextInput> {
        let colors = self.colors;
        let input = cx.new(|cx| TextInput::new("", masked, colors, cx));
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        input
    }

    fn put_question(&mut self, prompt: Prompt, refused: bool, cx: &mut Context<Self>) {
        let mut lines = Vec::new();
        if refused {
            lines.push("Permission denied, please try again.".to_owned());
        }
        let question = match prompt {
            Prompt::Password { user, host, reply } => {
                lines.push(format!("{user}@{host}'s password"));
                self.secret_question(lines, reply, cx)
            }
            Prompt::KeyPassphrase { path, reply } => {
                lines.push(format!("Passphrase for key '{}'", path.display()));
                self.secret_question(lines, reply, cx)
            }
            Prompt::UnknownHostKey {
                host,
                port,
                algorithm,
                fingerprint_sha256,
                reply,
            } => Question {
                lines: vec![
                    format!("The authenticity of host '{host}:{port}' can't be established."),
                    format!("{algorithm} key fingerprint is {fingerprint_sha256}."),
                    "Continue connecting?".to_owned(),
                ],
                input: None,
                yes_no: true,
                skippable: false,
                kind: Kind::HostKey(Some(reply)),
            },
            Prompt::Challenge {
                name,
                instructions,
                prompts,
                reply,
            } => {
                let mut pending: VecDeque<_> = prompts.into();
                let mut head: Vec<String> = [name, instructions]
                    .into_iter()
                    .filter(|l| !l.is_empty())
                    .collect();
                let first = pending.pop_front();
                let echo = first.as_ref().is_some_and(|p| p.echo);
                head.extend(first.map(|p| p.text));
                Question {
                    lines: head,
                    input: Some(self.field(!echo, cx)),
                    yes_no: false,
                    skippable: false,
                    kind: Kind::Challenge {
                        pending,
                        answers: Vec::new(),
                        reply: Some(reply),
                    },
                }
            }
        };
        self.step = Step::Asking(question);
    }

    fn secret_question(
        &self,
        lines: Vec<String>,
        reply: Sender<Option<SecretString>>,
        cx: &mut Context<Self>,
    ) -> Question {
        Question {
            lines,
            input: Some(self.field(true, cx)),
            yes_no: false,
            skippable: false,
            kind: Kind::Secret(Some(reply)),
        }
    }

    /// Enter in the field.
    pub fn submit(&mut self, cx: &mut Context<Self>) {
        let Step::Asking(question) = &mut self.step else {
            return;
        };
        let typed = question
            .input
            .as_ref()
            .map(|i| i.read(cx).text().to_owned())
            .unwrap_or_default();
        let skippable = question.skippable;
        match &mut question.kind {
            Kind::Secret(reply) => {
                let secret = SecretString::from(typed);
                self.driver.on_prompt_answered(Some(secret.clone()));
                let reply = reply.take();
                self.step = Step::Connecting;
                if let Some(reply) = reply {
                    let _ = reply.send(Some(secret));
                }
                cx.notify();
            }
            Kind::Challenge {
                pending,
                answers,
                reply,
            } => {
                answers.push(SecretString::from(typed));
                if let Some(next) = pending.pop_front() {
                    question.lines = vec![next.text];
                    if let Some(input) = &question.input {
                        input.update(cx, |i, cx| i.set_text("", cx));
                    }
                } else {
                    let all = std::mem::take(answers);
                    let reply = reply.take();
                    self.step = Step::Connecting;
                    if let Some(reply) = reply {
                        let _ = reply.send(Some(all));
                    }
                }
                cx.notify();
            }
            Kind::NewVault => {
                self.step = self.between();
                let outcome = self
                    .driver
                    .on_new_vault_passphrase(Some(SecretString::from(typed)));
                self.drive(outcome, cx);
            }
            Kind::Vault(ask) => {
                let ask = *ask;
                self.step = self.between();
                if typed.is_empty() && skippable {
                    let outcome = self.driver.on_vault_skipped(ask, &KeeperVault(cx));
                    return self.drive(outcome, cx);
                }
                let typed = match ask {
                    VaultAsk::Pin => Typed::Pin(typed),
                    VaultAsk::Passphrase => Typed::Passphrase(SecretString::from(typed)),
                };
                self.note = Some("Unlocking the vault…".into());
                let work = Keeper::try_unlock(typed, cx);
                cx.spawn(async move |this, cx| {
                    let tried = work.await;
                    let _ = this.update(cx, |s, cx| {
                        s.note = None;
                        let outcome = s.driver.on_vault_tried(tried, &KeeperVault(cx));
                        s.drive(outcome, cx);
                    });
                })
                .detach();
                cx.notify();
            }
            Kind::HostKey(_) | Kind::Approve => {}
        }
    }

    /// Yes or No to the host key, or to running a command.
    pub fn answer_yes(&mut self, yes: bool, cx: &mut Context<Self>) {
        let Step::Asking(question) = &mut self.step else {
            return;
        };
        match &mut question.kind {
            Kind::HostKey(reply) => {
                let reply = reply.take();
                self.step = Step::Connecting;
                if let Some(reply) = reply {
                    let _ = reply.send(yes);
                }
                cx.notify();
            }
            Kind::Approve => {
                self.step = self.between();
                let outcome = self.driver.on_approval(yes, &KeeperVault(cx));
                self.drive(outcome, cx);
            }
            _ => {}
        }
    }

    /// Escape or Cancel: refuses whatever is asked, which ends the connection.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        let up = self.between();
        match std::mem::replace(&mut self.step, Step::Connecting) {
            Step::Asking(Question { kind, .. }) => match kind {
                Kind::HostKey(Some(reply)) => {
                    let _ = reply.send(false);
                    cx.notify();
                }
                Kind::Secret(Some(reply)) => {
                    self.driver.on_prompt_answered(None);
                    let _ = reply.send(None);
                    cx.notify();
                }
                Kind::Challenge {
                    reply: Some(reply), ..
                } => {
                    let _ = reply.send(None);
                    cx.notify();
                }
                Kind::Vault(ask) => {
                    self.step = up;
                    let outcome = self.driver.on_vault_skipped(ask, &KeeperVault(cx));
                    self.drive(outcome, cx);
                }
                Kind::Approve => {
                    self.step = up;
                    let outcome = self.driver.on_approval(false, &KeeperVault(cx));
                    self.drive(outcome, cx);
                }
                Kind::NewVault => {
                    self.step = up;
                    let outcome = self.driver.on_new_vault_passphrase(None);
                    self.drive(outcome, cx);
                }
                _ => cx.notify(),
            },
            other => {
                self.step = other;
                cx.notify();
            }
        }
    }

    /// Start over after a failure.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        if matches!(self.step, Step::Failed(_)) {
            self.handle = None;
            self.begin(cx);
        }
    }

    /// "Save it" or "Not now" to the offer.
    pub fn answer_offer(&mut self, save: bool, cx: &mut Context<Self>) {
        let outcome = self.driver.answer_save_offer(save, &KeeperVault(cx));
        self.drive(outcome, cx);
    }
}

/// Why a login ended, in the panel's words. A changed host key says how to forget the old
/// one and leaves that to the person.
fn closed_reason(
    error: Option<String>,
    exit_status: Option<u32>,
    reason: &Disconnect,
    spec: &ConnectSpec,
) -> String {
    let base = match (error, exit_status) {
        (Some(e), _) => e,
        (None, Some(code)) => format!("exit status {code}"),
        (None, None) => "the host closed the session".into(),
    };
    match reason {
        Disconnect::HostKeyChanged { hop } => {
            let (host, port) = hop
                .as_ref()
                .map_or((spec.host.as_str(), spec.port), |(h, p)| (h.as_str(), *p));
            let target = if port == 22 {
                host.to_owned()
            } else {
                format!("'[{host}]:{port}'")
            };
            format!(
                "{base}. If the host was reinstalled, run ssh-keygen -R {target} and try again."
            )
        }
        _ => base,
    }
}

#[cfg(test)]
#[path = "panel_login_tests.rs"]
mod tests;
