#![allow(clippy::unwrap_used)]

use std::time::Duration;

use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

use super::*;
use crate::agents::protocol::{AgentError, AgentErrorCode, BrokerMessage};

/// [`serve_stdio_in`] with no Agent settings to look at: a closed tern is never "MCP disabled".
/// The end-to-end tests dial a socket and nothing else.
async fn serve_stdio<R, W>(reader: R, writer: W, socket_path: PathBuf) -> io::Result<()>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    serve_stdio_in(reader, writer, socket_path, None).await
}

/// The one fake broker of these tests. It listens on `sock`, takes a connection per step, reads
/// the request and does what the step says. `finish` gives the requests it was sent, in order.
#[cfg(unix)]
struct FakeBroker {
    seen: std::sync::Arc<std::sync::Mutex<Vec<BrokerRequest>>>,
    task: tokio::task::JoinHandle<()>,
}

#[cfg(unix)]
enum Step {
    /// Answer with these frames.
    Frames(Vec<BrokerMessage>),
    /// Hang up without answering.
    HangUp,
    /// Answer with bytes that are not UTF-8.
    Garbage,
    /// Say `ready`, then wait for what the front sends next (a cancel) and answer late, as a
    /// broker that is slow to notice would.
    Stall(tokio::sync::oneshot::Sender<()>),
}

