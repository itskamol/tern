//! Streaming CLI client for `tern exec [--timeout <secs>] <host> -- <command>`.
//!
//! Connects to tern's local `agent.sock` broker so CLI execution reuses Saved connections, Vault,
//! Decision approval, Host Grants, and Activity without opening a GUI window. Streams remote
//! stdout and stderr chunks to local stdout and stderr as they arrive, preserves the remote exit
//! code, and on `Ctrl-C` requests remote cancellation while honestly noting that SSH servers may
//! ignore signal requests (RFC 4254 §6.9).

use std::io;
use std::path::Path;

use tokio::io::{AsyncWrite, AsyncWriteExt as _};
use tokio::sync::watch;

use super::client::{Break, Call, ClientFrame, Effect, Failure, Wait, send};
use super::protocol::{BrokerRequest, BrokerResult, ExecStreamResponse};
use super::socket_path;

const EXIT_INTERRUPTED: i32 = 130;

/// Parsed CLI arguments for `tern exec`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecCliArgs {
    pub host: String,
    pub command: String,
    pub timeout_secs: Option<u64>,
}

/// Runs `tern exec` against the running tern broker and returns the desired process exit code.
///
/// # Errors
/// Returns an error if the settings directory cannot be resolved or the tokio runtime fails.
pub fn run(args: ExecCliArgs) -> anyhow::Result<i32> {
    let dir = crate::settings::dir()
        .ok_or_else(|| anyhow::anyhow!("settings directory is unavailable"))?;
    let sock = socket_path(&dir);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let code = rt.block_on(async move {
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let sig_task = tokio::spawn(async move {
            if wait_interrupt().await {
                cancel_tx.send_replace(true);
            }
        });
        let mut stdout = tokio::io::stdout();
        let mut stderr = tokio::io::stderr();
        let res = run_client(&sock, args, &mut stdout, &mut stderr, cancel_rx).await;
        sig_task.abort();
        res
    })?;
    Ok(code)
}

async fn wait_interrupt() -> bool {
    #[cfg(unix)]
    {
        let mut term =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
        tokio::select! {
            res = tokio::signal::ctrl_c() => res.is_ok(),
            _ = async {
                match term.as_mut() {
                    Some(sig) => {
                        sig.recv().await;
                    }
                    None => std::future::pending::<()>().await,
                }
            } => true,
        }
    }
    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c().await.is_ok()
    }
}

fn exit_code_for_signal(sig: &str) -> i32 {
    let upper = sig.to_ascii_uppercase();
    let num = match upper.as_str() {
        "HUP" => 1,
        "INT" => 2,
        "QUIT" => 3,
        "ABRT" => 6,
        "KILL" => 9,
        "ALRM" => 14,
        "TERM" => 15,
        _ => 0,
    };
    128 + num
}

async fn write_err_line<W: AsyncWrite + Unpin>(stderr: &mut W, msg: &str) -> io::Result<()> {
    stderr.write_all(msg.as_bytes()).await?;
    stderr.write_all(b"\n").await?;
    stderr.flush().await
}

