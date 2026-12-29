//! A side chat's agent context start (SPEC-033 REQ-255, ADR-001) with the fake provider: the
//! fork when the parent is eligible, the transcript start for each reason, a rejected and a bad
//! fork, a parent turn racing the fork, the parent's unchanged binding, and Start new session.
use super::*;
use crate::agent::{AgentActionIntent, AgentAnswer, AgentRunStatus, ModelRef, providers::fake};
use crate::conversations::{DiscussionOwner, Submission};
use crate::preferences::InlineChatDefaults;
use crate::{Workbench, WorkbenchError};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn fake_model() -> ModelRef {
    ModelRef {
        provider: ProviderKind::Fake,
        model_id: fake::MODEL.into(),
    }
}

/// A specification with a posted parent discussion, run by the fake provider; the workbench is
/// dropped before the directory is removed.
struct Fixture {
    root: PathBuf,
    app: Option<Workbench>,
    specification_id: String,
    parent: Submission,
}

impl Fixture {
    fn new() -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-spec-side-chat-start-{}", id()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::write(root.join("spec/README.md"), "# Side chats\n").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let specification_id = app
            .open_specification(root.join("spec").to_str().unwrap())
            .unwrap()
            .id;
        app.save_provider_program(
            ProviderKind::Codex,
            crate::agent::ProviderProgram {
                enabled: true,
                executable_path: Some(crate::test_support::absolute(
                    "/missing/peer-spec-fake-provider-codex",
                )),
            },
        )
        .unwrap();
        app.configure_agent(InlineChatDefaults {
            model: fake_model(),
            reasoning_effort: "standard".into(),
        })
        .unwrap();
        let draft = app
            .start_chat_draft(&DiscussionOwner::specification(&specification_id), &id())
            .unwrap();
        let parent = post(
            &app,
            &draft.id,
            draft.revision,
            "Parent question about scope",
        );
        Self {
            root,
            app: Some(app),
            specification_id,
            parent,
        }
    }

    fn app(&self) -> &Workbench {
        self.app.as_ref().unwrap()
    }

    fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.root.join("state/workbench.sqlite")).unwrap()
    }

    /// Binds the parent's open context to the provider thread `thread` of `provider` under
    /// containment policy `policy_version`, as a completed turn leaves it.
    fn bind_parent(&self, thread: &str, provider: &str, policy_version: i64) {
        let context = id();
        let database = self.database();
        database
            .execute(
                "INSERT INTO agent_contexts(conversation_id,context_id,provider_thread_id) VALUES(?1,?2,?3)",
                params![self.parent.conversation_id, context, thread],
            )
            .unwrap();
        database
            .execute(
                "INSERT INTO agent_continuity(context_id,provider_thread_id,boundary,pending_run_id,sent_messages,policy_version,provider)
                 VALUES(?1,?2,'{}',NULL,'[]',?3,?4)",
                params![context, thread, policy_version, provider],
            )
            .unwrap();
    }

    /// Binds the parent's context to a forkable fake thread `thread`.
    fn bind_forkable_parent(&self, thread: &str) {
        self.bind_parent(thread, "fake", crate::agent::CONTAINMENT_POLICY_VERSION);
    }

    /// Everything stored about the parent's agent context and its binding.
    fn parent_rows(&self) -> Vec<String> {
        let database = self.database();
        let mut statement = database
            .prepare(
                "SELECT json_array(a.context_id,a.provider_thread_id,a.closed_reason,c.provider_thread_id,
                     c.boundary,c.pending_run_id,c.sent_messages,c.policy_version,c.provider,c.delivered)
                 FROM agent_contexts a LEFT JOIN agent_continuity c ON c.context_id=a.context_id
                 WHERE a.conversation_id=?1",
            )
            .unwrap();
        statement
            .query_map([&self.parent.conversation_id], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// Posts a side chat of the parent message.
    fn side_chat(&self) -> Submission {
        let draft = self
            .app()
            .start_side_chat_draft(
                &self.parent.conversation_id,
                &self.parent.message_id,
                "the scope excerpt",
            )
            .unwrap();
        post(
            self.app(),
            &draft.id,
            draft.revision,
            "What does the excerpt mean?",
        )
    }

    /// The recorded start of the side chat `conversation_id`.
    fn recorded(&self, conversation_id: &str) -> (Option<String>, Option<String>) {
        self.database()
            .query_row(
                "SELECT context_start,context_start_reason FROM side_chats WHERE conversation_id=?1",
                [conversation_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    }

    /// The provider thread the side chat's open context is bound to.
    fn side_chat_thread(&self, conversation_id: &str) -> Option<String> {
        self.database()
            .query_row(
                "SELECT provider_thread_id FROM agent_contexts WHERE conversation_id=?1 AND closed_reason IS NULL",
                [conversation_id],
                |row| row.get(0),
            )
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        drop(self.app.take());
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn post(app: &Workbench, draft_id: &str, revision: i64, body: &str) -> Submission {
    let saved = app.save_draft(draft_id, revision, "Scope", body).unwrap();
    app.submit_message(&saved.id, saved.revision, &id())
        .unwrap()
}

/// Admits an Answer turn of the discussion of `submission`, triggered by its message.
fn begin(app: &Workbench, submission: &Submission) -> Result<AgentRun, WorkbenchError> {
    let version = app
        .read_conversation(&submission.conversation_id)
        .unwrap()
        .message_version;
    app.begin_agent_action(
        &submission.conversation_id,
        &id(),
        version,
        &submission.message_id,
        AgentActionIntent::Answer,
        None,
    )
}

/// Polls the run until `ready`.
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

/// Waits for the fake's question of `run_id`, answers it and waits for the run to end.
fn answer_and_finish(app: &Workbench, run_id: &str) -> AgentRun {
    let waiting = await_run(app, run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let request = waiting.question_request.unwrap().request_id;
    let draft = app.read_agent_question_draft(run_id, &request).unwrap();
    let draft = app
        .save_agent_question_draft(
            run_id,
            &request,
            draft.revision,
            vec![AgentAnswer {
                question_id: fake::QUESTION.into(),
                answers: vec!["README".into()],
            }],
        )
        .unwrap();
    app.answer_agent_questions(run_id, &request, draft.revision)
        .unwrap();
    await_run(app, run_id, |run| !run.status.is_active())
}

/// Runs one Answer turn of `submission`'s discussion to its end.
fn run_turn(app: &Workbench, submission: &Submission) -> AgentRun {
    let run = begin(app, submission).unwrap();
    answer_and_finish(app, &run.run_id)
}

/// The names of the context entries the turn of `run_id` sent.
fn entries(app: &Workbench, run_id: &str) -> Vec<String> {
    app.agent_run_input(run_id)
        .unwrap()
        .expect("the turn recorded its input")
        .entries
        .into_iter()
        .map(|entry| entry.name)
        .collect()
}

fn completed(run: &AgentRun) {
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
}

/// REQ-255.1, .2, .4, .5, .7: an eligible parent session is forked; the fork is bound to the
/// side chat's own context, the parent's messages are captured but not sent, the preamble and
/// excerpt are, and the evidence says forked. The parent's rows are unchanged.
#[test]
fn side_chat_start_forks_the_parent_session_when_eligible() {
    let fixture = Fixture::new();
    let app = fixture.app();
    fixture.bind_forkable_parent("parent-thread-eligible");
    let before = fixture.parent_rows();
    let side_chat = fixture.side_chat();
    let run = run_turn(app, &side_chat);
    completed(&run);

    assert_eq!(
        fixture.recorded(&side_chat.conversation_id),
        (Some("forked".into()), None)
    );
    let thread = fixture
        .side_chat_thread(&side_chat.conversation_id)
        .unwrap();
    assert!(thread.starts_with("fake-fork-"), "{thread}");
    let sent = entries(app, &run.run_id);
    assert!(sent.contains(&"peerspec_side_chat".into()), "{sent:?}");
    assert!(
        sent.contains(&"peerspec_side_chat_excerpt".into()),
        "{sent:?}"
    );
    assert!(
        !sent.contains(&"peerspec_parent_discussion".into()),
        "{sent:?}"
    );
    let input = app.agent_run_input(&run.run_id).unwrap().unwrap();
    let preamble = input
        .entries
        .iter()
        .find(|entry| entry.name == "peerspec_side_chat")
        .and_then(|entry| entry.text.clone())
        .unwrap();
    assert!(preamble.contains("side chat"), "{preamble}");
    assert!(preamble.contains("your user"), "{preamble}");
    let working_directory = crate::platform::canonicalize(&fixture.root.join("spec")).unwrap();
    assert!(
        preamble.contains(working_directory.to_str().unwrap()),
        "{preamble}"
    );
    let excerpt = app
        .agent_run_input_entry(&run.run_id, "peerspec_side_chat_excerpt")
        .unwrap();
    assert!(excerpt.contains("the scope excerpt"), "{excerpt}");
    // Captured at admission even though the fork does not send it.
    let captured: String = fixture
        .database()
        .query_row(
            "SELECT input FROM agent_admissions WHERE run_id=?1",
            [&run.run_id],
            |row| row.get(0),
        )
        .unwrap();
    assert!(captured.contains("Parent question about scope"));
    assert_eq!(fixture.parent_rows(), before);
}

/// REQ-255.3, .4: an explicit rejection before any response starts from the transcript in the
/// same turn: the parent's messages are sent and the evidence says rejected.
#[test]
fn side_chat_start_rejected_fork_sends_the_transcript() {
    let fixture = Fixture::new();
    let app = fixture.app();
    fixture.bind_forkable_parent("parent-thread-rejecting");
    fake::set_fork_mode(
        "parent-thread-rejecting",
        fake::ForkMode::RejectBeforeResponse,
    );
    let before = fixture.parent_rows();
    let side_chat = fixture.side_chat();
    let run = run_turn(app, &side_chat);
    completed(&run);

    assert_eq!(
        fixture.recorded(&side_chat.conversation_id),
        (Some("transcript".into()), Some("rejected".into()))
    );
    let parent = app
        .agent_run_input_entry(&run.run_id, "peerspec_parent_discussion")
        .unwrap();
    assert!(parent.contains("Parent question about scope"), "{parent}");
    assert!(entries(app, &run.run_id).contains(&"peerspec_side_chat".into()));
    assert_eq!(fixture.side_chat_thread(&side_chat.conversation_id), None);
    assert_eq!(fixture.parent_rows(), before);
}

/// REQ-255.4: a fork response that fails verification refuses the context; it never falls back,
/// records no start and leaves the parent unchanged.
#[test]
fn side_chat_start_refuses_a_bad_fork_response() {
    let fixture = Fixture::new();
    let app = fixture.app();
    fixture.bind_forkable_parent("parent-thread-bad");
    fake::set_fork_mode("parent-thread-bad", fake::ForkMode::BadResponse);
    let before = fixture.parent_rows();
    let side_chat = fixture.side_chat();
    let run = run_turn(app, &side_chat);

    assert_eq!(run.status, AgentRunStatus::Failed);
    assert!(run.context_refused);
    assert_eq!(fixture.recorded(&side_chat.conversation_id), (None, None));
    assert!(app.agent_run_input(&run.run_id).unwrap().is_none());
    assert_eq!(fixture.parent_rows(), before);
}

/// The transcript start of a side chat run with the fake when the parent is not eligible.
fn assert_not_eligible(fixture: &Fixture, side_chat: &Submission, run: &AgentRun) {
    completed(run);
    assert_eq!(
        fixture.recorded(&side_chat.conversation_id),
        (Some("transcript".into()), Some("not_eligible".into()))
    );
    let parent = fixture
        .app()
        .agent_run_input_entry(&run.run_id, "peerspec_parent_discussion")
        .unwrap();
    assert!(parent.contains("Parent question about scope"), "{parent}");
}

/// REQ-255.1, .3: a parent without a session starts the side chat from the transcript.
#[test]
fn side_chat_start_without_a_parent_session_sends_the_transcript() {
    let fixture = Fixture::new();
    let side_chat = fixture.side_chat();
    let run = run_turn(fixture.app(), &side_chat);
    assert_not_eligible(&fixture, &side_chat, &run);
}

/// REQ-255.1: a parent session of another provider is not forked.
#[test]
fn side_chat_start_with_another_provider_sends_the_transcript() {
    let fixture = Fixture::new();
    fixture.bind_parent(
        "codex-parent-thread",
        "codex",
        crate::agent::CONTAINMENT_POLICY_VERSION,
    );
    let before = fixture.parent_rows();
    let side_chat = fixture.side_chat();
    let run = run_turn(fixture.app(), &side_chat);
    assert_not_eligible(&fixture, &side_chat, &run);
    assert_eq!(fixture.parent_rows(), before);
}

/// REQ-255.1: a parent session under another containment policy version is not forked.
#[test]
fn side_chat_start_under_another_policy_version_sends_the_transcript() {
    let fixture = Fixture::new();
    fixture.bind_parent(
        "old-policy-thread",
        "fake",
        crate::agent::CONTAINMENT_POLICY_VERSION - 1,
    );
    let side_chat = fixture.side_chat();
    let run = run_turn(fixture.app(), &side_chat);
    assert_not_eligible(&fixture, &side_chat, &run);
}

/// REQ-255.1, .9: in One session mode the side chat is an ordinary discussion of the
/// specification: its turn gets the parent's messages and the preamble, never a fork.
#[test]
fn side_chat_start_in_one_session_mode_sends_the_transcript() {
    let fixture = Fixture::new();
    fixture.bind_forkable_parent("one-session-thread");
    let side_chat = fixture.side_chat();
    fixture
        .database()
        .execute(
            "UPDATE editing_specs SET selected_mode='SingleWorker',effective_mode='SingleWorker' WHERE specification_id=?1",
            [&fixture.specification_id],
        )
        .unwrap();
    let run = run_turn(fixture.app(), &side_chat);
    assert_not_eligible(&fixture, &side_chat, &run);
    assert!(entries(fixture.app(), &run.run_id).contains(&"peerspec_side_chat".into()));
}

/// REQ-255.1: a parent whose turn is reserved is not forked.
#[test]
fn side_chat_start_while_the_parent_is_busy_sends_the_transcript() {
    let fixture = Fixture::new();
    let app = fixture.app();
    fixture.bind_forkable_parent("busy-parent-thread");
    let side_chat = fixture.side_chat();
    let parent_run = begin(app, &fixture.parent).unwrap();
    await_run(app, &parent_run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    // Admission freezes the transcript start while the parent holds the specification. Its
    // provider can begin once the parent releases the in-place turn.
    let side_run = begin(app, &side_chat).unwrap();
    completed(&answer_and_finish(app, &parent_run.run_id));
    let run = answer_and_finish(app, &side_run.run_id);
    assert_not_eligible(&fixture, &side_chat, &run);
}

/// REQ-255.2, D15: a parent turn that starts between the side chat's admission and its fork
/// request is admitted alongside it. Their in-place work runs in order and the parent's binding is unchanged.
#[test]
fn side_chat_start_a_parent_turn_racing_the_fork_leaves_the_parent_unchanged() {
    let fixture = Fixture::new();
    let app = fixture.app();
    fixture.bind_forkable_parent("racing-parent-thread");
    let before = fixture.parent_rows();
    let side_chat = fixture.side_chat();
    // The fake forks after its question, so the parent turn starts before the fork request.
    let side_run = begin(app, &side_chat).unwrap();
    await_run(app, &side_run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let parent_run = begin(app, &fixture.parent).unwrap();
    assert!(parent_run.status.is_active());
    // The waiting parent holds a reservation at fork time, but cannot enter the same real
    // specification folder until the side chat releases its snapshot.
    completed(&answer_and_finish(app, &side_run.run_id));
    completed(&answer_and_finish(app, &parent_run.run_id));
    assert_eq!(
        fixture.recorded(&side_chat.conversation_id),
        (Some("forked".into()), None)
    );
    assert_eq!(fixture.parent_rows(), before);
}

/// REQ-255.7: an ask beside the side chat's first turn starts a context of its own; ending first,
/// it never records how the side chat's context started, so the first turn's fork is the record.
#[test]
fn side_chat_start_an_ask_beside_the_first_turn_records_nothing() {
    let fixture = Fixture::new();
    let app = fixture.app();
    fixture.bind_forkable_parent("ask-beside-parent-thread");
    let side_chat = fixture.side_chat();
    // An edit request, since an ask runs only beside a turn that is not an answer.
    let version = app
        .read_conversation(&side_chat.conversation_id)
        .unwrap()
        .message_version;
    let side_run = app
        .begin_agent_action(
            &side_chat.conversation_id,
            &id(),
            version,
            &side_chat.message_id,
            AgentActionIntent::RequestEdit,
            None,
        )
        .unwrap();
    await_run(app, &side_run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let draft = app
        .start_reply_draft(&side_chat.conversation_id, &id())
        .unwrap();
    let asked = post(app, &draft.id, draft.revision, "And beside the turn?");
    let ask_run = begin(app, &asked).unwrap();
    completed(&answer_and_finish(app, &ask_run.run_id));
    assert!(asks::is_ask(&fixture.database(), &ask_run.run_id).unwrap());
    assert_eq!(fixture.recorded(&side_chat.conversation_id), (None, None));
    answer_and_finish(app, &side_run.run_id);
    assert_eq!(
        fixture.recorded(&side_chat.conversation_id),
        (Some("forked".into()), None)
    );
}

/// REQ-255.8: Start new session on a forked side chat starts a transcript-fed session that
/// includes the parent's messages again; the first start stays on record.
#[test]
fn side_chat_start_new_session_after_a_fork_sends_the_transcript() {
    let fixture = Fixture::new();
    let app = fixture.app();
    fixture.bind_forkable_parent("reset-parent-thread");
    let side_chat = fixture.side_chat();
    completed(&run_turn(app, &side_chat));
    app.reset_agent_context(&side_chat.conversation_id).unwrap();
    let run = run_turn(app, &side_chat);
    completed(&run);
    let parent = app
        .agent_run_input_entry(&run.run_id, "peerspec_parent_discussion")
        .unwrap();
    assert!(parent.contains("Parent question about scope"), "{parent}");
    assert_eq!(
        fixture.recorded(&side_chat.conversation_id),
        (Some("forked".into()), None)
    );
}

/// REQ-255.1: a provider that cannot fork gives the transcript start with reason not supported,
/// before any other condition; the provider table says who forks.
#[test]
fn side_chat_start_without_fork_support_is_not_supported() {
    let fixture = Fixture::new();
    let app = fixture.app();
    fixture.bind_forkable_parent("unsupported-parent-thread");
    let side_chat = fixture.side_chat();
    let state = app.writer().unwrap();
    let connection = &state.store.connection;
    let (link, started) =
        crate::conversations::side_chats::for_agent(connection, &side_chat.conversation_id)
            .unwrap()
            .unwrap();
    let decided = |fork, turn, provider| {
        decide(
            connection,
            &app.agents.compactions,
            &side_chat.conversation_id,
            &link,
            started,
            turn,
            fork,
            provider,
        )
        .unwrap()
    };
    assert_eq!(
        decided(
            Capability::Unavailable,
            SideChatTurn::Discussion,
            ProviderKind::OpenCode
        ),
        SideChatStart::Transcript {
            reason: TranscriptReason::NotSupported
        }
    );
    assert_eq!(
        decided(
            Capability::Available,
            SideChatTurn::Discussion,
            ProviderKind::Fake
        ),
        SideChatStart::Fork(SessionFork {
            parent_thread_id: "unsupported-parent-thread".into(),
            after_run: None,
        })
    );
    for turn in [SideChatTurn::Ask, SideChatTurn::Worker] {
        assert_eq!(
            decided(Capability::Available, turn, ProviderKind::Fake),
            SideChatStart::Transcript {
                reason: TranscriptReason::NotEligible
            }
        );
    }
    assert_eq!(
        ProviderKind::OpenCode.fork_session(None),
        Capability::Unavailable
    );
    assert_eq!(
        ProviderKind::ClaudeCode.fork_session(None),
        Capability::Available
    );
    assert_eq!(
        ProviderKind::Codex.fork_session(Some(true)),
        Capability::Available
    );
    assert_eq!(
        ProviderKind::Codex.fork_session(None),
        Capability::Available
    );
    assert_eq!(
        ProviderKind::Codex.fork_session(Some(false)),
        Capability::Unavailable
    );
    assert_eq!(ProviderKind::Fake.fork_session(None), Capability::Available);
}
