//! Forks with the fake provider: what a fork copies and keeps, how its first turn continues the
//! session that wrote the answer, and when it starts from the transcript instead.
use super::*;
use crate::Workbench;
use crate::agent::providers::fake::{self, ForkMode};
use crate::agent::{
    AgentActionIntent, AgentAnswer, AgentRun, AgentRunStatus, ModelRef, ProviderKind,
};
use crate::conversations::{
    Actor, DiscussionFilter, DiscussionOwner, DiscussionSort, DiscussionVisibility,
};
use crate::preferences::InlineChatDefaults;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// A specification with one discussion of two answered questions, the workbench dropped before
/// the directory is removed.
struct Fixture {
    root: PathBuf,
    app: Option<Workbench>,
    source: String,
    first: AgentRun,
    second: AgentRun,
}

impl Fixture {
    fn new() -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-spec-fork-start-{}", id()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::write(root.join("spec/README.md"), "# Forks\n").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let specification_id = app
            .open_specification(root.join("spec").to_str().unwrap())
            .unwrap()
            .id;
        app.configure_agent(InlineChatDefaults {
            model: ModelRef {
                provider: ProviderKind::Fake,
                model_id: fake::MODEL.into(),
            },
            reasoning_effort: "standard".into(),
        })
        .unwrap();
        let draft = app
            .start_chat_draft(&DiscussionOwner::specification(&specification_id), &id())
            .unwrap();
        let source = post(&app, &draft, "First question");
        let first = finish(&app, &begin(&app, &source));
        ask(&app, &source, "Second question");
        let second = finish(&app, &begin(&app, &source));
        Self {
            root,
            app: Some(app),
            source,
            first,
            second,
        }
    }

    fn app(&self) -> &Workbench {
        self.app.as_ref().unwrap()
    }

    fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.root.join("state/workbench.sqlite")).unwrap()
    }

    /// Binds the source's context to `thread`, which received every message a person posted.
    fn bind(&self, thread: &str) {
        let received: Vec<(String, i64)> = messages(self.app(), &self.source)
            .into_iter()
            .filter(|(author, ..)| *author == Actor::LocalHuman)
            .map(|(_, id, _)| (id, 1))
            .collect();
        self.database()
            .execute(
                "INSERT INTO agent_continuity(context_id,provider_thread_id,boundary,sent_messages,policy_version,provider)
                 VALUES(?1,?2,'{}',?3,?4,'fake')",
                params![
                    self.first.context_id,
                    thread,
                    serde_json::to_string(&received).unwrap(),
                    policy::CONTAINMENT_POLICY_VERSION
                ],
            )
            .unwrap();
    }

    /// How the first context of the fork `conversation_id` started.
    fn recorded(&self, conversation_id: &str) -> (Option<String>, Option<String>) {
        self.database()
            .query_row(
                "SELECT context_start,context_start_reason FROM discussion_forks WHERE conversation_id=?1",
                [conversation_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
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

/// Posts `body` from `draft`; returns the discussion.
fn post(app: &Workbench, draft: &crate::conversations::Draft, body: &str) -> String {
    let saved = app
        .save_draft(&draft.id, draft.revision, "Scope", body)
        .unwrap();
    app.submit_message(&saved.id, saved.revision, &id())
        .unwrap()
        .conversation_id
}

fn ask(app: &Workbench, conversation_id: &str, body: &str) {
    let draft = app.start_reply_draft(conversation_id, &id()).unwrap();
    assert_eq!(post(app, &draft, body), conversation_id);
}

/// Starts an Answer turn on the discussion's latest message of the person.
fn begin(app: &Workbench, conversation_id: &str) -> String {
    let trigger = app.latest_human_message(conversation_id).unwrap().unwrap();
    app.begin_agent_action(
        conversation_id,
        &id(),
        app.read_conversation(conversation_id)
            .unwrap()
            .message_version,
        &trigger.id,
        AgentActionIntent::Answer,
        None,
    )
    .unwrap()
    .run_id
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

/// Answers the fake's question of `run_id` and waits for its answer.
fn finish(app: &Workbench, run_id: &str) -> AgentRun {
    let run = end(app, run_id);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    run
}

/// Answers the fake's question of `run_id` and waits for the end of the turn.
fn end(app: &Workbench, run_id: &str) -> AgentRun {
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

/// Every message of the discussion as (author, id, text), oldest first.
fn messages(app: &Workbench, conversation_id: &str) -> Vec<(Actor, String, String)> {
    app.list_messages(conversation_id, 0)
        .unwrap()
        .into_iter()
        .map(|message| (message.author, message.id, message.body))
        .collect()
}

fn texts(app: &Workbench, conversation_id: &str) -> Vec<String> {
    messages(app, conversation_id)
        .into_iter()
        .map(|(_, _, body)| body)
        .collect()
}

/// The text of the entry `name` the turn of `run` sent, if it sent one.
fn entry(app: &Workbench, run: &AgentRun, name: &str) -> Option<String> {
    let input = app.agent_run_input(&run.run_id).unwrap().unwrap();
    let entry = input.entries.into_iter().find(|entry| entry.name == name)?;
    // A message list names its text; PeerSpec's own notes carry it.
    Some(
        entry
            .text
            .unwrap_or_else(|| app.agent_run_input_entry(&run.run_id, name).unwrap()),
    )
}

#[test]
fn a_fork_copies_up_to_the_answer_and_leaves_the_source_as_it_was() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let source = texts(app, &fixture.source);
    let fork = app
        .fork_discussion(&fixture.source, &fixture.first.run_id)
        .unwrap();
    assert_ne!(fork.conversation_id, fixture.source);
    assert_eq!(texts(app, &fork.conversation_id), source[..2]);
    assert_eq!(texts(app, &fixture.source), source);
    assert_eq!(fork.draft.body, "");

    let snapshot = app.conversation_snapshot(&fork.conversation_id).unwrap();
    let copies = messages(app, &fork.conversation_id);
    let origin = snapshot.forked_from.unwrap();
    assert_eq!(origin.conversation_id, fixture.source);
    assert_eq!(origin.last_message_id, copies[1].1);
    assert_eq!(snapshot.editable_message_id, None);
    assert_ne!(
        copies[1].1, fixture.first.run_id,
        "a copy is its own message"
    );

    // Deleting the source leaves the fork whole.
    let preview = app.preview_discussion_deletion(&fixture.source).unwrap();
    app.delete_discussion(&fixture.source, &preview.revision_token)
        .unwrap();
    assert_eq!(texts(app, &fork.conversation_id), source[..2]);
    let snapshot = app.conversation_snapshot(&fork.conversation_id).unwrap();
    assert_eq!(snapshot.forked_from.unwrap().title, None);
}

#[test]
fn a_new_fork_is_listed_with_the_time_it_was_made() {
    let fixture = Fixture::new();
    let app = fixture.app();
    fixture
        .database()
        .execute(
            "UPDATE message_versions SET recorded_at='2020-01-01T00:00:00.000Z'",
            [],
        )
        .unwrap();
    let fork = app
        .fork_discussion(&fixture.source, &fixture.first.run_id)
        .unwrap();
    let specification_id = fork.draft.specification_id.clone().unwrap();
    let page = app
        .discussion_summaries(
            &specification_id,
            None,
            DiscussionFilter::Open,
            DiscussionSort::LatestActivity,
            None,
        )
        .unwrap();
    let activity = |id: &str| {
        let row = page.items.iter().find(|row| row.id == id).unwrap();
        row.last_activity_at.clone().unwrap()
    };
    assert_eq!(activity(&fixture.source), "2020-01-01T00:00:00.000Z");
    assert!(activity(&fork.conversation_id).as_str() > "2020-01-01T00:00:00.000Z");
}

#[test]
fn only_an_agents_answer_of_the_discussion_can_be_forked() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let question = messages(app, &fixture.source)[0].1.clone();
    assert!(matches!(
        app.fork_discussion(&fixture.source, &question),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(matches!(
        app.fork_discussion(&fixture.source, &id()),
        Err(WorkbenchError::Unavailable(_))
    ));
    let side = app
        .start_side_chat_draft(&fixture.source, &fixture.first.run_id, "Fake answer")
        .unwrap();
    let side = post(app, &side, "About this part");
    let answer = finish(app, &begin(app, &side));
    assert!(matches!(
        app.fork_discussion(&side, &answer.run_id),
        Err(WorkbenchError::InvalidInput(_))
    ));
}

#[test]
fn a_fork_continues_the_session_that_wrote_the_answer_cut_after_it() {
    let fixture = Fixture::new();
    let app = fixture.app();
    fixture.bind("fork-source-thread");
    let fork = app
        .fork_discussion(&fixture.source, &fixture.first.run_id)
        .unwrap()
        .conversation_id;
    ask(app, &fork, "Another direction");
    let run = finish(app, &begin(app, &fork));
    assert_eq!(fixture.recorded(&fork), (Some("forked".into()), None));
    let boundary: String = fixture
        .database()
        .query_row(
            "SELECT boundary FROM agent_continuity WHERE context_id=?1",
            [&run.context_id],
            |row| row.get(0),
        )
        .unwrap();
    let boundary: serde_json::Value = serde_json::from_str(&boundary).unwrap();
    assert_eq!(boundary["forked_from"], "fork-source-thread");
    assert_eq!(boundary["after_run"], fixture.first.run_id.as_str());
    // The copied session holds every copied message, so none is sent again.
    assert_eq!(entry(app, &run, "peerspec_discussion"), None);
    let preamble = entry(app, &run, "peerspec_fork").unwrap();
    assert!(preamble.contains("forked from another one"), "{preamble}");

    // A fork of the fork goes back to the run that first wrote the answer.
    let copy = messages(app, &fork)[1].1.clone();
    let again = app.fork_discussion(&fork, &copy).unwrap().conversation_id;
    ask(app, &again, "A third direction");
    finish(app, &begin(app, &again));
    assert_eq!(fixture.recorded(&again), (Some("forked".into()), None));

    // The fork's own session holds the messages it copied, also for a fork of its own answer.
    let again = app
        .fork_discussion(&fork, &run.run_id)
        .unwrap()
        .conversation_id;
    ask(app, &again, "A fourth direction");
    let run = finish(app, &begin(app, &again));
    assert_eq!(fixture.recorded(&again), (Some("forked".into()), None));
    let sent = entry(app, &run, "peerspec_discussion").unwrap_or_default();
    assert!(!sent.contains("First question"), "{sent}");
}

#[test]
fn a_fork_whose_source_was_deleted_sends_nothing_its_session_holds() {
    let fixture = Fixture::new();
    let app = fixture.app();
    fixture.bind("deleted-source-thread");
    let fork = app
        .fork_discussion(&fixture.source, &fixture.first.run_id)
        .unwrap()
        .conversation_id;
    let preview = app.preview_discussion_deletion(&fixture.source).unwrap();
    app.delete_discussion(&fixture.source, &preview.revision_token)
        .unwrap();
    ask(app, &fork, "Another direction");
    let run = finish(app, &begin(app, &fork));
    assert_eq!(fixture.recorded(&fork), (Some("forked".into()), None));
    assert_eq!(entry(app, &run, "peerspec_discussion"), None);
}

#[test]
fn a_fork_that_failed_starts_from_the_copied_messages_next_time() {
    let fixture = Fixture::new();
    let app = fixture.app();
    fixture.bind("failing-thread");
    fake::set_fork_mode("failing-thread", ForkMode::BadResponse);
    let fork = app
        .fork_discussion(&fixture.source, &fixture.first.run_id)
        .unwrap()
        .conversation_id;
    ask(app, &fork, "Another direction");
    let failed = end(app, &begin(app, &fork));
    assert_eq!(failed.status, AgentRunStatus::Failed);
    assert_eq!(
        fixture.recorded(&fork),
        (Some("transcript".into()), Some("rejected".into()))
    );
    ask(app, &fork, "Once more");
    let run = finish(app, &begin(app, &fork));
    // An ordinary first turn, which receives the whole discussion.
    let (plan, captured): (Option<String>, i64) = fixture
        .database()
        .query_row(
            "SELECT json_extract(input,'$.manifest.fork'),json_array_length(input,'$.manifest.messages')
             FROM agent_admissions WHERE run_id=?1",
            [&run.run_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((plan, captured), (None, 4));
}

#[test]
fn a_fork_never_shows_its_copies_to_other_people() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let database = fixture.database();
    let visibility = || {
        let fork = app
            .fork_discussion(&fixture.source, &fixture.first.run_id)
            .unwrap();
        app.read_conversation(&fork.conversation_id)
            .unwrap()
            .visibility
    };
    assert_eq!(visibility(), DiscussionVisibility::Everyone);
    let second = messages(app, &fixture.source)[2].1.clone();
    database
        .execute_batch(&format!(
            "INSERT INTO people(id,label,is_self,pin) VALUES('mina','Mina',0,'{}');
             UPDATE messages SET requested_by='mina' WHERE id='{second}';",
            "a".repeat(64)
        ))
        .unwrap();
    assert_eq!(
        visibility(),
        DiscussionVisibility::Everyone,
        "another person's request that is not copied"
    );
    // A paused or ended share can disclose new discussions again.
    database
        .execute(
            "INSERT INTO shares(specification_id,session,epoch,general_access,auto_apply,join_mode,enrollment_port,data_port,started_at_ms,state,disclosed_after_ordinal)
             SELECT specification_id,?1,?2,'people',0,'secured',1,2,0,'ended',0 FROM conversations LIMIT 1",
            [id(), id()],
        )
        .unwrap();
    assert_eq!(visibility(), DiscussionVisibility::OnlyMe);
}

#[test]
fn the_message_box_of_an_inline_fork_can_be_cleared() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let specification_id = fixture.first.specification_id.clone().unwrap();
    let source = "# Forks\n";
    let draft = app
        .start_inline_discussion_draft(
            &specification_id,
            &id(),
            "README.md",
            &crate::files::digest(source.as_bytes()),
            crate::anchors::Utf16Range::new(2, 7),
            crate::anchors::AnchorKind::Passage,
            None,
        )
        .unwrap();
    let inline = post(app, &draft, "About this passage");
    let answer = finish(app, &begin(app, &inline));
    let fork = app.fork_discussion(&inline, &answer.run_id).unwrap();
    let draft = fork.draft;
    let typed = app
        .save_draft(&draft.id, draft.revision, "Scope", "Another direction")
        .unwrap();
    let cleared = app
        .save_draft(&typed.id, typed.revision, "Scope", "")
        .unwrap();
    assert_eq!(cleared.body, "");
    assert!(
        app.read_conversation_anchor(&fork.conversation_id, None)
            .unwrap()
            .is_some()
    );
}

#[test]
fn a_message_posted_while_the_answer_was_written_is_sent_to_the_fork() {
    let fixture = Fixture::new();
    let app = fixture.app();
    ask(app, &fixture.source, "Third question");
    let run_id = begin(app, &fixture.source);
    await_run(app, &run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    ask(app, &fixture.source, "One more thing");
    let third = finish(app, &run_id);
    fixture.bind("late-message-thread");
    let fork = app
        .fork_discussion(&fixture.source, &third.run_id)
        .unwrap()
        .conversation_id;
    ask(app, &fork, "Continue");
    let run = finish(app, &begin(app, &fork));
    let sent = entry(app, &run, "peerspec_discussion").unwrap();
    assert!(sent.contains("One more thing"), "{sent}");
    assert!(!sent.contains("Third question"), "{sent}");

    // Steered into that turn, its session holds the message before the answer.
    let steered = messages(app, &fixture.source)
        .into_iter()
        .find(|(_, _, body)| body == "One more thing")
        .unwrap()
        .1;
    fixture
        .database()
        .execute(
            "INSERT INTO agent_steering(request_id,run_id,message_id,message_version,body,thread_id,turn_id,status)
             VALUES(?1,?2,?3,1,'One more thing','thread','turn','Delivered')",
            params![id(), third.run_id, steered],
        )
        .unwrap();
    let fork = app
        .fork_discussion(&fixture.source, &third.run_id)
        .unwrap()
        .conversation_id;
    ask(app, &fork, "Continue");
    let run = finish(app, &begin(app, &fork));
    let sent = entry(app, &run, "peerspec_discussion").unwrap_or_default();
    assert!(!sent.contains("One more thing"), "{sent}");
}

#[test]
fn a_fork_without_a_session_to_copy_starts_from_the_copied_messages() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let started = |after: &AgentRun| {
        let fork = app
            .fork_discussion(&fixture.source, &after.run_id)
            .unwrap()
            .conversation_id;
        ask(app, &fork, "Another direction");
        let run = finish(app, &begin(app, &fork));
        let sent = entry(app, &run, "peerspec_discussion").unwrap();
        assert!(sent.contains("First question"), "{sent}");
        assert_eq!(entry(app, &run, "peerspec_fork"), None);
        (sent, fixture.recorded(&fork))
    };
    let (sent, recorded) = started(&fixture.first);
    assert!(!sent.contains("Second question"), "{sent}");
    assert_eq!(
        recorded,
        (Some("transcript".into()), Some("not_eligible".into()))
    );
    // The provider can refuse the copy it was asked for.
    fixture.bind("rejecting-thread");
    fake::set_fork_mode("rejecting-thread", ForkMode::RejectBeforeResponse);
    let (sent, recorded) = started(&fixture.second);
    assert!(sent.contains("Second question"), "{sent}");
    assert_eq!(
        recorded,
        (Some("transcript".into()), Some("rejected".into()))
    );
}

#[test]
fn a_provider_that_cannot_cut_a_session_is_known_before_the_turn() {
    use crate::agent::providers::codex::ForkSupport;
    let whole_only = ForkSupport {
        session: true,
        at_turn: false,
    };
    let codex = ProviderKind::Codex;
    assert_eq!(codex.fork_at_answer(None), Capability::Available);
    assert_eq!(
        codex.fork_at_answer(Some(whole_only)),
        Capability::Unavailable
    );
    assert_eq!(
        ProviderKind::Antigravity.fork_at_answer(None),
        Capability::Unavailable
    );
}

/// One small conversation with the installed `provider`: a fork after the second of three answers
/// knows what came before it and nothing after it. Prompts only disposable text.
fn a_real_fork_ends_with_its_answer(provider: ProviderKind, model: &str) {
    let root = crate::test_support::non_repository_temp_dir()
        .join(format!("peer-spec-real-fork-{}", id()));
    std::fs::create_dir_all(root.join("spec")).unwrap();
    std::fs::write(root.join("spec/README.md"), "# Forks\n").unwrap();
    let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
    let specification_id = app
        .open_specification(root.join("spec").to_str().unwrap())
        .unwrap()
        .id;
    app.save_provider_program(
        provider,
        crate::agent::ProviderProgram {
            enabled: true,
            executable_path: None,
        },
    )
    .unwrap();
    app.check_provider(provider, &crate::Cancellation::new())
        .unwrap();
    let offered = app
        .discover_agent()
        .unwrap()
        .models
        .into_iter()
        .find(|offered| offered.provider == provider && offered.id == model)
        .expect("the installed program offers the model");
    app.configure_agent(InlineChatDefaults {
        model: ModelRef {
            provider,
            model_id: model.into(),
        },
        reasoning_effort: offered.default_reasoning_effort,
    })
    .unwrap();
    let answer = |conversation_id: &str| {
        let run_id = begin(&app, conversation_id);
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            let run = app.agent_run(&run_id).unwrap();
            if !run.status.is_active() {
                assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
                return (run, texts(&app, conversation_id).pop().unwrap());
            }
            if Instant::now() > deadline {
                app.stop_agent(&run_id).unwrap();
                app.wait_for_agents_to_stop(Duration::from_secs(10))
                    .unwrap();
                panic!("the turn did not end: {:?}", run.status);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let draft = app
        .start_chat_draft(&DiscussionOwner::specification(&specification_id), &id())
        .unwrap();
    let source = post(&app, &draft, "Remember the word APPLE. Reply only OK.");
    answer(&source);
    ask(&app, &source, "Remember the word BANANA. Reply only OK.");
    let (second, _) = answer(&source);
    ask(&app, &source, "Remember the word CHERRY. Reply only OK.");
    answer(&source);
    let fork = app
        .fork_discussion(&source, &second.run_id)
        .unwrap()
        .conversation_id;
    ask(
        &app,
        &fork,
        "Which words did I ask you to remember? List only them.",
    );
    let (run, listed) = answer(&fork);
    let recorded: (Option<String>, Option<String>) = app
        .writer()
        .unwrap()
        .store
        .connection
        .query_row(
            "SELECT context_start,context_start_reason FROM discussion_forks WHERE conversation_id=?1",
            [&fork],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    println!(
        "{provider:?}: {recorded:?} {listed:?} {:?}",
        app.context_usage(&fork)
    );
    assert_eq!(recorded, (Some("forked".into()), None));
    assert_eq!(entry(&app, &run, "peerspec_discussion"), None);
    assert!(
        listed.contains("APPLE") && listed.contains("BANANA"),
        "{listed}"
    );
    assert!(!listed.contains("CHERRY"), "{listed}");
    // The source goes on in its own session.
    ask(
        &app,
        &source,
        "Which words did I ask you to remember? List only them.",
    );
    let (_, listed) = answer(&source);
    assert!(listed.contains("CHERRY"), "{listed}");
    app.stop_all_agents().unwrap();
    app.wait_for_agents_to_stop(Duration::from_secs(10))
        .unwrap();
    drop(app);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[ignore = "runs the installed Codex with five small model turns"]
fn real_codex_fork_ends_with_its_answer() {
    a_real_fork_ends_with_its_answer(ProviderKind::Codex, "gpt-6.3-astra");
}

#[test]
#[ignore = "runs the installed Claude Code with five small model turns"]
fn real_claude_fork_ends_with_its_answer() {
    a_real_fork_ends_with_its_answer(ProviderKind::ClaudeCode, "haiku");
}

#[test]
#[ignore = "runs the installed OpenCode 1.x with five turns of a free model"]
fn real_opencode_fork_ends_with_its_answer() {
    a_real_fork_ends_with_its_answer(ProviderKind::OpenCode, "opencode/deepseek-v4.1-flash-free");
}
