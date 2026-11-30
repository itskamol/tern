//! Local Unix socket broker (`agent.sock`, mode `0o600`) and request orchestration (ADR 0003,
//! ADR 0004).
//!
//! Binds `agent.sock` on [`SshRuntime`] only when Agents are enabled, leaving `tern.sock`
//! untouched. Exposes all **Saved connections** (`hosts.json`) to Agents, gates ungranted
//! `run_command` requests behind a click-only Decision with per-Host in-memory **Grants**,
//! and executes commands through [`super::headless_login`].

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use gpui::{AsyncApp, Context, Task, WeakEntity};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use super::attention::AttentionCue;
use super::broker_exec::{
    AbortOnDrop, AgentOutcomeKind, DenyReason, ExecMode, caller_display, execute_command,
    is_vault_locked,
};
pub use super::broker_exec::{build_run_command_prompt, format_activity, summarize_command};
use super::broker_socket::{IncomingRequest, Responder, bind_and_serve};
use super::coordinator::AgentCoordinator;
use super::grants::GrantFingerprint;
use super::protocol::{
    AgentError, AgentErrorCode, BrokerRequest, BrokerResult, HostSummary, ListHostsResponse,
    MAX_COMMAND_BYTES, TimeoutPhase, UserActionReason,
};
use super::store::AgentConfig;
use crate::connections::Connection;
use crate::decisions::{DecisionOutcome, PendingDecision, QueueFull, sanitize_display_text};
use crate::platform::SshRuntime;

/// Decision button identifier for one-time execution approval.
pub const CHOICE_ALLOW_ONCE: &str = "allow_once";
/// Decision button identifier for creating a per-Host in-memory Grant until lock/sleep/quit/revoke.
pub const CHOICE_ALLOW_UNTIL_LOCK: &str = "allow_until_lock";
/// Decision button identifier for declining the request.
pub const CHOICE_DENY: &str = "deny";
/// Synthetic [`DecisionOutcome::Chosen`] value delivered when the Vault unlocks and wakes
/// waiting Agent vault-unlock Decisions.
pub const VAULT_UNLOCKED_CHOICE: &str = "vault_unlocked";
/// Default wall-clock deadline before an unanswered Agent Decision expires with `timed_out`.
pub const DEFAULT_DECISION_TIMEOUT: Duration = Duration::from_secs(60);

/// Progress message sent while an Agent request is waiting for human approval in tern.
pub const WAITING_FOR_APPROVAL_MESSAGE: &str = "Waiting for approval in tern...";
/// Progress message sent while an approved Agent request is waiting for Vault unlock in tern.
pub const WAITING_FOR_VAULT_UNLOCK_MESSAGE: &str = "Waiting for vault unlock in tern...";

const LIST_HOSTS_USAGE: &str = "Call run_command with an alias from hosts and a shell command or script (up to 64 KiB). Optional timeout_secs defaults to 30 (clamped to 1..=300).";
const MAX_PENDING_REQUESTS: usize = 32;
const BROKER_GONE: &str = "tern agent broker is no longer available";

/// Point-in-time configuration and Saved connections read from [`AgentCoordinator`].
#[derive(Debug, Clone)]
pub struct BrokerSnapshot {
    pub dir: PathBuf,
    pub known_hosts: Option<PathBuf>,
    pub config: AgentConfig,
    pub connections: Vec<Connection>,
}

/// How authorization was resolved for a `run_command` request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentDecision {
    AllowOnce,
    AllowUntilLock,
    GrantReused,
    Denied,
    Expired,
    Cancelled,
    Paused,
}

/// Summary of a completed `run_command` request, emitted by [`AgentCoordinator`] for quiet
/// **Activity** entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentOutcome {
    pub caller: String,
    pub host: String,
    pub decision: AgentDecision,
    pub kind: AgentOutcomeKind,
}

/// Active `agent.sock` listener and dispatch task. Dropping it stops accepting new connections
/// and removes `agent.sock` cleanly.
pub struct BrokerHandle {
    socket_path: PathBuf,
    shutdown: watch::Sender<bool>,
    _dispatch: Task<()>,
}

impl std::fmt::Debug for BrokerHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrokerHandle")
            .field("socket_path", &self.socket_path)
            .finish_non_exhaustive()
    }
}