/// Core testable streaming client driving one `BrokerRequest::ExecStream` over `socket_path`.
///
/// # Errors
/// Returns an [`io::Error`] if writing to `stdout` or `stderr` fails.
pub async fn run_client<WOut, WErr>(
    socket_path: &Path,
    args: ExecCliArgs,
    stdout: &mut WOut,
    stderr: &mut WErr,
    cancel_rx: watch::Receiver<bool>,
) -> io::Result<i32>
where
    WOut: AsyncWrite + Unpin,
    WErr: AsyncWrite + Unpin,
{
    let request = BrokerRequest::ExecStream {
        caller: Some("tern exec".to_owned()),
        host: args.host,
        command: args.command,
        timeout_secs: args.timeout_secs,
        wants_progress: true,
    };

    let call = Call {
        socket: socket_path,
        // `tern exec` says the same thing when MCP is off as when tern is closed, so it does not
        // look at the settings. It does not wait for tern either.
        settings_dir: None,
        request: &request,
        effect: Effect::MayChange,
        wait: Wait::Never,
    };
    let mut session = match send(&call, cancel_rx).await {
        Ok(s) => s,
        Err(failure) => return report_failure(stderr, failure).await,
    };

    loop {
        match session.next_frame().await {
            Ok(ClientFrame::Progress(message)) => {
                write_err_line(stderr, &format!("tern exec: {message}")).await?;
            }
            Ok(ClientFrame::Stdout(bytes)) => {
                stdout.write_all(&bytes).await?;
                stdout.flush().await?;
            }
            Ok(ClientFrame::Stderr(bytes)) => {
                stderr.write_all(&bytes).await?;
                stderr.flush().await?;
            }
            Ok(ClientFrame::Result(BrokerResult::Ok { data })) => {
                let Ok(done) = serde_json::from_value::<ExecStreamResponse>(data) else {
                    return Ok(0);
                };
                if let Some(code) = done.exit_code {
                    return Ok(i32::try_from(code.min(255)).unwrap_or(255));
                }
                if let Some(sig) = done.signal {
                    write_err_line(
                        stderr,
                        &format!("tern exec: remote process terminated by signal {sig}"),
                    )
                    .await?;
                    return Ok(exit_code_for_signal(&sig));
                }
                return Ok(0);
            }
            Ok(ClientFrame::Result(BrokerResult::Error(err))) => {
                write_err_line(stderr, &format!("tern exec: {}", err.message)).await?;
                return Ok(1);
            }
            Err(failure) => return report_failure(stderr, failure).await,
        }
    }
}

/// Says what a failed exchange means on `stderr` and gives the exit code.
async fn report_failure<WErr: AsyncWrite + Unpin>(
    stderr: &mut WErr,
    failure: Failure,
) -> io::Result<i32> {
    let line = match failure {
        Failure::Cancelled => {
            write_err_line(
                stderr,
                "tern exec: interrupted (requested remote cancellation; remote process stop is not guaranteed)",
            )
            .await?;
            return Ok(EXIT_INTERRUPTED);
        }
        Failure::PermissionDenied(e) => {
            format!("tern exec: permission denied connecting to tern agent.sock ({e})")
        }
        Failure::McpDisabled(detail) | Failure::TernNotRunning { detail, .. } => format!(
            "tern exec: tern is not running or local MCP/Agent broker is disabled ({detail})"
        ),
        Failure::OutcomeUnknown(Break::Send(e)) => {
            format!("tern exec: failed to send request ({e})")
        }
        Failure::OutcomeUnknown(Break::Receive(e)) => format!("tern exec: broker read error ({e})"),
        Failure::OutcomeUnknown(Break::Closed) => {
            "tern exec: broker closed connection unexpectedly".to_owned()
        }
        Failure::BrokenResponse(e) => format!("tern exec: malformed broker response ({e})"),
        #[cfg(not(unix))]
        Failure::UnsupportedPlatform => {
            "tern exec: local unix socket broker is unsupported on this platform".to_owned()
        }
    };
    write_err_line(stderr, &line).await?;
    Ok(1)
}

