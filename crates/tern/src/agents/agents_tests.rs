//! End-to-end tests exercising the full local Agent seam (ADR 0003, ADR 0004):
//! MCP stdio (`mcp::serve_stdio`) <-> real `agent.sock` (mode `0o600`) <-> `gpui::TestApp` broker
//! (`broker::BrokerHandle`) <-> real `DecisionQueue` <-> strict headless Login ladder
//! (`headless_login`) <-> in-process loopback `russh` `exec` server + `TempDir`.
//!
//! No real network, no `~/.ssh`, no user config dir, and no real macOS Keychain access.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{Entity, TestApp};
use russh::keys::{Algorithm, PrivateKey, PublicKey};
use russh::server::{self, Auth, Msg};
use russh::{Channel, ChannelId, MethodKind, MethodSet};
use serde_json::{Value, json};
use tern_ssh::SecretString;
use tern_vault::{Key, Vault};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

use super::attention::{AgentAttention, AttentionCue};
use super::broker::{
    CHOICE_ALLOW_ONCE, CHOICE_ALLOW_UNTIL_LOCK, CHOICE_DENY, WAITING_FOR_APPROVAL_MESSAGE,
    WAITING_FOR_VAULT_UNLOCK_MESSAGE,
};
use super::coordinator::AgentCoordinator;
use super::grants::GrantFingerprint;
use super::mcp;
use super::protocol::{MAX_COMMAND_BYTES, UserActionReason};
use super::socket_path;
use crate::activity_log::ActivityLog;
use crate::connections::Connection;
use crate::decision_center::{DecisionCenter, DecisionKind};
use crate::decisions::{DecisionId, DecisionPrompt};
use crate::keeper::Keeper;
use crate::lock_on_sleep::Cause;
use crate::password_command::Approved;
use crate::platform::SshRuntime;
use crate::saved_connections::{Origin, SavedConnections};

const TEST_PASSWORD: &str = "hunter2";

#[derive(Clone)]
enum ServerAuth {
    Password(&'static str),
    PublicKey(PublicKey),
    Challenge,
}

#[derive(Clone)]
struct ExecReply {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    exit_status: u32,
    delay: Duration,
    ack: bool,
    delay_after_output: Duration,
}

impl ExecReply {
    fn ok(stdout: &str) -> Self {
        Self {
            stdout: stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
            exit_status: 0,
            delay: Duration::ZERO,
            ack: true,
            delay_after_output: Duration::ZERO,
        }
    }
}

type ExecHandler = Arc<dyn Fn(&str) -> ExecReply + Send + Sync>;

struct TestSshServer {
    _rt: tokio::runtime::Runtime,
    port: u16,
    host_key: PublicKey,
    connections: Arc<AtomicUsize>,
    commands: Arc<Mutex<Vec<String>>>,
    non_exec_requests: Arc<Mutex<Vec<&'static str>>>,
}

impl TestSshServer {
    fn start(
        auth: ServerAuth,
        on_exec: impl Fn(&str) -> ExecReply + Send + Sync + 'static,
    ) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let host_priv = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let host_key = host_priv.public_key().clone();
        let methods = match &auth {
            ServerAuth::Password(_) => MethodSet::from(&[MethodKind::Password][..]),
            ServerAuth::PublicKey(_) => MethodSet::from(&[MethodKind::PublicKey][..]),
            ServerAuth::Challenge => MethodSet::from(&[MethodKind::KeyboardInteractive][..]),
        };
        let config = Arc::new(server::Config {
            methods,
            auth_rejection_time: Duration::ZERO,
            auth_rejection_time_initial: Some(Duration::ZERO),
            keys: vec![host_priv],
            ..Default::default()
        });
        let listener = rt
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let connections = Arc::new(AtomicUsize::new(0));
        let commands = Arc::new(Mutex::new(Vec::new()));
        let non_exec_requests = Arc::new(Mutex::new(Vec::new()));
        let handler: ExecHandler = Arc::new(on_exec);

        let conns_bg = Arc::clone(&connections);
        let cmds_bg = Arc::clone(&commands);
        let non_exec_bg = Arc::clone(&non_exec_requests);
        rt.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                conns_bg.fetch_add(1, Ordering::SeqCst);
                let cfg = Arc::clone(&config);
                let h = PeerHandler {
                    auth: auth.clone(),
                    on_exec: Arc::clone(&handler),
                    commands: Arc::clone(&cmds_bg),
                    non_exec_requests: Arc::clone(&non_exec_bg),
                };
                tokio::spawn(async move {
                    if let Ok(running) = server::run_stream(cfg, stream, h).await {
                        let _ = running.await;
                    }
                });
            }
        });

        Self {
            _rt: rt,
            port,
            host_key,
            connections,
            commands,
            non_exec_requests,
        }
    }

    fn write_known_hosts(&self, dir: &Path) -> PathBuf {
        let path = dir.join("known_hosts");
        let line = format!(
            "[127.0.0.1]:{} {}\n",
            self.port,
            self.host_key.to_openssh().unwrap()
        );
        std::fs::write(&path, line).unwrap();
        path
    }
}

struct PeerHandler {
    auth: ServerAuth,
    on_exec: ExecHandler,
    commands: Arc<Mutex<Vec<String>>>,
    non_exec_requests: Arc<Mutex<Vec<&'static str>>>,
}

impl server::Handler for PeerHandler {
    type Error = russh::Error;

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<Auth, Self::Error> {
        match &self.auth {
            ServerAuth::Password(expected) if password == *expected => Ok(Auth::Accept),
            _ => Ok(Auth::Reject {
                proceed_with_methods: None,
                partial_success: false,
            }),
        }
    }

    async fn auth_publickey(
        &mut self,
        _user: &str,
        key: server::VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        match &self.auth {
            ServerAuth::PublicKey(expected) if key.public_key == expected => Ok(Auth::Accept),
            _ => Ok(Auth::Reject {
                proceed_with_methods: None,
                partial_success: false,
            }),
        }
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _user: &str,
        _submethods: &str,
        _response: Option<server::Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        match &self.auth {
            ServerAuth::Challenge => Ok(Auth::Partial {
                name: Cow::Borrowed("2FA"),
                instructions: Cow::Borrowed("Enter OTP"),
                prompts: Cow::Owned(vec![(Cow::Borrowed("Code: "), false)]),
            }),
            _ => Ok(Auth::Reject {
                proceed_with_methods: None,
                partial_success: false,
            }),
        }
    }

    async fn channel_open_session(
        &mut self,
        _channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _session: &mut server::Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn pty_request(
        &mut self,
        _channel: ChannelId,
        _term: &str,
        _col_width: u32,
        _row_height: u32,
        _pix_width: u32,
        _pix_height: u32,
        _modes: &[(russh::Pty, u32)],
        _session: &mut server::Session,
    ) -> Result<(), Self::Error> {
        self.non_exec_requests.lock().unwrap().push("pty");
        Ok(())
    }

    async fn agent_request(
        &mut self,
        channel: ChannelId,
        session: &mut server::Session,
    ) -> Result<bool, Self::Error> {
        self.non_exec_requests.lock().unwrap().push("agent");
        session.channel_failure(channel)?;
        Ok(false)
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut server::Session,
    ) -> Result<(), Self::Error> {
        let cmd = String::from_utf8_lossy(data).into_owned();
        self.commands.lock().unwrap().push(cmd.clone());
        let reply = (self.on_exec)(&cmd);
        if reply.ack {
            session.channel_success(channel)?;
        }
        let handle = session.handle();
        tokio::spawn(async move {
            if !reply.delay.is_zero() {
                tokio::time::sleep(reply.delay).await;
            }
            if !reply.stdout.is_empty() {
                let _ = handle.data(channel, reply.stdout).await;
            }
            if !reply.stderr.is_empty() {
                let _ = handle.extended_data(channel, 1, reply.stderr).await;
            }
            if !reply.delay_after_output.is_zero() {
                tokio::time::sleep(reply.delay_after_output).await;
            }
            let _ = handle.exit_status_request(channel, reply.exit_status).await;
            let _ = handle.eof(channel).await;
            let _ = handle.close(channel).await;
        });
        Ok(())
    }
}

#[derive(Debug)]
struct SpyAttention {
    active: AtomicBool,
    cues: Mutex<Vec<AttentionCue>>,
}

impl SpyAttention {
    fn new(active: bool) -> Arc<Self> {
        Arc::new(Self {
            active: AtomicBool::new(active),
            cues: Mutex::new(Vec::new()),
        })
    }
}

impl AgentAttention for SpyAttention {
    fn is_app_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    fn alert_background(&self, cue: &AttentionCue) {
        self.cues.lock().unwrap().push(cue.clone());
    }
}

/// Real app-global [`AgentCoordinator`] + [`DecisionCenter`] wired in `gpui::TestApp` with zero
/// open `Shell` windows and an injected [`SpyAttention`].
struct CoordinatorRig {
    coordinator: Entity<AgentCoordinator>,
    decisions: Entity<DecisionCenter>,
    attention: Arc<SpyAttention>,
}

/// Edits the Saved connections, through the catalog's one write path, until they are `next`
/// (the same names in the same order).
fn edit_saved(app: &mut TestApp, next: &[Connection]) {
    app.update(|cx| {
        SavedConnections::global(cx).update(cx, |saved, cx| {
            for (ix, conn) in next.iter().enumerate() {
                if saved.list()[ix] != *conn {
                    saved
                        .save(Some(ix), conn.clone(), Origin::Local, cx)
                        .unwrap();
                }
            }
        });
    });
    app.run_until_parked();
}

impl CoordinatorRig {
    fn install(
        app: &mut TestApp,
        dir: PathBuf,
        known_hosts: PathBuf,
        connections: impl AsRef<[Connection]>,
    ) -> Self {
        let attention = SpyAttention::new(false);
        let attention_for_coord: Arc<dyn AgentAttention> = attention.clone();
        let (decisions, coordinator) = app.update(|cx| {
            if ActivityLog::try_global(cx).is_none() {
                ActivityLog::install(cx);
            }
            SavedConnections::install_seeded(&dir, connections.as_ref(), cx);
            let decisions = DecisionCenter::install(cx);
            let coordinator = AgentCoordinator::install_for_test(
                dir,
                Some(known_hosts),
                decisions.clone(),
                attention_for_coord,
                true,
                cx,
            );
            (decisions, coordinator)
        });
        Self {
            coordinator,
            decisions,
            attention,
        }
    }

