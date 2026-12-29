//! Viewer asks: a viewer's request starts or continues the viewer's discussion of a document,
//! applied directly, and the viewer's discussions report their turns, changes and decisions. A
//! refused request leaves no draft, two requests at once share one discussion and a deleted
//! discussion is forgotten. Runs use the
//! test-only fake provider, which asks a question and takes its answer as an edit script.
use super::*;
use crate::ProjectTrust;
use crate::agent::scheduling::EditingMode;
use crate::agent::{
    AgentAnswer, AgentRun, AgentRunStatus, ModelRef, ProviderKind, SubmitAction, SubmitReceipt,
};
use crate::conversations::DiscussionVisibility;
use crate::domain::SourceSpanKind;
use crate::plugins::package::tests::{TestEntry, manifest_text, zip_of};
use crate::preferences::InlineChatDefaults;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const DOCUMENT: &str = "model.hello.json";
const SOURCE: &str = "{\"hello\": 1}\n";
/// A document of the same viewer without any text yet.
const EMPTY_DOCUMENT: &str = "empty.hello.json";
const PLUGIN: &str = "hello-viewer";

/// A trusted project with the specification `specs/model`, the hello viewer installed and the
/// fake provider as the default model.
struct Fixture {
    root: PathBuf,
    app: Workbench,
    specification_id: String,
}

impl Fixture {
    fn new() -> Self {
        let fixture = Self::without_agent();
        fixture.configure_agent();
        fixture
    }

    /// No default model is configured, so every request's turn is refused at admission.
    fn without_agent() -> Self {
        Self::with_viewer("request_snapshots = true\n")
    }

    fn with_viewer(options: &str) -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-asks-{}", uuid::Uuid::new_v4()));
        let project = root.join("project");
        for (path, contents) in [
            ("specs/model/README.md", "# Model\n"),
            ("specs/model/model.hello.json", SOURCE),
            ("specs/model/empty.hello.json", ""),
        ] {
            let path = project.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let added = app
            .add_project(project.to_str().unwrap(), "Models", ProjectTrust::Trusted)
            .unwrap();
        let specification_id = added
            .catalog
            .projects
            .iter()
            .find(|candidate| candidate.id == added.project_id)
            .unwrap()
            .specifications
            .iter()
            .find(|specification| specification.relative_path.ends_with("model"))
            .unwrap()
            .id
            .clone();
        let manifest = manifest_text(PLUGIN, "Hello viewer", "1.0.0", ".hello.json") + options;
        let package = root.join("hello.zip");
        std::fs::write(
            &package,
            zip_of(&[
                TestEntry::File("plugin.toml", manifest.as_bytes()),
                TestEntry::File("viewer.html", b"<!doctype html><p>viewer</p>"),
            ]),
        )
        .unwrap();
        let package = package.to_str().unwrap();
        let preview = app.inspect_plugin_package(package).unwrap();
        app.install_plugin(package, &preview.checksum).unwrap();
        Self {
            root,
            app,
            specification_id,
        }
    }

    fn configure_agent(&self) {
        self.app
            .configure_agent(InlineChatDefaults {
                model: ModelRef {
                    provider: ProviderKind::Fake,
                    model_id: "fake-model".into(),
                },
                reasoning_effort: "standard".into(),
            })
            .unwrap();
    }

