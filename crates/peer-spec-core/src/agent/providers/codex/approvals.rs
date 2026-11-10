//! Codex's approval requests (app-server v2 `ServerRequest`, codex-cli 0.160): what each one asks
//! the person (`agent::approvals`) and its answer in that method's own response shape. A thread
//! asks only with the `user` reviewer (`policy::Approvals::Person`, the Ask mode); in auto review
//! Codex's `auto_review` reviewer decides, and a turn with full access asks no one.
//!
//! | Method | Asks about | Allow | Deny |
//! |---|---|---|---|
//! | `item/commandExecution/requestApproval` | a command, or network access when it names a host | `{"decision":"accept"}` | `{"decision":"decline"}` |
//! | `item/fileChange/requestApproval` | file changes | `{"decision":"accept"}` | `{"decision":"decline"}` |
//! | `item/permissions/requestApproval` | more permissions | `{"permissions":<requested>,"scope":"turn"}` | `{"permissions":{},"scope":"turn"}` |
//!
//! `decline` lets the turn continue; nothing is granted for the session. An MCP elicitation
//! (`mcpServer/elicitation/request`) asks for a form Peer Spec does not show, so it is declined
//! ([`elicitation_decline`]).
use crate::agent::approvals::ApprovalDecision;
use crate::agent::{AgentApprovalKind, AgentApprovalRequest};
use serde_json::{Value, json};

/// The MCP elicitation request method, answered with [`elicitation_decline`].
pub(super) const ELICITATION: &str = "mcpServer/elicitation/request";

/// The answer to an MCP elicitation: declined, so the turn continues without it.
pub(super) fn elicitation_decline() -> Value {
    json!({"action": "decline"})
}

/// The answer to Codex's request `id` of a `method` Peer Spec does not take: an MCP elicitation
/// is declined, anything else is unsupported (-32601), and the turn goes on.
pub(super) fn refusal(id: &Value, method: &str) -> Value {
    if method == ELICITATION {
        json!({"id": id, "result": elicitation_decline()})
    } else {
        json!({"id": id, "error": {"code": -32601,
            "message": "Peer Spec does not implement this provider callback."}})
    }
}

const COMMAND_EXECUTION: &str = "item/commandExecution/requestApproval";
const FILE_CHANGE: &str = "item/fileChange/requestApproval";
const PERMISSIONS: &str = "item/permissions/requestApproval";

/// Whether `method` is one of Codex's approval request methods, which [`parse`] reads.
pub(super) fn is_approval_method(method: &str) -> bool {
    matches!(method, COMMAND_EXECUTION | FILE_CHANGE | PERMISSIONS)
}

/// A Codex approval request method and what its response needs.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum ApprovalMethod {
    CommandExecution,
    FileChange,
    /// The requested permission profile, granted as asked on Allow.
    Permissions {
        requested: Value,
    },
}

impl ApprovalMethod {
    /// The result of the provider request for `decision`, in the method's response shape.
    pub(super) fn response(&self, decision: ApprovalDecision) -> Value {
        match (self, decision) {
            (Self::CommandExecution | Self::FileChange, ApprovalDecision::Allow) => {
                json!({"decision": "accept"})
            }
            (Self::CommandExecution | Self::FileChange, ApprovalDecision::Deny) => {
                json!({"decision": "decline"})
            }
            (Self::Permissions { requested }, ApprovalDecision::Allow) => {
                json!({"permissions": requested, "scope": "turn"})
            }
            (Self::Permissions { .. }, ApprovalDecision::Deny) => {
                json!({"permissions": {}, "scope": "turn"})
            }
        }
    }
}