impl Drop for BrokerHandle {
    fn drop(&mut self) {
        self.shutdown.send_replace(true);
        let _ = std::fs::remove_file(&self.socket_path);
        tracing::info!(socket = %self.socket_path.display(), "agent_broker_stopped");
    }
}

impl BrokerHandle {
    /// Binds `socket_path` (mode `0o600`) on [`SshRuntime`] and spawns the GPUI dispatch loop
    /// targeting `coordinator`.
    ///
    /// # Errors
    /// Returns an [`io::Error`] if the parent directory cannot be created, the socket cannot be
    /// bound, or permissions cannot be restricted to `0o600`.
    pub fn start(
        socket_path: PathBuf,
        coordinator: WeakEntity<AgentCoordinator>,
        cx: &mut Context<AgentCoordinator>,
    ) -> io::Result<Self> {
        let rt = SshRuntime::handle(cx);
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let (req_tx, req_rx) = async_channel::bounded::<IncomingRequest>(MAX_PENDING_REQUESTS);

        bind_and_serve(&socket_path, &rt, req_tx, shutdown_rx)?;

        let dispatch = cx.spawn(async move |_, cx| {
            while let Ok(incoming) = req_rx.recv().await {
                let coordinator = coordinator.clone();
                cx.spawn(async move |cx| {
                    handle_incoming(coordinator, incoming, cx).await;
                })
                .detach();
            }
        });

        tracing::info!(socket = %socket_path.display(), "agent_broker_started");
        Ok(Self {
            socket_path,
            shutdown: shutdown_tx,
            _dispatch: dispatch,
        })
    }
}

async fn handle_incoming(
    coordinator: WeakEntity<AgentCoordinator>,
    incoming: IncomingRequest,
    cx: &mut AsyncApp,
) {
    let IncomingRequest { request, responder } = incoming;
    let result = match request {
        BrokerRequest::ListHosts { query, .. } => {
            handle_list_hosts(&coordinator, query.as_deref(), cx)
        }
        BrokerRequest::RunCommand {
            caller,
            host: target_host,
            command,
            timeout_secs,
            wants_progress,
        } => {
            RunCommand {
                coordinator,
                caller: caller_display(caller.as_deref()),
                target_host,
                command,
                timeout_secs,
                wants_progress,
                mode: ExecMode::Buffered,
                responder: &responder,
            }
            .run(cx)
            .await
        }
        BrokerRequest::ExecStream {
            caller,
            host: target_host,
            command,
            timeout_secs,
            wants_progress,
        } => {
            RunCommand {
                coordinator,
                caller: caller_display(caller.as_deref()),
                target_host,
                command,
                timeout_secs,
                wants_progress,
                mode: ExecMode::Stream,
                responder: &responder,
            }
            .run(cx)
            .await
        }
        BrokerRequest::Cancel => BrokerResult::Error(AgentError::new(
            AgentErrorCode::Denied,
            "unexpected cancel frame",
        )),
    };
    responder.finish(result).await;
}

fn match_host_query(conn: &Connection, query: &str, query_lower: &str) -> Option<u8> {
    if conn.name == query {
        return Some(0);
    }
    let alias_lower = conn.name.to_lowercase();
    if alias_lower == query_lower {
        return Some(1);
    }
    if alias_lower.starts_with(query_lower) {
        return Some(2);
    }
    if alias_lower.contains(query_lower) {
        return Some(3);
    }
    if conn.host.to_lowercase().contains(query_lower)
        || conn.user.to_lowercase().contains(query_lower)
    {
        return Some(4);
    }
    if conn
        .group
        .as_deref()
        .is_some_and(|g| g.to_lowercase().contains(query_lower))
        || conn
            .tags
            .iter()
            .any(|t| t.to_lowercase().contains(query_lower))
    {
        return Some(5);
    }
    None
}

