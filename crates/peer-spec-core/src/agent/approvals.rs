//! Approval requests: an action a provider wants to take outside what its turn allows (a command
//! outside the sandbox, a blocked network host, a write outside the private copy, a tool its rules
//! do not allow). The turn's mode, frozen in the run's capture, decides who answers:
//!
//! - ask: the person, in the discussion, unless the request is a command where no sandbox
//!   confines commands and the discussion allows such commands ([`ALLOW_FOR_DISCUSSION`], read
//!   when each request arrives). A turn answering another person's request (always in Ask) never
//!   takes the discussion's allowed commands, nor offers to allow them: the owner answers each of
//!   its requests;
//! - auto review: the provider's own reviewer, so few requests reach Peer Spec; one that does is
//!   answered as in Ask;
//! - full access: Peer Spec allows the request at once ([`automatic_decision`]), without holding
//!   a question or changing the run status. Questions, the provider's sandbox and its deny rules
//!   are unchanged.
//!
//! A provider adapter translates its request into an [`AgentApprovalRequest`]; [`question_request`]
//! turns that into the shared question request (one question, [`QUESTION_ID`], with the options
//! [`ALLOW`], [`ALLOW_FOR_DISCUSSION`] for an unconfined command, and [`DENY`]), so drafts,
//! admission, delivery and the inbox work as for any question. An [`ALLOW_FOR_DISCUSSION`] answer
//! a live turn takes also sets the discussion's `commands_allowed` ([`allows_for_discussion`]);
//! the request itself is allowed like [`ALLOW`]. The admitted answer comes back through
//! [`decision`]; the adapter answers its provider in the request's own response shape. An adapter
//! asks [`automatic_decision`] before holding a request and answers an automatic decision in the
//! same shape. A stopped turn answers its open approvals as denied.
//!
//! Dependency direction: uses the neutral types and the discussion's stored choices; providers
//! call it.
use super::work_steps::bounded;
use super::{
    Access, AgentAnswer, AgentApprovalKind, AgentApprovalRequest, AgentQuestion,
    AgentQuestionOption, AgentQuestionRequest,
};
use crate::WorkbenchError;
use rusqlite::Connection;

/// The id of an approval request's one question.
pub(in crate::agent) const QUESTION_ID: &str = "approval";
/// The option label that allows the action once.
pub(in crate::agent) const ALLOW: &str = "Allow";
/// The option label of a command request where no sandbox confines commands: allows it and every
/// later such command of the discussion without asking (SPEC-035 D3), in this turn too.
pub(in crate::agent) const ALLOW_FOR_DISCUSSION: &str = "Allow for this discussion";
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

/// The decision Peer Spec makes itself for an approval request that arrives now in a turn of
/// `conversation_id` frozen with `access`: [`ApprovalDecision::Allow`] under full access, or for
/// a request `for_discussion` may cover (a command no sandbox confines) while the discussion
/// allows such commands, unless the turn answers `another_persons_request`; `None` when the
/// person decides. Reads the discussion's stored choices.
pub(in crate::agent) fn automatic_decision(
    connection: &Connection,
    conversation_id: &str,
    access: Access,
    another_persons_request: bool,
    for_discussion: bool,
) -> Result<Option<ApprovalDecision>, WorkbenchError> {
    let allowed = access.is_full()
        || (for_discussion
            && !another_persons_request
            && crate::conversations::preferences::for_conversation(connection, conversation_id)?
                .commands_allowed);
    Ok(allowed.then_some(ApprovalDecision::Allow))
}

/// The question request of `approval` under the provider's `request_id`, with every text bounded.
/// `for_discussion` offers [`ALLOW_FOR_DISCUSSION`]: the request is a command no sandbox
/// confines, in a turn that does not answer `another_persons_request` (whose requests the
/// discussion's allowed commands never cover).
pub(in crate::agent) fn question_request(
    request_id: String,
    approval: AgentApprovalRequest,
    another_persons_request: bool,
    for_discussion: bool,
) -> AgentQuestionRequest {
    let for_discussion = for_discussion && !another_persons_request;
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
            options: std::iter::once(AgentQuestionOption {
                label: ALLOW.into(),
                description: "The agent does this once.".into(),
            })
            .chain(for_discussion.then(|| AgentQuestionOption {
                label: ALLOW_FOR_DISCUSSION.into(),
                description: "Also allows later commands in this discussion.".into(),
            }))
            .chain(std::iter::once(AgentQuestionOption {
                label: DENY.into(),
                description: "The agent continues without it.".into(),
            }))
            .collect(),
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
            [label] if label == ALLOW || label == ALLOW_FOR_DISCUSSION => {
                Ok(ApprovalDecision::Allow)
            }
            [label] if label == DENY => Ok(ApprovalDecision::Deny),
            _ => Err(invalid()),
        },
        _ => Err(invalid()),
    }
}

