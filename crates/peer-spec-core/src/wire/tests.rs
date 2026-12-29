use crate::agent::{
    AgentChoice, AgentIntegrations, AgentRunStatus, ShutdownDraft, ShutdownOperation,
    ShutdownPreparation, ShutdownQueue, ShutdownRun, ShutdownSourceOperation, SubmitRequest,
};
use crate::conversations::{
    Actor, BellPage, ComposerRecipient, DiscussionAttention, DiscussionCursor, DiscussionFilter,
    DiscussionGroup, DiscussionGroupCounts, DiscussionInboxCursor, DiscussionInboxFilter,
    DiscussionInboxPage, DiscussionInboxRow, DiscussionOwner, DiscussionPage, DiscussionPreview,
    DiscussionScope, DiscussionSort, DiscussionSummary, DiscussionVisibility, ReadTarget,
    ResolutionTarget,
};
use crate::references::ReferenceTarget;
use crate::review::SourceRecoveryKind;
use crate::skill_mentions::{LocatedSkillMention, encode, locate};
use crate::{
    ChangeKind, ChangeNotice, Lane, OperationId, OperationOutcome, OperationProgress,
    RecoveryAction, RecoveryBlocker, RecoveryBlockerKind, RecoveryScope, StoreRefusal,
    WorkbenchError, WorkbenchFailure,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::fmt::Debug;

/// Serializes `value` to exactly `expected` and reads it back unchanged.
fn pinned<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: T, expected: Value) {
    let encoded = serde_json::to_value(&value).unwrap();
    assert_eq!(encoded, expected);
    assert_eq!(serde_json::from_value::<T>(encoded).unwrap(), value);
}

fn submit_json() -> Value {
    json!({
        "draft_id": "d",
        "draft_revision": 3,
        "submission_id": "s",
        "content_digest": "c",
        "to": {"kind": "own_agent"},
        "answer_only": false,
        "choice": {
            "model": {"provider": "codex", "model_id": "m"},
            "reasoning_effort": "high",
            "integrations": {"mcp_servers_enabled": false, "plugins_enabled": true, "skills_enabled": true}
        },
        "refinement_id": null
    })
}

#[test]
fn change_notices_have_a_pinned_shape() {
    pinned(
        ChangeKind::CollaborationChanged { generation: None },
        json!({"CollaborationChanged": {"generation": null}}),
    );
    pinned(
        ChangeKind::CollaborationChanged {
            generation: Some(3),
        },
        json!({"CollaborationChanged": {"generation": 3}}),
    );
    pinned(
        ChangeNotice {
            sequence: 7,
            kind: ChangeKind::RunChanged {
                run_id: "r".into(),
                version: 2,
            },
        },
        json!({"sequence": 7, "kind": {"RunChanged": {"run_id": "r", "version": 2}}}),
    );
    pinned(ChangeKind::Resync, json!("Resync"));
    pinned(
        ChangeKind::AgentSetupChanged {},
        json!({"AgentSetupChanged": {}}),
    );
    pinned(
        ChangeKind::ProviderLimitsChanged {
            provider: crate::agent::ProviderKind::Codex,
        },
        json!({"ProviderLimitsChanged": {"provider": "codex"}}),
    );
    pinned(
        ChangeKind::OperationSettled {
            operation_id: "o".into(),
            outcome: OperationOutcome::Failed {
                code: "git_network".into(),
            },
        },
        json!({"OperationSettled": {"operation_id": "o", "outcome": {"Failed": {"code": "git_network"}}}}),
    );
    pinned(OperationOutcome::Cancelled, json!("Cancelled"));
    pinned(
        ChangeKind::OperationProgressed {
            operation_id: "o".into(),
            progress: OperationProgress {
                phase: "Counting objects".into(),
                completed: 12,
                total: None,
            },
        },
        json!({"OperationProgressed": {"operation_id": "o", "progress": {"phase": "Counting objects", "completed": 12, "total": null}}}),
    );
    pinned(
        ChangeKind::DiscussionGroupChanged {
            project_id: None,
            specification_id: Some("s".into()),
        },
        json!({"DiscussionGroupChanged": {"project_id": null, "specification_id": "s"}}),
    );
    // PeerSpec's own messages name the app as their author.
    pinned(Actor::PeerSpec, json!("PeerSpec"));
}