fn handle_list_hosts(
    coordinator: &WeakEntity<AgentCoordinator>,
    query: Option<&str>,
    cx: &mut AsyncApp,
) -> BrokerResult {
    let trimmed = query.map(str::trim).filter(|q| !q.is_empty());
    let Ok(outcome) = coordinator.update(cx, |c, cx| {
        let snapshot = c.broker_snapshot(cx);
        if snapshot.config.paused {
            return Err(AgentError::new(
                AgentErrorCode::AgentsPaused,
                "agents are paused in tern",
            ));
        }

        let selected: Vec<&Connection> = match trimmed {
            None => snapshot.connections.iter().collect(),
            Some(q) => {
                let q_lower = q.to_lowercase();
                let mut ranked: Vec<(u8, &Connection)> = snapshot
                    .connections
                    .iter()
                    .filter_map(|c| match_host_query(c, q, &q_lower).map(|rank| (rank, c)))
                    .collect();
                ranked.sort_by_key(|(rank, _)| *rank);
                ranked.into_iter().map(|(_, c)| c).collect()
            }
        };

        let hosts = selected
            .into_iter()
            .map(|conn| {
                let fingerprint = GrantFingerprint::for_connection(conn, &snapshot.connections);
                let grant_active = c.verify_grant(&conn.name, fingerprint, cx);
                HostSummary {
                    alias: conn.name.clone(),
                    host: conn.host.clone(),
                    user: conn.user.clone(),
                    port: conn.port,
                    group: conn.group.clone(),
                    tags: conn.tags.clone(),
                    grant_active,
                }
            })
            .collect();
        Ok(ListHostsResponse {
            hosts,
            usage: LIST_HOSTS_USAGE.to_owned(),
        })
    }) else {
        return BrokerResult::Error(AgentError::new(AgentErrorCode::TernNotRunning, BROKER_GONE));
    };

    match outcome {
        Ok(payload) => match serde_json::to_value(payload) {
            Ok(data) => BrokerResult::Ok { data },
            Err(e) => BrokerResult::Error(AgentError::new(AgentErrorCode::SshError, e.to_string())),
        },
        Err(err) => BrokerResult::Error(err),
    }
}

fn saved_connection(snapshot: &BrokerSnapshot, host: &str) -> Option<Connection> {
    snapshot
        .connections
        .iter()
        .find(|c| c.name == host)
        .cloned()
}

fn validate_command(command: &str) -> Result<(), String> {
    if command.trim().is_empty() {
        return Err("command must not be empty".to_owned());
    }
    if command.len() > MAX_COMMAND_BYTES {
        return Err(format!(
            "command exceeded maximum size of {MAX_COMMAND_BYTES} bytes"
        ));
    }
    Ok(())
}

enum Precheck {
    Paused,
    UnknownHost,
    InvalidCommand(String),
    Granted {
        snapshot: BrokerSnapshot,
        conn: Connection,
    },
    NeedsDecision {
        conn: Connection,
        fingerprint: GrantFingerprint,
    },
}

enum Postcheck {
    Paused,
    UnknownHost,
    Changed,
    Ready(Box<(BrokerSnapshot, Connection)>),
}

struct PostcheckStop {
    result: BrokerResult,
    report: Option<(AgentDecision, AgentOutcomeKind)>,
}

enum PostcheckOutcome {
    Ready(Box<(BrokerSnapshot, Connection)>),
    Stopped(Box<PostcheckStop>),
}

/// Struct-held state for one `run_command` or `exec_stream` broker request.
struct RunCommand<'a> {
    coordinator: WeakEntity<AgentCoordinator>,
    caller: String,
    target_host: String,
    command: String,
    timeout_secs: Option<u64>,
    wants_progress: bool,
    mode: ExecMode,
    responder: &'a Responder,
}