    /// What the Agent's work raised in the Activity list, oldest first: the outcomes, not the
    /// notices that an approval or a vault unlock is waiting.
    fn outcomes(&self, app: &TestApp) -> Vec<String> {
        app.read(|cx| {
            ActivityLog::global(cx)
                .read(cx)
                .entries()
                .filter(|e| e.kind == crate::messages::Kind::Activity)
                .map(|e| e.text.clone())
                .filter(|t| {
                    !t.starts_with("Approval needed for ") && !t.starts_with("Unlock vault for ")
                })
                .collect()
        })
    }

    fn answer(&self, app: &mut TestApp, id: DecisionId, choice: &str) {
        let decisions = self.decisions.clone();
        let choice = choice.to_owned();
        app.update(|cx| {
            decisions.update(cx, |d, cx| {
                assert!(d.answer(id, &choice, cx).is_some());
            });
        });
    }

    fn wait_for_decision(&self, app: &mut TestApp) -> (DecisionId, DecisionPrompt) {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            app.run_until_parked();
            let found = app.update(|cx| {
                self.decisions
                    .update(cx, |d, cx| d.front_snapshot(Instant::now(), cx))
                    .map(|snap| (snap.id, snap.prompt))
            });
            if let Some(pair) = found {
                return pair;
            }
            assert!(Instant::now() < deadline, "timed out waiting for Decision");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn has_vault_unlock(&self, app: &mut TestApp) -> bool {
        app.read(|cx| self.decisions.read(cx).has_agent_vault_unlocks())
    }
}

struct McpHarness {
    tx: tokio::sync::mpsc::UnboundedSender<Value>,
    rx: async_channel::Receiver<Value>,
    _server: tokio::task::JoinHandle<()>,
}

impl McpHarness {
    fn start(sock: PathBuf, app: &TestApp) -> Self {
        let rt = app.read(SshRuntime::handle);
        let (in_tx, mut in_rx) = tokio::sync::mpsc::unbounded_channel::<Value>();
        let (out_tx, out_rx) = async_channel::bounded::<Value>(32);

        let server = rt.spawn(async move {
            let (mut client_tx, server_rx) = tokio::io::duplex(256 * 1024);
            let (server_tx, client_rx) = tokio::io::duplex(256 * 1024);
            let mcp_task = tokio::spawn(async move {
                let _ = mcp::serve_stdio_in(BufReader::new(server_rx), server_tx, sock, None).await;
            });
            let writer = tokio::spawn(async move {
                while let Some(msg) = in_rx.recv().await {
                    let mut line = serde_json::to_vec(&msg).unwrap();
                    line.push(b'\n');
                    if client_tx.write_all(&line).await.is_err() {
                        break;
                    }
                    let _ = client_tx.flush().await;
                }
            });
            let reader = tokio::spawn(async move {
                let mut reader = BufReader::new(client_rx);
                let mut line = String::new();
                while reader.read_line(&mut line).await.unwrap_or(0) > 0 {
                    if let Ok(val) = serde_json::from_str::<Value>(&line) {
                        let _ = out_tx.send(val).await;
                    }
                    line.clear();
                }
            });
            let _ = tokio::join!(writer, reader, mcp_task);
        });

        let harness = Self {
            tx: in_tx,
            rx: out_rx,
            _server: server,
        };
        harness.send(json!({
            "jsonrpc": "2.0",
            "id": "init",
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "clientInfo": { "name": "Claude Code", "version": "1.0" }
            }
        }));
        let init = harness.recv_id("init", app);
        assert_eq!(init["result"]["serverInfo"]["name"], "tern");
        harness
    }

    fn send(&self, msg: Value) {
        self.tx.send(msg).unwrap();
    }

    fn recv_next(&self, app: &TestApp) -> Value {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            app.run_until_parked();
            if let Ok(val) = self.rx.try_recv() {
                return val;
            }
            assert!(Instant::now() < deadline, "timed out waiting for MCP frame");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn recv_id(&self, id: &str, app: &TestApp) -> Value {
        loop {
            let msg = self.recv_next(app);
            if msg.get("id").and_then(Value::as_str) == Some(id) {
                return msg;
            }
        }
    }
}

fn wait_until(app: &mut TestApp, mut pred: impl FnMut(&mut TestApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        app.run_until_parked();
        if pred(app) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for condition");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn saved_password_conn(name: &str, port: u16) -> Connection {
    Connection {
        name: name.into(),
        host: "127.0.0.1".into(),
        port,
        user: "deploy".into(),
        password_command: Some(format!("printf {TEST_PASSWORD}")),
        ..Connection::default()
    }
}

fn approve_password_cmd(dir: &Path, conn: &Connection) {
    if let Some(cmd) = &conn.password_command {
        Approved::approve(dir, cmd).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn end_to_end_run_command_grant_reuse_invalidation_and_activity() {
    let dir = tempfile::tempdir().unwrap();
    let server = TestSshServer::start(ServerAuth::Password(TEST_PASSWORD), |cmd| {
        if cmd.contains("fail.py") {
            ExecReply {
                stdout: b"out\n".to_vec(),
                stderr: b"boom\n".to_vec(),
                exit_status: 2,
                delay: Duration::ZERO,
                ack: true,
                delay_after_output: Duration::ZERO,
            }
        } else {
            ExecReply::ok(&format!("ran: {cmd}\n"))
        }
    });
    let known_hosts = server.write_known_hosts(dir.path());
    let staging = saved_password_conn("staging", server.port);
    let prod = saved_password_conn("prod", server.port);
    approve_password_cmd(dir.path(), &staging);

    let mut app = TestApp::new();
    app.update(|cx| SshRuntime::install(cx).unwrap());
    let rig = CoordinatorRig::install(
        &mut app,
        dir.path().to_path_buf(),
        known_hosts,
        vec![staging.clone(), prod.clone()],
    );

    // Verify socket mode 0o600.
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(socket_path(dir.path()))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    let mcp = McpHarness::start(socket_path(dir.path()), &app);

    // 1. list_hosts exposes all Saved connections with host/user/port metadata.
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "list-1",
        "method": "tools/call",
        "params": { "name": "list_hosts", "arguments": {} }
    }));
    let list_resp = mcp.recv_id("list-1", &app);
    assert_eq!(list_resp["result"]["isError"], false);
    let hosts = list_resp["result"]["structuredContent"]["hosts"]
        .as_array()
        .unwrap();
    assert_eq!(hosts.len(), 2);
    assert_eq!(hosts[0]["alias"], "staging");
    assert_eq!(hosts[0]["user"], "deploy");
    assert_eq!(hosts[1]["alias"], "prod");

    // 2. First multi-line run_command raises compact Decision + progress + background cue.
    let script = "set -euo pipefail\nnode ./check.js\necho done";
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "run-1",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "staging", "command": script },
            "_meta": { "progressToken": "tok-1" }
        }
    }));
    let (id, prompt) = rig.wait_for_decision(&mut app);
    assert_eq!(
        prompt.command.as_deref(),
        Some("set -euo pipefail (+2 lines)")
    );
    assert!(prompt.has_choice(CHOICE_ALLOW_ONCE));
    assert!(prompt.has_choice(CHOICE_ALLOW_UNTIL_LOCK));
    assert!(prompt.has_choice(CHOICE_DENY));

    // Background attention cue fired because SpyAttention starts inactive.
    {
        let cues = rig.attention.cues.lock().unwrap();
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].title, "Approval needed for staging");
    }

    // Progress notification arrives before decision is answered.
    let progress = mcp.recv_next(&app);
    assert_eq!(progress["method"], "notifications/progress");
    assert_eq!(progress["params"]["message"], WAITING_FOR_APPROVAL_MESSAGE);

    // Approve with Allow host until lock -> creates per-Host Grant.
    rig.answer(&mut app, id, CHOICE_ALLOW_UNTIL_LOCK);

    let res1 = mcp.recv_id("run-1", &app);
    assert_eq!(res1["result"]["isError"], false);
    assert_eq!(res1["result"]["structuredContent"]["exit_code"], 0);
    assert_eq!(
        res1["result"]["structuredContent"]["stdout"],
        format!("ran: {script}\n")
    );
    assert!(server.non_exec_requests.lock().unwrap().is_empty());

    // 3. Second DIFFERENT command on staging reuses the Host Grant with zero Decision!
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "run-2",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "staging", "command": "python3 ./fail.py" }
        }
    }));
    let res2 = mcp.recv_id("run-2", &app);
    assert_eq!(res2["result"]["isError"], false);
    assert_eq!(res2["result"]["structuredContent"]["exit_code"], 2);
    assert_eq!(res2["result"]["structuredContent"]["stderr"], "boom\n");

    // The second command asked nothing: the first one's Grant carried it.
    assert!(app.read(|cx| rig.decisions.read(cx).is_empty()));
    assert_eq!(
        rig.outcomes(&app),
        [
            "Claude Code ran command on staging (exit 0)",
            "Claude Code ran command on staging (exit 2)"
        ]
    );
    assert_eq!(
        *server.commands.lock().unwrap(),
        vec![script.to_owned(), "python3 ./fail.py".to_owned()]
    );

    // 4. Grant for staging does NOT apply to prod.
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "run-prod",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "prod", "command": "uptime" }
        }
    }));
    let (prod_id, _) = rig.wait_for_decision(&mut app);
    rig.answer(&mut app, prod_id, CHOICE_DENY);
    let prod_res = mcp.recv_id("run-prod", &app);
    assert_eq!(prod_res["result"]["isError"], true);
    assert_eq!(prod_res["result"]["structuredContent"]["error"], "denied");

    // 5. Screen lock clears active Grants so staging requires a Decision again.
    app.update(|cx| {
        rig.coordinator
            .update(cx, |c, cx| c.on_sleep_or_lock(Cause::ScreenLocked, cx));
    });
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "run-after-lock",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "staging", "command": "whoami" }
        }
    }));
    let (lock_id, _) = rig.wait_for_decision(&mut app);
    rig.answer(&mut app, lock_id, CHOICE_ALLOW_ONCE);
    let after_lock = mcp.recv_id("run-after-lock", &app);
    assert_eq!(after_lock["result"]["isError"], false);

    // 6. Pause agents rejects list_hosts and run_command with agents_paused.
    app.update(|cx| {
        rig.coordinator
            .update(cx, |c, cx| c.set_paused(true, cx).unwrap());
    });
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "paused-run",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "staging", "command": "uptime" }
        }
    }));
    let paused_res = mcp.recv_id("paused-run", &app);
    assert_eq!(
        paused_res["result"]["structuredContent"]["error"],
        "agents_paused"
    );

    // 7. Unknown host, empty command, and oversized command are denied without dialing SSH.
    app.update(|cx| {
        rig.coordinator
            .update(cx, |c, cx| c.set_paused(false, cx).unwrap());
    });
    let conns_before = server.connections.load(Ordering::SeqCst);
    for (id, h_name, cmd) in [
        ("bad-host", "ssh-config-only", "ls".to_owned()),
        ("bad-empty", "staging", "   \n ".to_owned()),
        ("bad-big", "staging", "x".repeat(MAX_COMMAND_BYTES + 1)),
    ] {
        mcp.send(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "name": "run_command",
                "arguments": { "host": h_name, "command": cmd }
            }
        }));
        let resp = mcp.recv_id(id, &app);
        assert_eq!(resp["result"]["structuredContent"]["error"], "denied");
    }
    assert_eq!(server.connections.load(Ordering::SeqCst), conns_before);
}