#[test]
fn collaboration_lifecycle_has_an_explicit_failure_and_nullable_generation_shape() {
    use crate::collaboration::lifecycle::{
        CollaborationFailure, CollaborationPhase, CollaborationState,
    };
    pinned(
        CollaborationState {
            phase: CollaborationPhase::Disabled,
            generation: Some(0),
        },
        json!({"phase":"Disabled","generation":0}),
    );
    pinned(
        CollaborationState {
            phase: CollaborationPhase::Failed(CollaborationFailure::MissingStoredState),
            generation: None,
        },
        json!({"phase":{"Failed":"MissingStoredState"},"generation":null}),
    );
}

#[test]
fn shutdown_preparation_has_a_pinned_shape_with_explicit_nulls() {
    pinned(
        ShutdownPreparation {
            running_turns: vec![ShutdownRun {
                run_id: "r".into(),
                conversation_id: "c".into(),
                specification_id: Some("s".into()),
                project_id: None,
                status: AgentRunStatus::Running,
                editing_worker: true,
                stop_requested: false,
            }],
            editing_queues: vec![ShutdownQueue {
                specification_id: "s".into(),
                running_job_ids: vec!["j1".into()],
                queued_job_ids: vec![],
                paused: false,
            }],
            git_checkouts: vec!["/repo".into()],
            source_operations: vec![ShutdownSourceOperation {
                specification_id: "s".into(),
                operation_id: "op".into(),
            }],
            unsaved_drafts: vec![ShutdownDraft {
                draft_id: "d".into(),
                specification_id: Some("s".into()),
                project_id: None,
                conversation_id: None,
            }],
            operations: vec![ShutdownOperation {
                operation_id: "scan".into(),
                lane: Lane::External,
            }],
            submissions_in_flight: vec!["sub".into()],
            refinements_in_flight: 1,
        },
        json!({
            "running_turns": [{"run_id": "r", "conversation_id": "c", "specification_id": "s",
                "project_id": null, "status": "Running", "editing_worker": true, "stop_requested": false}],
            "editing_queues": [{"specification_id": "s", "running_job_ids": ["j1"],
                "queued_job_ids": [], "paused": false}],
            "git_checkouts": ["/repo"],
            "source_operations": [{"specification_id": "s", "operation_id": "op"}],
            "unsaved_drafts": [{"draft_id": "d", "specification_id": "s", "project_id": null,
                "conversation_id": null}],
            "operations": [{"operation_id": "scan", "lane": "External"}],
            "submissions_in_flight": ["sub"],
            "refinements_in_flight": 1
        }),
    );
}

#[test]
fn recovery_blockers_have_a_pinned_shape() {
    pinned(
        RecoveryBlocker {
            scope: RecoveryScope::Specification {
                specification_id: "s".into(),
            },
            kind: RecoveryBlockerKind::SourceOperation {
                operation_id: "op".into(),
                proposal_id: None,
                recovery: SourceRecoveryKind::PartiallyApplied,
            },
            diagnostic: "why".into(),
            actions: vec![RecoveryAction::Complete, RecoveryAction::Abandon],
        },
        json!({
            "scope": {"Specification": {"specification_id": "s"}},
            "kind": {"SourceOperation": {"operation_id": "op", "proposal_id": null,
                "recovery": "PartiallyApplied"}},
            "diagnostic": "why",
            "actions": ["Complete", "Abandon"]
        }),
    );
    pinned(
        RecoveryBlockerKind::QueueActivation,
        json!("QueueActivation"),
    );
}

#[test]
fn reference_targets_have_a_pinned_shape() {
    pinned(
        ReferenceTarget::Specification {
            specification_id: "s".into(),
            relative_path: "a.md".into(),
            revision: "rev".into(),
            start_utf8: 4,
            end_utf8: 9,
        },
        json!({"Specification": {"specification_id": "s", "relative_path": "a.md",
            "revision": "rev", "start_utf8": 4, "end_utf8": 9}}),
    );
    pinned(
        ReferenceTarget::OpenInEditor {
            path: "/x.rs".into(),
            line: 3,
        },
        json!({"OpenInEditor": {"path": "/x.rs", "line": 3}}),
    );
    pinned(
        ReferenceTarget::RevealOnly {
            path: "/run.command".into(),
        },
        json!({"RevealOnly": {"path": "/run.command"}}),
    );
}

