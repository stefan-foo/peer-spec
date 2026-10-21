//! Approval requests: an action a provider wants to take outside what its turn allows (a command
//! outside the sandbox, a blocked network host, a write outside the private copy, a tool its rules
//! do not allow). The provider's approval mode ([`ApprovalMode`]) decides who answers:
//!
//! - ask: the person, in the discussion;
//! - auto review: the provider's own reviewer, chosen when the turn starts, so nothing reaches
//!   Peer Spec;
//! - full access: Peer Spec allows the request at once ([`automatic_decision`], read from the
//!   current settings when each request arrives), without holding a question or changing the run
//!   status. Questions, the provider's sandbox and its deny rules are unchanged.
//!
//! A provider adapter translates its request into an [`AgentApprovalRequest`]; [`question_request`]
//! turns that into the shared question request (one question, [`QUESTION_ID`], with the options
//! [`ALLOW`], [`ALLOW_ALL`] and [`DENY`]), so drafts, admission, delivery and the inbox work as for
//! any question. Admitting [`ALLOW_ALL`] switches the provider to full access first
//! ([`switches_to_full_access`]); the request itself is then allowed like [`ALLOW`].
//! The admitted answer comes back through [`decision`]; the adapter answers its provider in the
//! request's own response shape. An adapter asks [`automatic_decision`] before holding a request
//! and answers an automatic decision in the same shape. A stopped turn answers its open approvals
//! as denied.
//!
//! Dependency direction: uses the neutral types and the saved settings only; providers call it.
use super::work_steps::bounded;
use super::{
    AgentAnswer, AgentApprovalKind, AgentApprovalRequest, AgentQuestion, AgentQuestionOption,
    AgentQuestionRequest, ApprovalMode, ProviderKind, persistence,
};
use crate::WorkbenchError;
use std::path::Path;

/// The id of an approval request's one question.
pub(in crate::agent) const QUESTION_ID: &str = "approval";
/// The option label that allows the action once.
pub(in crate::agent) const ALLOW: &str = "Allow";
/// The option label that allows the action and switches the provider to full access, so its later
/// requests, in this turn too, are allowed without asking. Every provider offers full access.
pub(in crate::agent) const ALLOW_ALL: &str = "Allow all";
/// The option label that refuses the action; the agent continues without it.
pub(in crate::agent) const DENY: &str = "Deny";
/// The largest text of an approval request, in bytes.
const TEXT_LIMIT: usize = 4096;
/// The most paths an approval request lists.
const PATH_LIMIT: usize = 32;

/// The answer to an approval request: the person's, or Peer Spec's under full access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agent) enum ApprovalDecision {
    Allow,
    Deny,
}

/// The decision Peer Spec makes itself for an approval request of `provider` that arrives now,
/// from the settings saved in the data `directory`: [`ApprovalDecision::Allow`] under full
/// access, `None` when the person decides (ask, or a request that still reaches Peer Spec under
/// auto review because the turn started before it was chosen). Reads the settings file only.
pub(in crate::agent) fn automatic_decision(
    directory: &Path,
    provider: ProviderKind,
) -> Result<Option<ApprovalDecision>, WorkbenchError> {
    Ok(
        match persistence::settings_at(directory)?.approval_mode(provider)? {
            ApprovalMode::FullAccess => Some(ApprovalDecision::Allow),
            ApprovalMode::Ask | ApprovalMode::AutoReview => None,
        },
    )
}

/// The question request of `approval` under the provider's `request_id`, with every text bounded.
pub(in crate::agent) fn question_request(
    request_id: String,
    approval: AgentApprovalRequest,
) -> AgentQuestionRequest {
    let approval = bounded_request(approval);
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
                    label: ALLOW_ALL.into(),
                    description:
                        "The agent does this and later requests without asking (Full access)."
                            .into(),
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
            [label] if label == ALLOW || label == ALLOW_ALL => Ok(ApprovalDecision::Allow),
            [label] if label == DENY => Ok(ApprovalDecision::Deny),
            _ => Err(invalid()),
        },
        _ => Err(invalid()),
    }
}

/// Whether admitting `answers` to `request` switches the provider to full access: the answer is
/// [`ALLOW_ALL`] to an approval request.
pub(in crate::agent) fn switches_to_full_access(
    request: &AgentQuestionRequest,
    answers: &[AgentAnswer],
) -> bool {
    request.approval.is_some()
        && matches!(answers, [answer] if answer.question_id == QUESTION_ID
            && matches!(answer.answers.as_slice(), [label] if label == ALLOW_ALL))
}

fn invalid() -> WorkbenchError {
    WorkbenchError::InvalidInput(
        "An approval takes exactly one answer: Allow, Allow all or Deny.".into(),
    )
}

/// `approval` with every text bounded and at most [`PATH_LIMIT`] paths.
fn bounded_request(approval: AgentApprovalRequest) -> AgentApprovalRequest {
    let text = |value: Option<String>| value.map(|value| bounded(&value, TEXT_LIMIT));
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
            .map(|path| bounded(path, TEXT_LIMIT))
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
        assert_eq!(labels, [ALLOW, ALLOW_ALL, DENY]);
        assert!(!question.is_other && !question.is_secret && request.is_blocking);
        let approval = request.approval.clone().unwrap();
        let command = approval.command.unwrap();
        assert!(command.len() <= TEXT_LIMIT && command.ends_with('…'));
        assert_eq!(approval.paths.len(), PATH_LIMIT);
        assert_eq!(approval.reason.as_deref(), Some("needs network"));

        assert_eq!(
            decision(&answer(&[ALLOW])).unwrap(),
            ApprovalDecision::Allow
        );
        assert_eq!(decision(&answer(&[DENY])).unwrap(), ApprovalDecision::Deny);
        assert_eq!(
            decision(&answer(&[ALLOW_ALL])).unwrap(),
            ApprovalDecision::Allow
        );
        assert!(switches_to_full_access(&request, &answer(&[ALLOW_ALL])));
        assert!(!switches_to_full_access(&request, &answer(&[ALLOW])));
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