/// The approval request of `method` with `params`; `None` when `method` asks for no approval.
pub(super) fn parse(
    method: &str,
    params: &Value,
) -> Option<(ApprovalMethod, AgentApprovalRequest)> {
    let text = |pointer: &str| {
        params
            .pointer(pointer)
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    match method {
        COMMAND_EXECUTION => {
            let host = text("/networkApprovalContext/host");
            let reason = text("/reason");
            let reason = if host.is_none() {
                let warning = "Allowing this command can let it run outside the sandbox with your account's file and network access.";
                Some(match reason {
                    Some(reason) => format!("{warning}\n{reason}"),
                    None => warning.to_owned(),
                })
            } else {
                reason
            };
            Some((
                ApprovalMethod::CommandExecution,
                AgentApprovalRequest {
                    kind: if host.is_some() {
                        AgentApprovalKind::NetworkAccess
                    } else {
                        AgentApprovalKind::Command
                    },
                    command: text("/command"),
                    tool: None,
                    input: params
                        .get("additionalPermissions")
                        .filter(|value| !value.is_null())
                        .map(Value::to_string),
                    cwd: text("/cwd"),
                    paths: Vec::new(),
                    network_host: host,
                    reason,
                },
            ))
        }
        FILE_CHANGE => Some((
            ApprovalMethod::FileChange,
            AgentApprovalRequest {
                kind: AgentApprovalKind::FileChange,
                command: None,
                tool: None,
                input: None,
                cwd: None,
                paths: text("/grantRoot").into_iter().collect(),
                network_host: None,
                reason: text("/reason"),
            },
        )),
        PERMISSIONS => {
            // A request naming no permissions grants nothing on Allow, never a null profile.
            let requested = params
                .get("permissions")
                .filter(|value| value.is_object())
                .cloned()
                .unwrap_or_else(|| json!({}));
            Some((
                ApprovalMethod::Permissions {
                    requested: requested.clone(),
                },
                AgentApprovalRequest {
                    kind: AgentApprovalKind::Permissions,
                    command: None,
                    tool: None,
                    input: Some(requested.to_string()),
                    cwd: text("/cwd"),
                    paths: requested_paths(&requested["fileSystem"]),
                    network_host: None,
                    reason: text("/reason"),
                },
            ))
        }
        _ => None,
    }
}

/// The paths a requested filesystem permission names: its `write` and `read` lists and the paths
/// of its `entries`.
fn requested_paths(file_system: &Value) -> Vec<String> {
    let listed = ["write", "read"]
        .into_iter()
        .flat_map(|key| file_system[key].as_array().into_iter().flatten())
        .filter_map(Value::as_str);
    let entries = file_system["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["path"]["path"].as_str());
    listed.chain(entries).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each approval method's request names what the person judges, and Allow or Deny answers in
    /// the method's own response shape.
    #[test]
    fn approvals_answer_in_each_methods_response_shape() {
        let (method, command) = parse(
            "item/commandExecution/requestApproval",
            &json!({"threadId": "t", "turnId": "u", "itemId": "i", "startedAtMs": 1,
                "command": "glab mr view 7", "cwd": "/w", "reason": "network",
                "networkApprovalContext": {"host": "gitlab.com", "protocol": "https"}}),
        )
        .unwrap();
        assert_eq!(command.kind, AgentApprovalKind::NetworkAccess);
        assert_eq!(command.command.as_deref(), Some("glab mr view 7"));
        assert_eq!(command.network_host.as_deref(), Some("gitlab.com"));
        assert_eq!(command.cwd.as_deref(), Some("/w"));
        assert_eq!(
            method.response(ApprovalDecision::Allow),
            json!({"decision": "accept"})
        );
        assert_eq!(
            method.response(ApprovalDecision::Deny),
            json!({"decision": "decline"})
        );
        let (_, plain) = parse(
            "item/commandExecution/requestApproval",
            &json!({"command": "cargo test"}),
        )
        .unwrap();
        assert_eq!(plain.kind, AgentApprovalKind::Command);
        assert!(plain.reason.unwrap().contains("outside the sandbox"));

        let (method, files) = parse(
            "item/fileChange/requestApproval",
            &json!({"grantRoot": "/repo", "reason": "write outside"}),
        )
        .unwrap();
        assert_eq!(files.kind, AgentApprovalKind::FileChange);
        assert_eq!(files.paths, ["/repo"]);
        assert_eq!(
            method.response(ApprovalDecision::Deny),
            json!({"decision": "decline"})
        );

        let requested = json!({"fileSystem": {"write": ["/a"], "entries": [
            {"access": "read", "path": {"type": "path", "path": "/b"}}]},
            "network": {"enabled": true}});
        let (method, permissions) = parse(
            "item/permissions/requestApproval",
            &json!({"cwd": "/w", "permissions": requested}),
        )
        .unwrap();
        assert_eq!(permissions.kind, AgentApprovalKind::Permissions);
        assert_eq!(permissions.paths, ["/a", "/b"]);
        assert_eq!(
            method.response(ApprovalDecision::Allow),
            json!({"permissions": requested, "scope": "turn"})
        );
        assert_eq!(
            method.response(ApprovalDecision::Deny),
            json!({"permissions": {}, "scope": "turn"})
        );

        for other in ["item/tool/requestUserInput", ELICITATION, "item/tool/call"] {
            assert!(parse(other, &json!({})).is_none(), "{other}");
            assert!(!is_approval_method(other), "{other}");
        }
        assert!(
            [COMMAND_EXECUTION, FILE_CHANGE, PERMISSIONS]
                .into_iter()
                .all(is_approval_method)
        );
    }
}
