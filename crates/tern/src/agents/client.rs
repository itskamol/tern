//! The Agent client: how `tern mcp` and `tern exec` reach tern's local `agent.sock` and what a
//! failed connection means.
//!
//! [`send`] takes one request, says whether it is read-only and whether to wait for tern to open.
//! It gives back an [`AgentStream`] of frames that ends in a result, or a [`Failure`] that already
//! carries the meaning: a break after a command was sent is [`Failure::OutcomeUnknown`], the same
//! break on a read-only request is [`Failure::TernNotRunning`]. A caller that agreed to wait is
//! told "Open Tern to continue." as the stream's first frame and gets the reply when tern listens.
//! The fronts only turn a [`Failure`] into their own words.
//! Underneath: bounded newline-delimited JSON framing, cancellation during connect, write and
//! read, and a `BrokerRequest::Cancel` notification under a short write timeout.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use tokio::sync::watch;

use super::protocol::{
    BoundedLineReader, BrokerMessage, BrokerRequest, BrokerResult, FrameError, MAX_FRAME_BYTES,
    write_json_line,
};
use super::store;

const CANCEL_WRITE_TIMEOUT: Duration = Duration::from_millis(500);
const OPEN_TERN_WAIT: Duration = Duration::from_secs(60);
const OPEN_TERN_POLL: Duration = Duration::from_millis(250);
/// What a caller that agreed to wait is told while tern is closed.
const OPEN_TERN_NOTICE: &str = "Open Tern to continue.";

/// Frame received from the local `agent.sock` broker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientFrame {
    Progress(String),
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    Result(BrokerResult),
}

/// Whether a request can change anything on a host. It decides what a broken connection means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Running it twice is harmless (`list_hosts`): a lost connection means tern is not running.
    ReadOnly,
    /// It may have run (`run_command`, `tern exec`): a lost connection means the outcome is unknown.
    MayChange,
}

/// Whether a request waits for tern to open when nothing listens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// Fail at once with [`Failure::TernNotRunning`].
    Never,
    /// Tell the caller to open tern, then try every `poll` until `limit` has passed.
    UpTo { limit: Duration, poll: Duration },
}

impl Wait {
    /// What an Agent that can show progress gets: a minute, looking four times a second.
    pub const FOR_TERN_TO_OPEN: Self = Self::UpTo {
        limit: OPEN_TERN_WAIT,
        poll: OPEN_TERN_POLL,
    };
}

/// One request to send to tern.
#[derive(Debug, Clone, Copy)]
pub struct Call<'a> {
    /// The Agent socket.
    pub socket: &'a Path,
    /// Where `agents.json` is, to tell "MCP disabled" from "tern closed" when nothing listens.
    /// `None` skips that look: any absent socket is then a closed tern that is worth waiting for.
    pub settings_dir: Option<&'a Path>,
    pub request: &'a BrokerRequest,
    pub effect: Effect,
    pub wait: Wait,
}

/// Where a connection broke after the request was sent, with the cause.
#[derive(Debug)]
pub enum Break {
    /// The request could not be written.
    Send(io::Error),
    /// The reply could not be read.
    Receive(FrameError),
    /// The broker hung up before a result.
    Closed,
}

/// What a failed exchange means.
#[derive(Debug)]
pub enum Failure {
    /// Nothing listens and `agents.json` says local MCP access is off. Holds the connect error.
    McpDisabled(String),
    /// Tern cannot be reached, or the connection broke on a read-only request.
    TernNotRunning {
        detail: String,
        /// Nothing listens and the settings (if looked at) allow it: opening tern would make this
        /// request work.
        waitable: bool,
    },
    PermissionDenied(io::Error),
    Cancelled,
    /// The connection broke after a command that may change something was sent.
    OutcomeUnknown(Break),
    /// The broker answered with something that is not a valid frame.
    BrokenResponse(String),
    #[cfg(not(unix))]
    UnsupportedPlatform,
}