/// Whether admitting `answers` to `request` allows the discussion's unconfined commands: the
/// answer is [`ALLOW_FOR_DISCUSSION`] to an approval request.
pub(in crate::agent) fn allows_for_discussion(
    request: &AgentQuestionRequest,
    answers: &[AgentAnswer],
) -> bool {
    request.approval.is_some()
        && matches!(answers, [answer] if answer.question_id == QUESTION_ID
            && matches!(answer.answers.as_slice(), [label] if label == ALLOW_FOR_DISCUSSION))
}

fn invalid() -> WorkbenchError {
    WorkbenchError::InvalidInput(
        "An approval takes exactly one answer: Allow, Allow for this discussion or Deny.".into(),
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
        let approval = |another_persons_request, for_discussion| {
            question_request(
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
                another_persons_request,
                for_discussion,
            )
        };
        let request = approval(false, true);
        assert_eq!(request.questions.len(), 1);
        let question = &request.questions[0];
        assert_eq!(question.id, QUESTION_ID);
        let labels: Vec<&str> = question.options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(labels, [ALLOW, ALLOW_FOR_DISCUSSION, DENY]);
        // A command of another person's request is never offered for the whole discussion.
        for (another_persons_request, for_discussion) in [(false, false), (true, true)] {
            let once: Vec<String> = approval(another_persons_request, for_discussion).questions[0]
                .options
                .iter()
                .map(|o| o.label.clone())
                .collect();
            assert_eq!(once, [ALLOW, DENY]);
        }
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
            decision(&answer(&[ALLOW_FOR_DISCUSSION])).unwrap(),
            ApprovalDecision::Allow
        );
        assert!(allows_for_discussion(
            &request,
            &answer(&[ALLOW_FOR_DISCUSSION])
        ));
        assert!(!allows_for_discussion(&request, &answer(&[ALLOW])));
        for invalid in [
            answer(&[]),
            answer(&["Maybe"]),
            answer(&[ALLOW, DENY]),
            Vec::new(),
        ] {
            assert!(decision(&invalid).is_err(), "{invalid:?}");
        }
    }

    /// The discussion's allowed commands decide a command of the owner's own turn, never one of a
    /// turn answering another person's request; Full access decides every request, whatever the
    /// specification changes, and auto review leaves what reaches Peer Spec to the person.
    #[test]
    fn allowed_commands_never_cover_another_persons_request() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            r#"CREATE TABLE conversations(id TEXT PRIMARY KEY, composer_preferences TEXT NOT NULL);
               INSERT INTO conversations VALUES('c',
                   '{"to":{"kind":"chat"},"model":null,"mode":null,"commands_allowed":true}');"#,
        )
        .unwrap();
        let decide = |access, another_persons_request| {
            automatic_decision(&db, "c", access, another_persons_request, true).unwrap()
        };
        assert_eq!(
            decide(Access::APPLY_DIRECTLY, false),
            Some(ApprovalDecision::Allow)
        );
        assert_eq!(decide(Access::APPLY_DIRECTLY, true), None);
        assert_eq!(decide(Access::REVIEW, true), None);
        assert_eq!(decide(Access::FULL, true), Some(ApprovalDecision::Allow));
        let auto_review = Access::new(
            crate::agent::AgentMode::AutoReview,
            crate::agent::SpecificationChanges::Review,
        );
        assert_eq!(decide(auto_review, false), Some(ApprovalDecision::Allow));
        assert_eq!(decide(auto_review, true), None);
        assert_eq!(
            automatic_decision(&db, "c", auto_review, false, false).unwrap(),
            None
        );
        assert_eq!(
            automatic_decision(&db, "c", Access::FULL, false, false).unwrap(),
            Some(ApprovalDecision::Allow)
        );
    }

    /// Another person's request runs in Ask: full access and auto review are capped, and the
    /// specification changes stay. Full access always applies specification changes directly.
    #[test]
    fn another_persons_request_asks_and_keeps_the_specification_changes() {
        use crate::agent::{AgentMode, SpecificationChanges};
        assert_eq!(
            Access::new(AgentMode::FullAccess, SpecificationChanges::Review),
            Access::FULL
        );
        for (access, capped) in [
            (Access::FULL, Access::APPLY_DIRECTLY),
            (
                Access::new(AgentMode::AutoReview, SpecificationChanges::Review),
                Access::REVIEW,
            ),
            (
                Access::new(AgentMode::AutoReview, SpecificationChanges::ApplyDirectly),
                Access::APPLY_DIRECTLY,
            ),
            (Access::REVIEW, Access::REVIEW),
        ] {
            assert_eq!(access.for_another_persons_request(), capped, "{access:?}");
        }
    }
}