#[cfg(unix)]
impl FakeBroker {
    fn start(sock: &std::path::Path, steps: Vec<Step>) -> Self {
        let listener = tokio::net::UnixListener::bind(sock).unwrap();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let record = seen.clone();
        let task = tokio::spawn(async move {
            for step in steps {
                let (stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
                    .await
                    .unwrap()
                    .unwrap();
                let (r, mut w) = stream.into_split();
                let mut r = BufReader::new(r);
                let mut line = String::new();
                r.read_line(&mut line).await.unwrap();
                record
                    .lock()
                    .unwrap()
                    .push(serde_json::from_str(&line).unwrap());
                match step {
                    Step::Frames(frames) => {
                        for frame in frames {
                            write_json_line(&mut w, &frame).await.unwrap();
                        }
                    }
                    Step::HangUp => {}
                    Step::Garbage => {
                        w.write_all(b"\xff\xfe\n").await.unwrap();
                        w.flush().await.unwrap();
                    }
                    Step::Stall(ready) => {
                        let _ = ready.send(());
                        line.clear();
                        if r.read_line(&mut line).await.is_ok_and(|n| n > 0) {
                            record
                                .lock()
                                .unwrap()
                                .push(serde_json::from_str(&line).unwrap());
                            let late = AgentError::new(AgentErrorCode::Denied, "cancelled");
                            let late = BrokerMessage::Result(BrokerResult::Error(late));
                            let _ = write_json_line(&mut w, &late).await;
                        }
                    }
                }
            }
        });
        Self { seen, task }
    }

    async fn finish(self) -> Vec<BrokerRequest> {
        self.task.await.unwrap();
        self.seen.lock().unwrap().clone()
    }
}

#[cfg(unix)]
async fn recv_within<T>(rx: tokio::sync::oneshot::Receiver<T>, label: &str) -> T {
    let received = tokio::time::timeout(std::time::Duration::from_secs(5), rx).await;
    assert!(received.is_ok(), "timed out waiting for {label}");
    received.unwrap().unwrap()
}

async fn exchange(
    writer: &mut tokio::io::DuplexStream,
    reader: &mut BufReader<tokio::io::DuplexStream>,
    req: Value,
) -> Value {
    let mut line = serde_json::to_vec(&req).unwrap();
    line.push(b'\n');
    writer.write_all(&line).await.unwrap();
    writer.flush().await.unwrap();
    let mut out = String::new();
    reader.read_line(&mut out).await.unwrap();
    serde_json::from_str(&out).unwrap()
}

#[tokio::test]
async fn initialize_ping_tools_list_and_closed_tern_recovery_work_without_restarting() {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("agent.sock");
    crate::agents::store::save(
        dir.path(),
        &crate::agents::store::AgentConfig {
            enabled: true,
            paused: false,
            bypass_permissions: false,
        },
    )
    .unwrap();

    let (mut client_tx, server_rx) = tokio::io::duplex(64 * 1024);
    let (server_tx, client_rx) = tokio::io::duplex(64 * 1024);
    let mut client_rx = BufReader::new(client_rx);

    let server = tokio::spawn(serve_stdio_in(
        BufReader::new(server_rx),
        server_tx,
        sock.clone(),
        Some(dir.path().to_path_buf()),
    ));

    // 1. initialize works while tern is closed and records clientInfo.name.
    let init = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "clientInfo": { "name": "Cursor", "version": "1.0" }
            }
        }),
    )
    .await;
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(init["result"]["serverInfo"]["name"], "tern");

    // 2. notifications/initialized emits no response; ping answers immediately.
    client_tx
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .await
        .unwrap();
    let pong = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }),
    )
    .await;
    assert_eq!(pong["id"], 2);
    assert_eq!(pong["result"], json!({}));

    // 3. tools/list works while tern is closed and exposes typed schemas.
    let tools = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }),
    )
    .await;
    let list = tools["result"]["tools"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["name"], "list_hosts");
    assert_eq!(list[1]["name"], "run_command");
    assert_eq!(
        list[1]["inputSchema"]["required"],
        json!(["host", "command"])
    );

    // 4. tools/call while closed returns tern_not_running and keeps tern mcp alive.
    // Without a progress token the answer is at once: a front that waited would take a minute.
    let closed = tokio::time::timeout(
        Duration::from_secs(5),
        exchange(
            &mut client_tx,
            &mut client_rx,
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "list_hosts", "arguments": {} }
            }),
        ),
    )
    .await
    .unwrap();
    assert_eq!(closed["result"]["isError"], true);
    assert_eq!(
        closed["result"]["structuredContent"]["error"],
        "tern_not_running"
    );
    #[cfg(unix)]
    assert_eq!(
        closed["result"]["structuredContent"]["message"],
        "Ask the user to open Tern, then retry this request."
    );

    // 5. A call with progress support asks the user to open Tern, then resumes on the same ID.
    #[cfg(unix)]
    {
        let open_prompt = tokio::time::timeout(
            Duration::from_secs(5),
            exchange(
                &mut client_tx,
                &mut client_rx,
                json!({
                    "jsonrpc": "2.0",
                    "id": 5,
                    "method": "tools/call",
                    "params": {"name": "list_hosts", "_meta": {"progressToken": "opening"}}
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(open_prompt["method"], "notifications/progress");
        assert_eq!(
            open_prompt["params"],
            json!({"progressToken": "opening", "progress": 1, "message": "Open Tern to continue."})
        );

        let broker = FakeBroker::start(
            &sock,
            vec![Step::Frames(vec![
                BrokerMessage::Progress {
                    message: "checking...".into(),
                },
                BrokerMessage::Result(BrokerResult::Ok {
                    data: json!({
                        "hosts": [{ "alias": "staging", "host": "10.0.0.10", "user": "deploy", "port": 22, "grant_active": false }],
                        "usage": "call run_command"
                    }),
                }),
            ])],
        );

        let recovered: Value = tokio::time::timeout(Duration::from_secs(5), async {
            let mut line = String::new();
            client_rx.read_line(&mut line).await.unwrap();
            let progress: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(
                progress["params"],
                json!({"progressToken": "opening", "progress": 2, "message": "checking..."})
            );
            line.clear();
            client_rx.read_line(&mut line).await.unwrap();
            serde_json::from_str(&line).unwrap()
        })
        .await
        .unwrap();
        assert_eq!(
            broker.finish().await,
            vec![BrokerRequest::ListHosts {
                caller: Some("Cursor".into()),
                query: None,
            }]
        );
        assert_eq!(recovered["id"], 5);
        assert_eq!(recovered["result"]["isError"], false);
        assert_eq!(
            recovered["result"]["structuredContent"]["hosts"][0]["alias"],
            "staging"
        );
    }

    // 6. Malformed JSON and invalid params return JSON-RPC errors without crashing.
    client_tx.write_all(b"{bad json\n").await.unwrap();
    let mut line = String::new();
    client_rx.read_line(&mut line).await.unwrap();
    let parse_err: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(parse_err["error"]["code"], ERR_PARSE);

    let bad_tool = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": { "name": "run_command", "arguments": { "host": "staging" } }
        }),
    )
    .await;
    assert_eq!(bad_tool["error"]["code"], ERR_INVALID_PARAMS);

    drop(client_tx);
    server.await.unwrap().unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn notifications_cancelled_with_string_id_sends_broker_cancel_and_suppresses_response() {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("agent.sock");
    let (broker_ready_tx, broker_ready_rx) = tokio::sync::oneshot::channel::<()>();
    let broker = FakeBroker::start(&sock, vec![Step::Stall(broker_ready_tx)]);

    let (mut client_tx, server_rx) = tokio::io::duplex(64 * 1024);
    let (server_tx, client_rx) = tokio::io::duplex(64 * 1024);
    let mut client_rx = BufReader::new(client_rx);
    let server = tokio::spawn(serve_stdio(BufReader::new(server_rx), server_tx, sock));

    let call = json!({
        "jsonrpc": "2.0",
        "id": "req-str-1",
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "staging", "command": "echo hi" },
            "_meta": { "progressToken": "p-1" }
        }
    });
    let mut bytes = serde_json::to_vec(&call).unwrap();
    bytes.push(b'\n');
    client_tx.write_all(&bytes).await.unwrap();
    client_tx.flush().await.unwrap();

    recv_within(broker_ready_rx, "fake broker ready").await;

    let cancel = json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": { "requestId": "req-str-1" }
    });
    let mut cbytes = serde_json::to_vec(&cancel).unwrap();
    cbytes.push(b'\n');
    client_tx.write_all(&cbytes).await.unwrap();
    client_tx.flush().await.unwrap();

    let seen = broker.finish().await;
    assert!(matches!(
        seen.as_slice(),
        [
            BrokerRequest::RunCommand {
                wants_progress: true,
                ..
            },
            BrokerRequest::Cancel
        ]
    ));

    // Next ping responds immediately with its own id (no suppressed response for req-str-1).
    let pong = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({ "jsonrpc": "2.0", "id": "req-str-2", "method": "ping" }),
    )
    .await;
    assert_eq!(pong["id"], "req-str-2");
    assert_eq!(pong["result"], json!({}));

    drop(client_tx);
    server.await.unwrap().unwrap();
}

