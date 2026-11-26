//! Strict headless **Login ladder** over isolated non-PTY [`tern_ssh::exec_stream`] (ADR 0003).
//!
//! Adapter over [`LoginDriver`] that declines every human-interaction [`Step`] with a structured
//! [`AgentErrorCode::UserActionRequired`] and [`UserActionReason`]. Succeeds silently with an
//! already-open vault (`KeeperVault`), already-approved `password_command` or `ProxyCommand`,
//! `ssh-agent`, or unencrypted key files. Never calls `Keeper::need_vault`.

use std::time::Instant;

use gpui::AsyncApp;
use tern_ssh::{
    ConnectSpec, ExecCancel, ExecError, ExecStreamEvent, ExecStreamOptions, ExecStreamResult,
    ExecTimeoutPhase, Prompt,
};

use super::protocol::{AgentError, AgentErrorCode, TimeoutPhase, UserActionReason};
use crate::login_ladder::{self, KeeperVault, LoginDriver, Note, Outcome, Step};
use crate::password_command::{self as pc, Approvals, Auth, Purpose};
use crate::platform::SshRuntime;

/// Inputs for one isolated, headless SSH `exec_stream` call on a Saved connection.
#[derive(Debug)]
pub struct HeadlessExec {
    pub spec: ConnectSpec,
    pub auth: Auth,
    pub approvals: Approvals,
    pub command: String,
    pub options: ExecStreamOptions,
}

/// Maps any human-interaction [`Step`] to a fail-closed [`AgentError`].
fn decline_step(step: Step, pre_dial: bool) -> AgentError {
    match step {
        Step::ApproveCommand(q) => {
            let msg = match q.purpose() {
                Purpose::Proxy => {
                    "proxy command requires approval in tern before agents can use this host"
                }
                Purpose::Login | Purpose::Fill => {
                    "password command requires approval in tern before agents can use this host"
                }
            };
            AgentError::user_action_required(UserActionReason::CommandApprovalRequired, msg)
        }
        Step::NeedVault | Step::AskVault { .. } => {
            let msg = if pre_dial {
                "unlock the tern vault to use this host's saved ssh key"
            } else {
                "unlock the tern vault to authenticate this host"
            };
            AgentError::user_action_required(UserActionReason::VaultLocked, msg)
        }
        Step::AskPrompt { prompt, .. } => match prompt {
            Prompt::UnknownHostKey { host, port, .. } => AgentError::user_action_required(
                UserActionReason::UnknownHostKey,
                format!(
                    "host key for {host}:{port} is not in known_hosts; connect interactively in tern first"
                ),
            ),
            Prompt::Challenge { .. } => AgentError::user_action_required(
                UserActionReason::InteractiveAuthRequired,
                "host requires interactive 2fa challenge; agents cannot answer interactive prompts",
            ),
            Prompt::Password { .. } | Prompt::KeyPassphrase { .. } => {
                AgentError::user_action_required(
                    UserActionReason::InteractiveAuthRequired,
                    "host requires interactive authentication; configure a key, vault entry, or approved password command in tern",
                )
            }
        },
        Step::ProxyRefused => AgentError::user_action_required(
            UserActionReason::CommandApprovalRequired,
            "proxy command requires approval in tern before agents can use this host",
        ),
        Step::Done
        | Step::Dial(_)
        | Step::RunCommand(_)
        | Step::AskNewVaultPassphrase { .. }
        | Step::AdoptAndStore { .. }
        | Step::StoreInVault { .. } => AgentError::new(
            AgentErrorCode::SshError,
            "unexpected login step in headless execution",
        ),
    }
}

