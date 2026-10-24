//! Reviewed multi-file creation, immutable provenance, atomic owner move and crash recovery.
use super::*;
use crate::agent::{AgentRunStatus, SubmitRequest};
use crate::conversations::ComposerRecipient;
use crate::journal::{Phase, faults};
use crate::review::{CreationProposalStatus, creation::tests::Fixture};
use crate::{ChangeKind, Workbench};
use serde_json::Value;
use std::time::Duration;

/// The completed creation that registered `specification` from a creation proposal, as retained
/// in `creation_operations`; `None` for a manual or discovered specification.
fn retained_creation(app: &Workbench, specification: &str) -> Option<CreationRecord> {
    let reads = app.core.reads().unwrap();
    let operation: Option<String> = reads
        .query_row(
            "SELECT id FROM creation_operations WHERE specification_id=?1 AND state='complete' AND creation_proposal_id IS NOT NULL",
            [specification],
            |r| r.get(0),
        )
        .optional()
        .unwrap();
    operation.map(|id| CreationRecord::read(&reads, &id).unwrap())
}

fn create(
    f: &Fixture,
    p: &crate::review::CreationProposalDetail,
) -> Result<crate::SpecificationRow, WorkbenchError> {
    let plan = f
        .app()
        .preview_creation_proposal(&p.summary.proposal_id, None)?;
    f.app().create_specification_from_proposal(
        &p.summary.proposal_id,
        &p.summary.folder,
        &plan.plan_id,
    )
}

fn capture(f: &Fixture, run: &str) -> (String, String) {
    f.app()
        .core
        .reads()
        .unwrap()
        .query_row(
            "SELECT manifest,digest FROM agent_captures WHERE run_id=?1",
            [run],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}

fn stages(f: &Fixture, root: &str) -> Vec<std::path::PathBuf> {
    let entries = match std::fs::read_dir(f.root.join("project").join(root)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => panic!("Cannot inspect stages: {error}"),
    };
    entries
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with(".peer-spec-create-")
        })
        .collect()
}

