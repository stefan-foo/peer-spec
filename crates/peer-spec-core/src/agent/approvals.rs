//! Approval requests: an action a provider wants to take outside what its turn allows (a command
//! outside the sandbox, a blocked network host, a write outside the private copy, a tool its rules
//! do not allow). The turn's mode, frozen in the run's capture, decides who answers:
//!
//! - ask: the person, in the discussion, unless the request is a command where no sandbox
//!   confines commands and the discussion allows such commands ([`ALLOW_FOR_DISCUSSION`], read
//!   when each request arrives). A turn answering another person's request (always in Ask) never
//!   takes the discussion's allowed commands, nor offers to allow them: the owner answers each of
//!   its requests;
//! - auto review: the provider's own reviewer, so few requests reach PeerSpec; one that does is
//!   answered as in Ask;
//! - full access: PeerSpec allows the request at once ([`automatic_decision`]), without holding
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
    AgentQuestionOption, AgentQuestionRequest, phone_draft_id,
};
use crate::WorkbenchError;
use rusqlite::{Connection, OptionalExtension};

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

/// The answer to an approval request: the person's, or PeerSpec's under full access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agent) enum ApprovalDecision {
    Allow,
    Deny,
}

/// The decision PeerSpec makes itself for an approval request that arrives now in a turn of
/// `conversation_id` frozen with `access`: [`ApprovalDecision::Allow`] under full access, or for
/// a request `for_discussion` may cover (a command no sandbox confines) while the discussion
/// allows such commands, unless the turn answers `another_persons_request` or came from a phone;
/// `None` when the person decides. A turn that only reads gets [`ApprovalDecision::Deny`]. Reads
/// the discussion's stored choices.
pub(in crate::agent) fn automatic_decision(
    connection: &Connection,
    conversation_id: &str,
    access: Access,
    another_persons_request: bool,
    phone_origin: bool,
    for_discussion: bool,
) -> Result<Option<ApprovalDecision>, WorkbenchError> {
    if access.reads_only() {
        return Ok(Some(ApprovalDecision::Deny));
    }
    let allowed = !phone_origin
        && (access.is_full()
            || (for_discussion
                && !another_persons_request
                && crate::conversations::preferences::for_conversation(
                    connection,
                    conversation_id,
                )?
                .commands_allowed));
    Ok(allowed.then_some(ApprovalDecision::Allow))
}

