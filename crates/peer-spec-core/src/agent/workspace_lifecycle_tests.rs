//! A context's workspace across turns and decisions, with the test-only fake provider (SPEC-016
//! REQ-102): continuation, synchronization after decisions and specification edits, discarded
//! edits of a stopped turn, recovery outcomes and closing the context.
use super::*;
use crate::Workbench;
use crate::agent::providers::fake::{MODEL, QUESTION};
use crate::agent::{
    AgentActionIntent, AgentAnswer, AgentConfiguration, AgentRun, AgentRunStatus, ModelRef,
    ProviderKind,
};
use crate::journal::{Phase, faults};
use crate::review::test_support::{ProposalFixture, installed_completion};
use crate::review::{ProposalStatus, SourceRecoveryAction};
use std::time::{Duration, Instant};

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Settings whose default model is the fake's.
fn configure_fake(app: &Workbench) {
    app.configure_agent(AgentConfiguration {
        executable_path: crate::test_support::absolute("/missing/peer-spec-fake-provider-codex"),
        model: ModelRef {
            provider: ProviderKind::Fake,
            model_id: MODEL.into(),
        },
        reasoning_effort: "standard".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    })
    .unwrap();
}

fn await_run(app: &Workbench, run_id: &str, ready: impl Fn(&AgentRun) -> bool) -> AgentRun {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let run = app.agent_run(run_id).unwrap();
        if ready(&run) {
            return run;
        }
        assert!(Instant::now() < deadline, "run state not reached: {run:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Posts a person's follow-up in the fixture's discussion.
fn post(app: &Workbench, fixture: &ProposalFixture, text: &str) {
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &id())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, text)
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &id())
        .unwrap();
}

/// Starts a turn of `intent` on the discussion's latest message and waits for the fake's question.
fn start(app: &Workbench, fixture: &ProposalFixture, intent: AgentActionIntent) -> AgentRun {
    let conversation = &fixture.conversation_id;
    let trigger = app.latest_human_message(conversation).unwrap().unwrap();
    let run = app
        .begin_agent_action(
            conversation,
            &id(),
            app.read_conversation(conversation).unwrap().message_version,
            &trigger.id,
            intent,
            None,
        )
        .unwrap();
    await_run(app, &run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    })
}

/// Runs a turn of `intent` to its end; `reply` is the fake's answer, a JSON edit script for
/// Request edit ([`crate::agent::providers::fake`]).
fn turn(
    app: &Workbench,
    fixture: &ProposalFixture,
    intent: AgentActionIntent,
    reply: serde_json::Value,
) -> AgentRun {
    let run = start(app, fixture, intent);
    let request = run.question_request.unwrap();
    let draft = app
        .read_agent_question_draft(&run.run_id, &request.request_id)
        .unwrap();
    let draft = app
        .save_agent_question_draft(
            &run.run_id,
            &request.request_id,
            draft.revision,
            vec![AgentAnswer {
                question_id: QUESTION.into(),
                answers: vec![reply.to_string()],
            }],
        )
        .unwrap();
    app.answer_agent_questions(&run.run_id, &request.request_id, draft.revision)
        .unwrap();
    let ended = finish(app, &run.run_id);
    assert_eq!(ended.status, AgentRunStatus::Completed, "{:?}", ended.error);
    ended
}

/// Waits for the run's end and for its worker to release its reservation.
fn finish(app: &Workbench, run_id: &str) -> AgentRun {
    await_run(app, run_id, |run| !run.status.is_active());
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
    app.agent_run(run_id).unwrap()
}

fn request_edit(app: &Workbench, fixture: &ProposalFixture, reply: serde_json::Value) -> AgentRun {
    turn(app, fixture, AgentActionIntent::RequestEdit, reply)
}

fn proposal_of(app: &Workbench, run: &AgentRun) -> crate::review::ProposalSummary {
    app.agent_run_proposal(&run.run_id).unwrap().unwrap()
}