#[cfg(all(test, unix))]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::time::Duration;

    use base64::Engine as _;
    use serde_json::json;
    use tokio::io::{AsyncBufReadExt as _, BufReader};
    use tokio::net::UnixListener;

    use super::*;
    use crate::agents::protocol::{BrokerMessage, write_json_line};

    #[tokio::test]
    async fn run_client_reports_malformed_response_and_stops_on_undecodable_chunk() {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("agent.sock");
        let listener = UnixListener::bind(&sock).unwrap();

        let server = tokio::spawn(async move {
            let (stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
                .await
                .unwrap()
                .unwrap();
            let (read_half, mut write_half) = stream.into_split();
            let mut lines = BufReader::new(read_half).lines();
            let _req = lines.next_line().await.unwrap().unwrap();

            write_json_line(
                &mut write_half,
                &BrokerMessage::StdoutChunk {
                    data_b64: base64::engine::general_purpose::STANDARD.encode(b"part1"),
                },
            )
            .await
            .unwrap();
            write_json_line(
                &mut write_half,
                &BrokerMessage::StdoutChunk {
                    data_b64: "!!!not-base64!!!".into(),
                },
            )
            .await
            .unwrap();
            write_json_line(
                &mut write_half,
                &BrokerMessage::StdoutChunk {
                    data_b64: base64::engine::general_purpose::STANDARD.encode(b"part2"),
                },
            )
            .await
            .unwrap();
            write_json_line(
                &mut write_half,
                &BrokerMessage::Result(BrokerResult::Ok {
                    data: json!({ "exit_code": 0 }),
                }),
            )
            .await
            .unwrap();
        });

        let (_tx, rx) = watch::channel(false);
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run_client(
            &sock,
            ExecCliArgs {
                host: "alpha".into(),
                command: "cat file".into(),
                timeout_secs: None,
            },
            &mut stdout,
            &mut stderr,
            rx,
        )
        .await
        .unwrap();

        server.await.unwrap();
        assert_eq!(code, 1);
        assert_eq!(stdout, b"part1");
        let stderr_text = String::from_utf8(stderr).unwrap();
        assert!(
            stderr_text.contains("tern exec: malformed broker response ("),
            "unexpected stderr: {stderr_text:?}"
        );
    }

    async fn exec_against(sock: &Path) -> (i32, String) {
        let (_tx, rx) = watch::channel(false);
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run_client(
            sock,
            ExecCliArgs {
                host: "alpha".into(),
                command: "id".into(),
                timeout_secs: None,
            },
            &mut stdout,
            &mut stderr,
            rx,
        )
        .await
        .unwrap();
        (code, String::from_utf8(stderr).unwrap())
    }

    #[tokio::test]
    async fn exec_says_tern_is_not_running_when_nothing_listens() {
        let dir = tempfile::tempdir().unwrap();
        let (code, stderr) = exec_against(&dir.path().join("agent.sock")).await;
        assert_eq!(code, 1);
        assert!(
            stderr.starts_with(
                "tern exec: tern is not running or local MCP/Agent broker is disabled ("
            ),
            "unexpected stderr: {stderr:?}"
        );
    }

    #[tokio::test]
    async fn exec_says_the_broker_closed_when_it_hangs_up_after_the_request() {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("agent.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let broker = tokio::spawn(async move {
            let (stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
                .await
                .unwrap()
                .unwrap();
            let (read_half, _write_half) = stream.into_split();
            let _req = BufReader::new(read_half).lines().next_line().await.unwrap();
        });
        let (code, stderr) = exec_against(&sock).await;
        broker.await.unwrap();
        assert_eq!(code, 1);
        assert_eq!(stderr, "tern exec: broker closed connection unexpectedly\n");
    }

    #[tokio::test]
    async fn exec_reports_a_read_error_when_the_broker_sends_invalid_utf8() {
        use tokio::io::AsyncWriteExt as _;

        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("agent.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let broker = tokio::spawn(async move {
            let (stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
                .await
                .unwrap()
                .unwrap();
            let (read_half, mut write_half) = stream.into_split();
            let _req = BufReader::new(read_half).lines().next_line().await.unwrap();
            write_half.write_all(b"\xff\xfe\n").await.unwrap();
            write_half.flush().await.unwrap();
        });
        let (code, stderr) = exec_against(&sock).await;
        broker.await.unwrap();
        assert_eq!(code, 1);
        assert!(
            stderr.starts_with("tern exec: broker read error ("),
            "unexpected stderr: {stderr:?}"
        );
    }

    #[tokio::test]
    async fn exec_says_permission_denied_when_the_socket_refuses_the_caller() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("agent.sock");
        let _listener = UnixListener::bind(&sock).unwrap();
        std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o000)).unwrap();
        let (code, stderr) = exec_against(&sock).await;
        let _ = std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o600));
        assert_eq!(code, 1);
        assert!(
            stderr.starts_with("tern exec: permission denied connecting to tern agent.sock ("),
            "unexpected stderr: {stderr:?}"
        );
    }
}