#[test]
fn located_skill_mentions_carry_byte_and_utf16_offsets() {
    let a = crate::test_support::absolute;
    let digest = "a".repeat(64);
    let mention = encode("review", &a("/p/SKILL.md"), &digest).unwrap();
    // The prefix is 5 bytes and 3 UTF-16 code units.
    let body = format!("\u{1F680} {mention}");
    let bytes = mention.len() as u64;
    let units = mention.encode_utf16().count() as u64;
    let located = locate(&body).unwrap();
    assert_eq!(
        located,
        vec![LocatedSkillMention {
            name: "review".into(),
            path: a("/p/SKILL.md"),
            digest: digest.clone(),
            start_utf8: 5,
            end_utf8: 5 + bytes,
            start_utf16: 3,
            end_utf16: 3 + units,
        }]
    );
    pinned(
        located[0].clone(),
        json!({"name": "review", "path": &a("/p/SKILL.md"), "digest": digest, "start_utf8": 5,
            "end_utf8": 5 + bytes, "start_utf16": 3, "end_utf16": 3 + units}),
    );
}

#[test]
fn errors_carry_code_message_and_typed_refusal() {
    let error = WorkbenchError::Conflict("Busy.".into());
    let failure = WorkbenchFailure::from(&error);
    assert_eq!(failure.code, "conflict");
    assert_eq!(failure.message, error.to_string());
    pinned(
        failure.clone(),
        json!({"code": "conflict", "message": failure.message, "store_refusal": null}),
    );
    let error = WorkbenchError::ProjectNotTrusted("Trust it first.".into());
    pinned(
        WorkbenchFailure::from(&error),
        json!({"code": "project_not_trusted", "message": error.to_string(), "store_refusal": null}),
    );
    let error = WorkbenchError::ProviderSetupRequired("Set up the sandbox.".into());
    pinned(
        WorkbenchFailure::from(&error),
        json!({"code": "provider_setup_required", "message": error.to_string(), "store_refusal": null}),
    );
    let refusal = StoreRefusal::InUse {
        path: "/data".into(),
        holder: None,
    };
    let failure = WorkbenchFailure::from(&WorkbenchError::StoreRefused(refusal.clone()));
    assert_eq!(failure.code, "store_refused");
    assert_eq!(failure.store_refusal, Some(refusal));
    pinned(
        failure.clone(),
        json!({"code": "store_refused", "message": failure.message,
            "store_refusal": {"InUse": {"path": "/data", "holder": null}}}),
    );
}

#[test]
fn project_trust_is_a_bare_variant_name() {
    pinned(crate::ProjectTrust::Trusted, json!("Trusted"));
    pinned(crate::ProjectTrust::Untrusted, json!("Untrusted"));
}

#[test]
fn submit_requests_round_trip_and_keep_absent_and_null_distinct() {
    let request: SubmitRequest = serde_json::from_value(submit_json()).unwrap();
    assert_eq!(
        request,
        SubmitRequest {
            draft_id: "d".into(),
            draft_revision: 3,
            submission_id: "s".into(),
            content_digest: "c".into(),
            to: ComposerRecipient::OwnAgent,
            answer_only: false,
            choice: Some(AgentChoice {
                model: crate::agent::ModelRef::codex("m"),
                reasoning_effort: "high".into(),
                integrations: Some(AgentIntegrations {
                    mcp_servers_enabled: false,
                    plugins_enabled: true,
                    skills_enabled: true,
                }),
            }),
            refinement_id: None,
        }
    );
    pinned(request, submit_json());
    // A model names its provider (D22); a bare model string is refused at the boundary.
    let mut bare = submit_json();
    bare["choice"]["model"] = json!("m");
    assert!(serde_json::from_value::<SubmitRequest>(bare).is_err());

    // `null` is none; an absent field is an error, never a silent none.
    for field in ["choice", "refinement_id"] {
        let mut value = submit_json();
        value[field] = Value::Null;
        assert!(serde_json::from_value::<SubmitRequest>(value.clone()).is_ok());
        value.as_object_mut().unwrap().remove(field);
        let error = serde_json::from_value::<SubmitRequest>(value).unwrap_err();
        assert!(error.to_string().contains(field), "{error}");
    }
    let mut value = submit_json();
    value["choice"]["integrations"] = Value::Null;
    let request: SubmitRequest = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(request.choice.unwrap().integrations, None);
    value["choice"]
        .as_object_mut()
        .unwrap()
        .remove("integrations");
    assert!(serde_json::from_value::<SubmitRequest>(value).is_err());

    // Unknown keys, such as a camelCase spelling, are refused at every level.
    let mut value = submit_json();
    value["refinementId"] = json!("p");
    assert!(serde_json::from_value::<SubmitRequest>(value).is_err());
    let mut value = submit_json();
    value["choice"]["reasoningEffort"] = json!("low");
    assert!(serde_json::from_value::<SubmitRequest>(value).is_err());
    let mut value = submit_json();
    value["choice"]["integrations"]["webSearch"] = json!(true);
    assert!(serde_json::from_value::<SubmitRequest>(value).is_err());
}