#[test]
fn extract_progress_token_accepts_non_empty_string_and_integers_only() {
    assert_eq!(
        extract_progress_token(&json!({ "_meta": { "progressToken": "tok" } })),
        Some(json!("tok"))
    );
    assert_eq!(
        extract_progress_token(&json!({ "_meta": { "progressToken": 7 } })),
        Some(json!(7))
    );
    assert_eq!(
        extract_progress_token(&json!({ "_meta": { "progressToken": "" } })),
        None
    );
    assert_eq!(
        extract_progress_token(&json!({ "_meta": { "progressToken": null } })),
        None
    );
    assert_eq!(
        extract_progress_token(&json!({ "_meta": { "progressToken": true } })),
        None
    );
    assert_eq!(extract_progress_token(&json!({})), None);
}

/// Validates a JSON object against our emitted MCP `outputSchema` (object/array/primitive types,
/// required keys, and `additionalProperties: false`).
fn assert_matches_object_schema(value: &Value, schema: &Value) {
    assert_eq!(schema["type"], "object");
    let obj = value.as_object().unwrap();
    let props = schema["properties"].as_object().unwrap();

    if let Some(required) = schema["required"].as_array() {
        for req in required {
            let key = req.as_str().unwrap();
            assert!(
                obj.contains_key(key),
                "missing required field '{key}' in {value}"
            );
        }
    }

    if schema["additionalProperties"] == json!(false) {
        for key in obj.keys() {
            assert!(
                props.contains_key(key),
                "unexpected additional field '{key}' in {value}"
            );
        }
    }

    for (key, val) in obj {
        let Some(prop_schema) = props.get(key) else {
            continue;
        };
        match prop_schema["type"].as_str().unwrap() {
            "string" => assert!(val.is_string(), "field '{key}' must be string: {val}"),
            "boolean" => assert!(val.is_boolean(), "field '{key}' must be bool: {val}"),
            "integer" => {
                assert!(
                    val.is_i64() || val.is_u64(),
                    "field '{key}' must be integer: {val}"
                );
                if let Some(min) = prop_schema.get("minimum").and_then(Value::as_i64) {
                    assert!(
                        val.as_i64().unwrap_or(i64::MAX) >= min,
                        "field '{key}' below minimum {min}: {val}"
                    );
                }
            }
            "array" => {
                let items = val.as_array().unwrap();
                let item_schema = &prop_schema["items"];
                match item_schema["type"].as_str().unwrap() {
                    "object" => {
                        for item in items {
                            assert_matches_object_schema(item, item_schema);
                        }
                    }
                    "string" => {
                        for item in items {
                            assert!(
                                item.is_string(),
                                "array item in '{key}' must be string: {item}"
                            );
                        }
                    }
                    other => {
                        assert_eq!(other, "object|string", "unsupported array item schema type")
                    }
                }
            }
            other => assert_eq!(
                other, "string|boolean|integer|array",
                "unsupported schema type"
            ),
        }
    }
}