#[test]
fn reviewed_creation_moves_the_same_discussion_and_drafts_and_retains_exact_origin() {
    let f = Fixture::new();
    let p = f.propose();
    let app = f.app();
    let conversation = &p.summary.conversation_id;
    let messages = app.list_messages(conversation, 0).unwrap();
    let original_capture = capture(&f, p.summary.origin.run_id().unwrap());
    let original_run =
        serde_json::to_value(app.agent_run(p.summary.origin.run_id().unwrap()).unwrap()).unwrap();
    let draft = app
        .start_reply_draft(conversation, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "", "Unposted reply")
        .unwrap();
    let transient = app
        .start_reply_draft(conversation, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let sequence = app.latest_change_sequence();
    let specification = create(&f, &p).unwrap();
    assert_eq!(specification.title, p.summary.title);
    assert_eq!(
        specification.last_activity_at,
        messages.iter().map(|m| m.recorded_at.clone()).max()
    );
    assert_eq!(
        serde_json::to_value(app.list_messages(conversation, 0).unwrap()).unwrap(),
        serde_json::to_value(messages).unwrap()
    );
    assert_eq!(
        capture(&f, p.summary.origin.run_id().unwrap()),
        original_capture
    );
    assert_eq!(
        files::digest(original_capture.0.as_bytes()),
        original_capture.1
    );
    assert_eq!(
        serde_json::to_value(app.agent_run(p.summary.origin.run_id().unwrap()).unwrap()).unwrap(),
        original_run
    );
    assert_eq!(
        app.read_conversation(conversation)
            .unwrap()
            .owner()
            .unwrap(),
        crate::conversations::DiscussionOwner::specification(&specification.id)
    );
    for id in [&draft.id, &transient.id] {
        let moved = app.read_draft(id).unwrap();
        assert_eq!(
            moved.specification_id.as_deref(),
            Some(specification.id.as_str())
        );
        assert_eq!(moved.project_id, None);
    }
    assert_eq!(app.read_draft(&draft.id).unwrap().body, "Unposted reply");
    let decided = app.read_creation_proposal(&p.summary.proposal_id).unwrap();
    assert_eq!(decided.status, CreationProposalStatus::Created);
    assert_eq!(decided.summary.group_digest, p.summary.group_digest);
    for file in &p.files {
        assert_eq!(
            std::fs::read(std::path::Path::new(&specification.path).join(&file.relative_path))
                .unwrap(),
            file.source.as_bytes()
        );
    }
    let origin = retained_creation(&app, &specification.id).unwrap();
    assert_eq!(
        origin.creation_proposal_id.as_deref(),
        Some(p.summary.proposal_id.as_str())
    );
    assert_eq!(origin.conversation_id.as_ref(), Some(conversation));
    assert_eq!(
        origin.manifest,
        p.files
            .iter()
            .map(|f| ManifestEntry {
                relative_path: f.relative_path.clone(),
                digest: f.revision.clone(),
            })
            .collect::<Vec<_>>()
    );
    let notices =
        crate::execution::tests::block_on(app.wait_for_changes(sequence, Duration::ZERO)).unwrap();
    for kind in [
        ChangeKind::CreationProposalChanged {
            conversation_id: conversation.clone(),
            proposal_id: p.summary.proposal_id.clone(),
        },
        ChangeKind::DiscussionGroupChanged {
            project_id: Some(f.project_id.clone()),
            specification_id: None,
        },
        ChangeKind::DiscussionGroupChanged {
            project_id: Some(f.project_id.clone()),
            specification_id: Some(specification.id.clone()),
        },
    ] {
        assert!(notices.iter().any(|n| n.kind == kind), "{kind:?}");
    }
    assert!(notices.iter().any(|n|matches!(&n.kind,ChangeKind::ConversationChanged {conversation_id,..} if conversation_id==conversation)));
    assert!(create(&f, &p).is_err());
    let run = f.start(Some(conversation), ComposerRecipient::OwnAgent, true);
    assert_eq!(
        run.specification_id.as_deref(),
        Some(specification.id.as_str())
    );
    assert_eq!(run.project_id, None);
    let manifest: Value = serde_json::from_str(&capture(&f, &run.run_id).0).unwrap();
    assert_eq!(
        std::path::PathBuf::from(
            manifest["repository"]["working_directory"]
                .as_str()
                .unwrap()
        ),
        std::path::PathBuf::from(&specification.path)
    );
    assert_eq!(manifest["sources"].as_array().unwrap().len(), 3);
    for source in manifest["sources"].as_array().unwrap() {
        assert!(
            origin
                .manifest
                .iter()
                .any(|entry| source["relative_path"] == *entry.relative_path
                    && source["digest"] == *entry.digest)
        );
    }
    assert_eq!(f.finish(&run, None).status, AgentRunStatus::Completed);
    let deletion = app.preview_discussion_deletion(conversation).unwrap();
    assert_eq!(deletion.retained_proposal_count, 1);
    assert_eq!(deletion.retained_source_operation_count, 1);
}

#[test]
fn destination_race_keeps_pending_evidence_and_another_reviewed_folder_succeeds() {
    let f = Fixture::new();
    let p = f.propose();
    let app = f.app();
    let plan = app
        .preview_creation_proposal(&p.summary.proposal_id, None)
        .unwrap();
    let destination = f
        .root
        .join("project")
        .join(&p.summary.root)
        .join(&p.summary.folder);
    std::fs::create_dir_all(&destination).unwrap();
    std::fs::write(destination.join("user.txt"), "Keep").unwrap();
    let error = app
        .create_specification_from_proposal(
            &p.summary.proposal_id,
            &p.summary.folder,
            &plan.plan_id,
        )
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::Conflict(_)));
    assert!(error.to_string().contains(&p.summary.folder));
    assert_eq!(
        std::fs::read_to_string(destination.join("user.txt")).unwrap(),
        "Keep"
    );
    assert_eq!(
        app.read_creation_proposal(&p.summary.proposal_id)
            .unwrap()
            .status,
        CreationProposalStatus::Pending
    );
    let plan = app
        .preview_creation_proposal(&p.summary.proposal_id, Some("Reviewed".into()))
        .unwrap();
    assert!(matches!(
        app.create_specification(
            &f.project_id,
            &p.summary.root,
            "Wrong",
            "Reviewed",
            &plan.plan_id
        ),
        Err(WorkbenchError::Conflict(_))
    ));
    app.create_specification_from_proposal(&p.summary.proposal_id, "Reviewed", &plan.plan_id)
        .unwrap();
}