#[test]
fn operation_ids_deserialize_under_the_constructor_rules() {
    pinned(OperationId::new("op-1").unwrap(), json!("op-1"));
    for refused in [
        json!(""),
        json!("a\u{7}b"),
        json!("x".repeat(129)),
        json!(5),
    ] {
        assert!(serde_json::from_value::<OperationId>(refused).is_err());
    }
    assert!(serde_json::from_value::<OperationId>(json!("x".repeat(128))).is_ok());
}

#[test]
fn discussion_inputs_round_trip() {
    pinned(
        ResolutionTarget {
            conversation_id: "c".into(),
            message_version: 3,
            resolution_version: 1,
        },
        json!({"conversation_id": "c", "message_version": 3, "resolution_version": 1}),
    );
    // A bulk resolution names the observed versions exactly; a camelCase spelling is refused.
    assert!(
        serde_json::from_value::<ResolutionTarget>(
            json!({"conversationId": "c", "message_version": 3, "resolution_version": 1})
        )
        .is_err()
    );
    pinned(DiscussionFilter::Unread, json!("Unread"));
    pinned(DiscussionFilter::NeedsAttention, json!("NeedsAttention"));
    pinned(DiscussionSort::LatestActivity, json!("LatestActivity"));
    pinned(DiscussionScope::Global, json!("Global"));
    pinned(None::<DiscussionScope>, json!(null));
    pinned(Some(DiscussionScope::Global), json!("Global"));
    pinned(Some(DiscussionScope::Inline), json!("Inline"));
    // A cursor is an opaque string: any string deserializes; only the listing judges it.
    pinned(DiscussionCursor::new("d1.a.4.2".into()), json!("d1.a.4.2"));
    pinned(DiscussionCursor::new("garbage".into()), json!("garbage"));
    pinned(
        DiscussionPage {
            items: vec![DiscussionSummary {
                id: "c".into(),
                specification_id: Some("s".into()),
                project_id: None,
                scope: DiscussionScope::Inline,
                visibility: DiscussionVisibility::OnlyMe,
                may_delete: true,
                title: "t".into(),
                ordinal: 1,
                message_version: 2,
                resolution_version: 0,
                read_message_version: 1,
                resolved: false,
                latest_message_ordinal: Some(9),
                is_unread: true,
                has_unread_agent_reply: true,
                last_activity_at: Some("2026-10-06T08:15:00.000Z".into()),
                preview: Some(DiscussionPreview {
                    author: Actor::Provider {
                        provider: "codex".into(),
                        model: "m".into(),
                    },
                    person: crate::people::PersonRef {
                        id: "self".into(),
                        label: String::new(),
                        is_self: true,
                        pin: None,
                    },
                    text: "Done".into(),
                }),
                starter: Some(crate::people::PersonRef {
                    id: "p1".into(),
                    label: "Ana".into(),
                    is_self: false,
                    pin: Some("a".repeat(64)),
                }),
                attention: Some(DiscussionAttention::RunFailed),
                design_request: Some(crate::design::requests::DesignRequestListing {
                    places: 3,
                    whole_design: false,
                    state: Some(crate::design::results::DesignRequestState::Ready),
                }),
                group: Some(DiscussionGroup::NeedsInput),
                side_chat_parent: Some(crate::conversations::SideChatParent {
                    conversation_id: "p".into(),
                    message_id: "m".into(),
                    excerpt: "e".into(),
                    parent_title: None,
                    parent_author: None,
                }),
                is_fork: true,
            }],
            next_cursor: None,
            has_more: false,
        },
        json!({"items": [{"id": "c", "specification_id": "s", "project_id": null, "scope": "Inline", "visibility": "OnlyMe", "may_delete": true, "title": "t",
            "ordinal": 1, "message_version": 2, "resolution_version": 0,
            "read_message_version": 1, "resolved": false, "latest_message_ordinal": 9,
            "is_unread": true, "has_unread_agent_reply": true, "last_activity_at": "2026-10-06T08:15:00.000Z",
            "preview": {"author": {"Provider": {"provider": "codex", "model": "m"}},
                "person": {"id": "self", "label": "", "is_self": true, "pin": null}, "text": "Done"},
            "starter": {"id": "p1", "label": "Ana", "is_self": false, "pin": "a".repeat(64)},
            "attention": "RunFailed", "group": "NeedsInput",
            "design_request": {"places": 3, "whole_design": false, "state": "Ready"},
            "is_fork": true,
            "side_chat_parent": {"conversation_id": "p", "message_id": "m", "excerpt": "e", "parent_title": null,
                "parent_author": null}}],
            "next_cursor": null, "has_more": false}),
    );
}