fn record(fixture: &ProposalFixture, context_id: &str) -> Option<WorkspaceRecord> {
    load(&fixture.database(), context_id).unwrap()
}

fn workspace_text(app: &Workbench, run: &AgentRun, path: &str) -> String {
    std::fs::read_to_string(
        working_directory(app.data_directory(), &run.context_id)
            .unwrap()
            .join(path),
    )
    .unwrap()
}

/// A fixture whose discussion has a pending proposal from a fake Request edit turn that wrote
/// `files`.
fn pending(files: serde_json::Value) -> (ProposalFixture, Workbench, AgentRun) {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    configure_fake(&app);
    let first = request_edit(&app, &fixture, serde_json::json!({ "write": files }));
    (fixture, app, first)
}

/// SCN-311: a follow-up keeps the pending proposal pending and continues on the same workspace;
/// the turn's proposal names the pending one as predecessor and holds both turns' edits.
#[test]
fn scn_311_a_follow_up_continues_the_workspace_and_names_the_predecessor() {
    let (fixture, app, first) = pending(serde_json::json!([
        {"path": "README.md", "text": "# First\r\n"}
    ]));
    let previous = proposal_of(&app, &first);
    post(&app, &fixture, "Enable the rules too");
    assert_eq!(
        app.read_proposal(&previous.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Pending
    );

    let second = request_edit(
        &app,
        &fixture,
        serde_json::json!({"write": [{"path": "rules.yaml", "text": "enabled: true\n"}]}),
    );
    assert_eq!(second.context_id, first.context_id);
    assert!(
        second.workspace_notes.is_empty(),
        "{:?}",
        second.workspace_notes
    );
    let revised = proposal_of(&app, &second);
    assert_eq!(
        revised.predecessor_id.as_deref(),
        Some(previous.proposal_id.as_str())
    );
    assert_eq!(revised.affected_paths, ["README.md", "rules.yaml"]);
}

/// SCN-312: a rejected proposal is not carried; the next turn starts from the specification and
/// its instructions say the proposal was rejected.
#[test]
fn scn_312_a_rejected_proposal_resets_the_workspace_and_is_noted() {
    let (fixture, app, first) = pending(serde_json::json!([
        {"path": "README.md", "text": "# First\r\n"}
    ]));
    let previous = proposal_of(&app, &first);
    app.reject_proposal(
        &previous.proposal_id,
        &previous.group_digest,
        &previous.base_revision,
    )
    .unwrap();
    let marked = record(&fixture, &first.context_id).unwrap();
    assert_eq!(marked.settled, SettledState::NeedsSync);
    post(&app, &fixture, "Try again");

    let second = request_edit(
        &app,
        &fixture,
        serde_json::json!({"write": [{"path": "rules.yaml", "text": "enabled: true\n"}]}),
    );
    assert!(second.workspace_notes.contains(&WorkspaceNote::Rejected {
        proposal_id: previous.proposal_id.clone()
    }));
    assert_eq!(
        workspace_text(&app, &second, "README.md"),
        "# Original\r\nCafé 🚀\r\n"
    );
    let fresh = proposal_of(&app, &second);
    assert_eq!(fresh.predecessor_id, None);
    assert_eq!(fresh.affected_paths, ["rules.yaml"]);
}

/// SCN-313 (D21): after one block is accepted the next turn starts from the specification and
/// names no predecessor; the remaining block stays reviewable and the instructions say which
/// block was accepted and which still waits.
#[test]
fn scn_313_block_acceptance_starts_the_next_turn_without_a_predecessor() {
    let (fixture, app, first) = pending(serde_json::json!([
        {"path": "README.md", "text": "# First\r\n"},
        {"path": "adrs/004-x.md", "text": "# Decision\n"}
    ]));
    let previous = proposal_of(&app, &first);
    let preview = app.preview_proposal(&previous.proposal_id).unwrap();
    let readme = preview
        .files
        .iter()
        .find(|file| file.relative_path == "README.md")
        .unwrap();
    app.accept_proposal_block(
        &previous.proposal_id,
        &previous.group_digest,
        &previous.base_revision,
        preview.acceptance_digest.as_deref().unwrap(),
        &readme.relative_path,
        &readme.blocks[0].id,
    )
    .unwrap();
    post(&app, &fixture, "Now the rules");

    let second = request_edit(
        &app,
        &fixture,
        serde_json::json!({"write": [{"path": "rules.yaml", "text": "enabled: true\n"}]}),
    );
    assert!(
        second
            .workspace_notes
            .contains(&WorkspaceNote::PartlyAccepted {
                proposal_id: previous.proposal_id.clone(),
                kept: vec!["README.md".into()],
                remaining: vec!["adrs/004-x.md".into()],
            })
    );
    let fresh = proposal_of(&app, &second);
    assert_eq!(fresh.predecessor_id, None);
    assert_eq!(fresh.affected_paths, ["rules.yaml"]);
    let remaining = app.preview_proposal(&previous.proposal_id).unwrap();
    assert!(
        remaining
            .files
            .iter()
            .any(|file| file.relative_path == "adrs/004-x.md")
    );
}

/// SCN-323: the person edited another specification file; the old proposal stays pending, the
/// turn starts from the current text with the proposal re-applied, and the instructions say so.
#[test]
fn scn_323_a_specification_edit_resets_and_reapplies_the_pending_proposal() {
    let (fixture, app, first) = pending(serde_json::json!([
        {"path": "README.md", "text": "# First\r\n"}
    ]));
    let previous = proposal_of(&app, &first);
    std::fs::write(fixture.root.join("spec/rules.yaml"), "enabled: maybe\n").unwrap();
    post(&app, &fixture, "Keep going");

    let second = request_edit(&app, &fixture, serde_json::json!({"write": []}));
    assert!(second.workspace_notes.contains(&WorkspaceNote::Reapplied {
        proposal_id: previous.proposal_id.clone(),
        paths: vec!["README.md".into()],
    }));
    assert_eq!(
        workspace_text(&app, &second, "rules.yaml"),
        "enabled: maybe\n"
    );
    assert_eq!(workspace_text(&app, &second, "README.md"), "# First\r\n");
    assert_eq!(
        app.read_proposal(&previous.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Pending
    );
}

/// SCN-330: a stopped revision's unfinished edits are discarded at the next turn's start, which
/// resets the workspace to the specification plus the pending proposal; the proposal stays in
/// review.
#[test]
fn scn_330_a_stopped_revision_has_its_edits_discarded() {
    let (fixture, app, first) = pending(serde_json::json!([
        {"path": "notes.md", "text": "# Notes\n"}
    ]));
    let previous = proposal_of(&app, &first);
    post(&app, &fixture, "Revise the notes");
    let stopped = start(&app, &fixture, AgentActionIntent::RequestEdit);
    let workspace = working_directory(app.data_directory(), &stopped.context_id).unwrap();
    std::fs::write(workspace.join("draft.md"), "half written").unwrap();
    app.stop_agent(&stopped.run_id).unwrap();
    finish(&app, &stopped.run_id);
    post(&app, &fixture, "Try once more");

    let next = request_edit(&app, &fixture, serde_json::json!({"write": []}));
    assert!(next.workspace_notes.contains(&WorkspaceNote::Discarded {
        paths: vec!["draft.md".into()]
    }));
    assert!(!workspace.join("draft.md").exists());
    assert_eq!(workspace_text(&app, &next, "notes.md"), "# Notes\n");
    assert_eq!(
        app.read_proposal(&previous.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Pending
    );
}

/// SCN-331: a pending proposal whose modified target the person edited is not re-applied, all or
/// none: the turn starts from the bare current text, both blocked and skipped entries are noted
/// and the old proposal stays reviewable beside a new one without predecessor.
#[test]
fn scn_331_a_moved_target_blocks_reapplying_the_pending_proposal() {
    let (fixture, app, first) = pending(serde_json::json!([
        {"path": "README.md", "text": "# First\r\n"},
        {"path": "adrs/004-x.md", "text": "# Decision\n"}
    ]));
    let previous = proposal_of(&app, &first);
    std::fs::write(fixture.root.join("spec/README.md"), "# Edited by hand\r\n").unwrap();
    post(&app, &fixture, "Continue");

    let second = request_edit(
        &app,
        &fixture,
        serde_json::json!({"write": [{"path": "rules.yaml", "text": "enabled: true\n"}]}),
    );
    assert!(
        second
            .workspace_notes
            .contains(&WorkspaceNote::NotReapplied {
                proposal_id: previous.proposal_id.clone(),
                blocking: vec!["README.md".into()],
                skipped: vec!["adrs/004-x.md".into()],
            })
    );
    assert_eq!(
        workspace_text(&app, &second, "README.md"),
        "# Edited by hand\r\n"
    );
    let fresh = proposal_of(&app, &second);
    assert_eq!(fresh.predecessor_id, None);
    assert_eq!(fresh.affected_paths, ["rules.yaml"]);
    assert_eq!(
        app.read_proposal(&previous.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Pending
    );
}

/// DD-04: each recovery outcome of an interrupted acceptance marks the producing context for
/// synchronization and notes the outcome for its next turn.
#[test]
fn recovery_outcomes_mark_the_context() {
    for action in [
        SourceRecoveryAction::Complete,
        SourceRecoveryAction::Revert,
        SourceRecoveryAction::Abandon,
    ] {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let proposal = fixture.propose_workspace(&app, |workspace| {
            for edit in fixture.edits() {
                std::fs::write(workspace.join(&edit.relative_path), edit.after_source).unwrap();
            }
        });
        let context_id = app.agent_run(&fixture.run_id).unwrap().context_id;
        let crash = faults::arm(
            app.data_directory(),
            installed_completion(),
            Phase::AfterRecord,
            1,
        );
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                fixture.accept(&app, &proposal)
            }))
            .is_err()
        );
        assert!(crash.fired());
        drop(app);
        let app = fixture.app();
        let operation = app
            .recovery_blockers()
            .unwrap()
            .into_iter()
            .find_map(|blocker| match blocker.kind {
                crate::RecoveryBlockerKind::SourceOperation { operation_id, .. } => {
                    Some(operation_id)
                }
                _ => None,
            })
            .unwrap();
        app.resolve_source_operation(&operation, action).unwrap();

        let marked = record(&fixture, &context_id).unwrap();
        assert_eq!(marked.settled, SettledState::NeedsSync, "{action:?}");
        assert_eq!(
            marked.notes.last(),
            Some(&WorkspaceNote::RecoveryResolved {
                proposal_id: proposal.summary.proposal_id.clone(),
                action,
            }),
            "{action:?}"
        );
    }
}

/// REQ-102.11: Start fresh and deleting the discussion forget the context's workspace record
/// and remove its folder.
#[test]
fn closing_a_context_removes_its_workspace() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    configure_fake(&app);
    let ask = turn(&app, &fixture, AgentActionIntent::Answer, "README".into());
    let folder = working_directory(app.data_directory(), &ask.context_id).unwrap();
    assert!(folder.is_dir());
    assert!(record(&fixture, &ask.context_id).is_some());

    app.reset_agent_context(&fixture.conversation_id).unwrap();
    assert!(record(&fixture, &ask.context_id).is_none());
    assert!(!folder.parent().unwrap().exists());

    post(&app, &fixture, "Again");
    let next = turn(&app, &fixture, AgentActionIntent::Answer, "README".into());
    assert_ne!(next.context_id, ask.context_id);
    let folder = working_directory(app.data_directory(), &next.context_id).unwrap();
    assert!(folder.is_dir());
    let preview = app
        .preview_discussion_deletion(&fixture.conversation_id)
        .unwrap();
    app.delete_discussion(&fixture.conversation_id, &preview.revision_token)
        .unwrap();
    assert!(record(&fixture, &next.context_id).is_none());
    assert!(!folder.parent().unwrap().exists());
}