/// Runs an isolated SSH `exec_stream` headlessly, invoking `on_stdout` and `on_stderr` as each
/// raw chunk arrives from the remote command.
///
/// Calls `on_dispatched` with the [`ExecCancel`] handle at the moment `tern_ssh::exec_stream` is
/// spawned so callers can distinguish pre-dispatch cancellation from post-dispatch disconnect
/// (`unknown_outcome`).
///
/// # Errors
/// Returns [`AgentError`] with:
/// - [`AgentErrorCode::UserActionRequired`] and a specific [`UserActionReason`] when human
///   interaction (vault unlock, command approval, host-key trust, password, or 2FA) is required;
/// - [`AgentErrorCode::TimedOut`] when the wall-clock timeout expires;
/// - [`AgentErrorCode::SshError`] on changed host key (hard stop), authentication rejection,
///   exec refusal, or transport error.
pub async fn run_stream<FOut, FutOut, FErr, FutErr>(
    req: HeadlessExec,
    on_dispatched: impl FnOnce(ExecCancel),
    mut on_stdout: FOut,
    mut on_stderr: FErr,
    cx: &mut AsyncApp,
) -> Result<ExecStreamResult, AgentError>
where
    FOut: FnMut(Vec<u8>) -> FutOut,
    FutOut: std::future::Future<Output = ()>,
    FErr: FnMut(Vec<u8>) -> FutErr,
    FutErr: std::future::Future<Output = ()>,
{
    let HeadlessExec {
        spec,
        auth,
        approvals,
        command,
        options,
    } = req;
    let mut driver = LoginDriver::new(spec, auth, approvals);

    // Pre-dial through the driver using read-only KeeperVault (NEVER Keeper::need_vault).
    let mut dial_spec = match cx.update(|cx| driver.pre_dial(&KeeperVault(cx))).step {
        Step::Dial(spec) => spec,
        other => return Err(decline_step(other, true)),
    };
    // Enforce isolation defensively (ADR 0003).
    dial_spec.forward_agent = false;
    dial_spec.forwards.clear();

    let deadline = options.effective_timeout().map(|t| Instant::now() + t);
    let rt = cx.update(|cx| SshRuntime::handle(cx));

    let mut stream = tern_ssh::exec_stream(dial_spec, command, options, &rt);
    on_dispatched(stream.cancel_handle());

    let mut prompt_failure: Option<AgentError> = None;

    while let Some(event) = stream.next().await {
        match event {
            ExecStreamEvent::Prompt(prompt) => {
                // Keep only the latest prompt failure; if a later prompt succeeds (returns None),
                // clear any earlier skipped-key failure so it cannot leak into later outcomes.
                let outcome = cx.update(|cx| driver.on_prompt(prompt, &KeeperVault(cx)));
                prompt_failure = drive_headless(&mut driver, outcome, deadline, cx).await;
            }
            ExecStreamEvent::Stdout(bytes) => on_stdout(bytes).await,
            ExecStreamEvent::Stderr(bytes) => on_stderr(bytes).await,
            ExecStreamEvent::Finished(result) => {
                return match result {
                    Ok(done) => Ok(done),
                    Err(exec_err) => Err(resolve_exec_error(&exec_err, prompt_failure)),
                };
            }
        }
    }

    Err(AgentError::new(
        AgentErrorCode::SshError,
        "ssh exec stream ended unexpectedly",
    ))
}

async fn drive_headless(
    driver: &mut LoginDriver,
    mut outcome: Outcome,
    deadline: Option<Instant>,
    cx: &mut AsyncApp,
) -> Option<AgentError> {
    loop {
        for note in outcome.notes {
            if let Note::CommandFailed(line) = note {
                tracing::warn!(error = %line, "agent_password_command_failed");
            }
        }
        match outcome.step {
            Step::Done => return None,
            Step::RunCommand(cmd) => {
                let cmd_timeout = match deadline {
                    Some(deadline) => {
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        if remaining.is_zero() {
                            driver.clear_pending();
                            return Some(AgentError::timed_out(
                                TimeoutPhase::NotDispatched,
                                "command timed out before password command ran",
                            ));
                        }
                        remaining.min(pc::TIMEOUT)
                    }
                    None => pc::TIMEOUT,
                };
                let res =
                    login_ladder::spawn_command(cmd, cmd_timeout, cx.background_executor()).await;
                outcome = cx.update(|cx| driver.on_command_done(res, &KeeperVault(cx)));
            }
            other => {
                driver.clear_pending();
                return Some(decline_step(other, false));
            }
        }
    }
}