#[tokio::test]
async fn initialize_negotiates_supported_protocol_version_and_gates_output_schema() {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("agent.sock");

    for (requested, expected, expect_output_schema) in [
        (Some("2025-06-18"), "2025-06-18", true),
        (Some("2025-03-26"), "2025-03-26", false),
        (Some("2024-11-05"), "2024-11-05", false),
        (Some("2099-01-01"), "2025-06-18", true),
        (None, "2025-06-18", true),
    ] {
        let (mut client_tx, server_rx) = tokio::io::duplex(64 * 1024);
        let (server_tx, client_rx) = tokio::io::duplex(64 * 1024);
        let mut client_rx = BufReader::new(client_rx);
        let server = tokio::spawn(serve_stdio(
            BufReader::new(server_rx),
            server_tx,
            sock.clone(),
        ));

        let params = match requested {
            Some(v) => json!({ "protocolVersion": v }),
            None => json!({}),
        };
        let init = exchange(
            &mut client_tx,
            &mut client_rx,
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": params }),
        )
        .await;
        assert_eq!(init["result"]["protocolVersion"], expected);

        let tools = exchange(
            &mut client_tx,
            &mut client_rx,
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        )
        .await;
        let list = tools["result"]["tools"].as_array().unwrap();
        assert_eq!(list.len(), 2);
        for tool in list {
            assert_eq!(
                tool.get("outputSchema").is_some(),
                expect_output_schema,
                "outputSchema presence mismatch for version {expected} on tool {}",
                tool["name"]
            );
        }

        drop(client_tx);
        server.await.unwrap().unwrap();
    }
}

#[test]
fn run_command_description_documents_environment_limits_and_is_error_semantics() {
    let payload = tools_list_payload();
    let list_hosts = &payload["tools"][0];
    assert_eq!(list_hosts["name"], "list_hosts");
    let list_desc = list_hosts["description"].as_str().unwrap();
    assert!(list_desc.contains("group"));
    assert!(list_desc.contains("tags"));
    assert!(list_desc.contains("safe to retry"));

    let run_cmd = &payload["tools"][1];
    assert_eq!(run_cmd["name"], "run_command");
    let desc = run_cmd["description"].as_str().unwrap();
    assert!(desc.contains("non-PTY"));
    assert!(desc.contains("non-interactive"));
    assert!(desc.contains("PATH"));
    assert!(desc.contains("sudo"));
    assert!(desc.contains("64 KiB"));
    assert!(desc.contains("stdout_truncated"));
    assert!(desc.contains("stderr_truncated"));
    assert!(desc.contains("isError"));
    assert!(desc.contains("exit_code"));
    assert!(desc.contains("tern_not_running"));
    assert!(desc.contains("unknown_outcome"));
    assert!(desc.contains("not_dispatched"));
    assert!(desc.contains("not guaranteed"));
    assert!(!desc.contains(".bashrc"));
    assert!(!desc.contains("ionice"));
}

