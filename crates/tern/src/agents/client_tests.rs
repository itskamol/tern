//! The Agent client's tests, at its interface: a request sent to a socket in a temporary folder.

#![allow(clippy::unwrap_used)]

use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;

use serde_json::json;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::UnixListener;

use super::*;
use crate::agents::protocol::{AgentError, AgentErrorCode};

fn list_hosts() -> BrokerRequest {
    BrokerRequest::ListHosts {
        caller: Some("test".into()),
        query: None,
    }
}

fn run_command() -> BrokerRequest {
    BrokerRequest::RunCommand {
        caller: Some("test".into()),
        host: "alpha".into(),
        command: "id".into(),
        timeout_secs: None,
        wants_progress: false,
    }
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn ok_result() -> BrokerMessage {
    BrokerMessage::Result(BrokerResult::Ok {
        data: json!({"ok": true}),
    })
}

/// A socket in a temporary folder whose broker runs `script` on the one connection it accepts,
/// after reading the request line.
struct Broker {
    _dir: tempfile::TempDir,
    socket: PathBuf,
    task: tokio::task::JoinHandle<()>,
}

impl Broker {
    fn start<F, Fut>(script: F) -> Self
    where
        F: FnOnce(
                tokio::net::unix::OwnedWriteHalf,
                BrokerRequest,
                BufReader<tokio::net::unix::OwnedReadHalf>,
            ) -> Fut
            + Send
            + 'static,
        Fut: std::future::Future<Output = ()> + Send,
    {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("agent.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let task = tokio::spawn(async move {
            let (stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
                .await
                .unwrap()
                .unwrap();
            let (read_half, write_half) = stream.into_split();
            let mut reader = BufReader::new(read_half);
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            script(write_half, serde_json::from_str(&line).unwrap(), reader).await;
        });
        Self {
            _dir: dir,
            socket,
            task,
        }
    }

    /// Sends `request` and returns what the client made of it, after the broker finished.
    async fn exchange(self, request: &BrokerRequest, effect: Effect) -> Outcome {
        let (_tx, rx) = watch::channel(false);
        let call = Call {
            socket: &self.socket,
            settings_dir: None,
            request,
            effect,
            wait: Wait::Never,
        };
        let outcome = drain(&call, rx).await;
        self.task.await.unwrap();
        outcome
    }
}

/// What the client gave back: the frames it read, then how the exchange ended.
#[derive(Debug)]
struct Outcome {
    frames: Vec<ClientFrame>,
    failure: Option<Failure>,
}

async fn drain(call: &Call<'_>, cancel_rx: watch::Receiver<bool>) -> Outcome {
    let mut frames = Vec::new();
    let mut stream = match send(call, cancel_rx).await {
        Ok(stream) => stream,
        Err(failure) => {
            return Outcome {
                frames,
                failure: Some(failure),
            };
        }
    };
    loop {
        match stream.next_frame().await {
            Ok(frame) => {
                let done = matches!(frame, ClientFrame::Result(_));
                frames.push(frame);
                if done {
                    return Outcome {
                        frames,
                        failure: None,
                    };
                }
            }
            Err(failure) => {
                return Outcome {
                    frames,
                    failure: Some(failure),
                };
            }
        }
    }
}

fn write_agents_json(dir: &std::path::Path, enabled: bool) {
    store::save(
        dir,
        &store::AgentConfig {
            enabled,
            paused: false,
            bypass_permissions: false,
        },
    )
    .unwrap();
}

async fn reach_missing_socket(dir: &std::path::Path, settings: bool) -> Failure {
    let socket = dir.join("agent.sock");
    let request = list_hosts();
    let call = Call {
        socket: &socket,
        settings_dir: settings.then_some(dir),
        request: &request,
        effect: Effect::ReadOnly,
        wait: Wait::Never,
    };
    let (_tx, rx) = watch::channel(false);
    send(&call, rx).await.err().unwrap()
}

#[tokio::test]
async fn a_request_gives_back_progress_and_output_frames_then_the_result() {
    let broker = Broker::start(|mut w, request, _| async move {
        assert!(matches!(request, BrokerRequest::ListHosts { .. }));
        write_json_line(
            &mut w,
            &BrokerMessage::Progress {
                message: "waiting".into(),
            },
        )
        .await
        .unwrap();
        write_json_line(
            &mut w,
            &BrokerMessage::StdoutChunk {
                data_b64: b64(b"hi"),
            },
        )
        .await
        .unwrap();
        write_json_line(
            &mut w,
            &BrokerMessage::StderrChunk {
                data_b64: b64(b"warn"),
            },
        )
        .await
        .unwrap();
        write_json_line(&mut w, &ok_result()).await.unwrap();
    });
    let outcome = broker.exchange(&list_hosts(), Effect::ReadOnly).await;
    assert!(outcome.failure.is_none(), "{outcome:?}");
    assert_eq!(
        outcome.frames,
        vec![
            ClientFrame::Progress("waiting".into()),
            ClientFrame::Stdout(b"hi".to_vec()),
            ClientFrame::Stderr(b"warn".to_vec()),
            ClientFrame::Result(BrokerResult::Ok {
                data: json!({"ok": true})
            }),
        ]
    );
}

#[tokio::test]
async fn cancelling_mid_flight_tells_the_broker_and_ends_the_exchange_cancelled() {
    let broker = Broker::start(|w, _request, mut reader| async move {
        let _keep_open = w;
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        assert_eq!(
            serde_json::from_str::<BrokerRequest>(&line).unwrap(),
            BrokerRequest::Cancel
        );
    });
    let (tx, rx) = watch::channel(false);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        tx.send_replace(true);
    });
    let request = run_command();
    let call = Call {
        socket: &broker.socket,
        settings_dir: None,
        request: &request,
        effect: Effect::MayChange,
        wait: Wait::Never,
    };
    let outcome = drain(&call, rx).await;
    broker.task.await.unwrap();
    assert!(
        matches!(outcome.failure, Some(Failure::Cancelled)),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn nothing_listening_with_local_mcp_access_on_is_tern_not_running_worth_waiting_for() {
    let dir = tempfile::tempdir().unwrap();
    write_agents_json(dir.path(), true);
    let failure = reach_missing_socket(dir.path(), true).await;
    assert!(
        matches!(failure, Failure::TernNotRunning { waitable: true, .. }),
        "{failure:?}"
    );
}

#[tokio::test]
async fn nothing_listening_with_local_mcp_access_off_is_mcp_disabled() {
    let dir = tempfile::tempdir().unwrap();
    write_agents_json(dir.path(), false);
    let failure = reach_missing_socket(dir.path(), true).await;
    assert!(matches!(failure, Failure::McpDisabled(_)), "{failure:?}");
}

#[tokio::test]
async fn nothing_listening_and_unreadable_settings_is_tern_not_running_not_worth_waiting_for() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(store::FILE_NAME), "not json").unwrap();
    let failure = reach_missing_socket(dir.path(), true).await;
    assert!(
        matches!(
            failure,
            Failure::TernNotRunning {
                waitable: false,
                ..
            }
        ),
        "{failure:?}"
    );
}