#[test]
fn resolved_discussion_move_announces_both_owners_even_without_a_group_change() {
    let f = Fixture::new();
    let p = f.propose();
    let app = f.app();
    let conversation = app.read_conversation(&p.summary.conversation_id).unwrap();
    app.set_conversation_resolved(
        &conversation.id,
        conversation.message_version,
        conversation.resolution_version,
        true,
    )
    .unwrap();
    let sequence = app.latest_change_sequence();
    let specification = create(&f, &p).unwrap();
    let notices =
        crate::execution::tests::block_on(app.wait_for_changes(sequence, Duration::ZERO)).unwrap();
    for specification_id in [None, Some(specification.id)] {
        assert!(notices.iter().any(|n| n.kind
            == ChangeKind::DiscussionGroupChanged {
                project_id: Some(f.project_id.clone()),
                specification_id: specification_id.clone()
            }));
    }
    assert!(app.read_conversation(&conversation.id).unwrap().resolved);
}

#[test]
fn active_run_refuses_creation_before_reservation_and_preparing_guards_every_decision() {
    let f = Fixture::new();
    let p = f.propose();
    let run = f.start(
        Some(&p.summary.conversation_id),
        ComposerRecipient::OwnAgent,
        true,
    );
    assert!(matches!(create(&f, &p), Err(WorkbenchError::Conflict(_))));
    let count: i64 = f
        .app()
        .core
        .reads()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM creation_operations", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
    f.finish(&run, None);
    let crash = faults::arm(
        f.app().data_directory(),
        StepKind::Reserved,
        Phase::AfterRecord,
        1,
    );
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| create(&f, &p))).is_err());
    assert!(crash.fired());
    let app = f.app();
    assert!(matches!(
        app.reject_creation_proposal(&p.summary.proposal_id),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(matches!(
        app.preview_creation_proposal(&p.summary.proposal_id, None),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(matches!(
        app.preview_discussion_deletion(&p.summary.conversation_id),
        Err(WorkbenchError::Conflict(_))
    ));
    let draft = app
        .start_reply_draft(
            &p.summary.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "", "Revision")
        .unwrap();
    for answer_only in [true, false] {
        assert!(matches!(
            app.submit_and_act(SubmitRequest {
                draft_id: draft.id.clone(),
                draft_revision: draft.revision,
                submission_id: uuid::Uuid::new_v4().to_string(),
                content_digest: "guards".into(),
                to: ComposerRecipient::OwnAgent,
                answer_only,
                choice: None,
                refinement_id: (!answer_only).then(|| p.summary.proposal_id.clone()),
            }),
            Err(WorkbenchError::Conflict(_))
        ));
    }
}

#[test]
fn every_multifile_journal_row_recovers_by_disk_identity_and_moves_only_after_publication() {
    for (kind, count) in [
        (StepKind::Reserved, 1),
        (StepKind::ParentIntent, 1),
        (StepKind::ParentCreated, 1),
        (StepKind::StagingIntent, 1),
        (StepKind::StagingCreated, 1),
        (StepKind::FolderIntent, 1),
        (StepKind::FolderCreated, 1),
        (StepKind::StageIntent, 3),
        (StepKind::Staged, 3),
        (StepKind::Verified, 1),
        (StepKind::PublishIntent, 1),
        (StepKind::Published, 1),
        (StepKind::SettleIntent, 1),
        (StepKind::Settled, 1),
    ] {
        for occurrence in 1..=count {
            for phase in [Phase::BeforeRecord, Phase::AfterRecord] {
                let mut f = Fixture::new();
                let p = f.propose();
                let label = format!("{kind:?} {phase:?} #{occurrence}");
                let crash = faults::arm(f.app().data_directory(), kind, phase, occurrence);
                assert!(
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| create(&f, &p)))
                        .is_err(),
                    "{label}"
                );
                assert!(crash.fired(), "{label}");
                drop(f.app.take());
                f.app = Some(Workbench::new(f.root.join("state").to_str().unwrap()).unwrap());
                let registered = matches!(
                    kind,
                    StepKind::Published | StepKind::SettleIntent | StepKind::Settled
                ) || (kind == StepKind::PublishIntent
                    && phase == Phase::AfterRecord);
                let state: Option<String> = f
                    .app()
                    .core
                    .reads()
                    .unwrap()
                    .query_row("SELECT state FROM creation_operations", [], |r| r.get(0))
                    .optional()
                    .unwrap();
                assert_eq!(
                    state,
                    if kind == StepKind::Reserved && phase == Phase::BeforeRecord {
                        None
                    } else {
                        Some(if registered { "complete" } else { "abandoned" }.into())
                    },
                    "{label}"
                );
                assert!(f.app().recovery_blockers().unwrap().is_empty(), "{label}");
                assert!(stages(&f, &p.summary.root).is_empty(), "{label}");
                let proposal = f
                    .app()
                    .read_creation_proposal(&p.summary.proposal_id)
                    .unwrap();
                assert_eq!(
                    proposal.status,
                    if registered {
                        CreationProposalStatus::Created
                    } else {
                        CreationProposalStatus::Pending
                    },
                    "{label}"
                );
                let conversation = f
                    .app()
                    .read_conversation(&p.summary.conversation_id)
                    .unwrap();
                if registered {
                    let spec = proposal.summary.specification_id.unwrap();
                    assert_eq!(conversation.specification_id, Some(spec.clone()), "{label}");
                    assert!(retained_creation(&f.app(), &spec).is_some());
                    for file in &p.files {
                        assert_eq!(
                            std::fs::read(
                                f.root
                                    .join("project")
                                    .join(&p.summary.root)
                                    .join(&p.summary.folder)
                                    .join(&file.relative_path)
                            )
                            .unwrap(),
                            file.source.as_bytes(),
                            "{label}"
                        );
                    }
                } else {
                    assert_eq!(
                        conversation.project_id,
                        Some(f.project_id.clone()),
                        "{label}"
                    );
                    assert!(
                        !f.root
                            .join("project")
                            .join(&p.summary.root)
                            .join(&p.summary.folder)
                            .exists(),
                        "{label}"
                    );
                }
            }
        }
    }
}

#[test]
fn failed_manifest_stage_discard_removes_owned_files_and_keeps_user_files_without_fences() {
    let mut f = Fixture::new();
    let p = f.propose();
    let crash = faults::arm(
        f.app().data_directory(),
        StepKind::Staged,
        Phase::AfterRecord,
        2,
    );
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| create(&f, &p))).is_err());
    assert!(crash.fired());
    drop(f.app.take());
    let stage = stages(&f, &p.summary.root).pop().unwrap();
    std::fs::write(stage.join("adrs/user.txt"), "Keep user bytes").unwrap();
    f.app = Some(Workbench::new(f.root.join("state").to_str().unwrap()).unwrap());
    let app = f.app();
    let blockers = app.recovery_blockers().unwrap();
    assert_eq!(blockers.len(), 1);
    assert_eq!(blockers[0].actions, [crate::RecoveryAction::Discard]);
    assert_eq!(
        app.read_creation_proposal(&p.summary.proposal_id)
            .unwrap()
            .status,
        CreationProposalStatus::Pending
    );
    let other = f.root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let other = app
        .add_project(
            other.to_str().unwrap(),
            "Other",
            crate::ProjectTrust::Trusted,
        )
        .unwrap()
        .project_id;
    let plan = app.preview_creation(&other, "specs", "Manual").unwrap();
    let manual = app
        .create_specification(&other, "specs", "A * title", "Manual", &plan.plan_id)
        .unwrap();
    assert!(retained_creation(&app, &manual.id).is_none());
    assert_eq!(
        std::fs::read(std::path::Path::new(&manual.path).join("README.md")).unwrap(),
        b"# A \\* title\n"
    );
    let operation: String = app
        .core
        .reads()
        .unwrap()
        .query_row(
            "SELECT id FROM creation_operations WHERE creation_proposal_id=?1",
            [&p.summary.proposal_id],
            |r| r.get(0),
        )
        .unwrap();
    let generation = app
        .list_catalog()
        .unwrap()
        .projects
        .iter()
        .find(|r| r.id == f.project_id)
        .unwrap()
        .catalog_generation;
    app.remove_project(&f.project_id, generation).unwrap();
    app.discard_creation(&operation).unwrap();
    assert_eq!(
        std::fs::read_to_string(stage.join("adrs/user.txt")).unwrap(),
        "Keep user bytes"
    );
    assert!(!stage.join("adrs/ADR-001.md").exists());
    assert!(!stage.join("design.md").exists());
}