#[test]
fn discussion_owners_are_externally_tagged_and_refuse_unknown_fields() {
    pinned(
        DiscussionOwner::specification("s"),
        json!({"Specification": {"specification_id": "s"}}),
    );
    pinned(
        DiscussionOwner::project("p"),
        json!({"Project": {"project_id": "p"}}),
    );
    for refused in [
        json!({"Project": {"project_id": "p", "specification_id": "s"}}),
        json!({"Project": {}}),
        json!("Project"),
    ] {
        assert!(serde_json::from_value::<DiscussionOwner>(refused).is_err());
    }
}

#[test]
fn inbox_types_have_pinned_wire_shapes() {
    pinned(
        BellPage {
            items: vec![],
            attention_count: 3,
        },
        json!({"items":[],"attention_count":3}),
    );
    pinned(
        ReadTarget {
            conversation_id: "c".into(),
            message_version: 2,
        },
        json!({"conversation_id":"c","message_version":2}),
    );
    assert!(
        serde_json::from_value::<ReadTarget>(
            json!({"conversation_id":"c","message_version":2,"unknown":true})
        )
        .is_err()
    );
    pinned(DiscussionInboxFilter::Open, json!("Open"));
    pinned(DiscussionInboxFilter::Resolved, json!("Resolved"));
    pinned(DiscussionInboxCursor::new("opaque".into()), json!("opaque"));
    for (group, name) in [
        (DiscussionGroup::NeedsInput, "NeedsInput"),
        (DiscussionGroup::ReadyForReview, "ReadyForReview"),
        (DiscussionGroup::Working, "Working"),
        (DiscussionGroup::Unread, "Unread"),
        (DiscussionGroup::Recent, "Recent"),
    ] {
        pinned(group, json!(name));
    }
    pinned(
        DiscussionInboxPage {
            items: vec![],
            counts: DiscussionGroupCounts {
                needs_input: 2,
                ready_for_review: 3,
                working: 4,
                unread: 5,
                recent: 6,
            },
            waiting_for_you_count: 5,
            next_cursor: None,
            has_more: false,
        },
        json!({"items":[], "waiting_for_you_count":5, "counts":{"needs_input":2,"ready_for_review":3,"working":4,"unread":5,"recent":6},
            "next_cursor":null,"has_more":false}),
    );
    // A project discussion's notice names its project only (SPEC-014 T4c).
    pinned(
        ChangeKind::DiscussionGroupChanged {
            project_id: Some("p".into()),
            specification_id: None,
        },
        json!({"DiscussionGroupChanged":{"project_id":"p","specification_id":null}}),
    );
    // A project discussion's inbox row lives in its project and has no specification.
    pinned(
        DiscussionInboxRow {
            discussion: DiscussionSummary {
                id: "c".into(),
                specification_id: None,
                project_id: Some("p".into()),
                scope: DiscussionScope::Global,
                visibility: DiscussionVisibility::Everyone,
                may_delete: true,
                title: "t".into(),
                ordinal: 1,
                message_version: 1,
                resolution_version: 0,
                read_message_version: 1,
                resolved: false,
                latest_message_ordinal: Some(3),
                is_unread: false,
                has_unread_agent_reply: false,
                last_activity_at: Some("2026-10-08T08:15:00.000Z".into()),
                preview: None,
                starter: None,
                attention: None,
                design_request: None,
                group: Some(DiscussionGroup::Recent),
                side_chat_parent: None,
                is_fork: false,
            },
            project_id: Some("p".into()),
            project_title: Some("Peer".into()),
            specification_id: None,
            specification_title: None,
        },
        json!({"discussion": {"id": "c", "specification_id": null, "project_id": "p", "scope": "Global", "visibility": "Everyone", "may_delete": true,
            "title": "t", "ordinal": 1, "message_version": 1, "resolution_version": 0,
            "read_message_version": 1, "resolved": false, "latest_message_ordinal": 3,
            "is_unread": false, "has_unread_agent_reply": false,
            "last_activity_at": "2026-10-08T08:15:00.000Z", "preview": null, "starter": null, "attention": null,
            "group": "Recent", "design_request": null, "side_chat_parent": null,
            "is_fork": false},
            "project_id": "p", "project_title": "Peer", "specification_id": null,
            "specification_title": null}),
    );
}

