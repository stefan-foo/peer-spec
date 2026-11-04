//! Viewer asks: a viewer's request starts or continues the viewer's discussion of a document,
//! applied directly, and the viewer's discussions report their turns, changes and decisions. A
//! refused request leaves no draft, two requests at once share one discussion and a deleted
//! discussion is forgotten. Runs use the
//! test-only fake provider, which asks a question and takes its answer as an edit script.
use super::*;
use crate::ProjectTrust;
use crate::agent::{AgentAnswer, AgentRun, AgentRunStatus, ModelRef, ProviderKind, SubmitAction};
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
        Self::with_agent(true)
    }

    /// No default model is configured, so every request's turn is refused at admission.
    fn without_agent() -> Self {
        Self::with_agent(false)
    }

    fn with_agent(configured: bool) -> Self {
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
        let manifest = manifest_text(PLUGIN, "Hello viewer", "1.0.0", ".hello.json");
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
        let fixture = Self {
            root,
            app,
            specification_id,
        };
        if configured {
            fixture.configure_agent();
        }
        fixture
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
        }
    }

    /// A request about the empty document as a whole: the empty range at its start.
    fn empty_document_request(&self, text: &str, conversation: ViewerConversation) -> ViewerAskRequest {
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
                [&receipt.submission.message_id],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn ask(&self, request: ViewerAskRequest) -> Result<ViewerAskReceipt, WorkbenchError> {
        self.app.ask_from_viewer(request, &Cancellation::new())
    }

    fn asks(&self) -> Vec<ViewerAsk> {
        self.app
            .viewer_asks(&self.specification_id, DOCUMENT, PLUGIN)
            .unwrap()
    }

    /// Answers the fake's question of the turn `receipt` started with the edit `script` and
    /// waits for every worker to finish.
    fn finish(&self, receipt: &ViewerAskReceipt, script: Value) {
        let SubmitAction::TurnStarted { run_id } = &receipt.submission.action else {
            panic!("no turn started: {receipt:?}");
        };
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
        assert!(
            self.app
                .wait_for_agents_to_stop(Duration::from_secs(20))
                .unwrap()
        );
    }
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
    assert_eq!(
        preferences.specification_changes,
        Some(SpecificationChanges::ApplyDirectly)
    );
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
    assert_eq!(listed, [separate.conversation_id.clone(), first.conversation_id]);
}

#[test]
fn a_resolved_discussion_is_not_continued_and_a_replay_returns_the_receipt() {
    let fixture = Fixture::new();
    let request = fixture.request("Make it two", ViewerConversation::Continue);
    let first = fixture.ask(request.clone()).unwrap();
    assert_eq!(fixture.ask(request).unwrap(), first, "the same submission");
    fixture.finish(&first, json!({"write": []}));
    let conversation = fixture.app.read_conversation(&first.conversation_id).unwrap();
    fixture
        .app
        .set_conversation_resolved(
            &first.conversation_id,
            conversation.message_version,
            conversation.resolution_version,
            true,
        )
        .unwrap();
    assert!(fixture.asks().is_empty(), "a resolved discussion is not listed");
    let next = fixture
        .ask(fixture.request("Again", ViewerConversation::Continue))
        .unwrap();
    assert!(!next.continued);
    assert_ne!(next.conversation_id, first.conversation_id);
}

#[test]
fn a_viewer_ask_is_refused_for_another_revision_viewer_or_blank_text() {
    let fixture = Fixture::new();
    let mut stale = fixture.request("Make it two", ViewerConversation::New);
    stale.expected_revision = "0".repeat(64);
    assert!(matches!(fixture.ask(stale), Err(WorkbenchError::Conflict(_))));
    let mut other = fixture.request("Make it two", ViewerConversation::New);
    other.plugin_id = "other-viewer".into();
    assert!(matches!(fixture.ask(other), Err(WorkbenchError::Conflict(_))));
    let blank = fixture.request("  ", ViewerConversation::New);
    assert!(matches!(fixture.ask(blank), Err(WorkbenchError::InvalidInput(_))));
    let long = fixture.request(&"x".repeat(MAXIMUM_ASK_CHARACTERS + 1), ViewerConversation::New);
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
    assert_eq!(of(ViewerResultState::Kept, true).undo, Some(ViewerUndo::Revert));
    for state in [ViewerResultState::Discarded, ViewerResultState::Undone] {
        assert_eq!(of(state, false), ViewerAskDecisions::default());
    }
    assert_eq!(ViewerAskDecisions::of(None), ViewerAskDecisions::default());
}

#[test]
fn an_ask_on_an_empty_document_is_about_the_document_and_an_empty_range_elsewhere_is_refused() {
    let fixture = Fixture::new();
    let reference = "[#empty.hello.json](peer-ref:file/empty.hello.json)";

    let first = fixture
        .ask(fixture.empty_document_request("Make this flat", ViewerConversation::New))
        .unwrap();

    assert!(!first.continued);
    // No passage to anchor on: a specification discussion that names the document.
    let conversation = fixture.app.read_conversation(&first.conversation_id).unwrap();
    assert_eq!(conversation.scope, crate::conversations::DiscussionScope::Global);
    assert_eq!(fixture.posted_body(&first), format!("Make this flat\n\n{reference}"));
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
    assert_eq!(fixture.posted_body(&next), format!("And a balcony\n\n{reference}"));

    // A document with text keeps the rule: an empty range is no passage.
    let mut empty_range = fixture.request("Make it two", ViewerConversation::New);
    empty_range.selection.start_utf16 = 0;
    empty_range.selection.end_utf16 = 0;
    assert!(matches!(fixture.ask(empty_range), Err(WorkbenchError::InvalidInput(_))));
    assert!(fixture.asks().is_empty());
    assert!(fixture.unposted_drafts().is_empty());
}