#[cfg(unix)]
#[test]
fn decision_expiry_pre_dispatch_cancel_and_post_dispatch_unknown_outcome() {
    let dir = tempfile::tempdir().unwrap();
    let server = TestSshServer::start(ServerAuth::Password(TEST_PASSWORD), |_| ExecReply {
        stdout: b"slow\n".to_vec(),
        stderr: Vec::new(),
        exit_status: 0,
        delay: Duration::from_secs(5),
        ack: true,
        delay_after_output: Duration::ZERO,
    });
    let known_hosts = server.write_known_hosts(dir.path());
    let staging = saved_password_conn("staging", server.port);
    approve_password_cmd(dir.path(), &staging);

    let mut app = TestApp::new();
    app.update(|cx| SshRuntime::install(cx).unwrap());
    let rig = CoordinatorRig::install(
        &mut app,
        dir.path().to_path_buf(),
        known_hosts,
        vec![staging],
    );
    app.update(|cx| {
        rig.coordinator
            .update(cx, |c, _| c.set_decision_timeout(Duration::from_secs(60)));
    });
    let mcp = McpHarness::start(socket_path(dir.path()), &app);

    // 1. Unanswered Decision expires with timed_out and never dials SSH.
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "exp-1",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "staging", "command": "uptime" }
        }
    }));
    let _ = rig.wait_for_decision(&mut app);
    app.update(|cx| {
        let expired = rig.decisions.update(cx, |d, cx| {
            d.sweep_at(Instant::now() + Duration::from_secs(61), cx)
        });
        assert_eq!(expired, 1);
    });
    let exp = mcp.recv_id("exp-1", &app);
    assert_eq!(exp["result"]["structuredContent"]["error"], "timed_out");
    assert_eq!(
        exp["result"]["structuredContent"]["phase"],
        "not_dispatched"
    );
    assert_eq!(exp["result"]["structuredContent"]["stdout"], "");
    assert_eq!(exp["result"]["structuredContent"]["stderr"], "");
    assert_eq!(server.connections.load(Ordering::SeqCst), 0);

    // 2. Pre-dispatch notifications/cancelled dismisses pending Decision cleanly and records no outcome.
    let outcomes_before_cancel = rig.outcomes(&app).len();
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "can-1",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "staging", "command": "uptime" }
        }
    }));
    let _ = rig.wait_for_decision(&mut app);
    mcp.send(json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": { "requestId": "can-1" }
    }));
    wait_until(&mut app, |app| {
        app.read(|cx| rig.decisions.read(cx).is_empty())
    });
    app.run_until_parked();
    assert_eq!(
        rig.outcomes(&app).len(),
        outcomes_before_cancel,
        "pre-dispatch caller cancel must leave no outcome"
    );
    assert_eq!(server.connections.load(Ordering::SeqCst), 0);

    // 3. Post-dispatch cancel records unknown_outcome.
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "can-2",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "staging", "command": "sleep 5" }
        }
    }));
    let (id, _) = rig.wait_for_decision(&mut app);
    rig.answer(&mut app, id, CHOICE_ALLOW_ONCE);
    wait_until(&mut app, |_| server.connections.load(Ordering::SeqCst) >= 1);
    mcp.send(json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": { "requestId": "can-2" }
    }));
    wait_until(&mut app, |app| {
        rig.outcomes(app)
            .iter()
            .any(|t| t.ends_with("disconnected during command on staging"))
    });
}

