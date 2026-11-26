//! The vault and password-command side of logging in for a [`Session`], driven by the shared
//! [`LoginDriver`]. Post-login password Fill (`session_actions.rs`) also borrows the terminal's
//! inline question/vault helpers here.

use std::time::{Duration, Instant};

use gpui::Context;
use tern_ssh::{ConnectSpec, ExposeSecret, Prompt, SecretString};
use tern_vault::{Key, Vault};

use super::Session;
use crate::keeper::{Ask, Keeper, Opening, Pending, Tried, Typed};
use crate::login::Login;
use crate::login_ladder::{self, KeeperVault, Note, Outcome, Step};
use crate::password_command::{self as pc, Question};

const QUIET: Duration = Duration::from_millis(500);
const QUIET_MAX: Duration = Duration::from_secs(3);

/// A question tern is asking inside the terminal for itself, and how to route its answer.
pub(super) enum Flow {
    /// "Run `…` on this Mac? (yes/no)" for a ProxyCommand or login password command.
    Approve,
    /// "Vault PIN …" or "Vault passphrase …" for a login step or save offer.
    Vault(Ask),
    /// "Save … in tern's vault? (yes/no)".
    OfferSave,
    /// "New vault passphrase: " or "Repeat vault passphrase: ".
    NewVault,
    /// Post-login Fill approval (`sudo` or login password command).
    FillApprove(Question, u64),
    /// Post-login Fill vault unlock (`sudo` password from vault).
    FillVault(Ask, u64),
}

impl Session {
    pub(super) fn on_prompt(&mut self, prompt: Prompt, cx: &mut Context<Self>) {
        let outcome = self.link.driver.on_prompt(prompt, &KeeperVault(cx));
        self.drive_login(outcome, cx);
    }

    pub(super) fn drive_login(&mut self, outcome: Outcome, cx: &mut Context<Self>) {
        for note in outcome.notes {
            match note {
                Note::FromVault(key) => {
                    self.show(
                        format!("\x1b[2m[{}]\x1b[0m\r\n", crate::login::from_vault(&key))
                            .as_bytes(),
                        cx,
                    );
                }
                Note::FromCommand => {
                    self.show(
                        format!("\x1b[2m[{}]\x1b[0m\r\n", crate::login::FROM_COMMAND).as_bytes(),
                        cx,
                    );
                }
                Note::CommandFailed(line) | Note::Text(line) => self.note(&line, cx),
            }
        }
        match outcome.step {
            Step::Done => {}
            Step::Dial(spec) => self.dial(spec, cx),
            Step::ApproveCommand(question) => {
                let text = question.text();
                self.ask_local(&text, true, Flow::Approve, cx);
            }
            Step::RunCommand(command) => self.run_login_command(command, cx),
            Step::NeedVault => self.need_vault_for_login(cx),
            Step::AskVault { ask, skippable } => self.ask_vault_for_login(ask, skippable, cx),
            Step::AskPrompt { prompt, refused } => self.put_question(prompt, refused, cx),
            Step::ProxyRefused => {
                self.note(
                    "Not connected: the proxy command was not run. Enter asks again.",
                    cx,
                );
                self.life.stop();
                cx.notify();
            }
            Step::AskNewVaultPassphrase { repeat } => {
                let text = if repeat {
                    "Repeat vault passphrase: "
                } else {
                    "New vault passphrase: "
                };
                self.ask_local(text, false, Flow::NewVault, cx);
            }
            Step::AdoptAndStore {
                passphrase,
                key,
                secret,
            } => {
                Keeper::adopt(Vault::new(passphrase), cx);
                self.store(key, secret, cx);
            }
            Step::StoreInVault { key, secret } => self.store(key, secret, cx),
        }
        self.release_held(cx);
    }

    fn dial(&mut self, dial: ConnectSpec, cx: &mut Context<Self>) {
        self._session_events = Self::start(&mut self.link, dial, self.size, cx);
    }

