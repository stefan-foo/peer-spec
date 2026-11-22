//! A context's workspace across turns and decisions, with the test-only fake provider (SPEC-016
//! REQ-102): continuation, synchronization after decisions and specification edits, discarded
//! edits of a stopped turn, recovery outcomes and closing the context.
use super::*;
use crate::Workbench;
use crate::agent::providers::fake::{MODEL, QUESTION};
use crate::agent::{
    AgentActionIntent, AgentAnswer, AgentRun, AgentRunStatus, ModelRef, ProviderKind,
};
use crate::journal::{Phase, faults};
use crate::preferences::InlineChatDefaults;
use crate::review::test_support::{ProposalFixture, installed_completion};
use crate::review::{ProposalStatus, SourceRecoveryAction};
use std::time::{Duration, Instant};

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Settings whose default model is the fake's.
fn configure_fake(app: &Workbench) {
    app.save_provider_program(
        crate::agent::ProviderKind::Codex,
        crate::agent::ProviderProgram {
            enabled: true,
            executable_path: Some(crate::test_support::absolute(
                "/missing/peer-spec-fake-provider-codex",
            )),
        },
    )
    .unwrap();
    app.configure_agent(InlineChatDefaults {
        model: ModelRef {
            provider: ProviderKind::Fake,
            model_id: MODEL.into(),
        },
        reasoning_effort: "standard".into(),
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
    let run = begin(app, fixture, intent, None);
    await_run(app, &run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    })
}

/// Admits a turn of `intent` on the discussion's latest message, refining `refinement` if given.
fn begin(
    app: &Workbench,
    fixture: &ProposalFixture,
    intent: AgentActionIntent,
    refinement: Option<&str>,
) -> AgentRun {
    let conversation = &fixture.conversation_id;
    let trigger = app.latest_human_message(conversation).unwrap().unwrap();
    app.begin_agent_action(
        conversation,
        &id(),
        app.read_conversation(conversation).unwrap().message_version,
        &trigger.id,
        intent,
        refinement,
    )
    .unwrap()
}

/// Runs a turn of `intent` to its end; `reply` is the fake's answer, a JSON edit script for
/// Request edit ([`crate::agent::providers::fake`]).
fn turn(
    app: &Workbench,
    fixture: &ProposalFixture,
    intent: AgentActionIntent,
    reply: serde_json::Value,
) -> AgentRun {
    answer(app, start(app, fixture, intent), reply)
}

/// Answers the fake's question of the waiting `run` with `reply` and runs it to its end.
fn answer(app: &Workbench, run: AgentRun, reply: serde_json::Value) -> AgentRun {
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

/// Record the request kind that gives this turn a private workspace and a reviewable result.
/// The fake provider exercises that lifecycle with ordinary specification files.
fn variations_request(app: &Workbench, fixture: &ProposalFixture) {
    let message = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    app.writer().unwrap().store.connection.execute(
        "INSERT INTO design_requests(message_id,relative_path,action,viewport_width,
             viewport_height,blocked,loaded_paths) VALUES(?1,'screen.html','Variations',800,600,'[]','[]')",
        [&message.id],
    ).unwrap();
}

fn request_edit(app: &Workbench, fixture: &ProposalFixture, reply: serde_json::Value) -> AgentRun {
    variations_request(app, fixture);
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

/// A stopped turn keeps what it edited as a suggestion (this replaces SCN-330's discard): the
/// stopped revision publishes a proposal that revises the pending one and holds both turns'
/// edits, the next turn continues on it, and nothing is reported as discarded.
#[test]
fn a_stopped_turn_keeps_its_edits_as_a_suggestion() {
    let (fixture, app, first) = pending(serde_json::json!([
        {"path": "notes.md", "text": "# Notes\n"}
    ]));
    let previous = proposal_of(&app, &first);
    post(&app, &fixture, "Revise the notes");
    variations_request(&app, &fixture);
    let stopped = start(&app, &fixture, AgentActionIntent::RequestEdit);
    let workspace = working_directory(app.data_directory(), &stopped.context_id).unwrap();
    std::fs::write(workspace.join("draft.md"), "half written").unwrap();
    app.stop_agent(&stopped.run_id).unwrap();
    let stopped = finish(&app, &stopped.run_id);
    assert_eq!(stopped.status, AgentRunStatus::Stopped);
    assert_eq!(stopped.error, None);

    let kept = proposal_of(&app, &stopped);
    assert_eq!(kept.status, ProposalStatus::Pending);
    assert_eq!(
        kept.predecessor_id.as_deref(),
        Some(previous.proposal_id.as_str())
    );
    assert_eq!(kept.affected_paths, ["draft.md", "notes.md"]);
    let marked = record(&fixture, &stopped.context_id).unwrap();
    assert_eq!(marked.settled, SettledState::Collected);
    assert_eq!(marked.running_run_id, None);

    post(&app, &fixture, "Try once more");
    let next = request_edit(&app, &fixture, serde_json::json!({"write": []}));
    assert!(
        !next
            .workspace_notes
            .iter()
            .any(|note| matches!(note, WorkspaceNote::Discarded { .. })),
        "{:?}",
        next.workspace_notes
    );
    assert_eq!(workspace_text(&app, &next, "draft.md"), "half written");
}

/// A decided proposal's edits were collected: after a rejection, the next turn resets the copy
/// to the specification without reporting the rejected edits as discarded.
#[test]
fn a_decided_proposal_is_synchronized_without_a_discard_note() {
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
    post(&app, &fixture, "Try again");
    let next = request_edit(&app, &fixture, serde_json::json!({"write": []}));
    assert!(
        !next
            .workspace_notes
            .iter()
            .any(|note| matches!(note, WorkspaceNote::Discarded { .. })),
        "{:?}",
        next.workspace_notes
    );
    assert!(
        next.discarded_files.is_empty(),
        "{:?}",
        next.discarded_files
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

/// REQ-102.6 (review finding T8): deciding an older proposal of the context that the workspace no
/// longer carries is noted for the next turn but leaves the carried pending proposal carried: the
/// next turn continues on it and names it as predecessor.
#[test]
fn deciding_an_older_proposal_keeps_the_carried_one() {
    let (fixture, app, first) = pending(serde_json::json!([
        {"path": "README.md", "text": "# First\r\n"}
    ]));
    let older = proposal_of(&app, &first);
    std::fs::write(fixture.root.join("spec/README.md"), "# Edited by hand\r\n").unwrap();
    post(&app, &fixture, "Continue");
    let second = request_edit(
        &app,
        &fixture,
        serde_json::json!({"write": [{"path": "rules.yaml", "text": "enabled: true\n"}]}),
    );
    let carried = proposal_of(&app, &second);
    assert_eq!(carried.predecessor_id, None);

    app.reject_proposal(
        &older.proposal_id,
        &older.group_digest,
        &older.base_revision,
    )
    .unwrap();
    let marked = record(&fixture, &first.context_id).unwrap();
    assert_eq!(marked.settled, SettledState::Collected);
    assert_eq!(
        marked.proposal_id.as_deref(),
        Some(carried.proposal_id.as_str())
    );
    post(&app, &fixture, "And the design");

    let third = request_edit(
        &app,
        &fixture,
        serde_json::json!({"write": [{"path": "notes.md", "text": "# Notes\n"}]}),
    );
    assert!(third.workspace_notes.contains(&WorkspaceNote::Rejected {
        proposal_id: older.proposal_id.clone()
    }));
    let revised = proposal_of(&app, &third);
    assert_eq!(
        revised.predecessor_id.as_deref(),
        Some(carried.proposal_id.as_str())
    );
    assert_eq!(revised.affected_paths, ["notes.md", "rules.yaml"]);
}

/// Runs a Request edit turn that refines `proposal_id`, answering with `reply`.
fn refine(
    app: &Workbench,
    fixture: &ProposalFixture,
    proposal_id: &str,
    reply: serde_json::Value,
) -> AgentRun {
    let run = begin(
        app,
        fixture,
        AgentActionIntent::RequestEdit,
        Some(proposal_id),
    );
    let run = await_run(app, &run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    answer(app, run, reply)
}

/// A first proposal that wrote README.md and added adrs/004-x.md, revised by a second turn that
/// also enabled the rules, so the first is no longer the one the workspace carries.
fn revised() -> (ProposalFixture, Workbench, String) {
    let (fixture, app, first) = pending(serde_json::json!([
        {"path": "README.md", "text": "# First\r\n"},
        {"path": "adrs/004-x.md", "text": "# Decision\n"}
    ]));
    let older = proposal_of(&app, &first).proposal_id;
    post(&app, &fixture, "Enable the rules too");
    let second = request_edit(
        &app,
        &fixture,
        serde_json::json!({"write": [{"path": "rules.yaml", "text": "enabled: true\n"}]}),
    );
    assert_eq!(
        proposal_of(&app, &second).predecessor_id.as_deref(),
        Some(older.as_str())
    );
    post(&app, &fixture, "Go back to the first version");
    (fixture, app, older)
}

/// REQ-102.9 (T9): refining a proposal the workspace no longer carries resets the workspace to
/// the specification with that proposal's entries applied before the turn; the carried revision's
/// other edits are not kept.
#[test]
fn refining_applies_entries_into_the_workspace() {
    let (fixture, app, older) = revised();
    let refined = refine(
        &app,
        &fixture,
        &older,
        serde_json::json!({"write": [{"path": "notes.md", "text": "# Notes\n"}]}),
    );
    assert!(
        refined.workspace_notes.contains(&WorkspaceNote::Reapplied {
            proposal_id: older.clone(),
            paths: vec!["README.md".into(), "adrs/004-x.md".into()],
        }),
        "{:?}",
        refined.workspace_notes
    );
    assert_eq!(workspace_text(&app, &refined, "README.md"), "# First\r\n");
    assert_eq!(
        workspace_text(&app, &refined, "rules.yaml"),
        "enabled: false\n"
    );
    let proposal = proposal_of(&app, &refined);
    assert_eq!(proposal.status, ProposalStatus::Pending);
    assert_eq!(
        proposal.affected_paths,
        ["README.md", "adrs/004-x.md", "notes.md"]
    );
    assert!(!fixture.root.join("spec/notes.md").exists());
}

/// REQ-102.9 (T9): a refinement whose target the person changed since is refused before the
/// provider starts, naming the changed file; nothing is published.
#[test]
fn refining_is_refused_when_a_target_moved() {
    let (fixture, app, older) = revised();
    std::fs::write(fixture.root.join("spec/README.md"), "# Edited by hand\r\n").unwrap();
    let run = begin(&app, &fixture, AgentActionIntent::RequestEdit, Some(&older));
    let ended = finish(&app, &run.run_id);
    assert_eq!(ended.status, AgentRunStatus::Failed, "{ended:?}");
    let error = ended.error.unwrap_or_default();
    assert!(
        error.contains("cannot be refined") && error.contains("README.md"),
        "{error}"
    );
    assert!(app.agent_run_proposal(&run.run_id).unwrap().is_none());
}

/// REQ-102.9 (T9): the refined result names the refined proposal as predecessor, here a rejected
/// one, and does not note that it may contain rejected edits.
#[test]
fn refinement_names_the_refined_proposal_as_predecessor() {
    let (fixture, app, first) = pending(serde_json::json!([
        {"path": "README.md", "text": "# First\r\n"}
    ]));
    let rejected = proposal_of(&app, &first);
    app.reject_proposal(
        &rejected.proposal_id,
        &rejected.group_digest,
        &rejected.base_revision,
    )
    .unwrap();
    post(&app, &fixture, "Keep the title but enable the rules");
    let refined = refine(
        &app,
        &fixture,
        &rejected.proposal_id,
        serde_json::json!({"write": [{"path": "rules.yaml", "text": "enabled: true\n"}]}),
    );
    let published = proposal_of(&app, &refined);
    assert_eq!(
        published.predecessor_id.as_deref(),
        Some(rejected.proposal_id.as_str())
    );
    assert_eq!(published.affected_paths, ["README.md", "rules.yaml"]);
    assert!(
        !refined
            .workspace_notes
            .iter()
            .any(|note| matches!(note, WorkspaceNote::MayContainRejected { .. })),
        "{:?}",
        refined.workspace_notes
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
    let first = request_edit(&app, &fixture, serde_json::json!({"write": []}));
    let folder = working_directory(app.data_directory(), &first.context_id).unwrap();
    assert!(folder.is_dir());
    assert!(record(&fixture, &first.context_id).is_some());

    app.reset_agent_context(&fixture.conversation_id).unwrap();
    assert!(record(&fixture, &first.context_id).is_none());
    assert!(!folder.parent().unwrap().exists());

    post(&app, &fixture, "Again");
    let next = request_edit(&app, &fixture, serde_json::json!({"write": []}));
    assert_ne!(next.context_id, first.context_id);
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

/// SPEC-026 D14, REQ-154.2 (SCN-430, core part): a turn with another provider than the
/// discussion's agent context last used ends that context and opens a new one instead of being
/// refused. The old context's workspace goes; the change waiting for review stays pending.
#[test]
fn another_provider_opens_a_new_context_and_keeps_pending_changes() {
    let (fixture, app, first) = pending(serde_json::json!([
        {"path": "README.md", "text": "# First\r\n"}
    ]));
    let previous = proposal_of(&app, &first);
    let folder = working_directory(app.data_directory(), &first.context_id).unwrap();
    // Make the context a Codex one: its latest run asked a Codex model.
    fixture
        .database()
        .execute(
            "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.requested_model',json(?2))
                 WHERE id=?1",
            rusqlite::params![
                first.run_id,
                serde_json::to_string(&ModelRef::codex("gpt-test")).unwrap()
            ],
        )
        .unwrap();
    post(&app, &fixture, "Go on");
    let second = turn(&app, &fixture, AgentActionIntent::Answer, "README".into());
    assert_ne!(second.context_id, first.context_id);
    assert!(notices(&app, &second).is_empty());
    assert!(record(&fixture, &first.context_id).is_none());
    assert!(!folder.parent().unwrap().exists());
    assert_eq!(
        app.read_proposal(&previous.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Pending
    );
}

/// The notices of `run`'s work steps.
fn notices(app: &Workbench, run: &AgentRun) -> Vec<String> {
    app.run_work_steps(&run.run_id)
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .filter(|step| step.kind == crate::agent::RunWorkStepKind::Notice)
        .map(|step| step.label)
        .collect()
}

/// A context whose uncertain delivery belongs to a turn that has already ended (stopped or failed
/// after it sent) is never acknowledged: the next turn ends it and opens a new one, without a
/// notice, instead of being refused. A context the provider refused is replaced the same way.
#[test]
fn a_context_that_cannot_continue_is_replaced_without_a_notice() {
    let (fixture, app, first) = pending(serde_json::json!([
        {"path": "README.md", "text": "# First\r\n"}
    ]));
    fixture
        .database()
        .execute(
            "INSERT INTO agent_continuity(context_id,pending_run_id) VALUES(?1,?2)
                 ON CONFLICT(context_id) DO UPDATE SET pending_run_id=excluded.pending_run_id",
            rusqlite::params![first.context_id, first.run_id],
        )
        .unwrap();
    post(&app, &fixture, "Go on");
    let second = turn(&app, &fixture, AgentActionIntent::Answer, "README".into());
    assert_ne!(second.context_id, first.context_id);
    assert!(notices(&app, &second).is_empty());

    fixture
        .database()
        .execute(
            "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.context_refused',json('true'))
                 WHERE id=?1",
            [&second.run_id],
        )
        .unwrap();
    post(&app, &fixture, "And again");
    let third = turn(&app, &fixture, AgentActionIntent::Answer, "README".into());
    assert_ne!(third.context_id, second.context_id);
    assert!(notices(&app, &third).is_empty());

    // A context that can continue is kept.
    post(&app, &fixture, "Once more");
    let fourth = turn(&app, &fixture, AgentActionIntent::Answer, "README".into());
    assert_eq!(fourth.context_id, third.context_id);
    assert!(notices(&app, &fourth).is_empty());

    // A bound session with an obsolete policy is replaced before any provider request.
    let database = fixture.database();
    crate::agent::continuity::pending(&database, &fourth).unwrap();
    crate::agent::continuity::bind(
        &database,
        &fourth,
        "legacy-thread",
        &serde_json::json!({"provider": "fake"}),
    )
    .unwrap();
    database
        .execute(
            "UPDATE agent_continuity SET policy_version=1 WHERE context_id=?1",
            [&fourth.context_id],
        )
        .unwrap();
    post(&app, &fixture, "Continue under the current policy");
    let fifth = turn(&app, &fixture, AgentActionIntent::Answer, "README".into());
    assert_ne!(fifth.context_id, fourth.context_id);
    assert!(app.agent_run(&fourth.run_id).is_ok());
}