impl RunCommand<'_> {
    fn report(&self, decision: AgentDecision, kind: AgentOutcomeKind, cx: &mut AsyncApp) {
        let outcome = AgentOutcome {
            caller: self.caller.clone(),
            host: self.target_host.clone(),
            decision,
            kind,
        };
        let _ = self
            .coordinator
            .update(cx, |c, cx| c.report_outcome(&outcome, cx));
    }

    fn fail(
        &self,
        decision: AgentDecision,
        code: AgentErrorCode,
        kind: AgentOutcomeKind,
        message: impl Into<String>,
        cx: &mut AsyncApp,
    ) -> BrokerResult {
        let res = BrokerResult::Error(AgentError::new(code, message));
        self.report(decision, kind, cx);
        res
    }

    fn cancelled_before_exec(&self) -> BrokerResult {
        BrokerResult::Error(AgentError::new(
            AgentErrorCode::Denied,
            "request cancelled by agent",
        ))
    }

    fn broker_gone(&self) -> BrokerResult {
        BrokerResult::Error(AgentError::new(AgentErrorCode::TernNotRunning, BROKER_GONE))
    }

    /// Awaits one queued Decision while bridging caller cancellation and optional MCP progress.
    async fn await_decision(
        &self,
        pending: PendingDecision,
        progress_message: &'static str,
        cx: &mut AsyncApp,
    ) -> DecisionOutcome {
        let (_, waiter, decision_cancel) = pending.into_parts();
        let rt = cx.update(|cx| SshRuntime::handle(cx));
        let mut cancel_rx = self.responder.cancel_receiver();
        let cancel_bridge = AbortOnDrop(rt.spawn(async move {
            if cancel_rx.wait_for(|&c| c).await.is_ok() {
                decision_cancel.cancel();
            }
        }));
        if self.wants_progress && !self.responder.is_cancelled() {
            self.responder.send_progress(progress_message).await;
        }
        let outcome = waiter.wait().await;
        drop(cancel_bridge);
        outcome
    }

    /// Re-verifies pause state, Saved connection existence, and fingerprint after an approval or
    /// vault-unlock wait, optionally recording a per-Host Grant when `record_grant` is true.
    fn postcheck(
        &self,
        expected_fp: GrantFingerprint,
        record_grant: bool,
        changed_msg: &'static str,
        cx: &mut AsyncApp,
    ) -> PostcheckOutcome {
        let stop =
            |result, report| PostcheckOutcome::Stopped(Box::new(PostcheckStop { result, report }));
        if self.responder.is_cancelled() {
            return stop(self.cancelled_before_exec(), None);
        }
        let Ok(recheck) = self.coordinator.update(cx, |c, cx| {
            let fresh = c.broker_snapshot(cx);
            if fresh.config.paused {
                return Postcheck::Paused;
            }
            let Some(conn) = saved_connection(&fresh, &self.target_host) else {
                return Postcheck::UnknownHost;
            };
            let fresh_fp = GrantFingerprint::for_connection(&conn, &fresh.connections);
            if fresh_fp != expected_fp {
                return Postcheck::Changed;
            }
            if record_grant {
                c.record_grant(&self.target_host, fresh_fp, cx);
            }
            Postcheck::Ready(Box::new((fresh, conn)))
        }) else {
            return stop(self.broker_gone(), None);
        };
        match recheck {
            Postcheck::Paused => stop(
                BrokerResult::Error(AgentError::new(
                    AgentErrorCode::AgentsPaused,
                    "agents are paused in tern",
                )),
                Some((AgentDecision::Paused, AgentOutcomeKind::Paused)),
            ),
            Postcheck::UnknownHost => stop(
                BrokerResult::Error(AgentError::new(
                    AgentErrorCode::Denied,
                    "saved connection is no longer available in tern",
                )),
                Some((
                    AgentDecision::Denied,
                    AgentOutcomeKind::Denied(DenyReason::UnknownHost),
                )),
            ),
            Postcheck::Changed => stop(
                BrokerResult::Error(AgentError::new(AgentErrorCode::Denied, changed_msg)),
                Some((
                    AgentDecision::Denied,
                    AgentOutcomeKind::Denied(DenyReason::HostChanged),
                )),
            ),
            Postcheck::Ready(ready) => PostcheckOutcome::Ready(ready),
        }
    }

    async fn run(self, cx: &mut AsyncApp) -> BrokerResult {
        if self.responder.is_cancelled() {
            return self.cancelled_before_exec();
        }

        let Ok(precheck) = self.coordinator.update(cx, |c, cx| {
            let snapshot = c.broker_snapshot(cx);
            if snapshot.config.paused {
                return Precheck::Paused;
            }
            if let Err(msg) = validate_command(&self.command) {
                return Precheck::InvalidCommand(msg);
            }
            let Some(conn) = saved_connection(&snapshot, &self.target_host) else {
                return Precheck::UnknownHost;
            };
            let fingerprint = GrantFingerprint::for_connection(&conn, &snapshot.connections);
            if c.verify_grant(&self.target_host, fingerprint, cx) {
                Precheck::Granted { snapshot, conn }
            } else {
                Precheck::NeedsDecision { conn, fingerprint }
            }
        }) else {
            return self.broker_gone();
        };

        let (conn, fingerprint) = match precheck {
            Precheck::Paused => {
                return self.fail(
                    AgentDecision::Paused,
                    AgentErrorCode::AgentsPaused,
                    AgentOutcomeKind::Paused,
                    "agents are paused in tern",
                    cx,
                );
            }
            Precheck::InvalidCommand(msg) => {
                return self.fail(
                    AgentDecision::Denied,
                    AgentErrorCode::Denied,
                    AgentOutcomeKind::Denied(DenyReason::InvalidCommand),
                    msg,
                    cx,
                );
            }
            Precheck::UnknownHost => {
                let msg = format!(
                    "host '{}' is not a saved connection; call list_hosts to see available hosts",
                    sanitize_display_text(&self.target_host),
                );
                return self.fail(
                    AgentDecision::Denied,
                    AgentErrorCode::Denied,
                    AgentOutcomeKind::Denied(DenyReason::UnknownHost),
                    msg,
                    cx,
                );
            }
            Precheck::Granted { snapshot, conn } => {
                if self.responder.is_cancelled() {
                    return self.cancelled_before_exec();
                }
                let (res, kind) = self.execute_with_vault_wait(&conn, &snapshot, cx).await;
                if let Some(kind) = kind {
                    self.report(AgentDecision::GrantReused, kind, cx);
                }
                return res;
            }
            Precheck::NeedsDecision { conn, fingerprint } => (conn, fingerprint),
        };

        let prompt = build_run_command_prompt(&self.caller, &conn, &self.command);
        let cue = AttentionCue::for_run_command(
            &self.caller,
            &conn.name,
            &summarize_command(&self.command),
        );
        let pending = match self.coordinator.update(cx, |c, cx| {
            c.ask_approval(conn.name.clone(), prompt, cue, cx)
        }) {
            Ok(Ok(pending)) => pending,
            Ok(Err(QueueFull)) => {
                return self.fail(
                    AgentDecision::Denied,
                    AgentErrorCode::Denied,
                    AgentOutcomeKind::Denied(DenyReason::QueueFull),
                    "too many pending approval decisions in tern",
                    cx,
                );
            }
            Err(_) => return self.broker_gone(),
        };

        let decision = match self
            .await_decision(pending, WAITING_FOR_APPROVAL_MESSAGE, cx)
            .await
        {
            DecisionOutcome::Chosen(choice) if choice == CHOICE_ALLOW_ONCE => {
                AgentDecision::AllowOnce
            }
            DecisionOutcome::Chosen(choice) if choice == CHOICE_ALLOW_UNTIL_LOCK => {
                AgentDecision::AllowUntilLock
            }
            DecisionOutcome::Expired => {
                let res = BrokerResult::Error(AgentError::timed_out(
                    TimeoutPhase::NotDispatched,
                    "approval decision expired",
                ));
                self.report(AgentDecision::Expired, AgentOutcomeKind::Expired, cx);
                return res;
            }
            DecisionOutcome::Cancelled => {
                if self.responder.is_cancelled() {
                    // Caller cancelled before SSH exec was dispatched: leave no Activity outcome.
                    return self.cancelled_before_exec();
                }
                let Ok(paused) = self
                    .coordinator
                    .update(cx, |c, cx| c.broker_snapshot(cx).config.paused)
                else {
                    return self.broker_gone();
                };
                if paused {
                    return self.fail(
                        AgentDecision::Paused,
                        AgentErrorCode::AgentsPaused,
                        AgentOutcomeKind::Paused,
                        "agents are paused in tern",
                        cx,
                    );
                }
                return self.fail(
                    AgentDecision::Cancelled,
                    AgentErrorCode::Denied,
                    AgentOutcomeKind::Cancelled,
                    "request cancelled in tern",
                    cx,
                );
            }
            DecisionOutcome::Chosen(_) => {
                return self.fail(
                    AgentDecision::Denied,
                    AgentErrorCode::Denied,
                    AgentOutcomeKind::Denied(DenyReason::Denied),
                    "request denied in tern",
                    cx,
                );
            }
        };

        let (fresh, conn) = match self.postcheck(
            fingerprint,
            decision == AgentDecision::AllowUntilLock,
            "saved connection changed before approval completed",
            cx,
        ) {
            PostcheckOutcome::Ready(ready) => *ready,
            PostcheckOutcome::Stopped(stop) => {
                if let Some((dec, kind)) = stop.report {
                    self.report(dec, kind, cx);
                }
                return stop.result;
            }
        };

        let (res, kind) = self.execute_with_vault_wait(&conn, &fresh, cx).await;
        if let Some(kind) = kind {
            self.report(decision, kind, cx);
        }
        res
    }

    /// Runs `self.command`; if the host requires a locked Vault, waits once for the human to
    /// unlock the Vault and retries execution strictly once (re-checking pause and fingerprint).
    /// Returns `None` for the outcome kind when caller-cancelled before `exec` was dispatched.
    async fn execute_with_vault_wait(
        &self,
        conn: &Connection,
        snapshot: &BrokerSnapshot,
        cx: &mut AsyncApp,
    ) -> (BrokerResult, Option<AgentOutcomeKind>) {
        let first = execute_command(
            conn,
            snapshot,
            &self.command,
            self.timeout_secs,
            self.mode,
            self.responder,
            cx,
        )
        .await;
        if !is_vault_locked(&first.0) || self.responder.is_cancelled() {
            return (first.0, Some(first.1));
        }

        let original_fp = GrantFingerprint::for_connection(conn, &snapshot.connections);
        let pending = match self
            .coordinator
            .update(cx, |c, cx| c.ask_vault_unlock(&self.caller, &conn.name, cx))
        {
            Ok(Some(pending)) => pending,
            Ok(None) => return (first.0, Some(first.1)),
            Err(_) => return (self.broker_gone(), Some(AgentOutcomeKind::Failed)),
        };

        match self
            .await_decision(pending, WAITING_FOR_VAULT_UNLOCK_MESSAGE, cx)
            .await
        {
            DecisionOutcome::Expired => (
                BrokerResult::Error(AgentError::user_action_required(
                    UserActionReason::VaultLocked,
                    "timed out waiting for vault unlock in tern",
                )),
                Some(AgentOutcomeKind::UserActionRequired(Some(
                    UserActionReason::VaultLocked,
                ))),
            ),
            DecisionOutcome::Cancelled => {
                if self.responder.is_cancelled() {
                    return (self.cancelled_before_exec(), None);
                }
                let Ok(paused) = self
                    .coordinator
                    .update(cx, |c, cx| c.broker_snapshot(cx).config.paused)
                else {
                    return (self.broker_gone(), Some(AgentOutcomeKind::Failed));
                };
                if paused {
                    (
                        BrokerResult::Error(AgentError::new(
                            AgentErrorCode::AgentsPaused,
                            "agents are paused in tern",
                        )),
                        Some(AgentOutcomeKind::Paused),
                    )
                } else {
                    (
                        BrokerResult::Error(AgentError::user_action_required(
                            UserActionReason::VaultLocked,
                            "vault unlock cancelled in tern",
                        )),
                        Some(AgentOutcomeKind::UserActionRequired(Some(
                            UserActionReason::VaultLocked,
                        ))),
                    )
                }
            }
            DecisionOutcome::Chosen(choice) if choice == VAULT_UNLOCKED_CHOICE => {
                match self.postcheck(
                    original_fp,
                    false,
                    "saved connection changed while waiting for vault unlock",
                    cx,
                ) {
                    PostcheckOutcome::Ready(ready) => {
                        let (fresh, fresh_conn) = *ready;
                        let (res, kind) = execute_command(
                            &fresh_conn,
                            &fresh,
                            &self.command,
                            self.timeout_secs,
                            self.mode,
                            self.responder,
                            cx,
                        )
                        .await;
                        (res, Some(kind))
                    }
                    PostcheckOutcome::Stopped(stop) => (stop.result, stop.report.map(|(_, k)| k)),
                }
            }
            DecisionOutcome::Chosen(_) => (
                BrokerResult::Error(AgentError::user_action_required(
                    UserActionReason::VaultLocked,
                    "vault unlock cancelled in tern",
                )),
                Some(AgentOutcomeKind::UserActionRequired(Some(
                    UserActionReason::VaultLocked,
                ))),
            ),
        }
    }
}