    /// The ids of saved drafts that were never posted.
    fn unposted_drafts(&self) -> Vec<String> {
        let reads = self.app.core.reads().unwrap();
        let mut query = reads
            .prepare(
                "SELECT id FROM drafts d
                 WHERE NOT EXISTS(SELECT 1 FROM submissions s WHERE s.draft_id=d.id)",
            )
            .unwrap();
        query
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    /// Whether a `viewer_discussions` row names `conversation_id`.
    fn remembers(&self, conversation_id: &str) -> bool {
        self.app
            .core
            .reads()
            .unwrap()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM viewer_discussions WHERE conversation_id=?1)",
                [conversation_id],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn revision(&self) -> String {
        self.app
            .read_document(&self.specification_id, DOCUMENT)
            .unwrap()
            .revision
    }

    fn request(&self, text: &str, conversation: ViewerConversation) -> ViewerAskRequest {
        ViewerAskRequest {
            submission_id: uuid::Uuid::new_v4().to_string(),
            specification_id: self.specification_id.clone(),
            plugin_id: PLUGIN.into(),
            relative_path: DOCUMENT.into(),
            expected_revision: self.revision(),
            selection: DocumentSelection {
                start_utf16: 1,
                end_utf16: 8,
                kind: SourceSpanKind::Text,
            },
            text: text.into(),
            conversation,
            context: None,
        }
    }

    /// A request about the empty document as a whole: the empty range at its start.
    fn empty_document_request(
        &self,
        text: &str,
        conversation: ViewerConversation,
    ) -> ViewerAskRequest {
        ViewerAskRequest {
            relative_path: EMPTY_DOCUMENT.into(),
            expected_revision: self
                .app
                .read_document(&self.specification_id, EMPTY_DOCUMENT)
                .unwrap()
                .revision,
            selection: DocumentSelection {
                start_utf16: 0,
                end_utf16: 0,
                kind: SourceSpanKind::Text,
            },
            ..self.request(text, conversation)
        }
    }

    /// The text of the message `receipt` posted.
    fn posted_body(&self, receipt: &ViewerAskReceipt) -> String {
        self.app
            .core
            .reads()
            .unwrap()
            .query_row(
                "SELECT body FROM message_versions WHERE message_id=?1 ORDER BY version DESC LIMIT 1",
                [&submitted(receipt).message_id],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn ask(&self, request: ViewerAskRequest) -> Result<ViewerAskReceipt, WorkbenchError> {
        self.app.ask_from_viewer(request, &Cancellation::new())
    }

    fn viewer_draft_request(&self) -> ViewerDraftRequest {
        ViewerDraftRequest {
            draft_id: uuid::Uuid::new_v4().to_string(),
            specification_id: self.specification_id.clone(),
            plugin_id: PLUGIN.into(),
            relative_path: DOCUMENT.into(),
            expected_revision: self.revision(),
            selection: DocumentSelection {
                start_utf16: 1,
                end_utf16: 8,
                kind: SourceSpanKind::Text,
            },
            context: Some(ViewerAskContext {
                label: "Selected value".into(),
                instructions: "[sel=L17 view=list] Keep the point the person selected.".into(),
            }),
            reviewed_body: None,
            owner_only: false,
        }
    }

    fn asks(&self) -> Vec<ViewerAsk> {
        self.app
            .viewer_asks(&self.specification_id, DOCUMENT, PLUGIN)
            .unwrap()
    }

    /// Answers the fake's question of the turn `receipt` started with the edit `script` and
    /// waits for every worker to finish.
    fn finish(&self, receipt: &ViewerAskReceipt, script: Value) {
        let run_id = match &submitted(receipt).action {
            SubmitAction::TurnStarted { run_id } => run_id,
            SubmitAction::Queued { job_id, .. } => job_id,
            _ => panic!("no turn admitted: {receipt:?}"),
        };
        self.finish_run(run_id, script);
        assert!(
            self.app
                .wait_for_agents_to_stop(Duration::from_secs(20))
                .unwrap()
        );
    }

    /// Ends one fake turn without waiting for a queued follow-up's worker to finish.
    fn finish_run(&self, run_id: &str, script: Value) {
        let run = await_run(&self.app, run_id, |run| {
            run.status == AgentRunStatus::WaitingForAnswers
        });
        let request = run.question_request.unwrap();
        let draft = self
            .app
            .read_agent_question_draft(run_id, &request.request_id)
            .unwrap();
        let draft = self
            .app
            .save_agent_question_draft(
                run_id,
                &request.request_id,
                draft.revision,
                vec![AgentAnswer {
                    question_id: request.questions[0].id.clone(),
                    answers: vec![script.to_string()],
                }],
            )
            .unwrap();
        self.app
            .answer_agent_questions(run_id, &request.request_id, draft.revision)
            .unwrap();
        let ended = await_run(&self.app, run_id, |run| !run.status.is_active());
        assert_eq!(ended.status, AgentRunStatus::Completed, "{:?}", ended.error);
    }
}

fn submitted(receipt: &ViewerAskReceipt) -> &SubmitReceipt {
    let FollowUpReceipt::Submitted { receipt } = &receipt.submission else {
        panic!("request did not post immediately: {receipt:?}");
    };
    receipt
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.app.close();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn await_run(app: &Workbench, run_id: &str, ready: impl Fn(&AgentRun) -> bool) -> AgentRun {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let run = app.agent_run(run_id).unwrap();
        if ready(&run) {
            return run;
        }
        assert!(Instant::now() < deadline, "run state not reached: {run:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_viewer_ask_starts_an_applied_discussion_that_later_asks_continue() {
    let fixture = Fixture::new();
    let first = fixture
        .ask(fixture.request("Make it two", ViewerConversation::Continue))
        .unwrap();
    assert!(!first.continued);
    let preferences = fixture
        .app
        .start_reply_draft(&first.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap()
        .composer_preferences;
    assert_eq!(preferences.to, ComposerRecipient::OwnAgent);
    let cooking = fixture.asks();
    assert_eq!(cooking.len(), 1);
    assert_eq!(cooking[0].conversation_id, first.conversation_id);
    assert_eq!(cooking[0].turn, ViewerAskTurn::Cooking);

    fixture.finish(
        &first,
        json!({"write": [{"path": DOCUMENT, "text": "{\"hello\": 2}\n"}]}),
    );
    let applied = fixture.asks();
    assert_eq!(applied[0].turn, ViewerAskTurn::Done);
    let result = applied[0].result.as_ref().expect("a change");
    assert_eq!(result.state, ViewerResultState::Applied);
    assert!(!result.other_files);
    assert_eq!(applied[0].decisions.undo, Some(ViewerUndo::UndoTurn));

    // The next request continues the same discussion, at the new revision.
    let next = fixture
        .ask(fixture.request("And three", ViewerConversation::Continue))
        .unwrap();
    assert!(next.continued);
    assert_eq!(next.conversation_id, first.conversation_id);
    // "New" always starts another one, which "continue" then follows.
    let separate = fixture
        .ask(fixture.request("Another idea", ViewerConversation::New))
        .unwrap();
    assert!(!separate.continued);
    assert_ne!(separate.conversation_id, first.conversation_id);
    let listed: Vec<_> = fixture
        .asks()
        .into_iter()
        .map(|ask| ask.conversation_id)
        .collect();
    assert_eq!(
        listed,
        [separate.conversation_id.clone(), first.conversation_id]
    );
}

#[test]
fn request_snapshots_are_private_immutable_and_delivered_only_by_the_authorized_look_tool() {
    use crate::agent::tools::view as snapshots;
    use crate::plugins::snapshots::ViewerSnapshot;
    let fixture = Fixture::new();
    let mut image = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    image.extend(320u32.to_be_bytes());
    image.extend(200u32.to_be_bytes());
    image.extend([8, 6, 0, 0, 0, 0x12, 0x34, 0x56, 0x78]);
    let request = fixture.request("Make this calmer", ViewerConversation::New);
    let receipt = fixture
        .app
        .ask_from_viewer_with_snapshot(
            request.clone(),
            Some(crate::CaptureResult::Captured(image.clone())),
            &Cancellation::new(),
        )
        .unwrap();
    let replay = fixture
        .app
        .ask_from_viewer_with_snapshot(
            request,
            Some(crate::CaptureResult::Failed("a later view".into())),
            &Cancellation::new(),
        )
        .unwrap();
    assert_eq!(receipt, replay, "replay keeps the first request and image");
    let posted = submitted(&receipt);
    let run_id = match &posted.action {
        SubmitAction::TurnStarted { run_id } => run_id.clone(),
        other => panic!("unexpected {other:?}"),
    };
    await_run(&fixture.app, &run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let context = ask_context::list(
        &fixture.app.core.reads().unwrap(),
        crate::attachments::Holder::Message(&posted.message_id),
    )
    .unwrap()
    .remove(0);
    let Some(ViewerSnapshot::Captured {
        snapshot_id,
        digest,
        ..
    }) = context.snapshot
    else {
        panic!("missing snapshot")
    };
    assert!(
        fixture
            .app
            .referenced_attachment(&digest)
            .unwrap()
            .path
            .is_file()
    );
    let attached = crate::attachments::list(
        &fixture.app.core.reads().unwrap(),
        crate::attachments::Holder::Message(&posted.message_id),
    )
    .unwrap();
    assert!(
        attached.is_empty(),
        "the model does not receive a normal image attachment"
    );
    let turn = crate::agent::tools::LiveTurn {
        run_id: run_id.clone(),
        specification_id: Some(fixture.specification_id.clone()),
        folder: fixture.root.join("project/specs/model"),
        viewport: None,
        plugin_sessions: Vec::new(),
        cancellation: Cancellation::new(),
    };
    assert!(
        snapshots::look(
            &fixture.app.core,
            &turn,
            &json!({"snapshot_id":"not-in-this-run"})
        )
        .is_err()
    );
    let seen = snapshots::look(
        &fixture.app.core,
        &turn,
        &json!({"snapshot_id":snapshot_id}),
    )
    .unwrap();
    assert_eq!(seen["content"][1]["type"], "image");
    assert_eq!(
        seen["content"][1]["data"],
        crate::base64::encode(&image, crate::base64::STANDARD, true)
    );
    assert_eq!(fixture.posted_body(&receipt), "Make this calmer");
    let other = crate::agent::tools::LiveTurn {
        run_id: "another-run".into(),
        ..turn.clone()
    };
    assert!(
        snapshots::look(
            &fixture.app.core,
            &other,
            &json!({"snapshot_id":snapshot_id})
        )
        .is_err()
    );
    turn.cancellation.cancel();
    assert!(
        snapshots::look(
            &fixture.app.core,
            &turn,
            &json!({"snapshot_id":snapshot_id})
        )
        .is_err()
    );
}

#[test]
fn a_failed_request_snapshot_preserves_the_words_and_explicit_absence() {
    let fixture = Fixture::new();
    let receipt = fixture
        .app
        .ask_from_viewer_with_snapshot(
            fixture.request("Try warmer colours", ViewerConversation::New),
            Some(crate::CaptureResult::Failed(
                "The view changed during capture.".into(),
            )),
            &Cancellation::new(),
        )
        .unwrap();
    let contexts = ask_context::list(
        &fixture.app.core.reads().unwrap(),
        crate::attachments::Holder::Message(&submitted(&receipt).message_id),
    )
    .unwrap();
    assert!(
        matches!(&contexts[0].snapshot, Some(super::super::snapshots::ViewerSnapshot::Unavailable { reason }) if reason == "The view changed during capture.")
    );
    assert_eq!(fixture.posted_body(&receipt), "Try warmer colours");
}

#[test]
fn an_answer_beside_a_viewer_turn_does_not_replace_the_turns_result() {
    for mode in [EditingMode::ParallelSessions, EditingMode::SingleWorker] {
        let fixture = Fixture::new();
        let activity = fixture
            .app
            .editing_activity(&fixture.specification_id)
            .unwrap();
        fixture
            .app
            .select_editing_mode(&fixture.specification_id, mode, activity.revision)
            .unwrap();
        let sent = fixture
            .ask(fixture.request("Make it two", ViewerConversation::Continue))
            .unwrap();
        let run_id = match &submitted(&sent).action {
            SubmitAction::TurnStarted { run_id } => run_id,
            SubmitAction::Queued { job_id, .. } => job_id,
            action => panic!("the viewer request did not start a turn: {action:?}"),
        };
        await_run(&fixture.app, run_id, |run| {
            run.status == AgentRunStatus::WaitingForAnswers
        });

        let draft = fixture
            .app
            .start_reply_draft(&sent.conversation_id, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let draft = fixture
            .app
            .save_draft(
                &draft.id,
                draft.revision,
                &draft.title,
                "What are you changing?",
            )
            .unwrap();
        let posted = fixture
            .app
            .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let version = fixture
            .app
            .read_conversation(&sent.conversation_id)
            .unwrap()
            .message_version;
        // An explicit Answer action has its own ask lane beside the queued editing worker.
        let side_run = fixture
            .app
            .begin_agent_action(
                &sent.conversation_id,
                &uuid::Uuid::new_v4().to_string(),
                version,
                &posted.message_id,
                crate::agent::AgentActionIntent::Answer,
                None,
            )
            .unwrap()
            .run_id;
        assert!(
            fixture
                .app
                .core
                .reads()
                .unwrap()
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM agent_asks WHERE run_id=?1)",
                    [&side_run],
                    |row| row.get::<_, bool>(0),
                )
                .unwrap(),
            "the answer runs beside the discussion turn"
        );
        fixture.finish_run(&side_run, json!({"write": []}));
        fixture.finish(
            &sent,
            json!({"write": [{"path": DOCUMENT, "text": "{\"hello\": 2}\n"}]}),
        );

        let expected = fixture.app.agent_run_proposal(run_id).unwrap().unwrap();
        assert!(fixture.app.agent_run_proposal(&side_run).unwrap().is_none());
        let completed = fixture.asks();
        assert_eq!(completed[0].turn, ViewerAskTurn::Done);
        assert_eq!(
            completed[0].result.as_ref().unwrap().proposal_id,
            expected.proposal_id,
            "{mode:?}: the later side answer does not hide the turn's change"
        );
    }
}

#[test]
fn a_viewer_follow_up_without_changes_does_not_reuse_an_earlier_result() {
    let fixture = Fixture::new();
    let first = fixture
        .ask(fixture.request("Make it two", ViewerConversation::Continue))
        .unwrap();
    fixture.finish(
        &first,
        json!({"write": [{"path": DOCUMENT, "text": "{\"hello\": 2}\n"}]}),
    );
    let earlier = fixture.asks()[0].result.clone().unwrap();
    assert_eq!(earlier.state, ViewerResultState::Applied);

    let next = fixture
        .ask(fixture.request("Explain the change", ViewerConversation::Continue))
        .unwrap();
    assert_eq!(next.conversation_id, first.conversation_id);
    let cooking = fixture.asks();
    assert_eq!(cooking[0].turn, ViewerAskTurn::Cooking);
    assert!(cooking[0].result.is_none());
    assert_eq!(cooking[0].decisions, ViewerAskDecisions::default());

    fixture.finish(&next, json!({"write": []}));

    let completed = fixture.asks();
    assert_eq!(completed[0].turn, ViewerAskTurn::Done);
    assert!(completed[0].result.is_none());
    assert_eq!(completed[0].decisions, ViewerAskDecisions::default());
    assert_eq!(
        fixture
            .app
            .read_proposal(&earlier.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Accepted,
        "the earlier change remains available in its own review history"
    );
}

#[test]
fn a_stopped_viewer_follow_up_does_not_reuse_an_earlier_result() {
    let fixture = Fixture::new();
    let first = fixture
        .ask(fixture.request("Make it two", ViewerConversation::Continue))
        .unwrap();
    fixture.finish(
        &first,
        json!({"write": [{"path": DOCUMENT, "text": "{\"hello\": 2}\n"}]}),
    );
    assert!(fixture.asks()[0].result.is_some());

    let next = fixture
        .ask(fixture.request("Change it again", ViewerConversation::Continue))
        .unwrap();
    let run_id = match &submitted(&next).action {
        SubmitAction::TurnStarted { run_id } => run_id,
        SubmitAction::Queued { job_id, .. } => job_id,
        action => panic!("the continued request did not start a turn: {action:?}"),
    };
    await_run(&fixture.app, run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    fixture.app.stop_agent(run_id).unwrap();
    assert!(
        fixture
            .app
            .wait_for_agents_to_stop(Duration::from_secs(20))
            .unwrap()
    );

    let stopped = fixture.asks();
    assert_eq!(stopped[0].turn, ViewerAskTurn::Stopped);
    assert!(stopped[0].result.is_none());
    assert_eq!(stopped[0].decisions, ViewerAskDecisions::default());
}

#[test]
fn an_undone_viewer_result_still_belongs_to_its_completed_run() {
    let fixture = Fixture::new();
    let sent = fixture
        .ask(fixture.request("Make it two", ViewerConversation::Continue))
        .unwrap();
    fixture.finish(
        &sent,
        json!({"write": [{"path": DOCUMENT, "text": "{\"hello\": 2}\n"}]}),
    );
    let applied = fixture.asks()[0].result.clone().unwrap();

    fixture
        .app
        .undo_turn_change(
            &applied.proposal_id,
            &[],
            &crate::review::UndoChoices::default(),
        )
        .unwrap();

    let undone = fixture.asks();
    assert_eq!(undone[0].turn, ViewerAskTurn::Done);
    let result = undone[0].result.as_ref().unwrap();
    assert_eq!(result.proposal_id, applied.proposal_id);
    assert_eq!(result.state, ViewerResultState::Undone);
    assert_eq!(undone[0].decisions, ViewerAskDecisions::default());
}

#[test]
fn viewer_context_is_private_and_literal_human_prefixes_are_not_removed() {
    let fixture = Fixture::new();
    let text = "[sel=L17 view=list] are words I chose to write";
    let mut request = fixture.request(text, ViewerConversation::New);
    request.context = Some(ViewerAskContext {
        label: "Item in the stock shelf".into(),
        instructions: "Private camera context: {\"sel\":\"L17\",\"view\":\"walk\"}".into(),
    });
    let sent = fixture.ask(request.clone()).unwrap();
    let messages = fixture.app.list_messages(&sent.conversation_id, 0).unwrap();
    let message = &messages[0];
    assert_eq!(message.body, text);
    assert_eq!(
        message.viewer_contexts,
        vec![crate::ViewerContextLabel {
            label: "Item in the stock shelf".into(),
            relative_path: DOCUMENT.into()
        }]
    );
    assert!(message.html.contains("are words I chose to write"));
    let visible = serde_json::to_string(message).unwrap();
    assert!(!visible.contains("Private camera context"));
    assert!(!visible.contains("source_revision"));
    let stored = ask_context::list(
        &*fixture.app.core.reads().unwrap(),
        crate::attachments::Holder::Message(&message.id),
    )
    .unwrap();
    assert_eq!(
        stored[0].instructions.as_deref(),
        request
            .context
            .as_ref()
            .map(|context| context.instructions.as_str())
    );
    fixture.finish(&sent, json!({"write": []}));
}

#[test]
fn invalid_or_oversized_private_viewer_context_is_refused_without_a_draft() {
    let fixture = Fixture::new();
    for context in [
        ViewerAskContext {
            label: " ".into(),
            instructions: "Position".into(),
        },
        ViewerAskContext {
            label: "Item".into(),
            instructions: " ".into(),
        },
        ViewerAskContext {
            label: "x".repeat(161),
            instructions: "Position".into(),
        },
        ViewerAskContext {
            label: "Item".into(),
            instructions: "x".repeat(16 * 1024 + 1),
        },
    ] {
        let mut request = fixture.request("Move it", ViewerConversation::Continue);
        request.context = Some(context);
        assert!(matches!(
            fixture.ask(request),
            Err(WorkbenchError::InvalidInput(_) | WorkbenchError::Limit(_))
        ));
    }
    assert!(fixture.unposted_drafts().is_empty());
    assert!(fixture.asks().is_empty());
}

#[test]
fn a_viewer_draft_retains_its_context_without_posting_and_replays_edited_words() {
    let fixture = Fixture::without_agent();
    let request = fixture.viewer_draft_request();
    let draft = fixture.app.start_viewer_draft(request.clone()).unwrap();
    assert!(draft.body.is_empty());
    assert!(draft.conversation_id.is_none());
    assert_eq!(draft.composer_preferences.to, ComposerRecipient::OwnAgent);
    assert_eq!(draft.viewer_contexts[0].label, "Selected value");
    let anchor = fixture
        .app
        .read_discussion_anchor(&draft.id, None)
        .unwrap()
        .unwrap();
    assert_eq!(anchor.original.selected_source(), "\"hello\"");
    let saved = fixture
        .app
        .save_draft(&draft.id, draft.revision, "", "Move it beside the window")
        .unwrap();
    std::fs::write(
        fixture.root.join("project/specs/model").join(DOCUMENT),
        "{\"different\": 1}\n",
    )
    .unwrap();
    fixture.app.set_plugin_enabled(PLUGIN, false).unwrap();
    assert_eq!(
        fixture.app.start_viewer_draft(request.clone()).unwrap(),
        saved
    );
    let mut changed = request;
    changed.context.as_mut().unwrap().instructions = "Different context".into();
    assert!(matches!(
        fixture.app.start_viewer_draft(changed),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(fixture.asks().is_empty());
    let runs: i64 = fixture
        .app
        .core
        .reads()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM agent_runs", [], |row| row.get(0))
        .unwrap();
    assert_eq!(runs, 0);
}

#[test]
fn legacy_viewer_drafts_require_context_and_cannot_replay_as_private() {
    let fixture = Fixture::without_agent();
    let mut wire = serde_json::to_value(fixture.viewer_draft_request()).unwrap();
    wire.as_object_mut().unwrap().remove("owner_only");
    wire.as_object_mut().unwrap().remove("reviewed_body");
    let mut request = serde_json::from_value::<ViewerDraftRequest>(wire.clone()).unwrap();
    assert!(!request.owner_only);
    wire.as_object_mut().unwrap().remove("context");
    assert!(serde_json::from_value::<ViewerDraftRequest>(wire).is_err());

    let draft = fixture.app.start_viewer_draft(request.clone()).unwrap();
    assert_eq!(draft.visibility, DiscussionVisibility::Everyone);
    request.owner_only = true;
    request.reviewed_body = Some("Private question".into());
    assert!(matches!(
        fixture.app.start_viewer_draft(request),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(fixture.app.read_draft(&draft.id).unwrap(), draft);
}

fn share_specification(fixture: &Fixture) {
    use crate::collaboration::hosting::{GeneralAccess, ShareOptions};
    use crate::collaboration::identity::DeviceIdentity;
    use crate::collaboration::pairing::JoinMode;
    let app = &fixture.app;
    app.set_collaboration_enabled(true).unwrap();
    app.core.shares.use_for_tests(DeviceIdentity::ephemeral());
    app.share_specification(
        &fixture.specification_id,
        ShareOptions {
            general_access: GeneralAccess::PeopleWithAccess,
            join_mode: JoinMode::Secured,
            auto_apply: false,
            host_label: "Host".into(),
            include_existing_discussions: true,
        },
    )
    .unwrap();
}

fn reviewed(fixture: &Fixture, private: bool) -> ViewerDraftRequest {
    let mut request = fixture.viewer_draft_request();
    request.reviewed_body = Some("Check the units.".into());
    request.owner_only = private;
    if !private {
        request.context = None;
    }
    request
}

#[test]
fn reviewed_drafts_enforce_recipient_context_and_keep_manual_refinement_compatible() {
    let fixture = Fixture::without_agent();
    let mut missing = fixture.viewer_draft_request();
    missing.context = None;
    let mut private = reviewed(&fixture, true);
    let mut group = reviewed(&fixture, false);
    group.context = private.context.take();
    let mut unreviewed = fixture.viewer_draft_request();
    unreviewed.owner_only = true;
    for invalid in [missing, private, group, unreviewed] {
        assert!(matches!(
            fixture.app.start_viewer_draft(invalid),
            Err(WorkbenchError::InvalidInput(_))
        ));
    }
    for body in [
        " ".to_owned(),
        "text\0".to_owned(),
        "x".repeat(16 * 1024 + 1),
    ] {
        let mut invalid = reviewed(&fixture, true);
        invalid.reviewed_body = Some(body);
        assert!(fixture.app.start_viewer_draft(invalid).is_err());
    }
    assert!(fixture.unposted_drafts().is_empty());
    let manual = fixture
        .app
        .start_viewer_draft(fixture.viewer_draft_request())
        .unwrap();
    assert!(manual.body.is_empty());
    let replacement = fixture
        .app
        .start_viewer_draft(fixture.viewer_draft_request())
        .unwrap();
    assert_eq!(fixture.unposted_drafts(), [replacement.id]);
    assert!(fixture.app.read_draft(&manual.id).is_err());
}

#[test]
fn a_cancelled_empty_comment_frees_its_place_but_a_saved_comment_stays() {
    let fixture = Fixture::without_agent();
    let app = &fixture.app;
    let open = || {
        app.start_discussion_draft(
            &fixture.specification_id,
            &uuid::Uuid::new_v4().to_string(),
            DOCUMENT,
            &fixture.revision(),
            Utf16Range::new(1, 8),
        )
        .unwrap()
    };
    let cancelled = open();
    app.release_empty_inline_draft(&cancelled.id, cancelled.revision + 1)
        .unwrap();
    assert_eq!(app.read_draft(&cancelled.id).unwrap(), cancelled);
    app.release_empty_inline_draft(&cancelled.id, cancelled.revision)
        .unwrap();
    assert!(app.read_draft(&cancelled.id).is_err());
    let reviewed = app.start_viewer_draft(reviewed(&fixture, true)).unwrap();
    app.release_empty_inline_draft(&reviewed.id, reviewed.revision)
        .unwrap();
    assert_eq!(app.read_draft(&reviewed.id).unwrap(), reviewed);
}

#[test]
fn discarding_a_reviewed_question_releases_its_slot_and_protects_newer_edits() {
    let fixture = Fixture::without_agent();
    let app = &fixture.app;
    let first = app.start_viewer_draft(reviewed(&fixture, true)).unwrap();
    let saved = app.save_draft(&first.id, first.revision, "", "").unwrap();
    assert!(!saved.viewer_contexts.is_empty());
    app.release_empty_inline_draft(&first.id, saved.revision)
        .unwrap();
    assert!(app.discard_inline_draft(&first.id, first.revision).is_err());
    assert_eq!(app.read_draft(&saved.id).unwrap(), saved);
    let next = reviewed(&fixture, true);
    assert!(app.start_viewer_draft(next.clone()).is_err());
    app.discard_inline_draft(&saved.id, saved.revision).unwrap();
    assert!(app.is_draft_deleted(&saved.id).unwrap());
    assert!(
        app.save_draft(&saved.id, saved.revision, "", "Late words")
            .is_err()
    );
    assert_eq!(
        app.start_viewer_draft(next.clone()).unwrap().id,
        next.draft_id
    );
}

#[test]
fn a_reviewed_private_question_cannot_be_made_public_in_another_window() {
    let fixture = Fixture::with_viewer("private_state = true\n");
    let app = &fixture.app;
    let original = app.start_viewer_draft(reviewed(&fixture, true)).unwrap();
    share_specification(&fixture);
    let edited = app
        .save_draft(&original.id, original.revision, "", "Changed wording")
        .unwrap();
    assert!(matches!(
        app.set_draft_visibility(&original.id, DiscussionVisibility::Everyone),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert_eq!(app.read_draft(&original.id).unwrap(), edited);
    assert_eq!(edited.visibility, DiscussionVisibility::OnlyMe);
}

#[test]
fn a_manual_refinement_can_still_change_its_audience_after_an_edit() {
    let fixture = Fixture::without_agent();
    share_specification(&fixture);
    let app = &fixture.app;
    let manual = app
        .start_viewer_draft(fixture.viewer_draft_request())
        .unwrap();
    let private = app
        .set_draft_visibility(&manual.id, DiscussionVisibility::OnlyMe)
        .unwrap();
    app.save_draft(&private.id, private.revision, "", "A question")
        .unwrap();
    let shared = app
        .set_draft_visibility(&manual.id, DiscussionVisibility::Everyone)
        .unwrap();
    assert_eq!(shared.visibility, DiscussionVisibility::Everyone);
}

#[test]
fn reviewed_questions_preserve_live_and_saved_composers_in_other_windows() {
    let fixture = Fixture::without_agent();
    let app = &fixture.app;
    let other = app
        .start_discussion_draft(
            &fixture.specification_id,
            &uuid::Uuid::new_v4().to_string(),
            DOCUMENT,
            &fixture.revision(),
            Utf16Range::new(1, 8),
        )
        .unwrap();
    let attempted = reviewed(&fixture, true);
    assert!(matches!(
        app.start_viewer_draft(attempted.clone()),
        Err(WorkbenchError::Conflict(_))
    ));
    // The previous window can still flush its in-flight text using the original version.
    let saved = app
        .save_draft(&other.id, other.revision, "", "Discussion excerpt")
        .unwrap();
    app.release_empty_inline_draft(&other.id, other.revision)
        .unwrap();
    assert!(matches!(
        app.start_viewer_draft(attempted.clone()),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(app.read_draft(&saved.id).unwrap(), saved);
    let posted = app
        .submit_message(&saved.id, saved.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    assert!(app.discard_inline_draft(&saved.id, saved.revision).is_err());
    let side = app
        .start_side_chat_draft(
            &posted.conversation_id,
            &posted.message_id,
            "Discussion excerpt",
        )
        .unwrap();
    let side = app
        .save_draft(&side.id, side.revision, "", "My notes")
        .unwrap();
    assert!(matches!(
        app.start_viewer_draft(attempted),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(app.read_draft(&side.id).unwrap(), side);
    app.discard_inline_draft(&side.id, side.revision).unwrap();
    assert!(app.is_draft_deleted(&side.id).unwrap());
}

#[test]
fn a_reviewed_question_is_saved_with_its_selection_and_retries_preserve_edits() {
    let fixture = Fixture::with_viewer("private_state = true\n");
    let app = &fixture.app;
    let request = reviewed(&fixture, true);
    let draft = app.start_viewer_draft(request.clone()).unwrap();
    assert_eq!(draft.visibility, DiscussionVisibility::OnlyMe);
    assert_eq!(draft.composer_preferences.to, ComposerRecipient::OwnAgent);
    assert_eq!(draft.body, "/ask Check the units.");
    assert_eq!(draft.viewer_contexts.len(), 1);
    assert_eq!(app.read_draft(&draft.id).unwrap(), draft);
    let changed = app
        .save_draft(&draft.id, draft.revision, "", "My own wording")
        .unwrap();
    assert_eq!(app.start_viewer_draft(request.clone()).unwrap(), changed);
    let mut different = request;
    different.reviewed_body = Some("Different text".into());
    assert!(matches!(
        app.start_viewer_draft(different),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(app.read_draft(&draft.id).unwrap(), changed);
    assert!(fixture.asks().is_empty());
}

fn joined_commenter() -> Fixture {
    use crate::collaboration::{protocol::scalar::WireUuid, share::LinkTarget};

    let fixture = Fixture::with_viewer("private_state = true\n");
    let target = LinkTarget {
        session: WireUuid(uuid::Uuid::new_v4()),
        epoch: WireUuid(uuid::Uuid::new_v4()),
        member: WireUuid(uuid::Uuid::new_v4()),
        host_pin: "a".repeat(64),
        host_name: "Host".into(),
        data_address: "127.0.0.1:1".parse().unwrap(),
        role: "commenter".into(),
    };
    let writer = fixture.app.writer().unwrap();
    writer
        .store
        .connection
        .execute(
            "INSERT INTO replica_bindings(specification_id,project_id,session,link_target,host_label,role,state)
             SELECT id,project_id,?2,?3,'Host','commenter','active' FROM specifications WHERE id=?1",
            params![
                fixture.specification_id,
                target.session.to_string(),
                serde_json::to_string(&target).unwrap()
            ],
        )
        .unwrap();
    drop(writer);
    fixture
}

#[test]
fn a_reviewed_group_draft_rechecks_the_role_after_preview() {
    let fixture = joined_commenter();
    let app = &fixture.app;
    let request = reviewed(&fixture, false);
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE replica_bindings SET role='viewer' WHERE specification_id=?1",
            [&fixture.specification_id],
        )
        .unwrap();
    assert!(matches!(
        app.start_viewer_draft(request.clone()),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(app.read_draft(&request.draft_id).is_err());
    assert!(fixture.unposted_drafts().is_empty());

    let private = app.start_viewer_draft(reviewed(&fixture, true)).unwrap();
    assert_eq!(private.visibility, DiscussionVisibility::OnlyMe);
    assert_eq!(private.composer_preferences.to, ComposerRecipient::OwnAgent);
}

#[test]
fn a_reviewed_group_draft_requires_a_replica_that_still_submits() {
    let fixture = joined_commenter();
    let app = &fixture.app;
    let request = reviewed(&fixture, false);
    let set_state = |state: &str| {
        app.writer()
            .unwrap()
            .store
            .connection
            .execute(
                "UPDATE replica_bindings SET state=?2 WHERE specification_id=?1",
                params![fixture.specification_id, state],
            )
            .unwrap();
    };
    for state in ["left", "ended"] {
        set_state(state);
        assert!(matches!(
            app.start_viewer_draft(request.clone()),
            Err(WorkbenchError::Conflict(_))
        ));
        assert!(fixture.unposted_drafts().is_empty());
    }
    set_state("paused");
    let draft = app.start_viewer_draft(request).unwrap();
    assert_eq!(draft.visibility, DiscussionVisibility::Everyone);
    assert_eq!(draft.composer_preferences.to, ComposerRecipient::Chat);
    assert_eq!(draft.body, "Check the units.");
    assert!(draft.viewer_contexts.is_empty());
}

#[test]
fn two_reviewed_group_messages_cannot_replace_each_other_or_reveal_private_context() {
    let fixture = Fixture::with_viewer("private_state = true\n");
    let app = &fixture.app;
    let first = reviewed(&fixture, false);
    assert!(matches!(
        app.start_viewer_draft(first.clone()),
        Err(WorkbenchError::Conflict(_))
    ));
    share_specification(&fixture);
    let second = reviewed(&fixture, false);
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| app.start_viewer_draft(first));
        let b = scope.spawn(|| app.start_viewer_draft(second));
        (a.join().unwrap(), b.join().unwrap())
    });
    let saved = match (a, b) {
        (Ok(saved), Err(WorkbenchError::Conflict(_)))
        | (Err(WorkbenchError::Conflict(_)), Ok(saved)) => saved,
        _ => panic!("one composer must win and the other must report a conflict"),
    };
    assert_eq!(saved.visibility, DiscussionVisibility::Everyone);
    assert_eq!(saved.composer_preferences.to, ComposerRecipient::Chat);
    assert_eq!(saved.body, "Check the units.");
    assert!(saved.viewer_contexts.is_empty());
    assert!(saved.conversation_id.is_none());
    assert!(
        app.read_discussion_anchor(&saved.id, None)
            .unwrap()
            .is_some()
    );
    assert_eq!(fixture.unposted_drafts(), [saved.id]);
    app.stop_sharing(&fixture.specification_id).unwrap();
}

#[test]
fn an_owner_only_viewer_draft_stays_private_when_published_before_sharing() {
    use crate::conversations::DiscussionAudience;

    let fixture = Fixture::with_viewer("private_state = true\n");
    let app = &fixture.app;
    let request = reviewed(&fixture, true);
    let draft = app.start_viewer_draft(request.clone()).unwrap();
    assert_eq!(draft.visibility, DiscussionVisibility::OnlyMe);
    assert_eq!(draft.composer_preferences.to, ComposerRecipient::OwnAgent);
    assert_eq!(app.read_draft(&draft.id).unwrap(), draft);
    assert!(
        !app.composer_state_for_draft(&draft.id)
            .unwrap()
            .offers_visibility_choice
    );
    let saved = app
        .save_draft(&draft.id, draft.revision, "", "Review my private answer")
        .unwrap();
    assert_eq!(app.start_viewer_draft(request.clone()).unwrap(), saved);
    let posted = app
        .submit_message(&saved.id, saved.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let conversation = app.read_conversation(&posted.conversation_id).unwrap();
    assert_eq!(conversation.visibility, DiscussionVisibility::OnlyMe);
    let messages = app.list_messages(&conversation.id, 0).unwrap();
    assert_eq!(messages[0].body, saved.body);
    assert_eq!(messages[0].viewer_contexts, draft.viewer_contexts);
    let context = ask_context::list(
        &*app.core.reads().unwrap(),
        crate::attachments::Holder::Message(&posted.message_id),
    )
    .unwrap();
    assert_eq!(
        context[0].instructions.as_ref(),
        Some(&request.context.as_ref().unwrap().instructions)
    );
    assert_eq!(context[0].source_revision, request.expected_revision);

    // Include existing discussions in a loopback share, then inspect what members can read.
    share_specification(&fixture);
    assert_eq!(
        app.composer_state(&conversation.id).unwrap().audience,
        DiscussionAudience::Solo
    );
    let (events, disclosed): (i64, i64) = app
        .core
        .reads()
        .unwrap()
        .query_row(
            "SELECT COUNT(*), COUNT(*) FILTER (WHERE instr(record, ?1) OR instr(record, ?2))
             FROM share_events",
            params![conversation.id, saved.body],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert!(events > 0);
    assert_eq!(disclosed, 0);
    app.stop_sharing(&fixture.specification_id).unwrap();
}

#[test]
fn a_private_state_viewer_cannot_submit_in_the_background_or_discard_a_draft() {
    let fixture = Fixture::with_viewer("private_state = true\n");
    fixture.configure_agent();
    let draft = fixture
        .app
        .start_viewer_draft(reviewed(&fixture, true))
        .unwrap();
    let saved = fixture
        .app
        .save_draft(&draft.id, draft.revision, "", "Still reviewing")
        .unwrap();
    let mut direct = fixture.request("Send now", ViewerConversation::New);
    direct.submission_id = draft.id;
    assert!(matches!(
        fixture.ask(direct),
        Err(WorkbenchError::InvalidInput(message)) if message.contains("review")
    ));
    assert_eq!(fixture.app.read_draft(&saved.id).unwrap(), saved);
    let empty = fixture.empty_document_request("Send now", ViewerConversation::Continue);
    assert!(matches!(
        fixture.ask(empty),
        Err(WorkbenchError::InvalidInput(message)) if message.contains("review")
    ));
    assert_eq!(fixture.unposted_drafts(), [saved.id]);
    assert!(fixture.asks().is_empty());
}

#[test]
fn a_viewer_draft_refuses_stale_source_or_another_viewer_without_retaining_a_draft() {
    let fixture = Fixture::without_agent();
    let mut request = fixture.viewer_draft_request();
    request.expected_revision = "0".repeat(64);
    assert!(matches!(
        fixture.app.start_viewer_draft(request),
        Err(WorkbenchError::Conflict(_))
    ));
    let mut request = fixture.viewer_draft_request();
    request.plugin_id = "another-viewer".into();
    assert!(matches!(
        fixture.app.start_viewer_draft(request),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(fixture.unposted_drafts().is_empty());
}

#[test]
fn a_viewer_draft_rolls_back_its_anchor_and_draft_when_context_cannot_be_attached() {
    let fixture = Fixture::without_agent();
    let request = fixture.viewer_draft_request();
    fixture.app.writer().unwrap().store.connection.execute_batch("CREATE TRIGGER refuse_viewer_draft_context BEFORE INSERT ON draft_viewer_contexts BEGIN SELECT RAISE(ABORT,'injected context failure'); END;").unwrap();
    assert!(fixture.app.start_viewer_draft(request.clone()).is_err());
    assert!(fixture.app.read_draft(&request.draft_id).is_err());
    assert!(fixture.unposted_drafts().is_empty());
    let state = fixture.app.writer().unwrap();
    assert!(!state.transient_drafts.contains_key(&request.draft_id));
    let anchors: i64 = state
        .store
        .connection
        .query_row(
            "SELECT COUNT(*) FROM discussion_anchors WHERE draft_id=?1",
            [&request.draft_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(anchors, 0);
    state
        .store
        .connection
        .execute_batch("DROP TRIGGER refuse_viewer_draft_context;")
        .unwrap();
    drop(state);
    assert!(
        fixture
            .app
            .start_viewer_draft(request)
            .unwrap()
            .body
            .is_empty()
    );
}

#[test]
fn a_viewer_context_keeps_large_initial_selections_within_the_existing_anchor_limit() {
    let fixture = Fixture::new();
    let source = format!("{{\"large\":\"{}\"}}\n", "x".repeat(8 * 1024));
    std::fs::write(
        fixture.root.join("project/specs/model").join(DOCUMENT),
        &source,
    )
    .unwrap();
    let mut request = fixture.request("Inspect the whole model", ViewerConversation::New);
    request.selection.start_utf16 = 0;
    request.selection.end_utf16 = source.encode_utf16().count() as u64;
    let sent = fixture.ask(request).unwrap();
    let contexts = ask_context::list(
        &*fixture.app.core.reads().unwrap(),
        crate::attachments::Holder::Message(&submitted(&sent).message_id),
    )
    .unwrap();
    let ask_context::ViewerSourceSelection::Passage { quote, .. } = &contexts[0].selection else {
        panic!("selected source was lost");
    };
    assert_eq!(quote, &source);
    fixture.finish(&sent, json!({"write": []}));
}

#[test]
fn a_resolved_discussion_is_not_continued_and_a_replay_returns_the_receipt() {
    let fixture = Fixture::new();
    let request = fixture.request("Make it two", ViewerConversation::Continue);
    let first = fixture.ask(request.clone()).unwrap();
    assert_eq!(fixture.ask(request).unwrap(), first, "the same submission");
    fixture.finish(&first, json!({"write": []}));
    let conversation = fixture
        .app
        .read_conversation(&first.conversation_id)
        .unwrap();
    fixture
        .app
        .set_conversation_resolved(
            &first.conversation_id,
            conversation.message_version,
            conversation.resolution_version,
            true,
        )
        .unwrap();
    assert!(
        fixture.asks().is_empty(),
        "a resolved discussion is not listed"
    );
    let next = fixture
        .ask(fixture.request("Again", ViewerConversation::Continue))
        .unwrap();
    assert!(!next.continued);
    assert_ne!(next.conversation_id, first.conversation_id);
}

#[test]
fn a_viewer_follow_up_keeps_its_selected_passage_and_delivers_once_after_the_running_turn() {
    for mode in [EditingMode::ParallelSessions, EditingMode::SingleWorker] {
        let fixture = Fixture::new();
        if mode == EditingMode::SingleWorker {
            let activity = fixture
                .app
                .editing_activity(&fixture.specification_id)
                .unwrap();
            fixture
                .app
                .select_editing_mode(&fixture.specification_id, mode, activity.revision)
                .unwrap();
        }
        let first = fixture
            .ask(fixture.request("First request", ViewerConversation::Continue))
            .unwrap();
        let first_run = match &submitted(&first).action {
            SubmitAction::TurnStarted { run_id } => run_id,
            SubmitAction::Queued { job_id, .. } => job_id,
            action => panic!("unexpected first action: {action:?}"),
        };
        await_run(&fixture.app, first_run, |run| {
            run.status == AgentRunStatus::WaitingForAnswers
        });

        let mut request = fixture.request(
            "Make the selected value bigger",
            ViewerConversation::Continue,
        );
        request.context = Some(ViewerAskContext {
            label: "Selected value".into(),
            instructions: "[sel=L17 view=list] Keep its original position.".into(),
        });
        let second = fixture.ask(request.clone()).unwrap();
        assert!(second.continued);
        assert_eq!(second.conversation_id, first.conversation_id);
        let FollowUpReceipt::Queued { follow_up_id, .. } = &second.submission else {
            panic!("the active discussion did not queue the request: {second:?}");
        };
        let follow_ups = fixture.app.list_follow_ups(&first.conversation_id).unwrap();
        assert_eq!(follow_ups.follow_ups.len(), 1);
        assert_eq!(follow_ups.follow_ups[0].id, *follow_up_id);
        let body = &follow_ups.follow_ups[0].body;
        assert_eq!(body, "Make the selected value bigger");
        assert_eq!(
            follow_ups.follow_ups[0].viewer_contexts,
            vec![crate::plugins::ViewerContextLabel {
                label: "Selected value".into(),
                relative_path: DOCUMENT.into()
            }]
        );
        assert!(
            !serde_json::to_string(&follow_ups)
                .unwrap()
                .contains("sel=L17")
        );
        let contexts = ask_context::list(
            &*fixture.app.core.reads().unwrap(),
            crate::attachments::Holder::FollowUp(follow_up_id),
        )
        .unwrap();
        let ask_context::ViewerSourceSelection::Passage {
            quote,
            before,
            after,
        } = &contexts[0].selection
        else {
            panic!("the follow-up lost its passage reference");
        };
        assert_eq!(contexts[0].relative_path, DOCUMENT);
        assert_eq!(quote, "\"hello\"");
        assert_eq!(before, "{");
        assert_eq!(after, ": 1}\n");
        assert_eq!(fixture.asks()[0].turn, ViewerAskTurn::Cooking);
        assert!(fixture.unposted_drafts().is_empty());

        // A retry replays its acknowledgement before reading the new source; its selected quote
        // and context remain those of the displayed revision rather than new offsets.
        std::fs::write(
            fixture.root.join("project/specs/model").join(DOCUMENT),
            "{\"different\": 10}\n",
        )
        .unwrap();
        assert_eq!(fixture.ask(request.clone()).unwrap(), second);
        let mut changed = request.clone();
        changed.context.as_mut().unwrap().instructions = "Other instructions".into();
        assert!(matches!(
            fixture.ask(changed),
            Err(WorkbenchError::InvalidInput(_))
        ));
        let mut stale = request.clone();
        stale.submission_id = uuid::Uuid::new_v4().to_string();
        assert!(matches!(
            fixture.ask(stale),
            Err(WorkbenchError::Conflict(_))
        ));
        assert_eq!(
            fixture
                .app
                .list_follow_ups(&first.conversation_id)
                .unwrap()
                .follow_ups,
            follow_ups.follow_ups
        );

        fixture.finish_run(first_run, json!({"write": []}));
        let deadline = Instant::now() + Duration::from_secs(20);
        let next = loop {
            let runs = fixture.app.list_agent_runs(&first.conversation_id).unwrap();
            if let Some(run) = runs.into_iter().find(|run| run.run_id != *first_run) {
                break run;
            }
            assert!(Instant::now() < deadline, "follow-up was never delivered");
            std::thread::sleep(Duration::from_millis(5));
        };
        await_run(&fixture.app, &next.run_id, |run| {
            run.status == AgentRunStatus::WaitingForAnswers
        });
        // Ordinary fake-provider turns do not write a provider turn-context file. The run's
        // durable admission retains the exact messages and private context actually captured.
        let captured_input: String = fixture
            .app
            .core
            .reads()
            .unwrap()
            .query_row(
                "SELECT input FROM agent_admissions WHERE run_id=?1",
                [&next.run_id],
                |row| row.get(0),
            )
            .unwrap();
        let captured_input: Value = serde_json::from_str(&captured_input).unwrap();
        let selected = captured_input["manifest"]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|message| message["body"] == "Make the selected value bigger")
            .unwrap();
        assert_eq!(
            selected["viewer_contexts"][0]["instructions"],
            "[sel=L17 view=list] Keep its original position."
        );
        assert_eq!(
            selected["viewer_contexts"][0]["selection"]["quote"],
            "\"hello\""
        );
        fixture.finish_run(&next.run_id, json!({"write": []}));
        assert!(
            fixture
                .app
                .wait_for_agents_to_stop(Duration::from_secs(20))
                .unwrap()
        );
        assert!(
            fixture
                .app
                .list_follow_ups(&first.conversation_id)
                .unwrap()
                .follow_ups
                .is_empty()
        );
        let messages = fixture
            .app
            .list_messages(&first.conversation_id, 0)
            .unwrap();
        assert_eq!(
            messages
                .iter()
                .filter(|message| message.body.starts_with("Make the selected value bigger"))
                .count(),
            1
        );
        assert_eq!(fixture.ask(request).unwrap(), second);
        assert_eq!(
            fixture
                .app
                .list_agent_runs(&first.conversation_id)
                .unwrap()
                .len(),
            2
        );
    }
}

#[test]
fn a_viewer_follow_up_can_be_edited_or_removed_without_running_it() {
    let fixture = Fixture::new();
    let first = fixture
        .ask(fixture.request("First request", ViewerConversation::Continue))
        .unwrap();
    let SubmitAction::TurnStarted { run_id } = &submitted(&first).action else {
        panic!("first request did not start");
    };
    await_run(&fixture.app, run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let edit = fixture
        .ask(fixture.request("Edit this request", ViewerConversation::Continue))
        .unwrap();
    let remove = fixture
        .ask(fixture.request("Remove this request", ViewerConversation::Continue))
        .unwrap();
    let follow_ups = fixture
        .app
        .list_follow_ups(&first.conversation_id)
        .unwrap()
        .follow_ups;
    assert_eq!(follow_ups.len(), 2);
    let draft = fixture
        .app
        .start_reply_draft(&first.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let restored = fixture
        .app
        .edit_follow_up(
            &follow_ups[0].id,
            follow_ups[0].version,
            &draft.id,
            draft.revision,
        )
        .unwrap();
    assert_eq!(restored.body, follow_ups[0].body);
    assert_eq!(restored.viewer_contexts, follow_ups[0].viewer_contexts);
    let saved = fixture
        .app
        .save_draft(
            &restored.id,
            restored.revision,
            &restored.title,
            "A revised request",
        )
        .unwrap();
    assert_eq!(saved.viewer_contexts, restored.viewer_contexts);
    let saved = fixture
        .app
        .edit_follow_up(
            &follow_ups[1].id,
            follow_ups[1].version,
            &saved.id,
            saved.revision,
        )
        .unwrap();
    assert_eq!(saved.viewer_contexts.len(), 2);
    let requeued = fixture
        .app
        .queue_follow_up(crate::agent::FollowUpRequest {
            draft_id: saved.id,
            draft_revision: saved.revision,
            submission_id: uuid::Uuid::new_v4().to_string(),
            content_digest: "revised-viewer-request".into(),
            answer_only: false,
            choice: None,
            steer: false,
        })
        .unwrap();
    assert!(matches!(requeued, FollowUpReceipt::Queued { .. }));
    let revised = fixture
        .app
        .list_follow_ups(&first.conversation_id)
        .unwrap()
        .follow_ups;
    assert_eq!(revised.len(), 1);
    assert_eq!(revised[0].viewer_contexts.len(), 2);
    fixture
        .app
        .remove_follow_up(&revised[0].id, revised[0].version)
        .unwrap();
    assert!(
        fixture
            .app
            .list_follow_ups(&first.conversation_id)
            .unwrap()
            .follow_ups
            .is_empty()
    );
    fixture.finish(&first, json!({"write": []}));
    assert_eq!(
        fixture
            .app
            .list_agent_runs(&first.conversation_id)
            .unwrap()
            .len(),
        1
    );
    let messages = fixture
        .app
        .list_messages(&first.conversation_id, 0)
        .unwrap();
    assert!(
        !messages
            .iter()
            .any(|message| message.body.starts_with("Edit this request")
                || message.body.starts_with("Remove this request"))
    );
    assert!(matches!(edit.submission, FollowUpReceipt::Queued { .. }));
    assert!(matches!(remove.submission, FollowUpReceipt::Queued { .. }));
}

#[test]
fn taking_back_a_waiting_viewer_job_keeps_its_private_context() {
    let fixture = Fixture::new();
    let activity = fixture
        .app
        .editing_activity(&fixture.specification_id)
        .unwrap();
    fixture
        .app
        .select_editing_mode(
            &fixture.specification_id,
            EditingMode::SingleWorker,
            activity.revision,
        )
        .unwrap();
    let activity = fixture
        .app
        .editing_activity(&fixture.specification_id)
        .unwrap();
    fixture
        .app
        .pause_editing_queue(&fixture.specification_id, activity.revision)
        .unwrap();
    let mut request = fixture.request("Move the item", ViewerConversation::New);
    request.context = Some(ViewerAskContext {
        label: "Item".into(),
        instructions: "[sel=L17 view=list]".into(),
    });
    let sent = fixture.ask(request).unwrap();
    let activity = fixture
        .app
        .editing_activity(&fixture.specification_id)
        .unwrap();
    let job = &activity.jobs[0];
    let draft = fixture
        .app
        .start_reply_draft(&sent.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let restored = fixture
        .app
        .take_back_queued_edit(&job.job_id, job.version, &draft.id, draft.revision)
        .unwrap();
    assert_eq!(restored.body, "Move the item");
    assert_eq!(restored.viewer_contexts[0].label, "Item");
    let contexts = ask_context::list(
        &*fixture.app.core.reads().unwrap(),
        crate::attachments::Holder::Draft {
            draft_id: &restored.id,
            revision: restored.revision,
        },
    )
    .unwrap();
    assert_eq!(
        contexts[0].instructions.as_deref(),
        Some("[sel=L17 view=list]")
    );
    assert!(
        fixture
            .app
            .list_messages(&sent.conversation_id, 0)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_viewer_ask_is_refused_for_another_revision_viewer_or_blank_text() {
    let fixture = Fixture::new();
    let mut stale = fixture.request("Make it two", ViewerConversation::New);
    stale.expected_revision = "0".repeat(64);
    assert!(matches!(
        fixture.ask(stale),
        Err(WorkbenchError::Conflict(_))
    ));
    let mut other = fixture.request("Make it two", ViewerConversation::New);
    other.plugin_id = "other-viewer".into();
    assert!(matches!(
        fixture.ask(other),
        Err(WorkbenchError::Conflict(_))
    ));
    let blank = fixture.request("  ", ViewerConversation::New);
    assert!(matches!(
        fixture.ask(blank),
        Err(WorkbenchError::InvalidInput(_))
    ));
    let long = fixture.request(
        &"x".repeat(MAXIMUM_ASK_CHARACTERS + 1),
        ViewerConversation::New,
    );
    assert!(matches!(fixture.ask(long), Err(WorkbenchError::Limit(_))));
    assert!(fixture.asks().is_empty());
}

#[test]
fn a_refused_ask_leaves_no_draft_and_its_retry_is_sent() {
    let fixture = Fixture::without_agent();
    let request = fixture.request("Make it two", ViewerConversation::Continue);

    let error = fixture.ask(request.clone()).unwrap_err();

    assert!(matches!(error, WorkbenchError::Unavailable(_)), "{error:?}");
    assert!(fixture.unposted_drafts().is_empty());
    assert!(fixture.app.read_draft(&request.submission_id).is_err());
    assert!(fixture.asks().is_empty());
    // The id was not retired: the same request is sent once an agent is configured.
    fixture.configure_agent();
    let sent = fixture.ask(request).unwrap();
    assert!(!sent.continued);
    assert!(fixture.unposted_drafts().is_empty());
}

#[test]
fn two_continue_asks_at_once_share_one_discussion() {
    let fixture = Fixture::new();
    let requests = [
        fixture.request("Make it two", ViewerConversation::Continue),
        fixture.request("And bigger", ViewerConversation::Continue),
    ];
    let barrier = std::sync::Barrier::new(requests.len());

    let results: Vec<_> = std::thread::scope(|scope| {
        let workers: Vec<_> = requests
            .iter()
            .map(|request| {
                let (fixture, barrier) = (&fixture, &barrier);
                scope.spawn(move || {
                    barrier.wait();
                    fixture.ask(request.clone())
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect()
    });

    let listed = fixture.asks();
    assert_eq!(listed.len(), 1, "{listed:?}");
    for result in &results {
        if let Ok(receipt) = result {
            assert_eq!(receipt.conversation_id, listed[0].conversation_id);
        }
    }
    assert!(results.iter().any(Result::is_ok), "{results:?}");
    assert!(fixture.unposted_drafts().is_empty());
}

#[test]
fn a_deleted_discussion_is_forgotten_with_its_deletion() {
    let fixture = Fixture::new();
    let first = fixture
        .ask(fixture.request("Make it two", ViewerConversation::New))
        .unwrap();
    fixture.finish(&first, json!({"write": []}));
    assert!(fixture.remembers(&first.conversation_id));
    assert_eq!(fixture.asks()[0].decisions, ViewerAskDecisions::default());

    let preview = fixture
        .app
        .preview_discussion_deletion(&first.conversation_id)
        .unwrap();
    fixture
        .app
        .delete_discussion(&first.conversation_id, &preview.revision_token)
        .unwrap();

    assert!(!fixture.remembers(&first.conversation_id));
    assert!(fixture.asks().is_empty());
    let next = fixture
        .ask(fixture.request("Again", ViewerConversation::Continue))
        .unwrap();
    assert!(!next.continued);
    assert_ne!(next.conversation_id, first.conversation_id);
}

#[test]
fn the_core_says_which_decisions_a_change_allows() {
    let result = |state, other_files| ViewerAskResult {
        proposal_id: "p".into(),
        state,
        other_files,
    };
    let of = |state, other_files| ViewerAskDecisions::of(Some(&result(state, other_files)));
    assert_eq!(
        of(ViewerResultState::Ready, false),
        ViewerAskDecisions {
            keep: true,
            discard: true,
            undo: None
        }
    );
    // A change of other files is kept from its review in the discussion.
    assert_eq!(
        of(ViewerResultState::Ready, true),
        ViewerAskDecisions {
            keep: false,
            discard: true,
            undo: None
        }
    );
    assert_eq!(
        of(ViewerResultState::Applied, false).undo,
        Some(ViewerUndo::UndoTurn)
    );
    assert_eq!(
        of(ViewerResultState::Kept, true).undo,
        Some(ViewerUndo::Revert)
    );
    for state in [ViewerResultState::Discarded, ViewerResultState::Undone] {
        assert_eq!(of(state, false), ViewerAskDecisions::default());
    }
    assert_eq!(ViewerAskDecisions::of(None), ViewerAskDecisions::default());
}

#[test]
fn a_pending_viewer_submission_is_separate_from_the_global_composer() {
    let fixture = Fixture::without_agent();
    let owner = DiscussionOwner::specification(&fixture.specification_id);
    let request = fixture.empty_document_request("Viewer input", ViewerConversation::New);
    let context = ViewerRequestContext::new(
        PLUGIN,
        EMPTY_DOCUMENT,
        &request.expected_revision,
        ask_context::ViewerSourceSelection::Document,
        None,
    )
    .unwrap();
    let pending = fixture
        .app
        .prepare_viewer_chat_draft(&owner, &request.submission_id, &context)
        .unwrap();
    assert_eq!(pending.viewer_contexts, vec![context.summary()]);
    let global = fixture
        .app
        .start_chat_draft(&owner, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    assert_ne!(global.id, pending.id);
    let global = fixture
        .app
        .save_draft(&global.id, global.revision, "", "Typed by the person")
        .unwrap();
    assert!(fixture.ask(request).is_err());
    assert!(fixture.app.read_draft(&pending.id).is_err());
    assert_eq!(
        fixture
            .app
            .start_chat_draft(&owner, &uuid::Uuid::new_v4().to_string())
            .unwrap(),
        global
    );
}

#[test]
fn an_ask_on_an_empty_document_is_about_the_document_and_an_empty_range_elsewhere_is_refused() {
    let fixture = Fixture::new();

    let first = fixture
        .ask(fixture.empty_document_request("Make this flat", ViewerConversation::New))
        .unwrap();

    assert!(!first.continued);
    // No passage to anchor on: a specification discussion that names the document.
    let conversation = fixture
        .app
        .read_conversation(&first.conversation_id)
        .unwrap();
    assert_eq!(
        conversation.scope,
        crate::conversations::DiscussionScope::Global
    );
    assert_eq!(fixture.posted_body(&first), "Make this flat");
    let listed = fixture
        .app
        .viewer_asks(&fixture.specification_id, EMPTY_DOCUMENT, PLUGIN)
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].conversation_id, first.conversation_id);

    fixture.finish(&first, json!({"write": []}));
    let next = fixture
        .ask(fixture.empty_document_request("And a balcony", ViewerConversation::Continue))
        .unwrap();
    assert!(next.continued);
    assert_eq!(next.conversation_id, first.conversation_id);
    assert_eq!(fixture.posted_body(&next), "And a balcony");

    // A document with text keeps the rule: an empty range is no passage.
    let mut empty_range = fixture.request("Make it two", ViewerConversation::New);
    empty_range.selection.start_utf16 = 0;
    empty_range.selection.end_utf16 = 0;
    assert!(matches!(
        fixture.ask(empty_range),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(fixture.asks().is_empty());
    assert!(fixture.unposted_drafts().is_empty());
}