#[tokio::test]
async fn nothing_listening_and_settings_not_given_is_tern_not_running_worth_waiting_for() {
    let dir = tempfile::tempdir().unwrap();
    let failure = reach_missing_socket(dir.path(), false).await;
    assert!(
        matches!(failure, Failure::TernNotRunning { waitable: true, .. }),
        "{failure:?}"
    );
}

#[tokio::test]
async fn a_socket_the_caller_may_not_open_is_permission_denied() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("agent.sock");
    let _listener = UnixListener::bind(&socket).unwrap();
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o000)).unwrap();
    let request = list_hosts();
    let call = Call {
        socket: &socket,
        settings_dir: Some(dir.path()),
        request: &request,
        effect: Effect::ReadOnly,
        wait: Wait::Never,
    };
    let (_tx, rx) = watch::channel(false);
    let failure = send(&call, rx).await.err().unwrap();
    let _ = std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600));
    assert!(
        matches!(failure, Failure::PermissionDenied(_)),
        "{failure:?}"
    );
}

#[tokio::test]
async fn a_broker_that_hangs_up_after_a_command_was_sent_leaves_the_outcome_unknown() {
    let broker = Broker::start(|_w, _request, _| async {});
    let outcome = broker.exchange(&run_command(), Effect::MayChange).await;
    assert!(
        matches!(
            outcome.failure,
            Some(Failure::OutcomeUnknown(Break::Closed))
        ),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn the_same_hang_up_on_a_read_only_request_is_tern_not_running() {
    let broker = Broker::start(|_w, _request, _| async {});
    let outcome = broker.exchange(&list_hosts(), Effect::ReadOnly).await;
    assert!(
        matches!(
            outcome.failure,
            Some(Failure::TernNotRunning {
                waitable: false,
                ..
            })
        ),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn a_read_error_after_a_command_was_sent_leaves_the_outcome_unknown() {
    let broker = Broker::start(|mut w, _request, _| async move {
        w.write_all(b"\xff\xfe\n").await.unwrap();
    });
    let outcome = broker.exchange(&run_command(), Effect::MayChange).await;
    assert!(
        matches!(
            outcome.failure,
            Some(Failure::OutcomeUnknown(Break::Receive(_)))
        ),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn the_same_read_error_on_a_read_only_request_is_tern_not_running() {
    let broker = Broker::start(|mut w, _request, _| async move {
        w.write_all(b"\xff\xfe\n").await.unwrap();
    });
    let outcome = broker.exchange(&list_hosts(), Effect::ReadOnly).await;
    assert!(
        matches!(
            outcome.failure,
            Some(Failure::TernNotRunning {
                waitable: false,
                ..
            })
        ),
        "{outcome:?}"
    );
}

// At `classify` and not at the client's interface on purpose: a broker that hangs up cannot be
// made to do it before the request is written, so the same failure would sometimes be seen when
// the answer is read instead.
#[test]
fn a_failed_write_is_outcome_unknown_for_a_command_and_tern_not_running_when_read_only() {
    let broken_pipe = || ClientError::WriteFailed(io::Error::from(io::ErrorKind::BrokenPipe));
    assert!(matches!(
        classify(broken_pipe(), Effect::MayChange),
        Failure::OutcomeUnknown(Break::Send(_))
    ));
    assert!(matches!(
        classify(broken_pipe(), Effect::ReadOnly),
        Failure::TernNotRunning {
            waitable: false,
            ..
        }
    ));
}

#[tokio::test]
async fn an_undecodable_chunk_is_a_broken_response_and_nothing_after_it_is_read() {
    for stderr in [false, true] {
        let broker = Broker::start(move |mut w, _request, _| async move {
            let chunk = |data_b64: String| {
                if stderr {
                    BrokerMessage::StderrChunk { data_b64 }
                } else {
                    BrokerMessage::StdoutChunk { data_b64 }
                }
            };
            write_json_line(&mut w, &chunk(b64(b"part1")))
                .await
                .unwrap();
            write_json_line(&mut w, &chunk("!!!not-base64!!!".into()))
                .await
                .unwrap();
            write_json_line(&mut w, &chunk(b64(b"part2")))
                .await
                .unwrap();
            write_json_line(&mut w, &ok_result()).await.unwrap();
        });
        let outcome = broker.exchange(&run_command(), Effect::MayChange).await;
        let first = if stderr {
            ClientFrame::Stderr(b"part1".to_vec())
        } else {
            ClientFrame::Stdout(b"part1".to_vec())
        };
        assert_eq!(outcome.frames, vec![first]);
        assert!(
            matches!(outcome.failure, Some(Failure::BrokenResponse(_))),
            "{outcome:?}"
        );
    }
}

#[tokio::test]
async fn a_line_that_is_not_a_frame_is_a_broken_response_even_for_a_read_only_request() {
    let broker = Broker::start(|mut w, _request, _| async move {
        w.write_all(b"{\"type\":\"nonsense\"}\n").await.unwrap();
    });
    let outcome = broker.exchange(&list_hosts(), Effect::ReadOnly).await;
    assert!(
        matches!(outcome.failure, Some(Failure::BrokenResponse(_))),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn an_error_result_is_a_result_not_a_failure() {
    let broker = Broker::start(|mut w, _request, _| async move {
        let denied = BrokerResult::Error(AgentError::new(AgentErrorCode::Denied, "no"));
        write_json_line(&mut w, &BrokerMessage::Result(denied))
            .await
            .unwrap();
    });
    let outcome = broker.exchange(&run_command(), Effect::MayChange).await;
    assert!(outcome.failure.is_none());
    assert!(matches!(
        outcome.frames.as_slice(),
        [ClientFrame::Result(BrokerResult::Error(_))]
    ));
}

#[tokio::test]
async fn a_stale_socket_file_nobody_listens_on_is_tern_not_running() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("agent.sock");
    drop(UnixListener::bind(&socket).unwrap());
    write_agents_json(dir.path(), true);
    let request = list_hosts();
    let call = Call {
        socket: &socket,
        settings_dir: Some(dir.path()),
        request: &request,
        effect: Effect::ReadOnly,
        wait: Wait::Never,
    };
    let (_tx, rx) = watch::channel(false);
    let failure = send(&call, rx).await.err().unwrap();
    assert!(
        matches!(failure, Failure::TernNotRunning { waitable: true, .. }),
        "{failure:?}"
    );
}

#[tokio::test]
async fn cancelling_while_the_settings_are_read_is_cancelled_not_a_verdict_on_them() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join(store::FILE_NAME);
    // A named pipe makes the read of `agents.json` wait until the test lets it go.
    assert!(
        tokio::process::Command::new("mkfifo")
            .arg(&settings)
            .status()
            .await
            .unwrap()
            .success()
    );
    let socket = dir.path().join("agent.sock");
    let request = list_hosts();
    let call = Call {
        socket: &socket,
        settings_dir: Some(dir.path()),
        request: &request,
        effect: Effect::ReadOnly,
        wait: Wait::Never,
    };
    let (tx, rx) = watch::channel(false);
    let back = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let release = tokio::spawn({
        let back = std::sync::Arc::clone(&back);
        async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            tx.send_replace(true);
            // A writer on the pipe, then none, lets the blocked read finish (with nothing to
            // parse). A reader that is slow to wake can miss a writer that comes and goes once,
            // and would then wait for ever: keep offering one until the call is back. Opening
            // the pipe for both reading and writing never waits for the other side.
            while !back.load(std::sync::atomic::Ordering::Relaxed) {
                let pipe = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&settings)
                    .unwrap();
                tokio::time::sleep(Duration::from_millis(25)).await;
                drop(pipe);
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        }
    });
    let failure = send(&call, rx).await.err().unwrap();
    back.store(true, std::sync::atomic::Ordering::Relaxed);
    release.await.unwrap();
    assert!(matches!(failure, Failure::Cancelled), "{failure:?}");
}

fn waiting_up_to(limit: Duration) -> Wait {
    Wait::UpTo {
        limit,
        poll: Duration::from_millis(5),
    }
}

/// Sends `list_hosts` to `socket` and waits as `wait` says.
async fn send_waiting(
    socket: &std::path::Path,
    settings_dir: &std::path::Path,
    wait: Wait,
    rx: watch::Receiver<bool>,
) -> Result<AgentStream, Failure> {
    let request = list_hosts();
    let call = Call {
        socket,
        settings_dir: Some(settings_dir),
        request: &request,
        effect: Effect::ReadOnly,
        wait,
    };
    send(&call, rx).await
}

fn is_open_tern_notice(frame: &ClientFrame) -> bool {
    *frame == ClientFrame::Progress("Open Tern to continue.".into())
}

#[tokio::test]
async fn a_waiting_request_is_told_to_open_tern_then_goes_through_once_tern_listens() {
    let dir = tempfile::tempdir().unwrap();
    write_agents_json(dir.path(), true);
    let socket = dir.path().join("agent.sock");
    let (_tx, rx) = watch::channel(false);
    let mut stream = send_waiting(
        &socket,
        dir.path(),
        waiting_up_to(Duration::from_secs(30)),
        rx,
    )
    .await
    .unwrap();

    assert!(is_open_tern_notice(&stream.next_frame().await.unwrap()));

    let listener = UnixListener::bind(&socket).unwrap();
    let broker = tokio::spawn(async move {
        let (stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
            .await
            .unwrap()
            .unwrap();
        let (read_half, mut write_half) = stream.into_split();
        let mut line = String::new();
        BufReader::new(read_half)
            .read_line(&mut line)
            .await
            .unwrap();
        assert!(matches!(
            serde_json::from_str(&line).unwrap(),
            BrokerRequest::ListHosts { .. }
        ));
        write_json_line(&mut write_half, &ok_result())
            .await
            .unwrap();
    });
    assert_eq!(
        stream.next_frame().await.unwrap(),
        ClientFrame::Result(BrokerResult::Ok {
            data: json!({"ok": true})
        })
    );
    broker.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_wait_that_reaches_its_limit_fails_as_tern_not_running_worth_retrying() {
    let dir = tempfile::tempdir().unwrap();
    write_agents_json(dir.path(), true);
    let socket = dir.path().join("agent.sock");
    let (_tx, rx) = watch::channel(false);
    let mut stream = send_waiting(
        &socket,
        dir.path(),
        waiting_up_to(Duration::from_millis(40)),
        rx,
    )
    .await
    .unwrap();

    assert!(is_open_tern_notice(&stream.next_frame().await.unwrap()));
    let failure = stream.next_frame().await.unwrap_err();
    assert!(
        matches!(failure, Failure::TernNotRunning { waitable: true, .. }),
        "{failure:?}"
    );
}

#[tokio::test]
async fn cancelling_a_wait_for_tern_ends_it_at_once() {
    let dir = tempfile::tempdir().unwrap();
    write_agents_json(dir.path(), true);
    let socket = dir.path().join("agent.sock");
    let (tx, rx) = watch::channel(false);
    let hour = Duration::from_secs(3600);
    let wait = Wait::UpTo {
        limit: hour,
        poll: hour,
    };
    let mut stream = send_waiting(&socket, dir.path(), wait, rx).await.unwrap();

    assert!(is_open_tern_notice(&stream.next_frame().await.unwrap()));
    tx.send_replace(true);
    // Neither the limit nor the next look is anywhere near: only the cancel can end the wait.
    let failure = tokio::time::timeout(Duration::from_secs(5), stream.next_frame())
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(failure, Failure::Cancelled), "{failure:?}");
}

#[tokio::test]
async fn a_request_that_waits_but_finds_local_mcp_access_off_fails_at_once_without_waiting() {
    let dir = tempfile::tempdir().unwrap();
    write_agents_json(dir.path(), false);
    let socket = dir.path().join("agent.sock");
    let (_tx, rx) = watch::channel(false);
    let failure = send_waiting(&socket, dir.path(), Wait::FOR_TERN_TO_OPEN, rx)
        .await
        .err()
        .unwrap();
    assert!(matches!(failure, Failure::McpDisabled(_)), "{failure:?}");
}

#[tokio::test(start_paused = true)]
async fn a_waiting_request_does_not_read_the_settings_again_while_it_waits() {
    let dir = tempfile::tempdir().unwrap();
    write_agents_json(dir.path(), true);
    let socket = dir.path().join("agent.sock");
    let (_tx, rx) = watch::channel(false);
    let mut stream = send_waiting(
        &socket,
        dir.path(),
        waiting_up_to(Duration::from_millis(60)),
        rx,
    )
    .await
    .unwrap();
    write_agents_json(dir.path(), false);

    assert!(is_open_tern_notice(&stream.next_frame().await.unwrap()));
    let failure = stream.next_frame().await.unwrap_err();
    assert!(
        matches!(failure, Failure::TernNotRunning { waitable: true, .. }),
        "{failure:?}"
    );
}