/// Only consults `prompt_failure` when `exec_err` itself is an authentication or unknown-host-key
/// error so a declined passphrase for a skipped key can never mask `Timeout`, `HostKeyChanged`,
/// `Cancelled`, `Refused`, or transport errors.
fn resolve_exec_error(exec_err: &ExecError, prompt_failure: Option<AgentError>) -> AgentError {
    match exec_err {
        ExecError::InteractiveAuthRequired { .. }
        | ExecError::AuthFailed { .. }
        | ExecError::UnknownHostKey { .. } => {
            prompt_failure.unwrap_or_else(|| map_exec_error(exec_err))
        }
        ExecError::HostKeyChanged { .. }
        | ExecError::Timeout { .. }
        | ExecError::Cancelled
        | ExecError::Refused
        | ExecError::Ssh(_) => map_exec_error(exec_err),
    }
}

fn map_exec_error(err: &ExecError) -> AgentError {
    match err {
        ExecError::UnknownHostKey { .. } => {
            AgentError::user_action_required(UserActionReason::UnknownHostKey, err.to_string())
        }
        ExecError::InteractiveAuthRequired { .. } => AgentError::user_action_required(
            UserActionReason::InteractiveAuthRequired,
            err.to_string(),
        ),
        ExecError::Timeout { phase, partial, .. } => {
            let phase = match phase {
                ExecTimeoutPhase::NotDispatched => TimeoutPhase::NotDispatched,
                ExecTimeoutPhase::DispatchUncertain => TimeoutPhase::DispatchUncertain,
                ExecTimeoutPhase::Running => TimeoutPhase::Running,
            };
            AgentError::timed_out(phase, err.to_string()).with_partial_output(
                String::from_utf8_lossy(&partial.stdout).into_owned(),
                String::from_utf8_lossy(&partial.stderr).into_owned(),
                partial.stdout_truncated,
                partial.stderr_truncated,
            )
        }
        ExecError::HostKeyChanged { .. }
        | ExecError::AuthFailed { .. }
        | ExecError::Refused
        | ExecError::Ssh(_)
        | ExecError::Cancelled => AgentError::new(AgentErrorCode::SshError, err.to_string()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use tern_ssh::oneshot;

    use super::*;

    #[test]
    fn decline_step_maps_every_interactive_step_to_expected_user_action_reason() {
        let approvals = Approvals::in_dir(None);

        let proxy_q = approvals.ask(Purpose::Proxy, "ssh -W %h:%p jump").unwrap();
        let err = decline_step(Step::ApproveCommand(proxy_q), true);
        assert_eq!(err.error, AgentErrorCode::UserActionRequired);
        assert_eq!(err.reason, Some(UserActionReason::CommandApprovalRequired));
        assert!(err.message.contains("proxy command"));

        let login_q = approvals.ask(Purpose::Login, "pass host").unwrap();
        let err = decline_step(Step::ApproveCommand(login_q), false);
        assert_eq!(err.reason, Some(UserActionReason::CommandApprovalRequired));
        assert!(err.message.contains("password command"));

        let err = decline_step(Step::NeedVault, true);
        assert_eq!(err.reason, Some(UserActionReason::VaultLocked));
        assert!(err.message.contains("saved ssh key"));

        let err = decline_step(Step::NeedVault, false);
        assert_eq!(err.reason, Some(UserActionReason::VaultLocked));

        let (tx, _) = oneshot::channel();
        let err = decline_step(
            Step::AskPrompt {
                prompt: Prompt::UnknownHostKey {
                    host: "prod".into(),
                    port: 2222,
                    algorithm: "ssh-ed25519".into(),
                    fingerprint_sha256: "SHA256:abc".into(),
                    reply: tx,
                },
                refused: false,
            },
            false,
        );
        assert_eq!(err.reason, Some(UserActionReason::UnknownHostKey));
        assert!(err.message.contains("prod:2222"));

        let (tx, _) = oneshot::channel();
        let err = decline_step(
            Step::AskPrompt {
                prompt: Prompt::Challenge {
                    name: String::new(),
                    instructions: String::new(),
                    prompts: Vec::new(),
                    reply: tx,
                },
                refused: false,
            },
            false,
        );
        assert_eq!(err.reason, Some(UserActionReason::InteractiveAuthRequired));
        assert!(err.message.contains("2fa"));

        let (tx, _) = oneshot::channel();
        let err = decline_step(
            Step::AskPrompt {
                prompt: Prompt::KeyPassphrase {
                    path: PathBuf::from("/k/id"),
                    reply: tx,
                },
                refused: false,
            },
            false,
        );
        assert_eq!(err.reason, Some(UserActionReason::InteractiveAuthRequired));
    }

    #[test]
    fn resolve_exec_error_never_lets_stale_prompt_failure_mask_non_auth_failures() {
        let stale = AgentError::user_action_required(
            UserActionReason::InteractiveAuthRequired,
            "declined encrypted key",
        );

        let timeout = resolve_exec_error(
            &ExecError::Timeout {
                timeout: Duration::from_secs(1),
                phase: ExecTimeoutPhase::Running,
                partial: tern_ssh::ExecPartialOutput {
                    stdout: b"line 1\n".to_vec(),
                    stderr: b"warn\n".to_vec(),
                    stdout_truncated: false,
                    stderr_truncated: true,
                },
            },
            Some(stale.clone()),
        );
        assert_eq!(timeout.error, AgentErrorCode::TimedOut);
        assert_eq!(timeout.reason, None);
        assert_eq!(timeout.phase, Some(TimeoutPhase::Running));
        assert_eq!(timeout.stdout.as_deref(), Some("line 1\n"));
        assert_eq!(timeout.stderr.as_deref(), Some("warn\n"));
        assert_eq!(timeout.stdout_truncated, Some(false));
        assert_eq!(timeout.stderr_truncated, Some(true));

        let changed = resolve_exec_error(
            &ExecError::HostKeyChanged { line: 4, hop: None },
            Some(stale.clone()),
        );
        assert_eq!(changed.error, AgentErrorCode::SshError);
        assert_eq!(changed.reason, None);
        assert!(changed.message.contains("host key changed"));

        let refused = resolve_exec_error(&ExecError::Refused, Some(stale.clone()));
        assert_eq!(refused.error, AgentErrorCode::SshError);
        assert_eq!(refused.reason, None);

        let cancelled = resolve_exec_error(&ExecError::Cancelled, Some(stale.clone()));
        assert_eq!(cancelled.error, AgentErrorCode::SshError);

        let ssh = resolve_exec_error(&ExecError::Ssh("reset".into()), Some(stale.clone()));
        assert_eq!(ssh.error, AgentErrorCode::SshError);
        assert_eq!(ssh.message, "reset");

        // Auth / unknown-host-key failures still preserve the specific prompt failure reason.
        let vault_locked =
            AgentError::user_action_required(UserActionReason::VaultLocked, "unlock vault");
        let auth = resolve_exec_error(
            &ExecError::InteractiveAuthRequired { hop: None },
            Some(vault_locked.clone()),
        );
        assert_eq!(auth, vault_locked);

        let auth_failed = resolve_exec_error(
            &ExecError::AuthFailed { hop: None },
            Some(vault_locked.clone()),
        );
        assert_eq!(auth_failed, vault_locked);

        let unknown = resolve_exec_error(
            &ExecError::UnknownHostKey { hop: None },
            Some(AgentError::user_action_required(
                UserActionReason::UnknownHostKey,
                "unknown key",
            )),
        );
        assert_eq!(unknown.error, AgentErrorCode::UserActionRequired);
        assert_eq!(unknown.reason, Some(UserActionReason::UnknownHostKey));
    }
}