#[cfg(unix)]
#[tokio::test]
async fn output_schema_matches_ok_nonzero_exit_and_preserves_vault_locked_reason() {
    use crate::agents::protocol::{
        HostSummary, ListHostsResponse, RunCommandResponse, UserActionReason,
    };

    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("agent.sock");

    let scripted_results = vec![
        BrokerResult::Ok {
            data: serde_json::to_value(ListHostsResponse {
                hosts: vec![
                    HostSummary {
                        alias: "alpha".into(),
                        host: "10.0.0.5".into(),
                        user: "deploy".into(),
                        port: 22,
                        group: Some("core".into()),
                        tags: vec!["production".into()],
                        grant_active: true,
                    },
                    HostSummary {
                        alias: "beta".into(),
                        host: "10.0.0.6".into(),
                        user: "ops".into(),
                        port: 22,
                        group: None,
                        tags: Vec::new(),
                        grant_active: false,
                    },
                ],
                usage: "call run_command".into(),
            })
            .unwrap(),
        },
        BrokerResult::Ok {
            data: serde_json::to_value(RunCommandResponse {
                host: "alpha".into(),
                exit_code: Some(0),
                signal: None,
                stdout: "ok\n".into(),
                stderr: String::new(),
                stdout_truncated: false,
                stderr_truncated: false,
                duration_ms: 42,
            })
            .unwrap(),
        },
        BrokerResult::Ok {
            data: serde_json::to_value(RunCommandResponse {
                host: "alpha".into(),
                exit_code: Some(7),
                signal: None,
                stdout: "partial\n".into(),
                stderr: "boom\n".into(),
                stdout_truncated: false,
                stderr_truncated: false,
                duration_ms: 19,
            })
            .unwrap(),
        },
        BrokerResult::Error(AgentError::user_action_required(
            UserActionReason::VaultLocked,
            "unlock vault in tern",
        )),
    ];

    let broker = FakeBroker::start(
        &sock,
        scripted_results
            .into_iter()
            .map(|result| Step::Frames(vec![BrokerMessage::Result(result)]))
            .collect(),
    );

    let (mut client_tx, server_rx) = tokio::io::duplex(64 * 1024);
    let (server_tx, client_rx) = tokio::io::duplex(64 * 1024);
    let mut client_rx = BufReader::new(client_rx);
    let server = tokio::spawn(serve_stdio(BufReader::new(server_rx), server_tx, sock));

    let init = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-06-18" }
        }),
    )
    .await;
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");

    let tools = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    )
    .await;
    let list_hosts_schema = &tools["result"]["tools"][0]["outputSchema"];
    let run_cmd_schema = &tools["result"]["tools"][1]["outputSchema"];

    // 1. list_hosts conforms to list_hosts.outputSchema.
    let hosts_res = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "list_hosts", "arguments": {} }
        }),
    )
    .await;
    assert_eq!(hosts_res["result"]["isError"], false);
    assert_matches_object_schema(&hosts_res["result"]["structuredContent"], list_hosts_schema);

    // 2. Normal exit 0 conforms to run_command.outputSchema.
    let ok_res = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "run_command", "arguments": { "host": "alpha", "command": "echo ok" } }
        }),
    )
    .await;
    assert_eq!(ok_res["result"]["isError"], false);
    assert_eq!(ok_res["result"]["structuredContent"]["exit_code"], 0);
    assert_matches_object_schema(&ok_res["result"]["structuredContent"], run_cmd_schema);

    // 3. Non-zero exit 7 still returns isError: false and conforms to run_command.outputSchema.
    let exit7_res = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": { "name": "run_command", "arguments": { "host": "alpha", "command": "exit 7" } }
        }),
    )
    .await;
    assert_eq!(exit7_res["result"]["isError"], false);
    assert_eq!(exit7_res["result"]["structuredContent"]["exit_code"], 7);
    assert_eq!(
        exit7_res["result"]["structuredContent"]["stdout"],
        "partial\n"
    );
    assert_eq!(exit7_res["result"]["structuredContent"]["stderr"], "boom\n");
    assert_matches_object_schema(&exit7_res["result"]["structuredContent"], run_cmd_schema);

    // 4. Structured broker error (vault_locked) preserves error, reason, and message.
    let locked_res = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": { "name": "run_command", "arguments": { "host": "alpha", "command": "whoami" } }
        }),
    )
    .await;
    assert_eq!(locked_res["result"]["isError"], true);
    assert_eq!(
        locked_res["result"]["structuredContent"]["error"],
        "user_action_required"
    );
    assert_eq!(
        locked_res["result"]["structuredContent"]["reason"],
        "vault_locked"
    );
    let text_json: Value =
        serde_json::from_str(locked_res["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text_json["reason"], "vault_locked");

    assert_eq!(broker.finish().await.len(), 4);
    drop(client_tx);
    server.await.unwrap().unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn list_hosts_forwards_query_and_rejects_non_string_query() {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("agent.sock");
    let broker = FakeBroker::start(
        &sock,
        vec![Step::Frames(vec![BrokerMessage::Result(
            BrokerResult::Ok {
                data: json!({
                    "hosts": [{ "alias": "alpha", "host": "10.0.0.5", "user": "deploy", "port": 22, "grant_active": true }],
                    "usage": "call run_command"
                }),
            },
        )])],
    );

    let (mut client_tx, server_rx) = tokio::io::duplex(64 * 1024);
    let (server_tx, client_rx) = tokio::io::duplex(64 * 1024);
    let mut client_rx = BufReader::new(client_rx);
    let server = tokio::spawn(serve_stdio(BufReader::new(server_rx), server_tx, sock));

    let res = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "list_hosts", "arguments": { "query": "alpha" } }
        }),
    )
    .await;
    assert_eq!(
        broker.finish().await,
        vec![BrokerRequest::ListHosts {
            caller: None,
            query: Some("alpha".into()),
        }]
    );
    assert_eq!(res["result"]["isError"], false);
    assert_eq!(
        res["result"]["structuredContent"]["hosts"][0]["grant_active"],
        true
    );

    let bad = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "list_hosts", "arguments": { "query": 42 } }
        }),
    )
    .await;
    assert_eq!(bad["error"]["code"], ERR_INVALID_PARAMS);

    drop(client_tx);
    server.await.unwrap().unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn closed_tern_with_local_mcp_access_off_asks_to_enable_it_and_does_not_wait() {
    let dir = tempfile::tempdir().unwrap();
    crate::agents::store::save(
        dir.path(),
        &crate::agents::store::AgentConfig {
            enabled: false,
            paused: false,
            bypass_permissions: false,
        },
    )
    .unwrap();
    let (mut client_tx, server_rx) = tokio::io::duplex(64 * 1024);
    let (server_tx, client_rx) = tokio::io::duplex(64 * 1024);
    let mut client_rx = BufReader::new(client_rx);
    let server = tokio::spawn(serve_stdio_in(
        BufReader::new(server_rx),
        server_tx,
        dir.path().join("agent.sock"),
        Some(dir.path().to_path_buf()),
    ));

    // A progress token would make a closed tern worth waiting for; a disabled one is not.
    let res = tokio::time::timeout(
        Duration::from_secs(5),
        exchange(
            &mut client_tx,
            &mut client_rx,
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": "list_hosts", "_meta": {"progressToken": "p"}}
            }),
        ),
    )
    .await
    .unwrap();

    assert_eq!(res["result"]["isError"], true);
    assert_eq!(
        res["result"]["structuredContent"]["error"],
        "tern_not_running"
    );
    assert_eq!(
        res["result"]["structuredContent"]["message"],
        "Ask the user to open Tern and enable local MCP access, then retry."
    );

    drop(client_tx);
    server.await.unwrap().unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn socket_permission_denied_returns_denied_instead_of_tern_not_running() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap();
    let locked_dir = dir.path().join("restricted");
    std::fs::create_dir(&locked_dir).unwrap();
    let sock = locked_dir.join("agent.sock");
    let _listener = tokio::net::UnixListener::bind(&sock).unwrap();
    std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o000)).unwrap();

    let (mut client_tx, server_rx) = tokio::io::duplex(64 * 1024);
    let (server_tx, client_rx) = tokio::io::duplex(64 * 1024);
    let mut client_rx = BufReader::new(client_rx);
    let server = tokio::spawn(serve_stdio(
        BufReader::new(server_rx),
        server_tx,
        sock.clone(),
    ));

    let res = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "list_hosts", "arguments": {} }
        }),
    )
    .await;

    let _ = std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o600));

    assert_eq!(res["result"]["isError"], true);
    assert_eq!(res["result"]["structuredContent"]["error"], "denied");
    assert!(
        res["result"]["structuredContent"]["message"]
            .as_str()
            .unwrap()
            .contains("permission denied")
    );

    drop(client_tx);
    server.await.unwrap().unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn post_connect_broker_drop_returns_unknown_outcome_for_run_command_and_tern_not_running_for_list_hosts()
 {
    let dir = tempfile::tempdir().unwrap();
    let missing_sock = dir.path().join("missing.sock");
    let sock = dir.path().join("agent.sock");

    // 1. Pre-connect failure on run_command returns tern_not_running (no phase).
    let (mut client_tx, server_rx) = tokio::io::duplex(64 * 1024);
    let (server_tx, client_rx) = tokio::io::duplex(64 * 1024);
    let mut client_rx = BufReader::new(client_rx);
    let server = tokio::spawn(serve_stdio(
        BufReader::new(server_rx),
        server_tx,
        missing_sock,
    ));
    let pre = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "run_command", "arguments": { "host": "alpha", "command": "id" } }
        }),
    )
    .await;
    assert_eq!(pre["result"]["isError"], true);
    assert_eq!(
        pre["result"]["structuredContent"]["error"],
        "tern_not_running"
    );
    assert!(pre["result"]["structuredContent"].get("phase").is_none());
    drop(client_tx);
    server.await.unwrap().unwrap();

    // 2. Post-connect drops (EOF and read error) map to unknown_outcome for run_command
    //    and tern_not_running for read-only list_hosts.
    // Calls 1 (run_command) and 2 (list_hosts) are hung up on; 3 and 4 get bytes that are not UTF-8.
    let broker = FakeBroker::start(
        &sock,
        vec![Step::HangUp, Step::HangUp, Step::Garbage, Step::Garbage],
    );

    let (mut client_tx, server_rx) = tokio::io::duplex(64 * 1024);
    let (server_tx, client_rx) = tokio::io::duplex(64 * 1024);
    let mut client_rx = BufReader::new(client_rx);
    let server = tokio::spawn(serve_stdio(BufReader::new(server_rx), server_tx, sock));

    let run_eof = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": { "name": "run_command", "arguments": { "host": "alpha", "command": "rm -rf /tmp/x" } }
        }),
    )
    .await;
    assert_eq!(run_eof["result"]["isError"], true);
    assert_eq!(
        run_eof["result"]["structuredContent"]["error"],
        "unknown_outcome"
    );
    assert!(
        run_eof["result"]["structuredContent"]
            .get("phase")
            .is_none()
    );
    assert!(
        run_eof["result"]["structuredContent"]["message"]
            .as_str()
            .unwrap()
            .contains("do not retry blindly")
    );

    let list_eof = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": { "name": "list_hosts", "arguments": {} }
        }),
    )
    .await;
    assert_eq!(list_eof["result"]["isError"], true);
    assert_eq!(
        list_eof["result"]["structuredContent"]["error"],
        "tern_not_running"
    );
    assert!(
        list_eof["result"]["structuredContent"]
            .get("phase")
            .is_none()
    );

    let run_read_err = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": { "name": "run_command", "arguments": { "host": "alpha", "command": "deploy" } }
        }),
    )
    .await;
    assert_eq!(run_read_err["result"]["isError"], true);
    assert_eq!(
        run_read_err["result"]["structuredContent"]["error"],
        "unknown_outcome"
    );
    assert!(
        run_read_err["result"]["structuredContent"]
            .get("phase")
            .is_none()
    );
    assert!(
        run_read_err["result"]["structuredContent"]["message"]
            .as_str()
            .unwrap()
            .contains("do not retry blindly")
    );

    let list_read_err = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "tools/call",
            "params": { "name": "list_hosts", "arguments": {} }
        }),
    )
    .await;
    assert_eq!(list_read_err["result"]["isError"], true);
    assert_eq!(
        list_read_err["result"]["structuredContent"]["error"],
        "tern_not_running"
    );

    assert_eq!(broker.finish().await.len(), 4);
    drop(client_tx);
    server.await.unwrap().unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn mcp_stdio_logs_start_finish_cancel_and_eof_with_in_flight_calls() {
    use std::io;
    use std::sync::{Arc, Mutex};

    use tracing_subscriber::layer::SubscriberExt as _;

    #[derive(Clone, Default)]
    struct BufWriter(Arc<Mutex<Vec<u8>>>);

    impl io::Write for BufWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let logs = BufWriter::default();
    let writer_factory = logs.clone();
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .json()
            .with_writer(move || writer_factory.clone()),
    );
    // Keep two registered dispatches so tracing-core leaves `has_just_one` mode and parallel
    // test threads without a subscriber cannot poison callsites to `Interest::never()`.
    let _multi_dispatch = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
    let _guard = tracing::subscriber::set_default(subscriber);

    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("agent.sock");

    let (cancel_ready_tx, cancel_ready_rx) = tokio::sync::oneshot::channel::<()>();
    let (eof_ready_tx, eof_ready_rx) = tokio::sync::oneshot::channel::<()>();
    let fake_broker = FakeBroker::start(
        &sock,
        vec![
            Step::Frames(vec![BrokerMessage::Result(BrokerResult::Ok {
                data: json!({ "hosts": [], "usage": "call run_command" }),
            })]),
            Step::Stall(cancel_ready_tx),
            Step::Stall(eof_ready_tx),
        ],
    );

    let (mut client_tx, server_rx) = tokio::io::duplex(64 * 1024);
    let (server_tx, client_rx) = tokio::io::duplex(64 * 1024);
    let mut client_rx = BufReader::new(client_rx);
    let server = tokio::spawn(serve_stdio(BufReader::new(server_rx), server_tx, sock));

    // 1. Finish path.
    let ok = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "list_hosts", "arguments": {} }
        }),
    )
    .await;
    assert_eq!(ok["result"]["isError"], false);

    // 2. Explicit client cancel path.
    let mut c1 = serde_json::to_vec(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "alpha", "command": "sleep 70", "timeout_secs": 120 },
            "_meta": { "progressToken": "tok-1" }
        }
    }))
    .unwrap();
    c1.push(b'\n');
    client_tx.write_all(&c1).await.unwrap();
    client_tx.flush().await.unwrap();
    recv_within(cancel_ready_rx, "cancel test broker ready").await;

    let mut cancel_msg = serde_json::to_vec(&json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": { "requestId": 2 }
    }))
    .unwrap();
    cancel_msg.push(b'\n');
    client_tx.write_all(&cancel_msg).await.unwrap();
    client_tx.flush().await.unwrap();

    // 3. In-flight call aborted when stdin closes (EOF).
    let mut c2 = serde_json::to_vec(&json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": { "host": "alpha", "command": "sleep 70" }
        }
    }))
    .unwrap();
    c2.push(b'\n');
    client_tx.write_all(&c2).await.unwrap();
    client_tx.flush().await.unwrap();
    recv_within(eof_ready_rx, "eof test broker ready").await;

    drop(client_tx);
    server.await.unwrap().unwrap();
    fake_broker.finish().await;

    let raw = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
    let events: Vec<Value> = raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let find = |msg: &str| {
        let found = events.iter().find(|e| e["fields"]["message"] == msg);
        assert!(found.is_some(), "missing log event '{msg}' in:\n{raw}");
        found.unwrap()
    };

    let start = find("mcp_tool_call_start");
    assert_eq!(start["fields"]["tool"], "list_hosts");
    assert_eq!(start["fields"]["has_progress_token"], false);

    let finish = find("mcp_tool_call_finish");
    assert_eq!(finish["fields"]["tool"], "list_hosts");
    assert!(finish["fields"]["duration_ms"].is_u64());

    let cancelled = find("mcp_tool_call_cancelled");
    assert_eq!(cancelled["fields"]["tool"], "run_command");
    assert_eq!(cancelled["fields"]["has_progress_token"], true);
    assert!(cancelled["fields"]["duration_ms"].is_u64());

    let eof = find("mcp_stdio_eof");
    assert_eq!(eof["fields"]["in_flight"], 1);

    let aborted = find("mcp_tool_call_aborted_on_eof");
    assert_eq!(aborted["fields"]["tool"], "run_command");
    assert_eq!(aborted["fields"]["has_progress_token"], false);
    assert!(aborted["fields"]["duration_ms"].is_u64());
}