#[test]
fn skills_and_composer_choices_cross_the_boundary() {
    // A completion request sends the discovered skills back for ranking; an unknown field is refused.
    let skill = json!({
        "name": "review", "description": "Reviews", "path": "/p/review/SKILL.md",
        "origin": "Personal", "is_project": false, "mention": "[$review](<x>)"
    });
    let parsed: crate::agent::skills::AgentSkill = serde_json::from_value(skill.clone()).unwrap();
    assert_eq!(serde_json::to_value(&parsed).unwrap(), skill);
    let mut extra = skill;
    extra["extra"] = json!(1);
    assert!(serde_json::from_value::<crate::agent::skills::AgentSkill>(extra).is_err());
    // The recipient is tagged by its snake_case kind. An absent mode is an explicit null,
    // and the command and app screenshot allowances are always present.
    let preferences = crate::conversations::ComposerPreferences::default();
    assert_eq!(
        serde_json::to_value(&preferences).unwrap(),
        json!({"to": {"kind": "chat"}, "model": null, "mode": null,
            "commands_allowed": false, "app_screenshots_allowed": false})
    );
    assert_eq!(
        serde_json::from_value::<crate::conversations::ComposerPreferences>(
            json!({"to": {"kind": "person_agent", "person_id": "anna"}, "model": null})
        )
        .unwrap()
        .to,
        crate::conversations::ComposerRecipient::PersonAgent {
            person_id: "anna".into()
        }
    );
    // The retired mode is not read as a recipient.
    assert!(
        serde_json::from_value::<crate::conversations::ComposerPreferences>(
            json!({"mode": "agent", "model": null})
        )
        .is_err()
    );
}

#[test]
fn saved_question_answers_refuse_unknown_fields() {
    // The interface sends its answers back to the core for saving; a misspelled field is an error.
    pinned(
        crate::agent::AgentAnswer {
            question_id: "q".into(),
            answers: vec!["a".into()],
        },
        json!({"question_id": "q", "answers": ["a"]}),
    );
    assert!(
        serde_json::from_value::<crate::agent::AgentAnswer>(
            json!({"questionId": "q", "answers": ["a"]})
        )
        .is_err()
    );
    assert!(
        serde_json::from_value::<crate::agent::AgentAnswer>(
            json!({"question_id": "q", "answers": ["a"], "extra": 1})
        )
        .is_err()
    );
}

#[test]
fn outstanding_proposals_wire_shape_is_additive() {
    let value = crate::review::OutstandingProposals {
        proposals: vec![],
        affected_paths: vec!["requirements.md".into()],
    };
    assert_eq!(
        serde_json::to_value(value).unwrap(),
        serde_json::json!({"proposals": [], "affected_paths": ["requirements.md"]})
    );
}

#[test]
fn creation_notice_and_decision_wire_shapes_are_pinned() {
    pinned(
        ChangeKind::CreationProposalChanged {
            conversation_id: "discussion".into(),
            proposal_id: "creation".into(),
        },
        json!({"CreationProposalChanged":{"conversation_id":"discussion","proposal_id":"creation"}}),
    );
    pinned(
        crate::review::CreationProposalStatus::Superseded,
        json!("Superseded"),
    );
    let file = crate::review::CreationProposalFile {
        relative_path: "requirements.md".into(),
        source: "# Requirements\n".into(),
        html: None,
        revision: "digest".into(),
    };
    assert_eq!(
        serde_json::to_value(file).unwrap(),
        json!({"relative_path":"requirements.md","source":"# Requirements\n","html":null,"revision":"digest"})
    );
}