#[cfg(unix)]
#[test]
fn headless_login_fails_closed_on_locked_vault_unknown_host_key_and_2fa() {
    let dir = tempfile::tempdir().unwrap();
    let user_key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let key_server =
        TestSshServer::start(ServerAuth::PublicKey(user_key.public_key().clone()), |_| {
            ExecReply::ok("vault-ok\n")
        });
    let challenge_server = TestSshServer::start(ServerAuth::Challenge, |_| ExecReply::ok("no"));

    let known_hosts = key_server.write_known_hosts(dir.path());
    let mut kh_text = std::fs::read_to_string(&known_hosts).unwrap();
    kh_text.push_str(&format!(
        "[127.0.0.1]:{} {}\n",
        challenge_server.port,
        challenge_server.host_key.to_openssh().unwrap()
    ));
    std::fs::write(&known_hosts, kh_text).unwrap();

    let vault_conn = Connection {
        name: "vault-host".into(),
        host: "127.0.0.1".into(),
        port: key_server.port,
        user: "deploy".into(),
        vault_key: Some("deploy-key".into()),
        ..Connection::default()
    };
    let challenge_conn = Connection {
        name: "twofa-host".into(),
        host: "127.0.0.1".into(),
        port: challenge_server.port,
        user: "deploy".into(),
        ..Connection::default()
    };

    let mut app = TestApp::new();
    app.update(|cx| {
        SshRuntime::install(cx).unwrap();
        let mut vault = Vault::new(SecretString::from("master-pass"));
        let pem = user_key
            .to_openssh(russh::keys::ssh_key::LineEnding::LF)
            .unwrap();
        vault.set(
            Key::SshKey {
                name: "deploy-key".into(),
            },
            SecretString::from(pem.to_string()),
        );
        let path = dir.path().join("vault.age");
        // Headless attempts only check that a vault exists. A real Keychain read is never needed.
        std::fs::write(&path, b"locked fixture").unwrap();
        Keeper::install_at_with_keychain(path, true, cx);
        Keeper::adopt(vault, cx);
        Keeper::lock(cx);
    });

    let rig = CoordinatorRig::install(
        &mut app,
        dir.path().to_path_buf(),
        known_hosts,
        vec![vault_conn, challenge_conn],
    );
    let mcp = McpHarness::start(socket_path(dir.path()), &app);

    // 1. Locked vault -> enqueues AgentVaultUnlock wait; cancelling fails closed with vault_locked
    //    without touching macOS Keychain.
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "v-1",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "vault-host", "command": "id" }
        }
    }));
    let (id, _) = rig.wait_for_decision(&mut app);
    rig.answer(&mut app, id, CHOICE_ALLOW_ONCE);
    wait_until(&mut app, |app| rig.has_vault_unlock(app));
    app.update(|cx| {
        rig.decisions
            .update(cx, |d, cx| d.cancel_agent_vault_unlocks(cx));
    });
    let v1 = mcp.recv_id("v-1", &app);
    assert_eq!(
        v1["result"]["structuredContent"]["error"],
        "user_action_required"
    );
    assert_eq!(
        v1["result"]["structuredContent"]["reason"],
        serde_json::to_value(UserActionReason::VaultLocked).unwrap()
    );
    app.update(|cx| {
        assert!(
            !Keeper::keychain_attempted(cx),
            "headless Agent login must never attempt macOS Keychain unlock"
        );
    });

    // 2. 2FA challenge -> user_action_required (interactive_auth_required).
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "c-1",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "twofa-host", "command": "id" }
        }
    }));
    let (id, _) = rig.wait_for_decision(&mut app);
    rig.answer(&mut app, id, CHOICE_ALLOW_ONCE);
    let c1 = mcp.recv_id("c-1", &app);
    assert_eq!(
        c1["result"]["structuredContent"]["error"],
        "user_action_required"
    );
    assert_eq!(
        c1["result"]["structuredContent"]["reason"],
        serde_json::to_value(UserActionReason::InteractiveAuthRequired).unwrap()
    );
}

/// ADR 0003: an Agent's own request for a locked vault waits for the person; it never starts a
/// Keychain read. The keeper sits over an in-memory store that would answer, to count the reads.
#[cfg(unix)]
#[test]
fn an_agents_request_for_a_locked_vault_does_not_read_the_keychain() {
    let dir = tempfile::tempdir().unwrap();
    let user_key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let key_server =
        TestSshServer::start(ServerAuth::PublicKey(user_key.public_key().clone()), |_| {
            ExecReply::ok("vault-ok\n")
        });
    let known_hosts = key_server.write_known_hosts(dir.path());
    let vault_conn = Connection {
        name: "vault-host".into(),
        host: "127.0.0.1".into(),
        port: key_server.port,
        user: "deploy".into(),
        vault_key: Some("deploy-key".into()),
        ..Connection::default()
    };
    let store = Arc::new(crate::keeper_store::MemoryStore::holding("master-pass"));

    let mut app = TestApp::new();
    app.update(|cx| {
        SshRuntime::install(cx).unwrap();
        let mut vault = Vault::new(SecretString::from("master-pass"));
        vault.set(
            Key::SshKey {
                name: "deploy-key".into(),
            },
            SecretString::from("key".to_owned()),
        );
        let path = dir.path().join("vault.age");
        std::fs::write(&path, b"locked fixture").unwrap();
        Keeper::install_at_with_store(
            path,
            true,
            Arc::clone(&store) as Arc<dyn crate::keeper_store::CredentialStore>,
            cx,
        );
        Keeper::adopt(vault, cx);
        Keeper::lock(cx);
    });
    let rig = CoordinatorRig::install(
        &mut app,
        dir.path().to_path_buf(),
        known_hosts,
        vec![vault_conn],
    );
    let mcp = McpHarness::start(socket_path(dir.path()), &app);

    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "v-1",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "vault-host", "command": "id" }
        }
    }));
    let (id, _) = rig.wait_for_decision(&mut app);
    rig.answer(&mut app, id, CHOICE_ALLOW_ONCE);
    wait_until(&mut app, |app| rig.has_vault_unlock(app));
    assert_eq!(store.reads(), 0, "the Agent's request waits for the person");
    app.update(|cx| {
        rig.decisions
            .update(cx, |d, cx| d.cancel_agent_vault_unlocks(cx));
    });
    let v1 = mcp.recv_id("v-1", &app);
    assert_eq!(
        v1["result"]["structuredContent"]["error"],
        "user_action_required"
    );
    assert_eq!(store.reads(), 0, "and giving up does not read it either");
}

#[cfg(unix)]
#[test]
fn list_hosts_query_ranks_exact_match_first_and_reports_grant_active() {
    let dir = tempfile::tempdir().unwrap();
    let known_hosts = dir.path().join("known_hosts");
    let make_conn = |name: &str, host: &str, user: &str| Connection {
        name: name.into(),
        host: host.into(),
        port: 22,
        user: user.into(),
        ..Connection::default()
    };

    let mut gamma = make_conn("gamma", "10.0.0.9", "ops");
    gamma.group = Some("alpha-cluster".into());
    gamma.tags = vec!["production".into(), "db".into()];

    let mut delta = make_conn("delta", "10.0.0.10", "ops");
    delta.tags = vec!["alpha-tag".into()];

    let mut epsilon = make_conn("epsilon", "10.0.0.11", "ops");
    epsilon.tags = vec!["staging".into()];

    let connections = vec![
        make_conn("alpha-public", "10.0.0.1", "ops"),
        gamma,
        make_conn("prod-alpha", "10.0.0.3", "ops"),
        make_conn("alpha public", "10.0.0.2", "ops"),
        make_conn("beta", "alpha.internal", "ops"),
        delta,
        epsilon,
        make_conn("alpha", "10.0.0.5", "deploy"),
    ];

    let mut app = TestApp::new();
    app.update(|cx| SshRuntime::install(cx).unwrap());
    let rig = CoordinatorRig::install(
        &mut app,
        dir.path().to_path_buf(),
        known_hosts,
        connections.clone(),
    );
    let mcp = McpHarness::start(socket_path(dir.path()), &app);

    // 1. Query ranks exact alias first, then prefix, substring, host/user, then group/tags.
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "q-1",
        "method": "tools/call",
        "params": { "name": "list_hosts", "arguments": { "query": "alpha" } }
    }));
    let q1 = mcp.recv_id("q-1", &app);
    assert_eq!(q1["result"]["isError"], false);
    let hosts = q1["result"]["structuredContent"]["hosts"]
        .as_array()
        .unwrap();
    let aliases: Vec<&str> = hosts.iter().map(|h| h["alias"].as_str().unwrap()).collect();
    assert_eq!(
        aliases,
        vec![
            "alpha",
            "alpha-public",
            "alpha public",
            "prod-alpha",
            "beta",
            "gamma",
            "delta",
        ]
    );
    assert!(hosts.iter().all(|h| h["grant_active"] == json!(false)));
    // Untagged/ungrouped host omits group and always returns tags as an array.
    assert!(hosts[0].get("group").is_none());
    assert_eq!(hosts[0]["tags"], json!([]));
    // Grouped/tagged host includes group and tags.
    assert_eq!(hosts[5]["alias"], "gamma");
    assert_eq!(hosts[5]["group"], "alpha-cluster");
    assert_eq!(hosts[5]["tags"], json!(["production", "db"]));

    // 1b. Querying "prod" matches alias before tag ("prod-alpha" before "gamma").
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "q-prod",
        "method": "tools/call",
        "params": { "name": "list_hosts", "arguments": { "query": "prod" } }
    }));
    let q_prod = mcp.recv_id("q-prod", &app);
    let prod_hosts = q_prod["result"]["structuredContent"]["hosts"]
        .as_array()
        .unwrap();
    let prod_aliases: Vec<&str> = prod_hosts
        .iter()
        .map(|h| h["alias"].as_str().unwrap())
        .collect();
    assert_eq!(prod_aliases, vec!["prod-alpha", "gamma"]);

    // 2. Granting "alpha" sets grant_active = true only for "alpha".
    app.update(|cx| {
        rig.coordinator.update(cx, |c, cx| {
            let alpha = connections.iter().find(|x| x.name == "alpha").unwrap();
            let fp = GrantFingerprint::for_connection(alpha, &connections);
            c.record_grant("alpha", fp, cx);
        });
    });

    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "q-2",
        "method": "tools/call",
        "params": { "name": "list_hosts", "arguments": { "query": "alpha" } }
    }));
    let q2 = mcp.recv_id("q-2", &app);
    let hosts = q2["result"]["structuredContent"]["hosts"]
        .as_array()
        .unwrap();
    assert_eq!(hosts[0]["alias"], "alpha");
    assert_eq!(hosts[0]["grant_active"], true);
    assert!(hosts[1..].iter().all(|h| h["grant_active"] == json!(false)));

    // 3. Editing "alpha" via on_connections_changed invalidates its Grant so grant_active drops to false.
    let mut edited = connections.clone();
    edited.iter_mut().find(|c| c.name == "alpha").unwrap().host = "10.0.0.99".into();
    edit_saved(&mut app, &edited);
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "q-3",
        "method": "tools/call",
        "params": { "name": "list_hosts", "arguments": { "query": "alpha" } }
    }));
    let q3 = mcp.recv_id("q-3", &app);
    let hosts = q3["result"]["structuredContent"]["hosts"]
        .as_array()
        .unwrap();
    assert_eq!(hosts[0]["alias"], "alpha");
    assert_eq!(hosts[0]["grant_active"], false);

    // 4. run_command still requires an exact alias (prefix "alph" is rejected).
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "run-prefix",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "alph", "command": "uptime" }
        }
    }));
    let prefix_res = mcp.recv_id("run-prefix", &app);
    assert_eq!(prefix_res["result"]["isError"], true);
    assert_eq!(prefix_res["result"]["structuredContent"]["error"], "denied");
}