/// Transport or framing failure, before it is given a meaning.
#[derive(Debug, thiserror::Error)]
enum ClientError {
    #[error("cancelled by caller")]
    Cancelled,
    #[error("permission denied connecting to tern agent.sock ({0})")]
    PermissionDenied(io::Error),
    #[error("tern is not running or local broker is unavailable ({0})")]
    Unavailable(io::Error),
    #[error("failed to send request to tern broker ({0})")]
    WriteFailed(io::Error),
    #[error("broker read error ({0})")]
    ReadFailed(FrameError),
    #[error("malformed broker response ({0})")]
    MalformedResponse(String),
    #[error("broker closed connection unexpectedly")]
    ClosedUnexpectedly,
    #[cfg(not(unix))]
    #[error("local unix socket broker is unsupported on this platform")]
    UnsupportedPlatform,
}

/// Gives a transport failure its meaning for a request with this `effect`.
fn classify(err: ClientError, effect: Effect) -> Failure {
    let read_only = effect == Effect::ReadOnly;
    let not_running = |detail: String| Failure::TernNotRunning {
        detail,
        waitable: false,
    };
    match err {
        ClientError::Cancelled => Failure::Cancelled,
        ClientError::PermissionDenied(e) => {
            tracing::debug!(error = %e, "mcp_broker_permission_denied");
            Failure::PermissionDenied(e)
        }
        ClientError::Unavailable(e) => {
            tracing::debug!(error = %e, "mcp_broker_unavailable");
            Failure::TernNotRunning {
                detail: e.to_string(),
                waitable: is_closed_tern(&e),
            }
        }
        ClientError::WriteFailed(e) => {
            tracing::warn!(error = %e, read_only, "mcp_broker_write_failed");
            if read_only {
                not_running(e.to_string())
            } else {
                Failure::OutcomeUnknown(Break::Send(e))
            }
        }
        ClientError::MalformedResponse(e) => {
            tracing::warn!(error = %e, "mcp_broker_bad_frame");
            Failure::BrokenResponse(e)
        }
        ClientError::ClosedUnexpectedly => {
            tracing::warn!(read_only, "mcp_broker_closed_unexpectedly");
            if read_only {
                not_running("connection closed before response".to_owned())
            } else {
                Failure::OutcomeUnknown(Break::Closed)
            }
        }
        ClientError::ReadFailed(e) => {
            tracing::warn!(error = %e, read_only, "mcp_broker_read_failed");
            if read_only {
                not_running(e.to_string())
            } else {
                Failure::OutcomeUnknown(Break::Receive(e))
            }
        }
        #[cfg(not(unix))]
        ClientError::UnsupportedPlatform => Failure::UnsupportedPlatform,
    }
}

/// Connects to the Agent socket and sends `call.request`.
///
/// # Errors
/// Returns the [`Failure`] that connecting or writing meant. When nothing listens and
/// `call.settings_dir` is given, `agents.json` is read: [`Failure::McpDisabled`] if local MCP access
/// is off, and a not-waitable [`Failure::TernNotRunning`] if the file cannot be read. When
/// nothing listens, the settings allow it and `call.wait` says to wait, the stream comes back
/// waiting instead of failing: see [`AgentStream::next_frame`].
pub async fn send(
    call: &Call<'_>,
    cancel_rx: watch::Receiver<bool>,
) -> Result<AgentStream, Failure> {
    let session = match ClientSession::connect(call.socket, call.request, cancel_rx.clone()).await {
        Ok(session) => session,
        Err(err) => {
            let failure = after_connect_failure(call, err, &cancel_rx).await;
            return match (failure, call.wait) {
                (Failure::TernNotRunning { waitable: true, .. }, Wait::UpTo { limit, poll }) => {
                    Ok(AgentStream {
                        phase: Phase::Waiting(Waiting {
                            socket: call.socket.to_path_buf(),
                            request: call.request.clone(),
                            poll,
                            deadline: tokio::time::Instant::now() + limit,
                            told: false,
                            cancel_rx,
                        }),
                        effect: call.effect,
                    })
                }
                (failure, _) => Err(failure),
            };
        }
    };
    Ok(AgentStream {
        phase: Phase::Connected(session),
        effect: call.effect,
    })
}