    fn run_login_command(&mut self, command: String, cx: &mut Context<Self>) {
        let work = login_ladder::spawn_command(command, pc::TIMEOUT, cx.background_executor());
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |s, cx| {
                let outcome = s.link.driver.on_command_done(result, &KeeperVault(cx));
                s.drive_login(outcome, cx);
            });
        })
        .detach();
    }

    fn need_vault_for_login(&mut self, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let need = Keeper::need_vault(cx, (), move |opening, (), cx| {
            let _ = this.update(cx, |s, cx| s.login_keychain_resolved(opening, cx));
        });
        match need {
            Pending::Waiting => {
                self.attempt.vault_busy = true;
                self.note("Asking the Keychain…", cx);
            }
            Pending::Now(opening, ()) => self.login_keychain_resolved(opening, cx),
        }
    }

    fn login_keychain_resolved(&mut self, opening: Opening, cx: &mut Context<Self>) {
        self.attempt.vault_busy = false;
        let outcome = self.link.driver.on_vault_opening(opening, &KeeperVault(cx));
        self.drive_login(outcome, cx);
    }

    fn ask_vault_for_login(&mut self, ask: Ask, skippable: bool, cx: &mut Context<Self>) {
        let text = match (ask, skippable) {
            (Ask::Pin, _) => "Vault PIN (Enter to use the passphrase): ",
            (Ask::Passphrase, false) => "Vault passphrase: ",
            (Ask::Passphrase, true) => "Vault passphrase (Enter to skip): ",
        };
        self.ask_local(text, false, Flow::Vault(ask), cx);
    }

    /// Opens the vault for a post-login Fill (`session_actions.rs`).
    pub(super) fn ask_unlock_for_fill(&mut self, seq: u64, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let need = Keeper::need_vault(cx, seq, move |opening, seq, cx| {
            let _ = this.update(cx, |s, cx| s.fill_keychain_resolved(opening, seq, cx));
        });
        match need {
            Pending::Waiting => {
                self.attempt.vault_busy = true;
                self.note("Asking the Keychain…", cx);
            }
            Pending::Now(opening, seq) => self.fill_keychain_resolved(opening, seq, cx),
        }
    }

    fn fill_keychain_resolved(&mut self, opening: Opening, seq: u64, cx: &mut Context<Self>) {
        self.attempt.vault_busy = false;
        match opening {
            Opening::Open => {
                self.fill_now(seq, cx);
                self.release_held(cx);
            }
            Opening::Ask(ask) => self.ask_fill_vault(ask, seq, cx),
        }
    }

    fn ask_fill_vault(&mut self, ask: Ask, seq: u64, cx: &mut Context<Self>) {
        // A fill asks in the middle of the remote's own prompt line: start on a fresh line.
        let text = match ask {
            Ask::Pin => "\r\nVault PIN (Enter to use the passphrase): ",
            Ask::Passphrase => "\r\nVault passphrase (Enter to skip): ",
        };
        self.ask_local(text, false, Flow::FillVault(ask, seq), cx);
    }

    pub(super) fn ask_fill_approval(
        &mut self,
        question: Question,
        seq: u64,
        cx: &mut Context<Self>,
    ) {
        let text = question.text();
        self.ask_local(&text, true, Flow::FillApprove(question, seq), cx);
    }

    fn put_question(&mut self, prompt: Prompt, refused: bool, cx: &mut Context<Self>) {
        // Asked again for the same secret means the last answer was refused; say so as
        // OpenSSH does, or a retry looks like the same prompt shown twice.
        if refused {
            self.show(b"Permission denied, please try again.\r\n", cx);
        }
        let (login, question) = Login::start(prompt);
        self.attempt.login = Some(login);
        self.show(&question, cx);
        // The tab, sidebar and status dots read `dot`; a session nobody is drawing would
        // otherwise keep the connecting dot (with Reduce Motion nothing else redraws it).
        cx.notify();
    }

    pub(super) fn ask_local(&mut self, text: &str, echo: bool, flow: Flow, cx: &mut Context<Self>) {
        let (login, question) = Login::ask(text, echo);
        self.attempt.login = Some(login);
        self.attempt.flow = Some(flow);
        self.show(&question, cx);
        cx.notify();
    }

    /// Asks to save a typed secret once the remote has been quiet for [`QUIET`] (at most
    /// [`QUIET_MAX`] after login), so the question does not land inside the login banner.
    pub(super) fn offer_save(&mut self, cx: &mut Context<Self>) {
        let started = Instant::now();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(QUIET / 2).await;
                let quiet = this
                    .update(cx, |s, _| s.last_output.elapsed() >= QUIET)
                    .unwrap_or(true);
                if quiet || started.elapsed() >= QUIET_MAX {
                    break;
                }
            }
            let _ = this.update(cx, |s, cx| {
                if s.attempt.login.is_some() || s.life.status() != super::Status::Connected {
                    return;
                }
                if let Some(desc) = s.link.driver.save_offer_description() {
                    let lead = if s.ends_line { "" } else { "\r\n" };
                    let text = format!("{lead}Save {desc} in tern's vault? (yes/no) ");
                    s.ask_local(&text, true, Flow::OfferSave, cx);
                }
            });
        })
        .detach();
    }

    /// A question finished; `answer` is what was typed, `None` after Ctrl-C.
    pub(super) fn answered(&mut self, answer: Option<SecretString>, cx: &mut Context<Self>) {
        let Some(flow) = self.attempt.flow.take() else {
            self.link.driver.on_prompt_answered(answer);
            return;
        };
        let typed = answer.filter(|a| !a.expose_secret().is_empty());
        match flow {
            Flow::Approve => {
                let yes = crate::login::is_yes(typed.as_ref());
                let outcome = self.link.driver.on_approval(yes, &KeeperVault(cx));
                self.drive_login(outcome, cx);
            }
            Flow::Vault(ask) => match typed {
                Some(secret) => {
                    let typed = match ask {
                        Ask::Pin => Typed::Pin(secret.expose_secret().to_owned()),
                        Ask::Passphrase => Typed::Passphrase(secret),
                    };
                    self.unlock_for_login(typed, cx);
                }
                None => {
                    let outcome = self.link.driver.on_vault_skipped(ask, &KeeperVault(cx));
                    self.drive_login(outcome, cx);
                }
            },
            Flow::OfferSave => {
                let save = crate::login::is_yes(typed.as_ref());
                let outcome = self.link.driver.answer_save_offer(save, &KeeperVault(cx));
                self.drive_login(outcome, cx);
            }
            Flow::NewVault => {
                let outcome = self.link.driver.on_new_vault_passphrase(typed);
                self.drive_login(outcome, cx);
            }
            Flow::FillApprove(question, seq) => {
                let yes = crate::login::is_yes(typed.as_ref());
                match self.link.driver.approvals_mut().answer(question, yes) {
                    Some(command) => self.run_fill_command(command, seq, cx),
                    None => self.note("Not run.", cx),
                }
            }
            Flow::FillVault(ask, seq) => match typed {
                Some(secret) => {
                    let typed = match ask {
                        Ask::Pin => Typed::Pin(secret.expose_secret().to_owned()),
                        Ask::Passphrase => Typed::Passphrase(secret),
                    };
                    self.unlock_for_fill(typed, seq, cx);
                }
                None if ask == Ask::Pin => self.ask_fill_vault(Ask::Passphrase, seq, cx),
                None => self.note("Not filled.", cx),
            },
        }
    }

    fn unlock_for_login(&mut self, typed: Typed, cx: &mut Context<Self>) {
        self.attempt.vault_busy = true;
        self.note("Unlocking the vault…", cx);
        let work = Keeper::try_unlock(typed, cx);
        cx.spawn(async move |this, cx| {
            let tried = work.await;
            let _ = this.update(cx, |s, cx| {
                s.attempt.vault_busy = false;
                let outcome = s.link.driver.on_vault_tried(tried, &KeeperVault(cx));
                s.drive_login(outcome, cx);
            });
        })
        .detach();
    }

    fn unlock_for_fill(&mut self, typed: Typed, seq: u64, cx: &mut Context<Self>) {
        self.attempt.vault_busy = true;
        self.note("Unlocking the vault…", cx);
        let work = Keeper::try_unlock(typed, cx);
        cx.spawn(async move |this, cx| {
            let tried = work.await;
            let _ = this.update(cx, |s, cx| {
                s.attempt.vault_busy = false;
                match tried {
                    Tried::Opened => s.fill_now(seq, cx),
                    Tried::Again { ask, message } => {
                        s.note(&message, cx);
                        return s.ask_fill_vault(ask, seq, cx);
                    }
                    Tried::Failed(message) => s.note(&message, cx),
                }
                s.release_held(cx);
            });
        })
        .detach();
    }

    /// Stores a secret in the open vault and writes it off the UI thread, in order with every
    /// other write; the vault stays open for the other tabs meanwhile.
    fn store(&mut self, key: Key, secret: SecretString, cx: &mut Context<Self>) {
        let Some(task) = Keeper::store(key, secret, cx) else {
            return self.note("Not saved: the vault is locked.", cx);
        };
        self.attempt.vault_busy = true;
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                match result {
                    Ok(()) => s.note("Saved in the vault.", cx),
                    Err(e) => {
                        tracing::warn!(error = %e, "vault_save_failed");
                        s.note(&format!("Could not save the vault: {e}"), cx);
                    }
                }
                s.attempt.vault_busy = false;
                s.release_held(cx);
            });
        })
        .detach();
    }

    pub(super) fn note(&self, text: &str, cx: &mut Context<Self>) {
        self.show(format!("\x1b[2m{text}\x1b[0m\r\n").as_bytes(), cx);
    }
}