#[cfg(unix)]
#[test]
fn run_command_timeout_reports_all_three_phases_and_partial_output() {
    let dir = tempfile::tempdir().unwrap();
    let server = TestSshServer::start(ServerAuth::Password(TEST_PASSWORD), |cmd| {
        if cmd == "no-ack" {
            ExecReply {
                stdout: Vec::new(),
                stderr: Vec::new(),
                exit_status: 0,
                delay: Duration::from_secs(5),
                ack: false,
                delay_after_output: Duration::ZERO,
            }
        } else {
            ExecReply {
                stdout: b"step 1 done\n".to_vec(),
                stderr: b"still waiting\n".to_vec(),
                exit_status: 0,
                delay: Duration::ZERO,
                ack: true,
                delay_after_output: Duration::from_secs(5),
            }
        }
    });
    let known_hosts = server.write_known_hosts(dir.path());

    // Blackhole TCP listener for not_dispatched timeout during connection setup.
    let blackhole = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let blackhole_port = blackhole.local_addr().unwrap().port();
    let blackhole_thread = std::thread::spawn(move || {
        if let Ok((stream, _)) = blackhole.accept() {
            std::thread::sleep(Duration::from_secs(3));
            drop(stream);
        }
    });

    let live = saved_password_conn("live", server.port);
    let stalled = saved_password_conn("stalled", blackhole_port);
    approve_password_cmd(dir.path(), &live);
    approve_password_cmd(dir.path(), &stalled);

    let mut app = TestApp::new();
    app.update(|cx| SshRuntime::install(cx).unwrap());
    let conns = vec![live.clone(), stalled.clone()];
    let rig = CoordinatorRig::install(
        &mut app,
        dir.path().to_path_buf(),
        known_hosts,
        conns.clone(),
    );
    app.update(|cx| {
        rig.coordinator.update(cx, |c, cx| {
            for conn in &conns {
                let fp = GrantFingerprint::for_connection(conn, &conns);
                c.record_grant(&conn.name, fp, cx);
            }
        });
    });
    let mcp = McpHarness::start(socket_path(dir.path()), &app);

    // 1. Stalled TCP handshake -> timed_out with phase = not_dispatched.
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "to-connect",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "stalled", "command": "uptime", "timeout_secs": 1 }
        }
    }));
    let r_connect = mcp.recv_id("to-connect", &app);
    assert_eq!(r_connect["result"]["isError"], true);
    assert_eq!(
        r_connect["result"]["structuredContent"]["error"],
        "timed_out"
    );
    assert_eq!(
        r_connect["result"]["structuredContent"]["phase"],
        "not_dispatched"
    );
    assert!(
        !r_connect["result"]["structuredContent"]["message"]
            .as_str()
            .unwrap()
            .contains("remote process stop is not guaranteed")
    );
    assert_eq!(r_connect["result"]["structuredContent"]["stdout"], "");
    assert_eq!(r_connect["result"]["structuredContent"]["stderr"], "");
    assert!(
        r_connect["result"]["structuredContent"]["duration_ms"]
            .as_u64()
            .unwrap()
            >= 900
    );

    // 2. Exec sent on wire without server channel_success -> phase = dispatch_uncertain.
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "to-uncertain",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "live", "command": "no-ack", "timeout_secs": 1 }
        }
    }));
    let r_uncertain = mcp.recv_id("to-uncertain", &app);
    assert_eq!(r_uncertain["result"]["isError"], true);
    assert_eq!(
        r_uncertain["result"]["structuredContent"]["error"],
        "timed_out"
    );
    assert_eq!(
        r_uncertain["result"]["structuredContent"]["phase"],
        "dispatch_uncertain"
    );
    assert!(
        r_uncertain["result"]["structuredContent"]["message"]
            .as_str()
            .unwrap()
            .contains("remote process stop is not guaranteed")
    );
    assert_eq!(r_uncertain["result"]["structuredContent"]["stdout"], "");
    assert_eq!(r_uncertain["result"]["structuredContent"]["stderr"], "");

    // 3. Server accepted and streamed partial output before timing out -> phase = running.
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "to-running",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "live", "command": "slow-partial", "timeout_secs": 1 }
        }
    }));
    let r_running = mcp.recv_id("to-running", &app);
    assert_eq!(r_running["result"]["isError"], true);
    assert_eq!(
        r_running["result"]["structuredContent"]["error"],
        "timed_out"
    );
    assert_eq!(r_running["result"]["structuredContent"]["phase"], "running");
    assert!(
        r_running["result"]["structuredContent"]["message"]
            .as_str()
            .unwrap()
            .contains("remote process stop is not guaranteed")
    );
    assert_eq!(
        r_running["result"]["structuredContent"]["stdout"],
        "step 1 done\n"
    );
    assert_eq!(
        r_running["result"]["structuredContent"]["stderr"],
        "still waiting\n"
    );
    assert_eq!(
        r_running["result"]["structuredContent"]["stdout_truncated"],
        false
    );
    assert_eq!(
        r_running["result"]["structuredContent"]["stderr_truncated"],
        false
    );
    assert!(
        r_running["result"]["structuredContent"]["duration_ms"]
            .as_u64()
            .unwrap()
            >= 900
    );

    let _ = rig;
    let _ = blackhole_thread.join();
}

