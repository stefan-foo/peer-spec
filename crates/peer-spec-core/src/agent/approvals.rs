//! Approval requests: an action a provider wants to take outside what its turn allows (a command
//! outside the sandbox, a blocked network host, a write outside the private copy, a tool its rules
//! do not allow). With auto review off the person decides it in the discussion; with auto review
//! on the provider's own reviewer decides, and nothing reaches Peer Spec.
//!
//! A provider adapter translates its request into an [`AgentApprovalRequest`]; [`question_request`]
//! turns that into the shared question request (one question, [`QUESTION_ID`], with the options
//! [`ALLOW`] and [`DENY`]), so drafts, admission, delivery and the inbox work as for any question.
//! The admitted answer comes back through [`decision`]; the adapter answers its provider in the
//! request's own response shape. A stopped turn answers its open approvals as denied.
//!
//! Dependency direction: uses the neutral types only; providers call it.
use super::{
    AgentAnswer, AgentApprovalKind, AgentApprovalRequest, AgentQuestion, AgentQuestionOption,
    AgentQuestionRequest,
};
use crate::WorkbenchError;

/// The id of an approval request's one question.
pub(in crate::agent) const QUESTION_ID: &str = "approval";
/// The option label that allows the action once.
pub(in crate::agent) const ALLOW: &str = "Allow";
/// The option label that refuses the action; the agent continues without it.
pub(in crate::agent) const DENY: &str = "Deny";
/// The largest text of an approval request, in bytes.
const TEXT_LIMIT: usize = 4096;
/// The most paths an approval request lists.
const PATH_LIMIT: usize = 32;
/// Ends a text cut at [`TEXT_LIMIT`].
const TRUNCATION_MARKER: &str = " … [truncated]";

/// The person's answer to an approval request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agent) enum ApprovalDecision {
    Allow,
    Deny,
}

/// The question request of `approval` under the provider's `request_id`, with every text bounded.
pub(in crate::agent) fn question_request(
    request_id: String,
    approval: AgentApprovalRequest,
) -> AgentQuestionRequest {
    let approval = bounded(approval);
    let question = match approval.kind {
        AgentApprovalKind::Command => "Allow this command?",
        AgentApprovalKind::FileChange => "Allow these file changes?",
        AgentApprovalKind::NetworkAccess => "Allow this network access?",
        AgentApprovalKind::Permissions => "Allow these permissions?",
        AgentApprovalKind::ProviderTool => "Allow this tool call?",
    };
    AgentQuestionRequest {
        request_id,
        questions: vec![AgentQuestion {
            id: QUESTION_ID.into(),
            header: "Approval".into(),
            question: question.into(),
            options: vec![
                AgentQuestionOption {
                    label: ALLOW.into(),
                    description: "The agent does this once.".into(),
                },
                AgentQuestionOption {
                    label: DENY.into(),
                    description: "The agent continues without it.".into(),
                },
            ],
            is_secret: false,
            is_other: false,
        }],
        is_blocking: true,
        is_async_message: false,
        approval: Some(approval),
    }
}

/// The decision of admitted `answers` to an approval request. Question admission already
/// required exactly one offered label; anything else is refused rather than read as consent.
pub(in crate::agent) fn decision(
    answers: &[AgentAnswer],
) -> Result<ApprovalDecision, WorkbenchError> {
    match answers {
        [answer] if answer.question_id == QUESTION_ID => match answer.answers.as_slice() {
            [label] if label == ALLOW => Ok(ApprovalDecision::Allow),
            [label] if label == DENY => Ok(ApprovalDecision::Deny),
            _ => Err(invalid()),
        },
        _ => Err(invalid()),
    }
}

fn invalid() -> WorkbenchError {
    WorkbenchError::InvalidInput("An approval takes exactly one answer: Allow or Deny.".into())
}

/// `text` cut to [`TEXT_LIMIT`] bytes at a character boundary, ending with
/// [`TRUNCATION_MARKER`] when cut.
pub(in crate::agent) fn bounded_text(text: &str) -> String {
    if text.len() <= TEXT_LIMIT {
        return text.to_owned();
    }
    let mut end = TEXT_LIMIT - TRUNCATION_MARKER.len();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{TRUNCATION_MARKER}", &text[..end])
}

/// `approval` with every text bounded and at most [`PATH_LIMIT`] paths.
fn bounded(approval: AgentApprovalRequest) -> AgentApprovalRequest {
    let text = |value: Option<String>| value.map(|value| bounded_text(&value));
    AgentApprovalRequest {
        kind: approval.kind,
        command: text(approval.command),
        tool: text(approval.tool),
        input: text(approval.input),
        cwd: text(approval.cwd),
        paths: approval
            .paths
            .iter()
            .take(PATH_LIMIT)
            .map(|path| bounded_text(path))
            .collect(),
        network_host: text(approval.network_host),
        reason: text(approval.reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(labels: &[&str]) -> Vec<AgentAnswer> {
        vec![AgentAnswer {
            question_id: QUESTION_ID.into(),
            answers: labels.iter().map(|label| (*label).to_owned()).collect(),
        }]
    }

    /// An approval is one Allow/Deny question carrying the bounded request; only exactly one
    /// offered label decides it.
    #[test]
    fn an_approval_is_one_allow_or_deny_question_with_bounded_texts() {
        let request = question_request(
            "7".into(),
            AgentApprovalRequest {
                kind: AgentApprovalKind::Command,
                command: Some("x".repeat(10_000)),
                tool: None,
                input: None,
                cwd: Some("/w".into()),
                paths: (0..40).map(|index| format!("/p{index}")).collect(),
                network_host: None,
                reason: Some("needs network".into()),
            },
        );
        assert_eq!(request.questions.len(), 1);
        let question = &request.questions[0];
        assert_eq!(question.id, QUESTION_ID);
        let labels: Vec<&str> = question.options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(labels, [ALLOW, DENY]);
        assert!(!question.is_other && !question.is_secret && request.is_blocking);
        let approval = request.approval.unwrap();
        let command = approval.command.unwrap();
        assert!(command.len() <= TEXT_LIMIT && command.ends_with(TRUNCATION_MARKER));
        assert_eq!(approval.paths.len(), PATH_LIMIT);
        assert_eq!(approval.reason.as_deref(), Some("needs network"));

        assert_eq!(
            decision(&answer(&[ALLOW])).unwrap(),
            ApprovalDecision::Allow
        );
        assert_eq!(decision(&answer(&[DENY])).unwrap(), ApprovalDecision::Deny);
        for invalid in [
            answer(&[]),
            answer(&["Maybe"]),
            answer(&[ALLOW, DENY]),
            Vec::new(),
        ] {
            assert!(decision(&invalid).is_err(), "{invalid:?}");
        }
    }
}