fn contains_closed_additional_properties(schema: &Value) -> bool {
    let Some(obj) = schema.as_object() else {
        return false;
    };
    if obj.get("additionalProperties") == Some(&json!(false)) {
        return true;
    }
    obj.values().any(contains_closed_additional_properties)
}

#[test]
fn output_schema_allows_additive_broker_fields_for_forward_compatibility() {
    let payload = tools_list_payload();
    let tools = payload["tools"].as_array().unwrap();

    for tool in tools {
        // Input schemas stay strict, while output schemas allow future additive broker fields so
        // an older long-lived `tern mcp` process keeps working when `Tern.app` upgrades.
        assert_eq!(
            tool["inputSchema"]["additionalProperties"],
            json!(false),
            "{} inputSchema must stay strict",
            tool["name"]
        );
        assert!(
            !contains_closed_additional_properties(&tool["outputSchema"]),
            "{} outputSchema must not set additionalProperties: false",
            tool["name"]
        );
    }

    assert_matches_object_schema(
        &json!({
            "hosts": [{
                "alias": "alpha",
                "host": "10.0.0.5",
                "user": "deploy",
                "port": 22,
                "tags": ["prod"],
                "grant_active": false,
                "future_field": "kept-forward-compatible"
            }],
            "usage": "call run_command",
            "future_top_level": true
        }),
        &tools[0]["outputSchema"],
    );
    assert_matches_object_schema(
        &json!({
            "host": "alpha",
            "exit_code": 0,
            "stdout": "ok\n",
            "stderr": "",
            "stdout_truncated": false,
            "stderr_truncated": false,
            "duration_ms": 12,
            "future_remote_pid": 4242
        }),
        &tools[1]["outputSchema"],
    );
}