#[cfg(unix)]
#[test]
fn vault_unlock_wait_resumes_once_and_never_runs_expired_or_cancelled_requests() {
    let dir = tempfile::tempdir().unwrap();
    let user_key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let pem = user_key
        .to_openssh(russh::keys::ssh_key::LineEnding::LF)
        .unwrap()
        .to_string();
    let server = TestSshServer::start(
        ServerAuth::PublicKey(user_key.public_key().clone()),
        |cmd| ExecReply::ok(&format!("unlocked:{cmd}\n")),
    );
    let known_hosts = server.write_known_hosts(dir.path());
    let vault_conn = Connection {
        name: "alpha".into(),
        host: "127.0.0.1".into(),
        port: server.port,
        user: "deploy".into(),
        vault_key: Some("deploy-key".into()),
        ..Connection::default()
    };

    let make_vault = || {
        let mut vault = Vault::new(SecretString::from("master-pass"));
        vault.set(
            Key::SshKey {
                name: "deploy-key".into(),
            },
            SecretString::from(pem.clone()),
        );
        vault
    };

    let mut app = TestApp::new();
    app.update(|cx| {
        SshRuntime::install(cx).unwrap();
        let path = dir.path().join("vault.age");
        // Headless attempts only check that a vault exists. A real Keychain read is never needed.
        std::fs::write(&path, b"locked fixture").unwrap();
        Keeper::install_at_with_keychain(path, true, cx);
        Keeper::adopt(make_vault(), cx);
        Keeper::lock(cx);
    });

    let rig = CoordinatorRig::install(
        &mut app,
        dir.path().to_path_buf(),
        known_hosts,
        vec![vault_conn.clone()],
    );
    let mcp = McpHarness::start(socket_path(dir.path()), &app);
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "init",
        "method": "initialize",
        "params": { "protocolVersion": "2025-06-18", "clientInfo": { "name": "Codex" } }
    }));
    let _ = mcp.recv_id("init", &app);

    // 1. Approval gate runs FIRST; vault wait starts only after approval and resumes once unlocked
    //    via the real Keeper::subscribe wiring on AgentCoordinator (with zero windows open!).
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "vw-1",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "alpha", "command": "uptime" },
            "_meta": { "progressToken": "p-vw-1" }
        }
    }));
    let (dec_id, _) = rig.wait_for_decision(&mut app);
    // While approval is pending, no vault unlock waiter may exist yet.
    assert!(!rig.has_vault_unlock(&mut app));
    rig.answer(&mut app, dec_id, CHOICE_ALLOW_UNTIL_LOCK);

    // Vault waiter appears + background attention cue fires; zero SSH dials or Keychain attempts yet.
    wait_until(&mut app, |app| rig.has_vault_unlock(app));
    assert_eq!(server.connections.load(Ordering::SeqCst), 0);
    app.update(|cx| {
        assert!(!Keeper::keychain_attempted(cx));
        {
            let cues = rig.attention.cues.lock().unwrap();
            assert!(cues.iter().any(|c| c.title.contains("Unlock vault")));
        }
        // Human unlocks the vault -> Keeper::subscribe auto-resolves the waiting Decision!
        Keeper::adopt(make_vault(), cx);
    });

    let mut saw_vault_progress = false;
    let res1 = loop {
        let msg = mcp.recv_next(&app);
        if msg.get("method").and_then(Value::as_str) == Some("notifications/progress")
            && msg["params"]["message"] == WAITING_FOR_VAULT_UNLOCK_MESSAGE
        {
            saw_vault_progress = true;
            continue;
        }
        if msg.get("id") == Some(&json!("vw-1")) {
            break msg;
        }
    };
    assert!(saw_vault_progress);
    assert_eq!(res1["result"]["isError"], false);
    assert_eq!(
        res1["result"]["structuredContent"]["stdout"],
        "unlocked:uptime\n"
    );
    assert_eq!(server.connections.load(Ordering::SeqCst), 1);

    // 2. Lock vault again (grant stays active unless lock_on_sleep); wait expires ->
    //    returns vault_locked, and unlocking later MUST NOT execute the expired command.
    app.update(Keeper::lock);
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "vw-exp",
        "method": "tools/call",
        "params": { "name": "run_command", "arguments": { "host": "alpha", "command": "stale-cmd" } }
    }));
    wait_until(&mut app, |app| rig.has_vault_unlock(app));
    app.update(|cx| {
        let expired = rig.decisions.update(cx, |d, cx| {
            d.sweep_at(Instant::now() + Duration::from_secs(61), cx)
        });
        assert_eq!(expired, 1);
    });
    let exp_res = mcp.recv_id("vw-exp", &app);
    assert_eq!(exp_res["result"]["isError"], true);
    assert_eq!(
        exp_res["result"]["structuredContent"]["error"],
        "user_action_required"
    );
    assert_eq!(
        exp_res["result"]["structuredContent"]["reason"],
        "vault_locked"
    );

    // Unlocking the vault later must not run stale-cmd.
    app.update(|cx| {
        Keeper::adopt(make_vault(), cx);
    });
    app.run_until_parked();
    assert_eq!(server.connections.load(Ordering::SeqCst), 1);
    assert_eq!(*server.commands.lock().unwrap(), vec!["uptime".to_owned()]);

    // 3. Human clicks Cancel while waiting -> returns vault_locked immediately.
    app.update(Keeper::lock);
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "vw-cancel",
        "method": "tools/call",
        "params": { "name": "run_command", "arguments": { "host": "alpha", "command": "cancelled-cmd" } }
    }));
    wait_until(&mut app, |app| rig.has_vault_unlock(app));
    app.update(|cx| {
        assert_eq!(
            rig.decisions
                .update(cx, |d, cx| d.cancel_agent_vault_unlocks(cx)),
            1
        );
    });
    let cancel_res = mcp.recv_id("vw-cancel", &app);
    assert_eq!(cancel_res["result"]["isError"], true);
    assert_eq!(
        cancel_res["result"]["structuredContent"]["error"],
        "user_action_required"
    );
    assert_eq!(
        cancel_res["result"]["structuredContent"]["reason"],
        "vault_locked"
    );
    assert_eq!(server.connections.load(Ordering::SeqCst), 1);
}

#[cfg(unix)]
#[test]
fn tern_exec_streams_before_exit_separates_stdout_stderr_preserves_exit_code_and_handles_cancel() {
    use tokio::io::AsyncReadExt as _;
    use tokio::sync::watch;

    use super::exec_cli::{ExecCliArgs, run_client};

    let dir = tempfile::tempdir().unwrap();
    let release_gate = Arc::new(tokio::sync::Notify::new());
    let release_srv = Arc::clone(&release_gate);
    let server = TestSshServer::start(ServerAuth::Password(TEST_PASSWORD), move |cmd| {
        if cmd == "follow-logs" {
            ExecReply {
                stdout: b"tail-line-1\n".to_vec(),
                stderr: Vec::new(),
                exit_status: 0,
                delay: Duration::ZERO,
                ack: true,
                delay_after_output: Duration::from_secs(30),
            }
        } else {
            let _ = &release_srv;
            ExecReply {
                stdout: b"first-line\n".to_vec(),
                stderr: b"warn-line\n".to_vec(),
                exit_status: 7,
                delay: Duration::ZERO,
                ack: true,
                delay_after_output: Duration::from_millis(600),
            }
        }
    });
    let known_hosts = server.write_known_hosts(dir.path());
    let alpha = saved_password_conn("alpha", server.port);
    approve_password_cmd(dir.path(), &alpha);

    let mut app = TestApp::new();
    app.update(|cx| SshRuntime::install(cx).unwrap());
    let conns = vec![alpha.clone()];
    let rig = CoordinatorRig::install(
        &mut app,
        dir.path().to_path_buf(),
        known_hosts,
        conns.clone(),
    );
    app.update(|cx| {
        rig.coordinator.update(cx, |c, cx| {
            let fp = GrantFingerprint::for_connection(&alpha, &conns);
            c.record_grant("alpha", fp, cx);
        });
    });
    let sock = socket_path(dir.path());
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();

    // 1. Live streaming: first stdout line arrives BEFORE exit; stderr stays separate; exit code 7.
    let (mut out_w, mut out_r) = tokio::io::duplex(16 * 1024);
    let (mut err_w, mut err_r) = tokio::io::duplex(16 * 1024);
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let sock1 = sock.clone();
    let client_task = rt.spawn(async move {
        let code = run_client(
            &sock1,
            ExecCliArgs {
                host: "alpha".into(),
                command: "build".into(),
                timeout_secs: None,
            },
            &mut out_w,
            &mut err_w,
            cancel_rx,
        )
        .await
        .unwrap();
        drop(out_w);
        drop(err_w);
        code
    });

    // Pump GPUI while waiting for the first streamed chunk BEFORE the 600ms exit delay finishes.
    let first_chunk_task = rt.spawn(async move {
        let mut buf = vec![0u8; 64];
        let n = out_r.read(&mut buf).await.unwrap();
        let first = String::from_utf8(buf[..n].to_vec()).unwrap();
        let mut rest = Vec::new();
        out_r.read_to_end(&mut rest).await.unwrap();
        let mut err_buf = Vec::new();
        err_r.read_to_end(&mut err_buf).await.unwrap();
        (
            first,
            String::from_utf8(rest).unwrap(),
            String::from_utf8(err_buf).unwrap(),
        )
    });

    wait_until(&mut app, |_| {
        client_task.is_finished() && first_chunk_task.is_finished()
    });
    let exit_code = rt.block_on(client_task).unwrap();
    let (first_out, rest_out, stderr_text) = rt.block_on(first_chunk_task).unwrap();
    assert_eq!(exit_code, 7);
    assert_eq!(format!("{first_out}{rest_out}"), "first-line\n");
    assert_eq!(stderr_text, "warn-line\n");
    assert_eq!(
        rig.outcomes(&app).last().map(String::as_str),
        Some("tern exec ran command on alpha (exit 7)")
    );

    // 2. Ctrl-C during follow stream returns 130 promptly after first line arrives.
    let (mut out_w, mut out_r) = tokio::io::duplex(16 * 1024);
    let (mut err_w, mut err_r) = tokio::io::duplex(16 * 1024);
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let follow_task = rt.spawn(async move {
        let code = run_client(
            &sock,
            ExecCliArgs {
                host: "alpha".into(),
                command: "follow-logs".into(),
                timeout_secs: None,
            },
            &mut out_w,
            &mut err_w,
            cancel_rx,
        )
        .await
        .unwrap();
        drop(out_w);
        drop(err_w);
        code
    });

    let first_follow = rt.spawn(async move {
        let mut buf = vec![0u8; 64];
        let n = out_r.read(&mut buf).await.unwrap();
        String::from_utf8(buf[..n].to_vec()).unwrap()
    });

    wait_until(&mut app, |_| first_follow.is_finished());
    assert_eq!(rt.block_on(first_follow).unwrap(), "tail-line-1\n");
    // Simulate Ctrl-C while remote follow command is still running (30s sleep).
    cancel_tx.send_replace(true);
    wait_until(&mut app, |_| follow_task.is_finished());
    assert_eq!(rt.block_on(follow_task).unwrap(), 130);

    let err_out = rt.block_on(async move {
        let mut s = String::new();
        err_r.read_to_string(&mut s).await.unwrap();
        s
    });
    assert!(
        err_out.contains("remote process stop is not guaranteed"),
        "expected honest RFC 4254 signal note in stderr, got: {err_out}"
    );
    let _ = rig;
}