#[test]
fn creation_review_wire_shapes_are_pinned() {
    let summary = crate::review::CreationProposalSummary {
        ordinal: 1,
        proposal_id: "creation".into(),
        predecessor_id: None,
        conversation_id: "discussion".into(),
        project_id: "project".into(),
        origin: crate::review::ProposalOrigin::LocalRun {
            run_id: "run".into(),
        },
        rationale: "Rationale".into(),
        title: "Title".into(),
        root: "specs".into(),
        folder: "New".into(),
        group_digest: "digest".into(),
        after_message_id: Some("run".into()),
        status: crate::review::CreationProposalStatus::Pending,
        specification_id: None,
        decided_at: None,
    };
    let expected = json!({"ordinal":1,"proposal_id":"creation","predecessor_id":null,"conversation_id":"discussion","project_id":"project","run_id":"run","rationale":"Rationale","title":"Title","root":"specs","folder":"New","group_digest":"digest","after_message_id":"run","status":"Pending","specification_id":null,"decided_at":null});
    assert_eq!(serde_json::to_value(&summary).unwrap(), expected);
    let detail = crate::review::CreationProposalDetail {
        summary,
        status: crate::review::CreationProposalStatus::Pending,
        files: vec![],
        plan: None,
        diagnostic: Some("Conflict".into()),
    };
    assert_eq!(
        serde_json::to_value(detail).unwrap(),
        json!({"summary":expected,"status":"Pending","files":[],"plan":null,"diagnostic":"Conflict"})
    );
}

/// SPEC-020 REQ-132.3: the read-only view of what a run's agent was told.
#[test]
fn agent_instruction_views_have_a_pinned_shape() {
    use crate::agent::instructions::{
        AgentInputEntry, AgentInputEntryKind, AgentInputText, AgentInstructionsDelivery,
        AgentRunInput,
    };
    pinned(
        AgentRunInput {
            instructions_delivery: AgentInstructionsDelivery::Initial,
            instructions: Some(AgentInputText::from(String::from("i"))),
            prompt: AgentInputText::from(String::from("pé")),
            entries: vec![AgentInputEntry {
                name: "peerspec_discussion".into(),
                kind: AgentInputEntryKind::Untrusted,
                bytes: 3,
                text: None,
            }],
            output_schema: Some(AgentInputText::from(String::from("{}"))),
        },
        json!({
            "instructions_delivery": "Initial",
            "instructions": {"text": "i", "bytes": 1},
            "prompt": {"text": "pé", "bytes": 3},
            "entries": [{"name": "peerspec_discussion", "kind": "Untrusted", "bytes": 3, "text": null}],
            "output_schema": {"text": "{}", "bytes": 2}
        }),
    );
}

#[test]
fn attachments_have_a_pinned_shape_with_explicit_null_sizes() {
    let digest = "0".repeat(64);
    pinned(
        crate::attachments::Attachment {
            id: "a".into(),
            name: "image.png".into(),
            media_type: "image/png".into(),
            bytes: 2048,
            width: Some(640),
            height: Some(480),
            digest: digest.clone(),
        },
        json!({"id": "a", "name": "image.png", "media_type": "image/png", "bytes": 2048,
            "width": 640, "height": 480, "digest": digest}),
    );
    pinned(
        crate::attachments::Attachment {
            id: "b".into(),
            name: "notes.md".into(),
            media_type: "text/plain".into(),
            bytes: 7,
            width: None,
            height: None,
            digest: digest.clone(),
        },
        json!({"id": "b", "name": "notes.md", "media_type": "text/plain", "bytes": 7,
            "width": null, "height": null, "digest": digest}),
    );
}

#[test]
fn element_anchor_landmarks_have_a_pinned_shape() {
    use crate::anchors::{
        AnchorKind, ElementLandmarks, ElementScope, Region, StandIn, StandInReason,
    };
    pinned(AnchorKind::Element, json!("Element"));
    pinned(
        ElementLandmarks {
            scope: ElementScope::WholeDesign,
            tag: "html".into(),
            id: None,
            classes: vec!["dark".into()],
            path: vec![],
            text_excerpt: "Pay".into(),
            stand_in: None,
            region: Some(Region {
                x: 1.5,
                y: 0.0,
                width: 20.0,
                height: 10.0,
                viewport_width: 393,
                viewport_height: 852,
            }),
            point: None,
        },
        json!({"scope": "WholeDesign", "tag": "html", "id": null, "classes": ["dark"],
            "path": [], "text_excerpt": "Pay", "stand_in": null,
            "region": {"x": 1.5, "y": 0.0, "width": 20.0, "height": 10.0,
                "viewport_width": 393, "viewport_height": 852}, "point": null}),
    );
    pinned(
        StandIn {
            reason: StandInReason::BrowserAdded,
            path: vec!["html".into(), "tbody".into()],
            text_excerpt: String::new(),
        },
        json!({"reason": "BrowserAdded", "path": ["html", "tbody"], "text_excerpt": ""}),
    );
}