/// Returns whether the durable submission that posted `message_id` came from the phone boundary.
/// Phone submissions use a reserved digest namespace and deterministic draft identity. The receipt
/// is committed in the same transaction as the run admission, and binding it to the admitted
/// trigger message covers queued and recovered runs without trusting mutable capture state. A
/// receipt claiming that namespace but failing validation is a recovery error, never a desktop
/// turn that can inherit broader approval.
pub(in crate::agent) fn is_phone_origin_for_message(
    connection: &Connection,
    message_id: &str,
) -> Result<bool, WorkbenchError> {
    let receipt = connection
        .query_row(
            "SELECT submission_id,content_digest,receipt FROM submission_receipts WHERE message_id=?1",
            [message_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    match receipt {
        Some((submission_id, digest, receipt)) => {
            phone_receipt_is_owned(&submission_id, message_id, &digest, &receipt)
        }
        None => Ok(false),
    }
}

/// Returns whether the run's admitted trigger message came from the phone boundary. The trigger
/// lookup binds the receipt to the run's immutable admission, so a retry with a new run id keeps
/// the same approval fence.
pub(in crate::agent) fn is_phone_origin(
    connection: &Connection,
    run_id: &str,
    conversation_id: &str,
) -> Result<bool, WorkbenchError> {
    let message_id: Option<String> = connection
        .query_row(
            "SELECT trigger.id
             FROM agent_admissions admission
             JOIN messages trigger ON trigger.id=json_extract(
                 admission.input, '$.manifest.action.trigger_message_id'
             )
             WHERE admission.run_id=?1 AND trigger.conversation_id=?2",
            (run_id, conversation_id),
            |row| row.get(0),
        )
        .optional()?;
    match message_id {
        Some(message_id) => is_phone_origin_for_message(connection, &message_id),
        None => Ok(false),
    }
}

/// Validates the receipt identity reserved by the phone submission path. A digest prefix alone is
/// insufficient because the general submission API accepts opaque digest strings.
fn phone_receipt_is_owned(
    submission_id: &str,
    message_id: &str,
    digest: &str,
    receipt_json: &str,
) -> Result<bool, WorkbenchError> {
    if !digest.starts_with("phone:") {
        return Ok(false);
    }
    if digest.len() != 70
        || !digest[6..]
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(WorkbenchError::RecoveryRequired(
            "A phone submission receipt has an invalid content digest.".into(),
        ));
    }
    let receipt = serde_json::from_str::<crate::agent::submission::SubmitReceipt>(receipt_json)
        .map_err(|_| {
            WorkbenchError::RecoveryRequired("A phone submission receipt is unreadable.".into())
        })?;
    if receipt.submission_id != submission_id
        || receipt.message_id != message_id
        || receipt.draft_id != phone_draft_id(submission_id)
    {
        return Err(WorkbenchError::RecoveryRequired(
            "A phone submission receipt has inconsistent identity evidence.".into(),
        ));
    }
    Ok(true)
}

/// The question request of `approval` under the provider's `request_id`, with every text bounded.
/// `for_discussion` offers [`ALLOW_FOR_DISCUSSION`]: the request is a command no sandbox
/// confines, in a turn that does not answer `another_persons_request` or come from a phone
/// (whose requests always need an individual decision).
pub(in crate::agent) fn question_request(
    request_id: String,
    approval: AgentApprovalRequest,
    another_persons_request: bool,
    phone_origin: bool,
    for_discussion: bool,
) -> AgentQuestionRequest {
    let for_discussion = for_discussion && !another_persons_request && !phone_origin;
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
        && request.questions.iter().any(|question| {
            question.id == QUESTION_ID
                && question
                    .options
                    .iter()
                    .any(|option| option.label == ALLOW_FOR_DISCUSSION)
        })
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
        let approval = |another_persons_request, phone_origin, for_discussion| {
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
                phone_origin,
                for_discussion,
            )
        };
        let request = approval(false, false, true);
        assert_eq!(request.questions.len(), 1);
        let question = &request.questions[0];
        assert_eq!(question.id, QUESTION_ID);
        let labels: Vec<&str> = question.options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(labels, [ALLOW, ALLOW_FOR_DISCUSSION, DENY]);
        // A command of another person's request is never offered for the whole discussion.
        for (another_persons_request, phone_origin, for_discussion) in [
            (false, false, false),
            (true, false, true),
            (false, true, true),
        ] {
            let once: Vec<String> = approval(another_persons_request, phone_origin, for_discussion)
                .questions[0]
                .options
                .iter()
                .map(|o| o.label.clone())
                .collect();
            assert_eq!(once, [ALLOW, DENY]);
        }
        assert!(!question.is_other && !question.is_secret && request.is_blocking);
        let approval_request = request.approval.clone().unwrap();
        let command = approval_request.command.unwrap();
        assert!(command.len() <= TEXT_LIMIT && command.ends_with('…'));
        assert_eq!(approval_request.paths.len(), PATH_LIMIT);
        assert_eq!(approval_request.reason.as_deref(), Some("needs network"));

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
        let phone_request = approval(false, true, true);
        assert!(!allows_for_discussion(
            &phone_request,
            &answer(&[ALLOW_FOR_DISCUSSION])
        ));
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
    /// specification changes, and auto review leaves what reaches PeerSpec to the person.
    #[test]
    fn allowed_commands_never_cover_another_persons_request() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            r#"CREATE TABLE conversations(id TEXT PRIMARY KEY, composer_preferences TEXT NOT NULL);
               INSERT INTO conversations VALUES('c',
                   '{"to":{"kind":"chat"},"model":null,"mode":null,"commands_allowed":true}');"#,
        )
        .unwrap();
        let decide = |access, another_persons_request, phone_origin| {
            automatic_decision(
                &db,
                "c",
                access,
                another_persons_request,
                phone_origin,
                true,
            )
            .unwrap()
        };
        assert_eq!(
            decide(Access::ASK, false, false),
            Some(ApprovalDecision::Allow)
        );
        assert_eq!(decide(Access::ASK, true, false), None);
        assert_eq!(decide(Access::ASK, true, false), None);
        assert_eq!(
            decide(Access::FULL, true, false),
            Some(ApprovalDecision::Allow)
        );
        let auto_review = Access::new(crate::agent::AgentMode::AutoReview);
        assert_eq!(
            decide(auto_review, false, false),
            Some(ApprovalDecision::Allow)
        );
        assert_eq!(decide(auto_review, true, false), None);
        assert_eq!(decide(Access::FULL, false, true), None);
        assert_eq!(decide(Access::ASK, false, true), None);
        assert_eq!(
            automatic_decision(&db, "c", auto_review, false, false, false).unwrap(),
            None
        );
        // A turn that only reads is refused, whatever the discussion allows.
        for access in [Access::ASK, Access::FULL] {
            assert_eq!(
                automatic_decision(&db, "c", access.reading_only(), false, false, true).unwrap(),
                Some(ApprovalDecision::Deny)
            );
        }
        assert_eq!(
            automatic_decision(&db, "c", Access::FULL, false, false, false).unwrap(),
            Some(ApprovalDecision::Allow)
        );
    }

    #[test]
    fn phone_receipts_mark_origin_for_recovered_runs() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE submission_receipts(submission_id TEXT PRIMARY KEY, content_digest TEXT NOT NULL, message_id TEXT NOT NULL, receipt TEXT NOT NULL);
             CREATE TABLE messages(id TEXT PRIMARY KEY, conversation_id TEXT NOT NULL);
             CREATE TABLE agent_admissions(run_id TEXT PRIMARY KEY, input TEXT NOT NULL);",
        )
        .unwrap();
        db.execute(
            "INSERT INTO messages(id,conversation_id) VALUES(?1,?2)",
            ("phone-message", "conversation"),
        )
        .unwrap();
        db.execute(
            "INSERT INTO messages(id,conversation_id) VALUES(?1,?2)",
            ("desktop-message", "conversation"),
        )
        .unwrap();
        db.execute(
            "INSERT INTO messages(id,conversation_id) VALUES(?1,?2)",
            ("spoof-message", "conversation"),
        )
        .unwrap();
        db.execute(
            "INSERT INTO messages(id,conversation_id) VALUES(?1,?2)",
            ("corrupt-message", "conversation"),
        )
        .unwrap();
        db.execute(
            "INSERT INTO submission_receipts(submission_id,content_digest,message_id,receipt) VALUES(?1,?2,?3,?4)",
            (
                "phone-run",
                &format!("phone:{}", "a".repeat(64)),
                "phone-message",
                &serde_json::to_string(&crate::agent::submission::SubmitReceipt {
                    submission_id: "phone-run".into(),
                    draft_id: phone_draft_id("phone-run"),
                    draft_revision: 1,
                    conversation_id: "conversation".into(),
                    message_id: "phone-message".into(),
                    action: crate::agent::submission::SubmitAction::None,
                })
                .unwrap(),
            ),
        )
        .unwrap();
        db.execute(
            "INSERT INTO submission_receipts(submission_id,content_digest,message_id,receipt) VALUES(?1,?2,?3,?4)",
            (
                "corrupt-run",
                &format!("phone:{}", "d".repeat(64)),
                "corrupt-message",
                "not-json",
            ),
        )
        .unwrap();
        db.execute(
            "INSERT INTO submission_receipts(submission_id,content_digest,message_id,receipt) VALUES(?1,?2,?3,?4)",
            (
                "spoof-run",
                &format!("phone:{}", "b".repeat(64)),
                "spoof-message",
                &serde_json::to_string(&crate::agent::submission::SubmitReceipt {
                    submission_id: "spoof-run".into(),
                    draft_id: phone_draft_id("different-request"),
                    draft_revision: 1,
                    conversation_id: "conversation".into(),
                    message_id: "spoof-message".into(),
                    action: crate::agent::submission::SubmitAction::None,
                })
                .unwrap(),
            ),
        )
        .unwrap();
        db.execute(
            "INSERT INTO submission_receipts(submission_id,content_digest,message_id,receipt) VALUES(?1,?2,?3,?4)",
            (
                "desktop-run",
                &format!("desktop:{}", "a".repeat(64)),
                "desktop-message",
                "{}",
            ),
        )
        .unwrap();
        db.execute(
            "INSERT INTO agent_admissions(run_id,input) VALUES(?1,?2)",
            (
                "phone-run",
                r#"{"manifest":{"action":{"trigger_message_id":"phone-message"}}}"#,
            ),
        )
        .unwrap();
        db.execute(
            "INSERT INTO agent_admissions(run_id,input) VALUES(?1,?2)",
            (
                "desktop-run",
                r#"{"manifest":{"action":{"trigger_message_id":"desktop-message"}}}"#,
            ),
        )
        .unwrap();
        assert!(is_phone_origin_for_message(&db, "phone-message").unwrap());
        assert!(!is_phone_origin_for_message(&db, "desktop-message").unwrap());
        assert!(matches!(
            is_phone_origin_for_message(&db, "spoof-message"),
            Err(WorkbenchError::RecoveryRequired(_))
        ));
        assert!(matches!(
            is_phone_origin_for_message(&db, "corrupt-message"),
            Err(WorkbenchError::RecoveryRequired(_))
        ));
        assert!(is_phone_origin(&db, "phone-run", "conversation").unwrap());
        assert!(!is_phone_origin(&db, "desktop-run", "conversation").unwrap());
        assert!(!is_phone_origin(&db, "missing-run", "conversation").unwrap());
    }

    /// Another person's request runs in Ask: full access and auto review are capped, and the
    /// specification changes stay. Full access always applies specification changes directly.
    #[test]
    fn another_persons_request_asks_and_keeps_the_specification_changes() {
        use crate::agent::AgentMode;
        assert_eq!(Access::new(AgentMode::FullAccess), Access::FULL);
        for (access, capped) in [
            (Access::FULL, Access::ASK),
            (Access::new(AgentMode::AutoReview), Access::ASK),
            (Access::new(AgentMode::AutoReview), Access::ASK),
            (Access::ASK, Access::ASK),
        ] {
            assert_eq!(access.for_another_persons_request(), capped, "{access:?}");
        }
    }
}