#[cfg(unix)]
#[test]
fn host_edit_cancels_pending_decision_and_invalidates_grant_without_touching_other_hosts() {
    let dir = tempfile::tempdir().unwrap();
    let known_hosts = dir.path().join("known_hosts");
    let bastion = Connection {
        name: "bastion".into(),
        host: "10.0.0.1".into(),
        port: 22,
        user: "ops".into(),
        ..Connection::default()
    };
    let mut app_host = Connection {
        name: "app".into(),
        host: "10.0.0.2".into(),
        port: 22,
        user: "deploy".into(),
        proxy_jump: "bastion".into(),
        ..Connection::default()
    };
    let other = Connection {
        name: "other".into(),
        host: "10.0.0.3".into(),
        port: 22,
        user: "deploy".into(),
        ..Connection::default()
    };
    let conns = vec![bastion.clone(), app_host.clone(), other.clone()];

    let mut app = TestApp::new();
    app.update(|cx| SshRuntime::install(cx).unwrap());
    let rig = CoordinatorRig::install(
        &mut app,
        dir.path().to_path_buf(),
        known_hosts,
        conns.clone(),
    );
    let mcp = McpHarness::start(socket_path(dir.path()), &app);

    // Record a Grant for "other" so we verify it survives edits to "app" and "bastion".
    app.update(|cx| {
        rig.coordinator.update(cx, |c, cx| {
            let fp = GrantFingerprint::for_connection(&other, &conns);
            c.record_grant("other", fp, cx);
        });
    });

    // 1. Direct edit of "app"'s host cancels its pending Agent Decision immediately.
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "edit-1",
        "method": "tools/call",
        "params": { "name": "run_command", "arguments": { "host": "app", "command": "uptime" } }
    }));
    let _ = rig.wait_for_decision(&mut app);

    app_host.host = "10.0.0.99".into();
    let edited = vec![bastion.clone(), app_host.clone(), other.clone()];
    edit_saved(&mut app, &edited);
    let r1 = mcp.recv_id("edit-1", &app);
    assert_eq!(r1["result"]["isError"], true);
    assert_eq!(r1["result"]["structuredContent"]["error"], "denied");
    assert!(app.read(|cx| rig.decisions.read(cx).is_empty()));
    assert_eq!(
        app.read(|cx| rig.coordinator.read(cx).snapshot().grants.len()),
        1,
        "other host's Grant must survive"
    );

    // 2. Transitive edit of "bastion" (referenced via ProxyJump) ALSO cancels "app"'s pending card.
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "edit-2",
        "method": "tools/call",
        "params": { "name": "run_command", "arguments": { "host": "app", "command": "uptime" } }
    }));
    let _ = rig.wait_for_decision(&mut app);

    let mut bastion2 = bastion;
    bastion2.port = 2222;
    let edited2 = vec![bastion2, app_host, other];
    edit_saved(&mut app, &edited2);
    let r2 = mcp.recv_id("edit-2", &app);
    assert_eq!(r2["result"]["isError"], true);
    assert_eq!(r2["result"]["structuredContent"]["error"], "denied");
    assert!(app.read(|cx| rig.decisions.read(cx).is_empty()));
}

#[cfg(unix)]
#[test]
fn invalidation_matrix_clears_grants_and_agent_decisions_while_preserving_clipboard() {
    let dir = tempfile::tempdir().unwrap();
    let known_hosts = dir.path().join("known_hosts");
    let staging = Connection {
        name: "staging".into(),
        host: "10.0.0.1".into(),
        port: 22,
        user: "deploy".into(),
        ..Connection::default()
    };
    let conns = vec![staging.clone()];

    let mut app = TestApp::new();
    app.update(|cx| SshRuntime::install(cx).unwrap());
    let rig = CoordinatorRig::install(
        &mut app,
        dir.path().to_path_buf(),
        known_hosts,
        conns.clone(),
    );

    let seed = |app: &mut TestApp| {
        app.update(|cx| {
            rig.coordinator.update(cx, |c, cx| {
                let fp = GrantFingerprint::for_connection(&staging, &conns);
                c.record_grant("staging", fp, cx);
            });
            rig.decisions.update(cx, |d, cx| {
                let _ = d.enqueue_agent_approval(
                    "staging".into(),
                    DecisionPrompt::new("Run uptime?", Vec::new()),
                    Some(Duration::from_secs(60)),
                    cx,
                );
                let _ = d.enqueue_agent_vault_unlock(
                    "Claude Code",
                    "staging",
                    Duration::from_secs(60),
                    cx,
                );
                d.enqueue_clipboard(
                    gpui::WeakEntity::new_invalid(),
                    "user@staging".into(),
                    "Allow clipboard?".into(),
                    Vec::new(),
                    cx,
                );
            });
        });
    };

    // 1. Sleep / screen lock clears Grant + Agent Approval + Agent Vault Unlock, leaves Clipboard.
    seed(&mut app);
    app.update(|cx| {
        let count = rig
            .coordinator
            .update(cx, |c, cx| c.on_sleep_or_lock(Cause::Sleep, cx));
        assert_eq!(count.grants, 1);
        assert_eq!(count.decisions, 2);
        assert!(rig.coordinator.read(cx).snapshot().grants.is_empty());
        assert!(
            rig.decisions
                .read(cx)
                .has_matching(|k| matches!(k, DecisionKind::Clipboard { .. }))
        );
        assert!(
            !rig.decisions
                .read(cx)
                .has_matching(|k| matches!(k, DecisionKind::AgentApproval { .. }))
        );
        assert!(!rig.decisions.read(cx).has_agent_vault_unlocks());
    });

    // 2. Pause clears Grant + Agent Decisions.
    seed(&mut app);
    app.update(|cx| {
        rig.coordinator
            .update(cx, |c, cx| c.set_paused(true, cx).unwrap());
        assert!(rig.coordinator.read(cx).snapshot().grants.is_empty());
        assert!(!rig.decisions.read(cx).has_agent_vault_unlocks());
        rig.coordinator
            .update(cx, |c, cx| c.set_paused(false, cx).unwrap());
    });

    // 3. Revoke all clears Grant + Agent Decisions.
    seed(&mut app);
    app.update(|cx| {
        let count = rig.coordinator.update(cx, |c, cx| c.revoke_all(cx));
        assert_eq!(count.grants, 1);
        assert_eq!(count.decisions, 2);
        assert!(rig.coordinator.read(cx).snapshot().grants.is_empty());
        assert!(!rig.decisions.read(cx).has_agent_vault_unlocks());
    });

    // 4. Disable clears Grant + Agent Decisions and stops broker.
    seed(&mut app);
    app.update(|cx| {
        rig.coordinator
            .update(cx, |c, cx| c.set_enabled(false, cx).unwrap());
        assert!(!rig.coordinator.read(cx).has_broker());
        assert!(rig.coordinator.read(cx).snapshot().grants.is_empty());
        assert!(!rig.decisions.read(cx).has_agent_vault_unlocks());
        assert!(
            rig.decisions
                .read(cx)
                .has_matching(|k| matches!(k, DecisionKind::Clipboard { .. }))
        );
    });
}

#[cfg(unix)]
#[test]
fn agent_command_run_with_no_window_is_recorded_in_activity_log() {
    let dir = tempfile::tempdir().unwrap();
    let server = TestSshServer::start(ServerAuth::Password(TEST_PASSWORD), |cmd| {
        ExecReply::ok(&format!("ran: {cmd}\n"))
    });
    let known_hosts = server.write_known_hosts(dir.path());
    let staging = saved_password_conn("staging", server.port);
    approve_password_cmd(dir.path(), &staging);
    crate::connections::save(dir.path(), std::slice::from_ref(&staging)).unwrap();

    let mut app = TestApp::new();
    let log = app.update(|cx| {
        SshRuntime::install(cx).unwrap();
        crate::activity_log::ActivityLog::install(cx)
    });
    let rig = CoordinatorRig::install(
        &mut app,
        dir.path().to_path_buf(),
        known_hosts,
        vec![staging],
    );

    let mcp = McpHarness::start(socket_path(dir.path()), &app);
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "run-windowless",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "staging", "command": "echo hello" }
        }
    }));

    let (id, _) = rig.wait_for_decision(&mut app);
    rig.answer(&mut app, id, CHOICE_ALLOW_ONCE);

    let res = mcp.recv_id("run-windowless", &app);
    assert_eq!(res["result"]["isError"], false);
    assert_eq!(res["result"]["structuredContent"]["exit_code"], 0);
    app.run_until_parked();

    let entries: Vec<(crate::messages::Kind, String)> = app.read(|cx| {
        log.read(cx)
            .entries()
            .map(|e| (e.kind, e.text.clone()))
            .collect()
    });
    assert_eq!(
        entries,
        vec![
            (
                crate::messages::Kind::Decision,
                "Allow command on staging?".to_owned()
            ),
            (
                crate::messages::Kind::Activity,
                "Approval needed for staging".to_owned()
            ),
            (
                crate::messages::Kind::Activity,
                "Claude Code ran command on staging (exit 0)".to_owned()
            ),
        ]
    );

    // Opening the main window afterwards shows what happened while it was closed, and a command
    // run with the window open is recorded once (not duplicated) and shown as today.
    let window = app.update(|cx| {
        cx.set_global(crate::keymap::Keymap::load(dir.path()));
        crate::keeper::Keeper::install_at(dir.path().join("vault.age"), cx);
        crate::saved_connections::SavedConnections::install(Some(dir.path().to_path_buf()), cx);
        crate::sync_module::SyncModule::install(Some(dir.path().to_path_buf()), cx);
        crate::updates::Updates::install_with(
            Some(dir.path().to_path_buf()),
            crate::updates::fake::Fake::new(),
            cx,
        );
        crate::shell::open_main_window_in(
            cx,
            Some(dir.path().to_path_buf()),
            Box::new(crate::tabs_store::DiskTabs::new(Some(
                dir.path().to_path_buf(),
            ))),
        )
        .unwrap()
    });
    app.run_until_parked();

    let after_open: Vec<(crate::messages::Kind, String)> = app.read(|cx| {
        crate::activity_log::ActivityLog::global(cx)
            .read(cx)
            .entries()
            .map(|e| (e.kind, e.text.clone()))
            .collect()
    });
    assert_eq!(after_open, entries);

    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "run-with-window",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "staging", "command": "echo second" }
        }
    }));
    let (id2, _) = rig.wait_for_decision(&mut app);
    rig.answer(&mut app, id2, CHOICE_ALLOW_ONCE);
    let res2 = mcp.recv_id("run-with-window", &app);
    assert_eq!(res2["result"]["isError"], false);
    app.run_until_parked();

    let after_second: Vec<(crate::messages::Kind, String)> = app.read(|cx| {
        crate::activity_log::ActivityLog::global(cx)
            .read(cx)
            .entries()
            .map(|e| (e.kind, e.text.clone()))
            .collect()
    });
    assert_eq!(after_second.len(), 6);
    assert_eq!(
        after_second[3..],
        [
            (
                crate::messages::Kind::Decision,
                "Allow command on staging?".to_owned()
            ),
            (
                crate::messages::Kind::Activity,
                "Approval needed for staging".to_owned()
            ),
            (
                crate::messages::Kind::Activity,
                "Claude Code ran command on staging (exit 0)".to_owned()
            ),
        ]
    );
    let shown = app.read(|cx| {
        let shell = window.read(cx).unwrap();
        let (status, titlebar) = shell.activity_slots(cx);
        status.or(titlebar).map(|s| s.to_string())
    });
    assert_eq!(
        shown.as_deref(),
        Some("Claude Code ran command on staging (exit 0)")
    );
}

