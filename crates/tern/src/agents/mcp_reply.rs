//! How an answer from tern reads as a `tools/call` result: a broker result as it is, a failed
//! exchange as the words the Agent is given (ADR 0003).

use serde_json::{Value, json};

use super::super::client::{Break, Failure};
use super::super::protocol::{AgentError, AgentErrorCode, BrokerResult};

pub(super) fn format_tool_result(result: BrokerResult) -> Value {
    match result {
        BrokerResult::Ok { data } => {
            let text = serde_json::to_string(&data).unwrap_or_else(|_| "{}".to_owned());
            json!({
                "content": [{ "type": "text", "text": text }],
                "structuredContent": data,
                "isError": false
            })
        }
        BrokerResult::Error(err) => {
            let data = serde_json::to_value(&err).unwrap_or_else(|_| json!({}));
            let text = serde_json::to_string(&err).unwrap_or_else(|_| "{}".to_owned());
            json!({
                "content": [{ "type": "text", "text": text }],
                "structuredContent": data,
                "isError": true
            })
        }
    }
}

fn tern_not_running(detail: &str) -> BrokerResult {
    BrokerResult::Error(AgentError::new(
        AgentErrorCode::TernNotRunning,
        format!("tern is not running or local MCP access is disabled ({detail})"),
    ))
}

fn unknown_outcome(message: impl Into<String>) -> BrokerResult {
    BrokerResult::Error(AgentError::new(AgentErrorCode::UnknownOutcome, message))
}

/// The JSON-RPC result for a failed exchange; `None` when the caller cancelled.
pub(super) fn failure_result(failure: Failure) -> Option<BrokerResult> {
    Some(match failure {
        Failure::Cancelled => return None,
        Failure::McpDisabled(_) => BrokerResult::Error(AgentError::new(
            AgentErrorCode::TernNotRunning,
            "Ask the user to open Tern and enable local MCP access, then retry.",
        )),
        Failure::TernNotRunning { waitable: true, .. } => BrokerResult::Error(AgentError::new(
            AgentErrorCode::TernNotRunning,
            "Ask the user to open Tern, then retry this request.",
        )),
        Failure::TernNotRunning { detail, .. } => tern_not_running(&detail),
        Failure::PermissionDenied(e) => BrokerResult::Error(AgentError::new(
            AgentErrorCode::Denied,
            format!("permission denied connecting to tern agent.sock ({e})"),
        )),
        Failure::OutcomeUnknown(Break::Send(e)) => unknown_outcome(format!(
            "failed sending request to tern broker ({e}); command may have reached tern — do not retry blindly"
        )),
        Failure::OutcomeUnknown(Break::Receive(e)) => unknown_outcome(format!(
            "lost connection to tern broker while waiting for response ({e}); command may have run — do not retry blindly"
        )),
        Failure::OutcomeUnknown(Break::Closed) => unknown_outcome(
            "tern broker closed connection before response; command may have run — do not retry blindly",
        ),
        Failure::BrokenResponse(_) => BrokerResult::Error(AgentError::new(
            AgentErrorCode::SshError,
            "received malformed response from tern broker",
        )),
        #[cfg(not(unix))]
        Failure::UnsupportedPlatform => {
            tern_not_running("local unix socket broker is unsupported on this platform")
        }
    })
}