#[test]
fn extension_types_have_a_pinned_shape() {
    pinned(
        ChangeKind::SettingsChanged {
            area: crate::SettingsArea::Plugins,
        },
        json!({"SettingsChanged": {"area": "Plugins"}}),
    );
    pinned(
        crate::PluginPackagePreview {
            private_state: true,
            import_actions: vec!["Import cards".into()],
            id: "hello-viewer".into(),
            name: "Hello viewer".into(),
            version: "1.0.0".into(),
            publisher: "PeerSpec examples".into(),
            description: None,
            viewers: vec![".demo.yaml".into()],
            program: true,
            agent_tools: true,
            validators: vec![".demo.yaml".into()],
            checksum: "c".into(),
            installed_version: None,
        },
        json!({"id": "hello-viewer", "name": "Hello viewer", "version": "1.0.0",
            "publisher": "PeerSpec examples", "description": null, "viewers": [".demo.yaml"],
            "program": true, "agent_tools": true, "validators": [".demo.yaml"],
            "checksum": "c", "installed_version": null, "private_state": true, "import_actions": ["Import cards"]}),
    );
    pinned(
        crate::InstalledPlugin {
            id: "hello-viewer".into(),
            name: "Hello viewer".into(),
            version: "1.0.0".into(),
            publisher: "PeerSpec examples".into(),
            description: Some("Cards".into()),
            viewers: vec![".hello.json".into()],
            program: false,
            agent_tools: false,
            validators: Vec::new(),
            checksum: "c".into(),
            enabled: false,
            problem: Some("Other already opens .hello.json files.".into()),
        },
        json!({"id": "hello-viewer", "name": "Hello viewer", "version": "1.0.0",
            "publisher": "PeerSpec examples", "description": "Cards", "viewers": [".hello.json"],
            "program": false, "agent_tools": false, "validators": [],
            "checksum": "c", "enabled": false,
            "problem": "Other already opens .hello.json files."}),
    );
    pinned(
        crate::PluginViewer {
            plugin_id: "hello-viewer".into(),
            checksum: "installed".into(),
            private_installation: Some("2".into()),
            plugin_name: "Hello viewer".into(),
            entry: "viewer.html".into(),
            requests: true,
            edits: true,
            request_snapshots: true,
            reveal_artifacts: true,
            private_state: true,
        },
        json!({"plugin_id": "hello-viewer", "plugin_name": "Hello viewer", "checksum": "installed", "private_installation": "2", "entry": "viewer.html",
            "requests": true, "edits": true, "request_snapshots": true, "reveal_artifacts": true, "private_state": true}),
    );
    pinned(
        crate::DocumentEntry {
            relative_path: "cards/card.hello.json".into(),
            title: "card.hello.json".into(),
            kind: crate::DocumentKind::SourceText,
            size: 10,
            viewer: Some(crate::PluginViewer {
                plugin_id: "hello-viewer".into(),
                checksum: "installed".into(),
                private_installation: None,
                plugin_name: "Hello viewer".into(),
                entry: "viewer.html".into(),
                requests: false,
                edits: false,
                request_snapshots: false,
                reveal_artifacts: false,
                private_state: false,
            }),
        },
        json!({"relative_path": "cards/card.hello.json", "title": "card.hello.json",
            "kind": "SourceText", "size": 10,
            "viewer": {"plugin_id": "hello-viewer", "plugin_name": "Hello viewer", "checksum": "installed", "private_installation": null,
                "entry": "viewer.html", "requests": false, "edits": false, "request_snapshots": false, "reveal_artifacts": false, "private_state": false}}),
    );
    pinned(
        crate::DocumentEntry {
            relative_path: "README.md".into(),
            title: "README.md".into(),
            kind: crate::DocumentKind::Markdown,
            size: 1,
            viewer: None,
        },
        json!({"relative_path": "README.md", "title": "README.md", "kind": "Markdown",
            "size": 1, "viewer": null}),
    );
}