async fn after_connect_failure(
    call: &Call<'_>,
    err: ClientError,
    cancel_rx: &watch::Receiver<bool>,
) -> Failure {
    let failure = classify(err, call.effect);
    let (
        Failure::TernNotRunning {
            detail,
            waitable: true,
        },
        Some(dir),
    ) = (&failure, call.settings_dir)
    else {
        return failure;
    };
    let dir = dir.to_path_buf();
    let config = tokio::task::spawn_blocking(move || store::load(&dir)).await;
    if *cancel_rx.borrow() {
        return Failure::Cancelled;
    }
    match config {
        Ok(Ok(config)) if !config.enabled => Failure::McpDisabled(detail.clone()),
        Ok(Ok(_)) => failure,
        _ => Failure::TernNotRunning {
            detail: detail.clone(),
            waitable: false,
        },
    }
}

/// The frames of one exchange, ending in [`ClientFrame::Result`].
pub struct AgentStream {
    phase: Phase,
    effect: Effect,
}

enum Phase {
    Waiting(Waiting),
    Connected(ClientSession),
}

/// A request that has not reached tern yet because nothing listens.
struct Waiting {
    socket: PathBuf,
    request: BrokerRequest,
    poll: Duration,
    deadline: tokio::time::Instant,
    /// The caller has been told to open tern.
    told: bool,
    cancel_rx: watch::Receiver<bool>,
}

impl Waiting {
    /// Tries every `poll` until tern listens or the deadline has passed. The settings are not read
    /// again: they were looked at once, and a person who enables MCP access while this waits
    /// is served by the next request.
    async fn until_listening(&mut self, effect: Effect) -> Result<ClientSession, Failure> {
        loop {
            tokio::select! {
                biased;
                _ = self.cancel_rx.wait_for(|&cancelled| cancelled) => return Err(Failure::Cancelled),
                () = tokio::time::sleep(self.poll) => {}
            }
            match ClientSession::connect(&self.socket, &self.request, self.cancel_rx.clone()).await
            {
                Ok(session) => return Ok(session),
                Err(ClientError::Unavailable(e))
                    if is_closed_tern(&e) && tokio::time::Instant::now() < self.deadline => {}
                Err(err) => return Err(classify(err, effect)),
            }
        }
    }
}

impl AgentStream {
    /// Reads the next frame, sending `BrokerRequest::Cancel` if the caller cancels.
    ///
    /// A stream that is waiting for tern first gives [`ClientFrame::Progress`] "Open Tern to
    /// continue.", then reads on once tern listens. Cancelling ends the wait at once. When the
    /// limit passes it fails with a waitable [`Failure::TernNotRunning`].
    ///
    /// # Errors
    /// Returns the [`Failure`] that a cancel, a break or a bad frame meant.
    pub async fn next_frame(&mut self) -> Result<ClientFrame, Failure> {
        loop {
            let waiting = match &mut self.phase {
                Phase::Connected(session) => {
                    return session
                        .next_frame()
                        .await
                        .map_err(|err| classify(err, self.effect));
                }
                Phase::Waiting(waiting) => waiting,
            };
            if !waiting.told {
                waiting.told = true;
                return Ok(ClientFrame::Progress(OPEN_TERN_NOTICE.to_owned()));
            }
            let session = waiting.until_listening(self.effect).await?;
            self.phase = Phase::Connected(session);
        }
    }
}

/// Nothing is listening on the socket, so opening tern would make the request work.
fn is_closed_tern(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
    )
}

#[cfg(unix)]
async fn wait_cancelled(rx: &mut watch::Receiver<bool>) {
    let _ = rx.wait_for(|&c| c).await;
}

/// Active single-request session over `agent.sock`.
#[cfg(unix)]
struct ClientSession {
    reader: BoundedLineReader<tokio::io::BufReader<tokio::net::unix::OwnedReadHalf>>,
    writer: tokio::net::unix::OwnedWriteHalf,
    cancel_rx: watch::Receiver<bool>,
}