#[cfg(unix)]
#[tokio::test]
async fn undecodable_chunk_returns_malformed_response_error_in_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("agent.sock");
    let broker = FakeBroker::start(
        &sock,
        vec![Step::Frames(vec![
            BrokerMessage::StdoutChunk {
                data_b64: "!!!not-base64!!!".into(),
            },
            BrokerMessage::Result(BrokerResult::Ok {
                data: json!({
                    "host": "alpha",
                    "exit_code": 0,
                    "stdout": "ok\n",
                    "stderr": "",
                    "stdout_truncated": false,
                    "stderr_truncated": false,
                    "duration_ms": 5
                }),
            }),
        ])],
    );

    let (mut client_tx, server_rx) = tokio::io::duplex(64 * 1024);
    let (server_tx, client_rx) = tokio::io::duplex(64 * 1024);
    let mut client_rx = BufReader::new(client_rx);
    let server = tokio::spawn(serve_stdio(BufReader::new(server_rx), server_tx, sock));

    let res = exchange(
        &mut client_tx,
        &mut client_rx,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "run_command", "arguments": { "host": "alpha", "command": "id" } }
        }),
    )
    .await;

    assert_eq!(res["result"]["isError"], true);
    assert_eq!(res["result"]["structuredContent"]["error"], "ssh_error");
    assert_eq!(
        res["result"]["structuredContent"]["message"],
        "received malformed response from tern broker"
    );

    drop(client_tx);
    broker.finish().await;
    server.await.unwrap().unwrap();
}
