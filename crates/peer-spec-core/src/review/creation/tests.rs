//! SPEC-014 creation publication through the neutral fake provider, with no canonical writes.
use super::*;
use crate::agent::{
    AgentAnswer, AgentRun, AgentRunStatus, ModelRef, ProviderKind, SubmitAction, SubmitRequest,
};
use crate::conversations::ComposerRecipient;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub(crate) struct Fixture {
    pub root: PathBuf,
    pub app: Option<Workbench>,
    pub project_id: String,
}

impl Fixture {
    pub fn new() -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("creation-proposals-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("project")).unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let project_id = app
            .add_project(
                root.join("project").to_str().unwrap(),
                "Project",
                crate::ProjectTrust::Trusted,
            )
            .unwrap()
            .project_id;
        app.save_provider_program(
            crate::agent::ProviderKind::Codex,
            crate::agent::ProviderProgram {
                enabled: true,
                executable_path: Some(crate::test_support::absolute("/unused/fake")),
            },
        )
        .unwrap();
        app.configure_agent(crate::preferences::InlineChatDefaults {
            model: ModelRef {
                provider: ProviderKind::Fake,
                model_id: "fake-model".into(),
            },
            reasoning_effort: "standard".into(),
        })
        .unwrap();
        Self {
            root,
            app: Some(app),
            project_id,
        }
    }
    pub fn app(&self) -> &Workbench {
        self.app.as_ref().unwrap()
    }
    pub fn start(
        &self,
        conversation: Option<&str>,
        to: ComposerRecipient,
        answer_only: bool,
    ) -> AgentRun {
        let app = self.app();
        let draft = match conversation {
            Some(id) => app
                .start_reply_draft(id, &uuid::Uuid::new_v4().to_string())
                .unwrap(),
            None => app
                .start_chat_draft(
                    &DiscussionOwner::project(&self.project_id),
                    &uuid::Uuid::new_v4().to_string(),
                )
                .unwrap(),
        };
        let draft = app
            .save_draft(
                &draft.id,
                draft.revision,
                "",
                "Please draft a specification",
            )
            .unwrap();
        app.save_composer_preferences(
            &draft.id,
            crate::conversations::ComposerPreferences {
                mode: None,
                specification_changes: Some(crate::agent::SpecificationChanges::ApplyDirectly),
                commands_allowed: false,
                ..Default::default()
            },
        )
        .unwrap();
        let receipt = crate::agent::with_legacy_project_creation(|| {
            app.submit_and_act(SubmitRequest {
                draft_id: draft.id,
                draft_revision: draft.revision,
                submission_id: uuid::Uuid::new_v4().to_string(),
                content_digest: "fixture-digest".into(),
                to,
                answer_only,
                choice: None,
                refinement_id: None,
            })
            .unwrap()
        });
        let id = match receipt.action {
            SubmitAction::TurnStarted { run_id } => run_id,
            other => panic!("{other:?}"),
        };
        self.await_run(&id, |r| r.status == AgentRunStatus::WaitingForAnswers)
    }
    pub fn await_run(&self, id: &str, predicate: impl Fn(&AgentRun) -> bool) -> AgentRun {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let run = self.app().agent_run(id).unwrap();
            if predicate(&run) {
                return run;
            }
            assert!(Instant::now() < deadline, "{run:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    pub fn finish(&self, run: &AgentRun, output: Option<Value>) -> AgentRun {
        let app = self.app();
        let request = run.question_request.as_ref().unwrap();
        let draft = app
            .read_agent_question_draft(&run.run_id, &request.request_id)
            .unwrap();
        let draft = app
            .save_agent_question_draft(
                &run.run_id,
                &request.request_id,
                draft.revision,
                vec![AgentAnswer {
                    question_id: "scope".into(),
                    answers: vec![
                        output
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "README".into()),
                    ],
                }],
            )
            .unwrap();
        app.answer_agent_questions(&run.run_id, &request.request_id, draft.revision)
            .unwrap();
        self.await_run(&run.run_id, |r| !r.status.is_active())
    }
    pub fn propose(&self) -> CreationProposalDetail {
        let run = self.start(None, ComposerRecipient::OwnAgent, false);
        let run = self.finish(&run, None);
        assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
        let summary = self
            .app()
            .list_creation_proposals(&run.conversation_id)
            .unwrap()
            .pop()
            .unwrap();
        self.app()
            .read_creation_proposal(&summary.proposal_id)
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(app) = self.app.take() {
            app.stop_all_agents().unwrap();
            app.wait_for_agents_to_stop(Duration::from_secs(20))
                .unwrap();
            drop(app);
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A fake reply script that writes `files` (path inside `.specs/Exports`, text) into the
/// discussion's `new-specification` folder.
fn script(files: &[(&str, &str)]) -> Value {
    json!({"write": files
        .iter()
        .map(|(path, text)| json!({"path": format!(".specs/Exports/{path}"), "text": text}))
        .collect::<Vec<_>>()})
}

fn suggestion() -> Value {
    script(&[("requirements.md", "# Export specification\n")])
}

#[test]
fn three_files_are_verified_pending_and_never_automatic_with_review_attention() {
    let fixture = Fixture::new();
    let app = fixture.app();
    app.save_default_access(crate::agent::Access::APPLY_DIRECTLY)
        .unwrap();
    let run = fixture.start(None, ComposerRecipient::OwnAgent, false);
    let run = fixture.finish(&run, None);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let summary = app
        .list_creation_proposals(&run.conversation_id)
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(
        (summary.root.as_str(), summary.folder.as_str()),
        (".specs", "Exports")
    );
    assert_eq!(
        summary.title, "Requirements",
        "requirements.md's first heading"
    );
    assert_eq!(summary.rationale, "Creation ready for review.");
    let detail = app.read_creation_proposal(&summary.proposal_id).unwrap();
    assert_eq!(detail.status, CreationProposalStatus::Pending);
    assert_eq!(detail.files.len(), 3);
    assert!(
        detail
            .files
            .iter()
            .all(|f| files::digest(f.source.as_bytes()) == f.revision && f.html.is_some())
    );
    assert_eq!(
        detail
            .files
            .iter()
            .find(|f| f.relative_path == "requirements.md")
            .unwrap()
            .source,
        "# Requirements\nExact staged bytes\r\n"
    );
    let capture: Value = serde_json::from_str(
        &app.writer()
            .unwrap()
            .store
            .connection
            .query_row(
                "SELECT manifest FROM agent_captures WHERE run_id=?1",
                [&run.run_id],
                |r| r.get::<_, String>(0),
            )
            .unwrap(),
    )
    .unwrap();
    // Frozen as chosen, though a project turn never applies its edits automatically.
    assert_eq!(capture["access"], "edit_automatically");
    assert!(!fixture.root.join("project/.specs").exists());
    // Review attention: the discussion waits in the bell's Ready for review group; the needs-you
    // count covers only NeedsInput (SPEC-015 REQ-091.1).
    let ready_for_review = || {
        let bell = app.bell(50).unwrap();
        assert_eq!(bell.attention_count, 0);
        bell.items.iter().any(|row| {
            row.discussion.id == run.conversation_id
                && row.discussion.group
                    == Some(crate::conversations::DiscussionGroup::ReadyForReview)
        })
    };
    assert!(ready_for_review());
    assert_eq!(
        app.list_agent_run_summaries(&run.conversation_id).unwrap()[0].creation_proposal_id,
        Some(summary.proposal_id.clone())
    );
    app.reject_creation_proposal(&summary.proposal_id).unwrap();
    assert!(!ready_for_review());
    assert_eq!(
        app.read_creation_proposal(&summary.proposal_id)
            .unwrap()
            .status,
        CreationProposalStatus::Rejected
    );
    assert!(app.reject_creation_proposal(&summary.proposal_id).is_err());
    assert!(!fixture.root.join("project/.specs").exists());
}

/// Files the agent leaves outside one `<root>/<folder>`, or that are not text, are named in the
/// run's details instead of failing the turn (D2).
#[test]
fn ignored_files_are_named_and_the_rest_is_proposed() {
    let fixture = Fixture::new();
    let run = fixture.start(None, ComposerRecipient::OwnAgent, false);
    let reply = json!({"write": [
        {"path": ".specs/Exports/requirements.md", "text": "# Exports\n"},
        {"path": ".specs/Exports/notes.bin", "text": "binary"},
        {"path": "loose.md", "text": "# Loose\n"}]});
    let ended = fixture.finish(&run, Some(reply));
    assert_eq!(ended.status, AgentRunStatus::Completed, "{:?}", ended.error);
    let mut ignored: Vec<_> = ended
        .excluded_files
        .iter()
        .map(|file| file.relative_path.as_str())
        .collect();
    ignored.sort();
    assert_eq!(ignored, [".specs/Exports/notes.bin", "loose.md"]);
    let detail = fixture.app().read_creation_proposal(
        &fixture
            .app()
            .list_creation_proposals(&run.conversation_id)
            .unwrap()[0]
            .proposal_id,
    );
    assert_eq!(detail.unwrap().files.len(), 1);
}

#[test]
fn invalid_creation_checks_fail_the_run_without_partial_answer() {
    let long_title = format!("# {}\n", "t".repeat(1025));
    let cases: Vec<(&str, Value)> = vec![
        ("5 (Markdown)", script(&[("config.json", "{}")])),
        (
            "2 (title)",
            script(&[("requirements.md", long_title.as_str())]),
        ),
    ];
    let fixture = Fixture::new();
    for (check, reply) in cases {
        let run = fixture.start(None, ComposerRecipient::OwnAgent, false);
        let ended = fixture.finish(&run, Some(reply));
        assert_eq!(ended.status, AgentRunStatus::Failed, "{check}: {ended:?}");
        assert!(
            ended.error.as_ref().unwrap().contains(check),
            "{check}: {ended:?}"
        );
        assert_eq!(
            fixture
                .app()
                .list_messages(&run.conversation_id, 0)
                .unwrap()
                .len(),
            1
        );
        assert!(
            fixture
                .app()
                .list_creation_proposals(&run.conversation_id)
                .unwrap()
                .is_empty()
        );
    }
    assert!(!fixture.root.join("project/.specs").exists());
}

#[test]
fn limits_and_existing_destination_refuse_publication() {
    let fixture = Fixture::new();
    let run = fixture.start(None, ComposerRecipient::OwnAgent, false);
    for (sources, check) in [
        (
            vec![("requirements.md".into(), "x".repeat(2 * 1024 * 1024 + 1))],
            "file size",
        ),
        (
            vec![
                ("requirements.md".into(), "x".repeat(2 * 1024 * 1024)),
                ("design.md".into(), "x".repeat(2 * 1024 * 1024)),
                ("tasks.md".into(), "x".into()),
            ],
            "total size",
        ),
    ] {
        let error = prepare_publication(
            &fixture.app().core,
            &run,
            None,
            "Rationale",
            "Title",
            ".specs",
            "Exports",
            sources,
        )
        .err()
        .unwrap();
        assert!(
            matches!(error,WorkbenchError::Limit(ref reason) if reason.contains(check)),
            "{error}"
        );
    }
    std::fs::create_dir_all(fixture.root.join("project/.specs/Exports")).unwrap();
    let ended = fixture.finish(&run, Some(suggestion()));
    assert_eq!(ended.status, AgentRunStatus::Failed);
    assert!(ended.error.unwrap().contains(".specs/Exports"));
    assert_eq!(
        fixture
            .app()
            .list_messages(&run.conversation_id, 0)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn revision_captures_predecessor_supersedes_atomically_and_rechecks_folder() {
    let fixture = Fixture::new();
    let first = fixture.propose();
    let run = fixture.start(
        Some(&first.summary.conversation_id),
        ComposerRecipient::OwnAgent,
        false,
    );
    // The next turn's folder holds the Pending creation's files where the agent revises them.
    let folder = fixture
        .root
        .join("state/agent-workspaces")
        .join(&run.context_id)
        .join("new-specification/.specs/Exports");
    for file in &first.files {
        assert_eq!(
            std::fs::read_to_string(folder.join(&file.relative_path)).unwrap(),
            file.source
        );
    }
    // Leaving the files as they are proposes nothing new.
    let ended = fixture.finish(&run, Some(json!({})));
    assert_eq!(ended.status, AgentRunStatus::Completed, "{:?}", ended.error);
    assert_eq!(
        fixture
            .app()
            .list_creation_proposals(&first.summary.conversation_id)
            .unwrap()
            .len(),
        1
    );
    let run = fixture.start(
        Some(&first.summary.conversation_id),
        ComposerRecipient::OwnAgent,
        false,
    );
    let ended = fixture.finish(
        &run,
        Some(script(&[("requirements.md", "# Requirements\nRevised\n")])),
    );
    assert_eq!(ended.status, AgentRunStatus::Completed, "{:?}", ended.error);
    let history = fixture
        .app()
        .list_creation_proposals(&first.summary.conversation_id)
        .unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].status, CreationProposalStatus::Superseded);
    assert_eq!(
        history[1].predecessor_id,
        Some(history[0].proposal_id.clone())
    );
    assert_eq!(
        fixture
            .app()
            .read_creation_proposal(&history[1].proposal_id)
            .unwrap()
            .files
            .len(),
        3,
        "the revision keeps the files it did not change"
    );
    std::fs::create_dir_all(
        fixture
            .root
            .join("project")
            .join(&history[1].root)
            .join("Changed"),
    )
    .unwrap();
    let error = fixture
        .app()
        .preview_creation_proposal(&history[1].proposal_id, Some("Changed".into()))
        .unwrap_err();
    assert!(
        matches!(error,WorkbenchError::Conflict(ref reason) if reason.contains(&format!("{}/Changed",history[1].root)))
    );
    assert!(
        fixture
            .app()
            .preview_creation_proposal(&history[1].proposal_id, Some("Fresh".into()))
            .is_ok()
    );
    let state = fixture.app().writer().unwrap();
    state.store.connection.execute("UPDATE creation_proposals SET evidence=json_set(evidence,'$.summary.title','tampered') WHERE id=?1",[&history[1].proposal_id]).unwrap();
    assert!(matches!(
        load(&state.store.connection, &history[1].proposal_id),
        Err(WorkbenchError::RecoveryRequired(_))
    ));
}

/// REQ-149.3: a project turn whose reply has no text fails with a typed error and posts no
/// answer, but the files it wrote under `new-specification` become a creation card.
#[test]
fn an_empty_reply_fails_the_run_and_keeps_the_creation() {
    let fixture = Fixture::new();
    let run = fixture.start(None, ComposerRecipient::OwnAgent, false);
    let mut reply = suggestion();
    reply["answer"] = json!("  ");
    let ended = fixture.finish(&run, Some(reply));
    assert_eq!(ended.status, AgentRunStatus::Failed);
    assert!(
        ended
            .error
            .as_deref()
            .unwrap()
            .contains("reply had no text"),
        "{:?}",
        ended.error
    );
    let summary = fixture
        .app()
        .list_creation_proposals(&run.conversation_id)
        .unwrap()
        .pop()
        .expect("the creation is kept");
    assert_eq!(
        summary.rationale,
        "The agent changed files but its reply had no text."
    );
    assert_eq!(
        (summary.root.as_str(), summary.folder.as_str()),
        (".specs", "Exports")
    );
    assert_eq!(
        fixture
            .app()
            .list_messages(&run.conversation_id, 0)
            .unwrap()
            .len(),
        1,
        "no answer is posted"
    );
}

#[test]
fn exact_creation_receipt_replay_reconciles_and_different_result_is_refused() {
    let fixture = Fixture::new();
    let run = fixture.start(None, ComposerRecipient::OwnAgent, false);
    let ended = fixture.finish(&run, Some(suggestion()));
    assert_eq!(ended.status, AgentRunStatus::Completed, "{:?}", ended.error);
    crate::agent::output::FinalOutput::parse("Creation ready for review.")
        .unwrap()
        .commit(&fixture.app().core, &ended)
        .unwrap();
    assert!(matches!(
        crate::agent::output::FinalOutput::parse("Different")
            .unwrap()
            .commit(&fixture.app().core, &ended),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(
        fixture
            .app()
            .list_messages(&run.conversation_id, 0)
            .unwrap()
            .len(),
        2
    );
}

/// Schema 25 tags creation evidence like change proposals: a local run's summary keeps its
/// original `run_id` field and `creation-proposal-group` digest; a peer publication has its own
/// digest domain, is stored with its origin columns and loads only while they state it.
#[test]
fn creation_origin_keeps_local_evidence_and_verifies_peer_publications() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let detail = fixture.propose();
    let summary = serde_json::to_value(&detail.summary).unwrap();
    assert_eq!(summary["run_id"].as_str(), detail.summary.origin.run_id());
    assert!(summary.get("publication").is_none());
    app.reject_creation_proposal(&detail.summary.proposal_id)
        .unwrap();
    let state = app.writer().unwrap();
    let db = &state.store.connection;
    let local = load(db, &detail.summary.proposal_id).unwrap();
    let s = &local.summary;
    let mut encoder = crate::digest::DigestEncoder::new("creation-proposal-group");
    encoder
        .text(&s.proposal_id)
        .optional_text(s.predecessor_id.as_deref())
        .text(s.origin.run_id().unwrap())
        .text(&s.conversation_id)
        .text(&s.project_id)
        .text(&local.project_identity)
        .text(&s.title)
        .text(&s.rationale)
        .text(&s.root)
        .text(&s.folder)
        .list(&local.files, |encoder, file| {
            encoder.text(&file.relative_path).text(&file.digest);
        });
    assert_eq!(encoder.finish(), s.group_digest);

    db.execute(
        "INSERT INTO people(id,pin,label,is_self) VALUES('ana',?1,'Ana',0)",
        ["a".repeat(64)],
    )
    .unwrap();
    let mut peer = local.clone();
    peer.summary.proposal_id = uuid::Uuid::new_v4().to_string();
    peer.summary.status = CreationProposalStatus::Pending;
    peer.summary.decided_at = None;
    peer.summary.origin = ProposalOrigin::PeerPublication {
        publication: crate::review::PeerPublication {
            person_id: "ana".into(),
            person_label: "Ana".into(),
            agent_provider: "codex".into(),
            agent_model: "gpt-5".into(),
            session: uuid::Uuid::nil().to_string(),
            operation: uuid::Uuid::nil().to_string(),
        },
    };
    peer.summary.group_digest = group_digest(&peer).unwrap();
    assert_ne!(peer.summary.group_digest, local.summary.group_digest);
    insert(db, &peer).unwrap();
    let id = peer.summary.proposal_id.clone();
    assert_eq!(load(db, &id).unwrap().summary.origin, peer.summary.origin);
    // A column that no longer states the evidence's origin is refused.
    db.execute(
        "UPDATE creation_proposals SET agent_model='other' WHERE id=?1",
        [&id],
    )
    .unwrap();
    assert!(matches!(
        load(db, &id),
        Err(WorkbenchError::RecoveryRequired(_))
    ));
}