#[cfg(unix)]
impl ClientSession {
    /// Connects to `socket_path` and sends `request`.
    ///
    /// # Errors
    /// Returns [`ClientError`] on cancellation, connection failure, or write failure.
    async fn connect(
        socket_path: &Path,
        request: &BrokerRequest,
        mut cancel_rx: watch::Receiver<bool>,
    ) -> Result<Self, ClientError> {
        let stream = tokio::select! {
            biased;
            () = wait_cancelled(&mut cancel_rx) => return Err(ClientError::Cancelled),
            connected = tokio::net::UnixStream::connect(socket_path) => match connected {
                Ok(stream) => stream,
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                    return Err(ClientError::PermissionDenied(e));
                }
                Err(e) => return Err(ClientError::Unavailable(e)),
            },
        };

        let (read_half, mut write_half) = stream.into_split();
        let write_res = tokio::select! {
            biased;
            () = wait_cancelled(&mut cancel_rx) => return Err(ClientError::Cancelled),
            res = write_json_line(&mut write_half, request) => res,
        };
        if let Err(e) = write_res {
            return Err(ClientError::WriteFailed(e));
        }

        Ok(Self {
            reader: BoundedLineReader::new(tokio::io::BufReader::new(read_half)),
            writer: write_half,
            cancel_rx,
        })
    }

    /// Reads the next broker frame, sending `BrokerRequest::Cancel` if `cancel_rx` fires.
    ///
    /// # Errors
    /// Returns [`ClientError`] on cancellation, EOF, read error, or a malformed response.
    async fn next_frame(&mut self) -> Result<ClientFrame, ClientError> {
        loop {
            let next = tokio::select! {
                biased;
                () = wait_cancelled(&mut self.cancel_rx) => {
                    let _ = tokio::time::timeout(
                        CANCEL_WRITE_TIMEOUT,
                        write_json_line(&mut self.writer, &BrokerRequest::Cancel),
                    )
                    .await;
                    return Err(ClientError::Cancelled);
                }
                line = self.reader.next_line(MAX_FRAME_BYTES) => line,
            };

            match next {
                Ok(Some(line)) => {
                    if line.trim().is_empty() {
                        continue;
                    }
                    match serde_json::from_str::<BrokerMessage>(&line) {
                        Ok(BrokerMessage::Progress { message }) => {
                            return Ok(ClientFrame::Progress(message));
                        }
                        Ok(BrokerMessage::StdoutChunk { data_b64 }) => {
                            let bytes = base64::engine::general_purpose::STANDARD
                                .decode(&data_b64)
                                .map_err(|e| ClientError::MalformedResponse(e.to_string()))?;
                            return Ok(ClientFrame::Stdout(bytes));
                        }
                        Ok(BrokerMessage::StderrChunk { data_b64 }) => {
                            let bytes = base64::engine::general_purpose::STANDARD
                                .decode(&data_b64)
                                .map_err(|e| ClientError::MalformedResponse(e.to_string()))?;
                            return Ok(ClientFrame::Stderr(bytes));
                        }
                        Ok(BrokerMessage::Result(result)) => {
                            return Ok(ClientFrame::Result(result));
                        }
                        Err(e) => return Err(ClientError::MalformedResponse(e.to_string())),
                    }
                }
                Ok(None) => return Err(ClientError::ClosedUnexpectedly),
                Err(e) => return Err(ClientError::ReadFailed(e)),
            }
        }
    }
}

/// Non-Unix stub session.
#[cfg(not(unix))]
struct ClientSession;

#[cfg(not(unix))]
impl ClientSession {
    /// Always returns [`ClientError::UnsupportedPlatform`].
    ///
    /// # Errors
    /// Always returns [`ClientError::UnsupportedPlatform`].
    async fn connect(
        _socket_path: &Path,
        _request: &BrokerRequest,
        _cancel_rx: watch::Receiver<bool>,
    ) -> Result<Self, ClientError> {
        Err(ClientError::UnsupportedPlatform)
    }

    /// Always returns [`ClientError::UnsupportedPlatform`].
    ///
    /// # Errors
    /// Always returns [`ClientError::UnsupportedPlatform`].
    async fn next_frame(&mut self) -> Result<ClientFrame, ClientError> {
        Err(ClientError::UnsupportedPlatform)
    }
}

#[cfg(test)]
#[path = "client_tests.rs"]
mod tests;