/// An Agent's request is not the person's input: a command run through the real MCP path under a
/// Grant, four minutes into a five-minute idle time, leaves the vault to lock a minute later.
#[cfg(unix)]
#[test]
fn an_agents_request_does_not_push_back_the_idle_lock() {
    use crate::keeper::LockRule;

    let dir = tempfile::tempdir().unwrap();
    let user_key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let key_server =
        TestSshServer::start(ServerAuth::PublicKey(user_key.public_key().clone()), |_| {
            ExecReply::ok("vault-ok\n")
        });
    let known_hosts = key_server.write_known_hosts(dir.path());
    let vault_conn = Connection {
        name: "vault-host".into(),
        host: "127.0.0.1".into(),
        port: key_server.port,
        user: "deploy".into(),
        vault_key: Some("deploy-key".into()),
        ..Connection::default()
    };
    let mut app = TestApp::new();
    app.update(|cx| {
        SshRuntime::install(cx).unwrap();
        let mut vault = Vault::new(SecretString::from("master-pass"));
        let pem = user_key
            .to_openssh(russh::keys::ssh_key::LineEnding::LF)
            .unwrap();
        vault.set(
            Key::SshKey {
                name: "deploy-key".into(),
            },
            SecretString::from(pem.to_string()),
        );
        let path = dir.path().join("vault.age");
        std::fs::write(&path, b"locked fixture").unwrap();
        Keeper::install_at(path, cx);
        Keeper::adopt(vault, cx);
        let rule = LockRule {
            minutes: 5,
            on_sleep: true,
        };
        Keeper::set_lock_rule(rule, cx);
        Keeper::person_was_active(cx.background_executor().now(), cx);
    });
    let conns = vec![vault_conn];
    let rig = CoordinatorRig::install(
        &mut app,
        dir.path().to_path_buf(),
        known_hosts,
        conns.clone(),
    );
    app.update(|cx| rig.coordinator.update(cx, |c, cx| c.grant_all(&conns, cx)));
    let mcp = McpHarness::start(socket_path(dir.path()), &app);

    app.advance_clock(Duration::from_secs(4 * 60));
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "idle-1",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "vault-host", "command": "id" }
        }
    }));
    let ran = mcp.recv_id("idle-1", &app);
    assert!(
        ran.to_string().contains("vault-ok"),
        "the command ran: {ran}"
    );
    assert!(app.update(|cx| Keeper::len(cx).is_some()), "still open");

    app.advance_clock(Duration::from_secs(60));
    app.run_until_parked();

    assert!(
        app.update(|cx| Keeper::len(cx).is_none()),
        "five minutes since the person's last input, whatever the Agent did"
    );
}

#[cfg(unix)]
#[test]
fn bypass_permissions_runs_without_decisions_across_lock_while_honoring_pause_and_saved_hosts() {
    let dir = tempfile::tempdir().unwrap();
    let user_key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let key_path = dir.path().join("id_ed25519");
    std::fs::write(
        &key_path,
        user_key
            .to_openssh(russh::keys::ssh_key::LineEnding::LF)
            .unwrap()
            .as_bytes(),
    )
    .unwrap();
    let server = TestSshServer::start(
        ServerAuth::PublicKey(user_key.public_key().clone()),
        |cmd| {
            let reply = format!("ran:{cmd}\n");
            ExecReply::ok(&reply)
        },
    );
    let known_hosts = server.write_known_hosts(dir.path());
    let conn = Connection {
        name: "staging".into(),
        host: "127.0.0.1".into(),
        port: server.port,
        user: "deploy".into(),
        identity_file: Some(key_path.to_string_lossy().into_owned()),
        ..Connection::default()
    };

    let mut app = TestApp::new();
    app.update(|cx| SshRuntime::install(cx).unwrap());
    let rig = CoordinatorRig::install(&mut app, dir.path().to_path_buf(), known_hosts, vec![conn]);
    app.update(|cx| {
        rig.coordinator
            .update(cx, |c, cx| c.set_bypass_permissions(true, cx).unwrap());
    });
    assert!(
        crate::agents::store::load(dir.path())
            .unwrap()
            .bypass_permissions
    );

    let mcp = McpHarness::start(socket_path(dir.path()), &app);

    // 1. list_hosts reports grant_active = true while bypass is on.
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "list-1",
        "method": "tools/call",
        "params": { "name": "list_hosts", "arguments": {} }
    }));
    let list_res = mcp.recv_id("list-1", &app);
    assert_eq!(list_res["result"]["isError"], false);
    assert_eq!(
        list_res["result"]["structuredContent"]["hosts"][0]["grant_active"],
        true
    );

    // 2. run_command executes without raising any Decision.
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "run-1",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "staging", "command": "uptime" }
        }
    }));
    let res1 = mcp.recv_id("run-1", &app);
    assert_eq!(res1["result"]["isError"], false);
    assert_eq!(
        res1["result"]["structuredContent"]["stdout"],
        "ran:uptime\n"
    );
    assert!(app.read(|cx| rig.decisions.read(cx).is_empty()));

    // 3. Screen lock, sleep, and session switch do NOT break bypass mode.
    for cause in [Cause::ScreenLocked, Cause::Sleep, Cause::SessionSwitched] {
        app.update(|cx| {
            rig.coordinator
                .update(cx, |c, cx| c.on_sleep_or_lock(cause, cx));
        });
    }
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "run-after-lock",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "staging", "command": "whoami" }
        }
    }));
    let res2 = mcp.recv_id("run-after-lock", &app);
    assert_eq!(res2["result"]["isError"], false);
    assert_eq!(
        res2["result"]["structuredContent"]["stdout"],
        "ran:whoami\n"
    );
    assert!(app.read(|cx| rig.decisions.read(cx).is_empty()));

    // 4. Unknown hosts remain denied even with bypass on.
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "unknown-host",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "not-saved", "command": "id" }
        }
    }));
    let unknown = mcp.recv_id("unknown-host", &app);
    assert_eq!(unknown["result"]["isError"], true);
    assert_eq!(unknown["result"]["structuredContent"]["error"], "denied");

    // 5. Pause agents still blocks requests immediately.
    app.update(|cx| {
        rig.coordinator
            .update(cx, |c, cx| c.set_paused(true, cx).unwrap());
    });
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "paused-run",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "staging", "command": "id" }
        }
    }));
    let paused = mcp.recv_id("paused-run", &app);
    assert_eq!(
        paused["result"]["structuredContent"]["error"],
        "agents_paused"
    );

    // 6. Turning bypass off restores the Decision gate immediately.
    app.update(|cx| {
        rig.coordinator.update(cx, |c, cx| {
            c.set_paused(false, cx).unwrap();
            c.set_bypass_permissions(false, cx).unwrap();
        });
    });
    mcp.send(json!({
        "jsonrpc": "2.0",
        "id": "run-gated",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "staging", "command": "date" }
        }
    }));
    let (id, _) = rig.wait_for_decision(&mut app);
    rig.answer(&mut app, id, CHOICE_DENY);
    let gated = mcp.recv_id("run-gated", &app);
    assert_eq!(gated["result"]["isError"], true);
    assert_eq!(gated["result"]["structuredContent"]["error"], "denied");
}
