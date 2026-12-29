//! The two agents of a discussion with the fake provider: what each is told, when each runs and
//! posts, and what ends their exchange.
use super::*;
use crate::Workbench;
use crate::agent::providers::fake::{self, Line, rehearse, release};
use crate::agent::{
    AgentRun, AgentRunStatus, FollowUpReceipt, FollowUpRequest, ModelRef, ProviderKind,
    SubmitAction, SubmitReceipt, SubmitRequest,
};
use crate::conversations::{ComposerRecipient, DiscussionFilter, DiscussionOwner, DiscussionSort};
use crate::preferences::InlineChatDefaults;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::{Duration, Instant};

thread_local! {
    static MEANWHILE: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
    static REFUSED_THREADS: Cell<u32> = const { Cell::new(0) };
}

/// Called between the preparation of a request and its admission, outside the writer.
pub(in crate::agent) fn meanwhile() {
    if let Some(happens) = MEANWHILE.with(|hook| hook.borrow_mut().take()) {
        happens();
    }
}

/// `thread`, or one the system refuses to start.
pub(in crate::agent) fn thread_of_a_run(thread: std::thread::Builder) -> std::thread::Builder {
    let refused = REFUSED_THREADS.get();
    if refused == 0 {
        return thread;
    }
    REFUSED_THREADS.set(refused - 1);
    thread.stack_size(1 << 60)
}

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn say(text: &str) -> Line {
    Line::Say(text.into())
}

fn hold(line: Line) -> Line {
    Line::Hold(Box::new(line))
}

fn choice() -> InlineChatDefaults {
    InlineChatDefaults {
        model: ModelRef {
            provider: ProviderKind::Fake,
            model_id: fake::MODEL.into(),
        },
        reasoning_effort: "standard".into(),
    }
}

fn failure(run_id: &str, can_retry: bool) -> Option<CompanionFailure> {
    Some(CompanionFailure {
        run_id: run_id.to_owned(),
        can_retry,
    })
}

/// A specification with one discussion, whose first message ran no agent.
struct Fixture {
    root: PathBuf,
    app: Option<Workbench>,
    discussion: String,
}

impl Fixture {
    /// A discussion whose main agent and companion say the given lines.
    fn new(
        main: impl IntoIterator<Item = Line>,
        companion: impl IntoIterator<Item = Line>,
    ) -> Self {
        let fixture = Self::alone(main);
        rehearse(&fixture.discussion, [], companion);
        fixture
            .app()
            .set_companion(&fixture.discussion, choice())
            .unwrap();
        fixture
    }

    /// A discussion with one agent.
    fn alone(main: impl IntoIterator<Item = Line>) -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-spec-companion-{}", id()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::write(root.join("spec/README.md"), "# Two agents\n").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let specification = app
            .open_specification(root.join("spec").to_str().unwrap())
            .unwrap();
        app.configure_agent(choice()).unwrap();
        let discussion = discussion(&app, &specification.id);
        rehearse(&discussion, main, []);
        Self {
            root,
            app: Some(app),
            discussion,
        }
    }

    fn app(&self) -> &Workbench {
        self.app.as_ref().unwrap()
    }

    fn reopen(&mut self) {
        drop(self.app.take());
        self.app = Some(Workbench::new(self.root.join("state").to_str().unwrap()).unwrap());
    }

    fn database(&self) -> Connection {
        Connection::open(self.root.join("state/workbench.sqlite")).unwrap()
    }

    /// Whether the discussion can have a second agent, without anything being announced: while it
    /// cannot, an automatic step that is due does not start.
    fn eligible(&self, eligible: bool) {
        let mode = if eligible {
            "ParallelSessions"
        } else {
            "Sequential"
        };
        self.database()
            .execute(
                "UPDATE editing_specs SET selected_mode=?1,effective_mode=?1",
                [mode],
            )
            .unwrap();
    }

    fn follow_up(&self, text: &str) -> FollowUpReceipt {
        self.app()
            .queue_follow_up(self.follow_up_request(text))
            .unwrap()
    }

    fn follow_up_request(&self, text: &str) -> FollowUpRequest {
        let request = self.request(text, ComposerRecipient::OwnAgent, true);
        FollowUpRequest {
            draft_id: request.draft_id,
            draft_revision: request.draft_revision,
            submission_id: request.submission_id,
            content_digest: request.content_digest,
            answer_only: true,
            choice: None,
            steer: false,
        }
    }

    fn stop(&self, run_id: &str) {
        self.app().stop_agent(run_id).unwrap();
        self.quiet();
    }

    fn request(&self, text: &str, to: ComposerRecipient, answer_only: bool) -> SubmitRequest {
        let app = self.app();
        let draft = app.start_reply_draft(&self.discussion, &id()).unwrap();
        let draft = app.save_draft(&draft.id, draft.revision, "", text).unwrap();
        SubmitRequest {
            submission_id: id(),
            draft_id: draft.id,
            draft_revision: draft.revision,
            content_digest: "digest".into(),
            to,
            answer_only,
            choice: None,
            refinement_id: None,
        }
    }

    fn submit(
        &self,
        text: &str,
        to: ComposerRecipient,
        answer_only: bool,
    ) -> Result<SubmitReceipt, WorkbenchError> {
        self.app()
            .submit_and_act(self.request(text, to, answer_only))
    }

    /// Asks the main agent; returns its run.
    fn ask(&self, text: &str) -> String {
        started(
            self.submit(text, ComposerRecipient::OwnAgent, true)
                .unwrap(),
        )
    }

    /// Asks the companion; returns its run.
    fn ask_second(&self, text: &str) -> String {
        started(
            self.submit(text, ComposerRecipient::SecondAgent, true)
                .unwrap(),
        )
    }

    fn state(&self) -> CompanionState {
        self.app()
            .conversation_snapshot(&self.discussion)
            .unwrap()
            .companion
    }

    /// Whether any agent works, or an ended run is still being settled.
    fn busy(&self) -> bool {
        let reserved: bool = self
            .database()
            .query_row("SELECT EXISTS(SELECT 1 FROM agent_reservations)", [], |r| {
                r.get(0)
            })
            .unwrap();
        reserved
            || crate::execution::recover_lock(&self.app().agents.active)
                .values()
                .any(|run| !run.worker.is_finished())
    }

    /// Waits until no agent works and nothing follows by itself.
    #[track_caller]
    fn quiet(&self) {
        wait(|| !self.busy());
    }

    /// Every message as (who, text), oldest first, without the first note.
    fn messages(&self) -> Vec<(&'static str, String)> {
        self.database()
            .prepare(
                "SELECT m.actor,m.companion_id IS NOT NULL,v.body FROM messages m
                 JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
                 WHERE m.conversation_id=?1 ORDER BY m.ordinal LIMIT -1 OFFSET 1",
            )
            .unwrap()
            .query_map([&self.discussion], |row| {
                let who = match (row.get::<_, String>(0)?.as_str(), row.get::<_, bool>(1)?) {
                    ("local-human", false) => "person",
                    ("local-human", true) => "person to second",
                    (_, false) => "main",
                    (_, true) => "second",
                };
                Ok((who, row.get(2)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn who(&self) -> Vec<&'static str> {
        self.messages().into_iter().map(|(who, _)| who).collect()
    }

    /// The runs of one purpose, oldest first.
    fn runs(&self, purpose: Purpose) -> Vec<AgentRun> {
        let connection = self.database();
        let ids: Vec<String> = connection
            .prepare("SELECT id FROM agent_runs WHERE conversation_id=?1 ORDER BY ordinal")
            .unwrap()
            .query_map([&self.discussion], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        ids.into_iter()
            .filter(|run| super::purpose(&connection, run).unwrap() == purpose)
            .map(|run| self.app().agent_run(&run).unwrap())
            .collect()
    }

    /// Waits for the `count`th run of `purpose` to be running.
    fn running(&self, purpose: Purpose, count: usize) -> String {
        wait(|| {
            self.runs(purpose)
                .get(count - 1)
                .is_some_and(|run| run.status == AgentRunStatus::Running)
        });
        self.runs(purpose)[count - 1].run_id.clone()
    }

    /// Everything the provider received in a run: its context entries by name, then the prompt.
    fn input(&self, run_id: &str) -> String {
        let input = self
            .app()
            .agent_run_input(run_id)
            .unwrap()
            .unwrap_or_else(|| panic!("{:?}", self.app().agent_run(run_id)));
        let entries: String = input
            .entries
            .iter()
            .map(|entry| {
                let text = entry.text.clone().unwrap_or_else(|| {
                    self.app()
                        .agent_run_input_entry(run_id, &entry.name)
                        .unwrap()
                });
                format!("<{}>\n{text}\n", entry.name)
            })
            .collect();
        let prompt = serde_json::to_value(&input.prompt).unwrap();
        format!("{entries}<prompt>\n{prompt}")
    }
}

/// Posts a discussion whose first message runs no agent.
fn discussion(app: &Workbench, specification_id: &str) -> String {
    discussion_of(app, &DiscussionOwner::specification(specification_id))
}

fn discussion_of(app: &Workbench, owner: &DiscussionOwner) -> String {
    let draft = app.start_chat_draft(owner, &id()).unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Two agents", "A note")
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &id())
        .unwrap()
        .conversation_id
}

impl Drop for Fixture {
    fn drop(&mut self) {
        drop(self.app.take());
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn started(receipt: SubmitReceipt) -> String {
    match receipt.action {
        SubmitAction::TurnStarted { run_id } => run_id,
        action => panic!("no turn started: {action:?}"),
    }
}

#[track_caller]
fn wait(ready: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready() {
        assert!(
            Instant::now() < deadline,
            "the expected state was not reached"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Contract 3: silence is success and leaves nothing behind; a reading's final text is not posted.
#[test]
fn a_silent_reading_leaves_nothing_in_the_discussion() {
    let fixture = Fixture::new([say("Use retries.")], [Line::Silence]);
    fixture.ask("How?");
    fixture.quiet();
    assert_eq!(fixture.who(), ["person", "main"]);
    let readings = fixture.runs(Purpose::Reading);
    assert_eq!(readings.len(), 1);
    assert_eq!(
        readings[0].status,
        AgentRunStatus::Completed,
        "{:?}",
        readings[0].error
    );
    let listed = fixture.app().list_agent_runs(&fixture.discussion).unwrap();
    assert_eq!(listed.len(), 1, "a silent reading is not shown");
    assert_eq!(
        fixture.state(),
        CompanionState {
            companion: Some(choice()),
            may_add: true,
            providers: vec![
                ProviderKind::Codex,
                ProviderKind::ClaudeCode,
                ProviderKind::Fake
            ],
            working_run_id: None,
            answering: false,
            failed_run: None,
            can_continue: false,
        }
    );
}

/// The exchange: the companion speaks, the main agent answers by itself, silence ends it. Each
/// agent receives each message once, under its author's name, though both use one model.
#[test]
fn the_agents_answer_each_other_until_one_has_nothing_to_add() {
    let fixture = Fixture::new(
        [say("Use retries."), say("Agreed: at most three.")],
        [
            say("Unbounded retries take the service down."),
            Line::Silence,
        ],
    );
    let first = fixture.ask("How do we handle failures?");
    fixture.quiet();
    assert_eq!(
        fixture.messages(),
        [
            ("person", "How do we handle failures?".to_owned()),
            ("main", "Use retries.".to_owned()),
            (
                "second",
                "Unbounded retries take the service down.".to_owned()
            ),
            ("main", "Agreed: at most three.".to_owned()),
        ]
    );

    let readings = fixture.runs(Purpose::Reading);
    let reading = fixture.input(&readings[0].run_id);
    assert_eq!(reading.matches("Use retries.").count(), 1, "{reading}");
    assert!(
        reading.contains("the main agent (Fake provider fake-model)"),
        "{reading}"
    );
    assert!(reading.contains("Suppose the person does exactly what the answer says."));
    assert!(reading.contains("How do we handle failures?"));

    let exchange = &fixture.runs(Purpose::Exchange)[0];
    let answering = fixture.input(&exchange.run_id);
    assert_eq!(
        answering.matches("Unbounded retries").count(),
        1,
        "{answering}"
    );
    assert!(
        answering.contains("the second agent (Fake provider fake-model)"),
        "{answering}"
    );
    assert!(
        !answering.contains("How do we handle failures?"),
        "the context holds it: {answering}"
    );
    assert_eq!(
        exchange.context_id,
        fixture.app().agent_run(&first).unwrap().context_id
    );

    // Each session holds what its agent wrote and received.
    let second = fixture.input(&readings[1].run_id);
    assert_eq!(
        second.matches("Agreed: at most three.").count(),
        1,
        "{second}"
    );
    for held in [
        "Unbounded retries",
        "Use retries.",
        "How do we handle failures?",
    ] {
        assert!(!second.contains(held), "{held}: {second}");
    }

    // The person's next turn receives nothing of it again.
    let next = fixture.ask("Write it down?");
    fixture.quiet();
    let next = fixture.input(&next);
    assert!(!next.contains("Unbounded retries"), "{next}");
}

/// Contract 6: whatever ends an exchange, nothing starts afterwards until the person says so, and
/// the messages it posted stay.
#[test]
fn stop_ends_the_exchange_and_continue_takes_it_up_again() {
    let fixture = Fixture::new(
        [
            say("Use retries."),
            hold(say("never")),
            say("At most three."),
        ],
        [
            say("Unbounded?"),
            hold(say("never")),
            say("Three it is."),
            Line::Silence,
        ],
    );
    fixture.ask("How?");
    let turn = fixture.running(Purpose::Exchange, 1);
    assert!(!fixture.state().can_continue, "it is going on");
    fixture.stop(&turn);
    assert_eq!(fixture.who(), ["person", "main", "second"]);
    assert_eq!(
        fixture.runs(Purpose::Exchange)[0].status,
        AgentRunStatus::Stopped
    );
    assert!(fixture.state().can_continue);

    // Continue answers the message that waits; stopping the reading that follows ends it as well.
    fixture
        .app()
        .continue_exchange(&fixture.discussion)
        .unwrap();
    let reading = fixture.running(Purpose::Reading, 2);
    let state = fixture.state();
    assert_eq!(
        (state.working_run_id.as_ref(), state.answering),
        (Some(&reading), false)
    );
    fixture.stop(&reading);
    assert_eq!(fixture.who(), ["person", "main", "second", "main"]);
    assert!(fixture.state().can_continue);

    fixture
        .app()
        .continue_exchange(&fixture.discussion)
        .unwrap();
    fixture.quiet();
    assert_eq!(fixture.who()[4..], ["second", "main"]);
    assert!(!fixture.state().can_continue, "silence ended it");
    assert!(matches!(
        fixture.app().continue_exchange(&fixture.discussion),
        Err(WorkbenchError::Conflict(_))
    ));
}

#[test]
fn removing_the_second_agent_ends_everything_it_was_doing() {
    for held in [Purpose::Reading, Purpose::Exchange] {
        let (main, second) = match held {
            Purpose::Reading => (vec![say("Yes.")], vec![hold(say("never"))]),
            _ => (vec![say("Yes."), hold(say("never"))], vec![say("No.")]),
        };
        let fixture = Fixture::new(main, second);
        fixture.ask("Right?");
        fixture.running(held, 1);
        let before = fixture.who();
        fixture.app().remove_companion(&fixture.discussion).unwrap();
        fixture.quiet();
        assert_eq!(fixture.who(), before, "messages stay and none follows");
        assert_eq!(fixture.runs(held)[0].status, AgentRunStatus::Stopped);
        let state = fixture.state();
        assert_eq!((state.companion, state.can_continue), (None, false));
        fixture.ask("Again?");
        fixture.quiet();
        assert_eq!(
            fixture.runs(Purpose::Reading).len(),
            1,
            "nobody reads any more"
        );
    }
}

/// The person's message comes next, whichever way it is sent, and both agents get it afterwards.
#[test]
fn the_persons_message_ends_the_exchange_and_is_answered_first() {
    for queued in [false, true] {
        let fixture = Fixture::new(
            [
                say("Use retries."),
                hold(say("never")),
                say("Then a queue."),
            ],
            [say("Unbounded?"), Line::Silence],
        );
        fixture.ask("How?");
        let turn = fixture.running(Purpose::Exchange, 1);
        if queued {
            let receipt = fixture.follow_up("Drop retries.");
            assert!(
                matches!(receipt, FollowUpReceipt::Submitted { .. }),
                "{receipt:?}"
            );
        } else {
            fixture.ask("Drop retries.");
        }
        fixture.quiet();
        assert_eq!(
            fixture.who(),
            ["person", "main", "second", "person", "main"]
        );
        assert_eq!(
            fixture.app().agent_run(&turn).unwrap().status,
            AgentRunStatus::Stopped
        );
        assert!(!fixture.state().can_continue, "it is over, not paused");
        let reading = fixture.input(&fixture.runs(Purpose::Reading)[1].run_id);
        assert_eq!(reading.matches("Drop retries.").count(), 1, "{reading}");
        let next = fixture.input(&fixture.runs(Purpose::Ordinary)[1].run_id);
        assert_eq!(next.matches("Drop retries.").count(), 1, "{next}");
    }
}

/// A message queued during the main agent's turn is next; the reading looks at the last answer.
#[test]
fn a_queued_message_goes_before_the_reading() {
    let fixture = Fixture::new([hold(say("One.")), say("Two.")], [Line::Silence]);
    fixture.ask("First?");
    fixture.running(Purpose::Ordinary, 1);
    let receipt = fixture.follow_up("Second?");
    assert!(
        matches!(receipt, FollowUpReceipt::Queued { .. }),
        "{receipt:?}"
    );
    release(&fixture.discussion);
    fixture.quiet();
    assert_eq!(fixture.who(), ["person", "main", "person", "main"]);
    let readings = fixture.runs(Purpose::Reading);
    assert_eq!(readings.len(), 1);
    assert!(fixture.input(&readings[0].run_id).contains("Two."));
}

/// Contract 3 and 6: a failure posts nothing, is not repeated by itself and pauses the exchange. A
/// failed reading leaves nothing in the discussion, but the person learns of it until they dismiss it
/// or a later run ends well.
#[test]
fn a_failure_ends_the_exchange_and_is_told() {
    let fixture = Fixture::new(
        [say("Yes."), say("Still."), say("Yes, really.")],
        [Line::Fail, Line::Silence, Line::Fail],
    );
    fixture.ask("Right?");
    fixture.quiet();
    assert_eq!(fixture.who(), ["person", "main"]);
    assert_eq!(fixture.runs(Purpose::Reading).len(), 1);
    let listed = |run: &str| {
        let runs = fixture.app().conversation_work_steps(&fixture.discussion);
        runs.unwrap().iter().any(|listed| listed.run_id == run)
    };
    let failed = fixture.runs(Purpose::Reading)[0].run_id.clone();
    let state = fixture.state();
    assert_eq!(
        state.failed_run,
        failure(&failed, false),
        "not one to retry"
    );
    assert!(!state.can_continue);
    assert!(!listed(&failed));
    assert!(fixture.app().retry_failed_run(&failed, &id()).is_err());
    fixture.ask("Sure?");
    fixture.quiet();
    assert_eq!(fixture.state().failed_run, None, "it reads again");
    fixture.ask("Really?");
    fixture.quiet();
    let failed = fixture.state().failed_run.unwrap().run_id;
    fixture.app().dismiss_run_failure(&failed).unwrap();
    assert_eq!(fixture.state().failed_run, None);
}

/// The main agent's failed automatic answer is shown like any failed turn, but only continued,
/// until the person dismisses it or the discussion goes on.
#[test]
fn a_failed_automatic_answer_is_shown_with_its_reason() {
    let fixture = Fixture::new(
        [say("Yes."), Line::Fail, Line::Fail, say("Then no.")],
        [say("No."), Line::Silence],
    );
    let app = fixture.app();
    let shown = || {
        let failed: bool = fixture
            .database()
            .query_row(
                &format!(
                    "SELECT {} FROM conversations c WHERE c.id=?1",
                    crate::agent::run_summaries::latest_personal_run_failed()
                ),
                [&fixture.discussion],
                |row| row.get(0),
            )
            .unwrap();
        let runs = app.list_agent_runs(&fixture.discussion).unwrap();
        let listed = runs.iter().find(|run| run.status == AgentRunStatus::Failed);
        assert_eq!(listed.is_some(), failed);
        listed.map(|run| {
            assert!(run.error.is_some());
            run.run_id.clone()
        })
    };
    fixture.ask("Right?");
    fixture.quiet();
    let first = shown().unwrap();
    assert_eq!(first, fixture.runs(Purpose::Exchange)[0].run_id);
    assert_eq!(fixture.state().failed_run, failure(&first, false));
    assert!(app.retry_failed_run(&first, &id()).is_err());

    app.continue_exchange(&fixture.discussion).unwrap();
    fixture.quiet();
    let second = shown().unwrap();
    assert_ne!(second, first, "the discussion went on after the first one");
    app.dismiss_run_failure(&second).unwrap();
    assert_eq!(shown(), None);
    assert_eq!(fixture.state().failed_run, None);

    app.continue_exchange(&fixture.discussion).unwrap();
    fixture.quiet();
    assert_eq!(fixture.who(), ["person", "main", "second", "main"]);
    assert_eq!(shown(), None);
}

/// Without the second agent there is no exchange to continue, so its failure goes with it.
#[test]
fn removing_the_second_agent_takes_a_failed_automatic_answer_away() {
    let fixture = Fixture::new([say("Yes."), Line::Fail], [say("No.")]);
    let app = fixture.app();
    fixture.ask("Right?");
    fixture.quiet();
    assert!(fixture.state().failed_run.is_some());
    app.remove_companion(&fixture.discussion).unwrap();
    let runs = app.list_agent_runs(&fixture.discussion).unwrap();
    assert!(runs.iter().all(|run| run.status != AgentRunStatus::Failed));
}

/// The exchange pauses after five messages of the second agent; only the person's message or
/// Continue starts the count again.
#[test]
fn an_exchange_pauses_after_five_rounds() {
    let fixture = Fixture::new([], (0..12).map(|round| say(&format!("Point {round}."))));
    let second = || fixture.who().iter().filter(|who| **who == "second").count();
    fixture.ask("How?");
    fixture.quiet();
    assert_eq!(second(), 5);
    assert_eq!(
        fixture.who().last(),
        Some(&"main"),
        "the last point was answered"
    );
    assert!(fixture.state().can_continue);
    fixture
        .app()
        .continue_exchange(&fixture.discussion)
        .unwrap();
    fixture.quiet();
    assert_eq!(second(), 10);
    assert!(fixture.state().can_continue);
    fixture.ask("Finish.");
    fixture.quiet();
    assert_eq!(second(), 12, "the person's message starts a new count");
    assert!(!fixture.state().can_continue);
}

/// Contract 6: a step that comes late loses against what the person did, and one that comes twice
/// starts once.
#[test]
fn a_late_or_repeated_step_never_starts_a_run() {
    let due = || {
        let fixture = Fixture::new([say("Yes.")], [Line::Silence]);
        fixture.eligible(false);
        let run = fixture.ask("Right?");
        fixture.quiet();
        fixture.eligible(true);
        assert!(fixture.runs(Purpose::Reading).is_empty());
        (fixture, run)
    };

    let (fixture, run) = due();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| fixture.app().settle_exchange(&run));
        }
    });
    fixture.quiet();
    assert_eq!(
        fixture.runs(Purpose::Reading).len(),
        1,
        "one start for one answer"
    );
    fixture.app().settle_exchange(&run);
    fixture.quiet();
    assert_eq!(fixture.runs(Purpose::Reading).len(), 1);
    assert!(!fixture.state().can_continue, "it was read");

    let (fixture, run) = due();
    let _ = fixture.app().stop_agent(&run);
    fixture.app().settle_exchange(&run);
    fixture.quiet();
    assert!(fixture.runs(Purpose::Reading).is_empty(), "the stop wins");

    let (fixture, run) = due();
    fixture
        .submit("A note.", ComposerRecipient::Chat, false)
        .unwrap();
    fixture.app().settle_exchange(&run);
    fixture.quiet();
    assert!(
        fixture.runs(Purpose::Reading).is_empty(),
        "the message wins"
    );

    // The answer to one message of the second agent starts once, also when the first try failed.
    let fixture = Fixture::new([say("Yes."), Line::Fail], [say("No.")]);
    fixture.ask("Right?");
    fixture.quiet();
    let reading = fixture.runs(Purpose::Reading)[0].run_id.clone();
    fixture.app().settle_exchange(&reading);
    fixture.quiet();
    assert_eq!(fixture.runs(Purpose::Exchange).len(), 1);
}

/// Contract 4: what a reading contributed is discarded when the discussion moved on meanwhile.
#[test]
fn a_contribution_about_something_older_is_not_posted() {
    type Change = fn(&Fixture);
    let changes: [(&str, Change); 4] = [
        ("the answer was edited", |fixture| {
            fixture
                .database()
                .execute(
                    "UPDATE companion_runs SET message_version=message_version+1",
                    [],
                )
                .unwrap();
        }),
        ("the person wrote a note", |fixture| {
            fixture
                .database()
                .execute(
                    "INSERT INTO messages(id,conversation_id,ordinal,version,actor)
                 SELECT 'newer',conversation_id,ordinal+1,1,'local-human' FROM messages
                 WHERE conversation_id=?1 ORDER BY ordinal DESC LIMIT 1",
                    [&fixture.discussion],
                )
                .unwrap();
        }),
        ("something newer replaced the token", |fixture| {
            fixture
                .database()
                .execute("UPDATE discussion_companions SET exchange='another'", [])
                .unwrap();
        }),
        ("the discussion cannot have one now", |fixture| {
            fixture.eligible(false);
        }),
    ];
    for (reason, change) in changes {
        let fixture = Fixture::new([say("Yes.")], [hold(say("No."))]);
        fixture.ask("Right?");
        fixture.running(Purpose::Reading, 1);
        change(&fixture);
        release(&fixture.discussion);
        fixture.quiet();
        assert!(!fixture.who().contains(&"second"), "{reason}");
        assert!(fixture.runs(Purpose::Exchange).is_empty(), "{reason}");
    }
}

/// A turn of the person that started and ended while the reading ran makes it stale, though its
/// message is gone from the end of the discussion.
#[test]
fn the_persons_message_stops_a_reading() {
    let fixture = Fixture::new(
        [say("Yes."), say("Later.")],
        [hold(say("No.")), Line::Silence],
    );
    fixture.ask("Right?");
    let reading = fixture.running(Purpose::Reading, 1);
    fixture.ask("And then?");
    fixture.quiet();
    assert_eq!(fixture.who(), ["person", "main", "person", "main"]);
    assert_eq!(
        fixture.app().agent_run(&reading).unwrap().status,
        AgentRunStatus::Stopped
    );
}

/// A reading is not a run the person has to stop before deleting the discussion.
#[test]
fn deleting_the_discussion_stops_a_reading() {
    let fixture = Fixture::new([say("Yes.")], [hold(say("No."))]);
    fixture.ask("Right?");
    let reading = fixture.running(Purpose::Reading, 1);
    let app = fixture.app();
    let preview = app
        .preview_discussion_deletion(&fixture.discussion)
        .unwrap();
    app.delete_discussion(&fixture.discussion, &preview.revision_token)
        .unwrap();
    assert_eq!(
        app.agent_run(&reading).unwrap().status,
        AgentRunStatus::Stopped
    );
    let left: i64 = fixture
        .database()
        .query_row("SELECT COUNT(*) FROM discussion_companions", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(left, 0);
}

/// Nor before creating the specification that the answer proposed.
#[test]
fn creating_a_proposed_specification_stops_a_reading() {
    let fixture = crate::review::creation::tests::Fixture::new();
    let app = fixture.app();
    let turn = fixture.start(None, ComposerRecipient::OwnAgent, false);
    let discussion = turn.conversation_id.clone();
    rehearse(&discussion, [], [hold(Line::Silence)]);
    app.set_companion(&discussion, choice()).unwrap();
    fixture.finish(&turn, None);
    wait(|| {
        app.core
            .reads()
            .unwrap()
            .query_row("SELECT EXISTS(SELECT 1 FROM companion_runs)", [], |row| {
                row.get(0)
            })
            .unwrap()
    });
    let proposal = app.list_creation_proposals(&discussion).unwrap().remove(0);
    let plan = app
        .preview_creation_proposal(&proposal.proposal_id, None)
        .unwrap();
    app.create_specification_from_proposal(&proposal.proposal_id, &proposal.folder, &plan.plan_id)
        .unwrap();
}

/// Contract 3: the tool stages one message; the last call counts, and none after the end.
#[test]
fn a_reading_posts_its_last_contribution_once() {
    let fixture = Fixture::new([say("Yes.")], [hold(Line::Silence)]);
    fixture.ask("Right?");
    let reading = fixture.running(Purpose::Reading, 1);
    let turn = crate::agent::tools::LiveTurn {
        run_id: reading.clone(),
        specification_id: None,
        folder: fixture.root.clone(),
        viewport: None,
        plugin_sessions: Vec::new(),
        purpose: Purpose::Reading,
        cancellation: crate::Cancellation::new(),
    };
    let say = |text: &str| {
        contribute(
            &fixture.app().core,
            &turn,
            &serde_json::json!({"text":text}),
        )
    };
    let core = &fixture.app().core;
    let context = fixture.app().agent_run(&reading).unwrap().context_id;
    let offered = core.peer_spec_tools().offer(core, &context).unwrap();
    let crate::agent::extensions::McpTransport::Http { token, .. } = &offered.transport else {
        panic!("the tools are served over HTTP")
    };
    let list = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"tools/list"});
    let list = crate::agent::tools::dispatch(core, token, &list).unwrap();
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1, "its only tool");
    assert_eq!(tools[0]["name"], "contribute");
    say("First thought.").unwrap();
    say("Second thought.").unwrap();
    assert_eq!(fixture.who(), ["person", "main"], "nothing is posted yet");
    release(&fixture.discussion);
    fixture.quiet();
    assert_eq!(
        fixture.messages()[2],
        ("second", "Second thought.".to_owned())
    );
    assert_eq!(fixture.who(), ["person", "main", "second", "main"]);
    assert!(say("Too late.").is_err());
}

/// Full communication: a long Markdown message arrives whole on both sides.
#[test]
fn long_messages_arrive_whole_on_both_sides() {
    let long = |name: &str| {
        let rows: String = (0..400)
            .map(|row| format!("| {name} {row} | value {row} |\n"))
            .collect();
        format!("## {name}\n\n| a | b |\n|---|---|\n{rows}\n```rust\nfn {name}() {{}}\n```")
    };
    let (point, answer) = (long("Point"), long("Answer"));
    let fixture = Fixture::new([say("Yes."), say(&answer)], [say(&point), Line::Silence]);
    fixture.ask("Right?");
    fixture.quiet();
    assert_eq!(fixture.messages()[2], ("second", point));
    assert_eq!(fixture.messages()[3], ("main", answer));
    let exchange = fixture.input(&fixture.runs(Purpose::Exchange)[0].run_id);
    let reading = fixture.input(&fixture.runs(Purpose::Reading)[1].run_id);
    for (input, name) in [(exchange, "Point"), (reading, "Answer")] {
        for row in [0, 200, 399] {
            let row = format!("| {name} {row} | value {row} |");
            assert_eq!(input.matches(&row).count(), 1, "{row}");
        }
        assert!(input.contains(&format!("fn {name}() {{}}")));
    }
}

/// The person asks the second agent: one answer, from it, also while the main agent works; the
/// main agent answers neither and gets both once, with its next turn.
#[test]
fn a_message_to_the_second_agent_is_answered_by_it_alone() {
    let fixture = Fixture::new(
        [say("Yes."), hold(say("Done.")), say("Noted.")],
        [
            Line::Silence,
            say("Ask the owner."),
            Line::Silence,
            Line::Silence,
        ],
    );
    fixture.ask("Right?");
    fixture.quiet();
    let turn = fixture.ask("Work on it.");
    fixture.running(Purpose::Ordinary, 2);
    let reply = fixture.ask_second("What would you do?");
    wait(|| !fixture.app().agent_run(&reply).unwrap().status.is_active());
    assert_eq!(
        fixture.app().agent_run(&turn).unwrap().status,
        AgentRunStatus::Running,
        "the main agent goes on"
    );
    assert_eq!(
        fixture.messages()[3..],
        [
            ("person to second", "What would you do?".to_owned()),
            ("second", "Ask the owner.".to_owned()),
        ]
    );
    let input = fixture.input(&reply);
    assert_eq!(input.matches("What would you do?").count(), 1, "{input}");
    assert!(
        input.contains("The person wrote this message to you"),
        "{input}"
    );
    assert!(
        !input.contains("Suppose the person does"),
        "it always answers"
    );
    release(&fixture.discussion);
    fixture.quiet();
    assert_eq!(fixture.who()[5..], ["main"], "nobody answers its answer");
    assert!(!fixture.state().can_continue, "it starts no exchange");
    let turns = fixture.runs(Purpose::Ordinary).len();

    let next = fixture.ask("So?");
    fixture.quiet();
    assert_eq!(fixture.runs(Purpose::Ordinary).len(), turns + 1);
    let next = fixture.input(&next);
    for text in ["What would you do?", "Ask the owner."] {
        assert_eq!(next.matches(text).count(), 1, "{text}: {next}");
    }
    let last = fixture.ask("Bye.");
    fixture.quiet();
    assert!(!fixture.input(&last).contains("Ask the owner."), "once");
}

#[test]
fn an_answer_the_person_asked_the_second_agent_for_can_be_stopped_or_fail() {
    let fixture = Fixture::new([], [hold(say("never")), Line::Fail, say("Now it works.")]);
    let reply = fixture.ask_second("What do you think?");
    fixture.running(Purpose::Reply, 1);
    let state = fixture.state();
    assert_eq!(
        (state.working_run_id.as_ref(), state.answering),
        (Some(&reply), true)
    );
    let refused = fixture.submit("And this?", ComposerRecipient::SecondAgent, true);
    assert!(
        matches!(refused, Err(WorkbenchError::Conflict(_))),
        "{refused:?}"
    );
    fixture.stop(&reply);
    assert_eq!(
        fixture.who(),
        ["person to second"],
        "the refused one was not posted"
    );
    assert_eq!(fixture.state().failed_run, None);

    let failed = fixture.ask_second("Try again.");
    fixture.quiet();
    assert_eq!(fixture.state().failed_run, failure(&failed, true));
    assert!(
        fixture
            .app()
            .list_agent_runs(&fixture.discussion)
            .unwrap()
            .iter()
            .any(|run| run.run_id == failed && run.status == AgentRunStatus::Failed)
    );
    fixture.ask_second("Once more.");
    fixture.quiet();
    assert_eq!(fixture.state().failed_run, None);
    assert_eq!(fixture.who().last(), Some(&"second"));

    fixture.app().remove_companion(&fixture.discussion).unwrap();
    let refused = fixture.submit("Still there?", ComposerRecipient::SecondAgent, true);
    assert!(
        matches!(refused, Err(WorkbenchError::Conflict(_))),
        "{refused:?}"
    );
}

/// Contract 1: with a reading in progress the discussion is as free as without one, and its main
/// context stays as it was.
#[test]
fn a_reading_is_invisible_to_the_discussion() {
    let fixture = Fixture::new([say("Yes."), say("Again yes.")], [hold(Line::Silence)]);
    let first = fixture.ask("Right?");
    let context = |fixture: &Fixture| -> (String, String) {
        fixture
            .database()
            .query_row(
                "SELECT context_id,provider_thread_id FROM agent_contexts WHERE conversation_id=?1",
                [&fixture.discussion],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    };
    fixture.running(Purpose::Reading, 1);
    let main = context(&fixture);
    let app = fixture.app();
    let snapshot = app.conversation_snapshot(&fixture.discussion).unwrap();
    assert_eq!(snapshot.active_run_id, None);
    assert_eq!(snapshot.latest_run_id.as_ref(), Some(&first));
    let composer = app.composer_state(&fixture.discussion).unwrap();
    assert_eq!(
        (composer.turn_run_id, composer.stop_requested),
        (None, false)
    );
    let shown = app
        .list_agent_runs(&fixture.discussion)
        .unwrap()
        .into_iter()
        .find(|run| run.run_id != first)
        .unwrap();
    assert_eq!(
        shown.provisional_text, "",
        "its text is never part of the discussion"
    );

    let second = fixture.ask("Sure?");
    fixture.quiet();
    assert_eq!(
        context(&fixture),
        main,
        "one context and session throughout"
    );
    assert_eq!(app.agent_run(&second).unwrap().context_id, main.0);
}

/// Contract 1: an automatic run starts only while enough run slots stay free, and never waits.
#[test]
fn a_reading_leaves_run_slots_free() {
    let fixture = Fixture::new([say("Yes.")], [Line::Silence]);
    let app = fixture.app();
    let mut others = Vec::new();
    for number in 0..7 {
        let folder = fixture.root.join(format!("other-{number}"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("README.md"), "# Other\n").unwrap();
        let specification = app.open_specification(folder.to_str().unwrap()).unwrap();
        let other = discussion(app, &specification.id);
        rehearse(&other, [hold(say("Busy."))], []);
        let draft = app.start_reply_draft(&other, &id()).unwrap();
        let draft = app.save_draft(&draft.id, draft.revision, "", "Go").unwrap();
        started(
            app.submit_and_act(SubmitRequest {
                draft_id: draft.id,
                draft_revision: draft.revision,
                ..fixture.request("Go", ComposerRecipient::OwnAgent, true)
            })
            .unwrap(),
        );
        others.push(other);
    }
    let run = fixture.ask("Right?");
    wait(|| {
        app.agent_run(&run).unwrap().status == AgentRunStatus::Completed
            && crate::execution::recover_lock(&app.agents.active)
                .get(&run)
                .is_none_or(|run| run.worker.is_finished())
    });
    assert!(fixture.runs(Purpose::Reading).is_empty());
    others.iter().for_each(|other| release(other));
    fixture.quiet();
    assert!(
        fixture.runs(Purpose::Reading).is_empty(),
        "skipped, not queued"
    );
}

/// Contract 5: suggested replies and option cards of the main answer stay on offer.
#[test]
fn a_message_of_the_second_agent_leaves_the_suggested_replies_on_offer() {
    let fixture = Fixture::new([say("Yes."), hold(say("never"))], [say("No.")]);
    let answer = fixture.ask("Right?");
    let connection = fixture.database();
    fixture.running(Purpose::Exchange, 1);
    connection
        .execute(
            "UPDATE messages SET suggested_replies='[\"Go on\"]' WHERE id=?1",
            [&answer],
        )
        .unwrap();
    assert_eq!(fixture.who().last(), Some(&"second"));
    let offered = |message: &str| {
        crate::conversations::offered_reply(&connection, &fixture.discussion, message, 0).unwrap()
    };
    assert_eq!(offered(&answer).as_deref(), Some("Go on"));
    let shown = fixture.app().list_messages(&fixture.discussion, 0).unwrap();
    let shown: Vec<_> = shown[1..]
        .iter()
        .map(|message| (message.second_agent, message.suggested_replies.len()))
        .collect();
    assert_eq!(shown, [(false, 0), (false, 1), (true, 0)]);
    assert_eq!(
        crate::conversations::latest_own_answer(&connection, &fixture.discussion, &answer)
            .unwrap()
            .as_deref(),
        Some("Yes.")
    );
}

/// After a restart nothing goes on by itself; the person can continue.
#[test]
fn an_exchange_is_paused_after_a_restart() {
    let mut fixture = Fixture::new([say("Yes."), hold(say("never"))], [say("No.")]);
    fixture.ask("Right?");
    fixture.running(Purpose::Exchange, 1);
    fixture.reopen();
    fixture.quiet();
    assert_eq!(fixture.who(), ["person", "main", "second"]);
    assert!(fixture.state().can_continue);
    fixture
        .app()
        .continue_exchange(&fixture.discussion)
        .unwrap();
    fixture.quiet();
    assert_eq!(fixture.who(), ["person", "main", "second", "main"]);
}

/// An edit turn's change reaches the reading, and the automatic answer cannot edit, whatever the
/// main agent does in it.
#[test]
fn only_the_persons_request_changes_files() {
    let edit = |text: &str| {
        Line::Edit(serde_json::json!({
            "answer":"Edited.","write":[{"path":"README.md","text":text}]}))
    };
    let fixture = Fixture::new(
        [
            edit("# Two agents\n\nRetry forever.\n"),
            edit("# Rewritten\n"),
        ],
        [say("Forever is too long.")],
    );
    let run = started(
        fixture
            .submit("Add retries.", ComposerRecipient::OwnAgent, false)
            .unwrap(),
    );
    fixture.quiet();
    let reading = fixture.input(&fixture.runs(Purpose::Reading)[0].run_id);
    assert!(reading.contains("+Retry forever."), "{reading}");
    let proposals: Vec<String> = fixture
        .database()
        .prepare("SELECT run_id FROM proposals")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(proposals, [run], "the automatic answer proposed nothing");
    let exchange = &fixture.runs(Purpose::Exchange)[0];
    assert_eq!(exchange.status, AgentRunStatus::Completed);
    assert!(
        fixture
            .input(&exchange.run_id)
            .contains("This turn only reads")
    );
}

/// CHANGE 3: after Remove the next turn is an ordinary one: what the provider receives and the
/// tools it is offered are those of a discussion that never had a second agent.
#[test]
fn after_remove_a_turn_is_what_it_was_before() {
    let normal = |fixture: &Fixture, run: &str| {
        let mut input = fixture.input(run);
        input = input.replace(
            fixture.root.canonicalize().unwrap().to_str().unwrap(),
            "ROOT",
        );
        input = input.replace(fixture.root.to_str().unwrap(), "ROOT");
        regex_ids(&input)
    };
    let alone = Fixture::alone([]);
    let with = Fixture::new([], [Line::Silence]);
    alone.ask("One?");
    with.ask("One?");
    alone.quiet();
    with.quiet();
    with.app().remove_companion(&with.discussion).unwrap();
    let expected = alone.ask("Two?");
    let run = with.ask("Two?");
    alone.quiet();
    with.quiet();
    assert_eq!(normal(&with, &run), normal(&alone, &expected));
    assert_eq!(with.runs(Purpose::Reading).len(), 1);
}

/// `text` with every UUID replaced.
fn regex_ids(text: &str) -> String {
    text.split(|c: char| !(c.is_ascii_hexdigit() || c == '-'))
        .filter(|word| uuid::Uuid::parse_str(word).is_ok())
        .fold(text.to_owned(), |text, id| text.replace(id, "ID"))
}

/// Another model takes the part: what the previous one did stops, and its messages are not the new
/// one's.
#[test]
fn a_change_of_model_takes_over_the_part() {
    let fixture = Fixture::new(
        [say("Yes."), hold(say("never")), say("Still yes.")],
        [say("No."), Line::Silence],
    );
    fixture.ask("Right?");
    fixture.running(Purpose::Exchange, 1);
    let mut other = choice();
    other.reasoning_effort = "deep".into();
    fixture
        .app()
        .set_companion(&fixture.discussion, other.clone())
        .unwrap();
    fixture.quiet();
    assert_eq!(fixture.who(), ["person", "main", "second"]);
    let state = fixture.state();
    assert_eq!(state.companion, Some(other));
    assert!(state.can_continue);
    fixture
        .app()
        .continue_exchange(&fixture.discussion)
        .unwrap();
    fixture.quiet();
    assert_eq!(fixture.who(), ["person", "main", "second", "main"]);
}

/// Where a discussion cannot have one it is not offered, and nothing can bring it in.
#[test]
fn a_second_agent_is_offered_only_where_it_can_take_part() {
    let fixture = Fixture::alone([]);
    assert!(fixture.state().may_add);
    fixture.eligible(false);
    assert!(!fixture.state().may_add);
    let refused = fixture.app().set_companion(&fixture.discussion, choice());
    assert!(
        matches!(refused, Err(WorkbenchError::Conflict(_))),
        "{refused:?}"
    );
    fixture.eligible(true);
    let mut other = choice();
    other.model.provider = ProviderKind::OpenCode;
    let refused = fixture.app().set_companion(&fixture.discussion, other);
    assert!(
        matches!(refused, Err(WorkbenchError::InvalidInput(_))),
        "{refused:?}"
    );
}

/// The list, a side chat about its message and the copied discussion tell the second agent from the
/// person's own.
#[test]
fn its_message_is_told_from_the_main_agents_outside_the_discussion() {
    let fixture = Fixture::new([], [say("No.")]);
    let answer = fixture.ask_second("Right?");
    fixture.quiet();
    let app = fixture.app();
    let specification = app
        .conversation_snapshot(&fixture.discussion)
        .unwrap()
        .conversation
        .specification_id
        .unwrap();
    let page = app
        .discussion_summaries(
            &specification,
            None,
            DiscussionFilter::All,
            DiscussionSort::LatestActivity,
            None,
        )
        .unwrap();
    assert!(page.items[0].preview.as_ref().unwrap().second_agent);
    let side_chat = app
        .start_side_chat_draft(&fixture.discussion, &answer, "No")
        .unwrap();
    let parent = side_chat.side_chat_parent.unwrap();
    assert!(parent.parent_author.unwrap().second_agent);
    let copied = app.export_discussion(&fixture.discussion).unwrap();
    assert!(
        copied.contains("## Comment to the second agent\n\nRight?\n\n## Second agent\n\nNo."),
        "{copied}"
    );
}

/// A fork copies both agents' messages as they are and starts with one agent.
#[test]
fn a_fork_keeps_the_messages_and_has_one_agent() {
    let mut fixture = Fixture::new([say("Yes."), say("Fair.")], [say("No."), Line::Silence]);
    let answer = {
        fixture.ask("Right?");
        fixture.quiet();
        fixture.runs(Purpose::Exchange)[0].run_id.clone()
    };
    // Without a copy of the session, the fork starts from the transcript.
    let session: String = fixture
        .database()
        .query_row(
            "SELECT provider_thread_id FROM agent_contexts WHERE conversation_id=?1",
            [&fixture.discussion],
            |row| row.get(0),
        )
        .unwrap();
    fake::set_fork_mode(&session, fake::ForkMode::RejectBeforeResponse);
    let fork = fixture
        .app()
        .fork_discussion(&fixture.discussion, &answer)
        .unwrap();
    fixture.discussion = fork.conversation_id;
    assert_eq!(fixture.who(), ["person", "main", "second", "main"]);
    assert_eq!(fixture.state().companion, None);
    rehearse(&fixture.discussion, [], []);
    let next = fixture.ask("Next?");
    fixture.quiet();
    let next = fixture.input(&next);
    assert!(
        next.contains("the second agent (Fake provider fake-model)"),
        "{next}"
    );
    assert_eq!(fixture.who()[4..], ["person", "main"]);
}

/// An automatic answer in a specification that is edited in place neither takes the folder from the
/// person's other discussions nor claims what the person changes meanwhile.
#[test]
fn an_automatic_answer_leaves_the_folder_to_others() {
    let mut fixture = Fixture::new([say("Yes."), hold(say("Right."))], [say("No.")]);
    fixture.ask("Right?");
    fixture.running(Purpose::Exchange, 1);
    let specification = fixture
        .app()
        .conversation_snapshot(&fixture.discussion)
        .unwrap()
        .conversation
        .specification_id
        .unwrap();
    fixture
        .app()
        .core
        .in_place_turns()
        .require_free(&specification)
        .unwrap();
    std::fs::write(fixture.root.join("spec/README.md"), "# Mine\n").unwrap();
    release(&fixture.discussion);
    fixture.quiet();
    fixture.reopen();
    assert_eq!(fixture.who(), ["person", "main", "second", "main"]);
    let changes: i64 = fixture
        .database()
        .query_row("SELECT COUNT(*) FROM proposals", [], |row| row.get(0))
        .unwrap();
    assert_eq!(changes, 0);
}

impl Fixture {
    /// The provider sessions of the second agent's runs, oldest first, as the runs recorded them.
    fn second_session(&self) -> (String, Option<String>) {
        self.database()
            .query_row(
                "SELECT context_id,provider_thread_id FROM discussion_companions
                 WHERE conversation_id=?1",
                [&self.discussion],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    }

    fn main_session(&self) -> (String, Option<String>) {
        self.database()
            .query_row(
                "SELECT context_id,provider_thread_id FROM agent_contexts WHERE conversation_id=?1",
                [&self.discussion],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    }

    /// The tools that the session of `context_id` is offered now.
    fn tools(&self, context_id: &str) -> serde_json::Value {
        self.call_tools(context_id, "tools/list", serde_json::Value::Null)["tools"].clone()
    }

    fn call_tools(
        &self,
        context_id: &str,
        method: &str,
        params: serde_json::Value,
    ) -> serde_json::Value {
        let core = &self.app().core;
        let offered = core.peer_spec_tools().offer(core, context_id).unwrap();
        let crate::agent::extensions::McpTransport::Http { token, .. } = &offered.transport else {
            panic!("the tools are served over HTTP")
        };
        let request = serde_json::json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
        crate::agent::tools::dispatch(core, token, &request).unwrap()["result"].clone()
    }
}

/// The second agent has one session of its own: a later run resumes it with the same instructions
/// and tools and receives only what is new, whether it reads or answers the person. The main
/// agent's session is unchanged by all of it.
#[test]
fn the_second_agent_keeps_one_session_and_receives_only_what_is_new() {
    let fixture = Fixture::new(
        [say("Use retries."), say("Three.")],
        [
            hold(Line::Silence),
            hold(say("Ask the owner.")),
            Line::Silence,
        ],
    );
    fixture.ask("How?");
    let reading = fixture.running(Purpose::Reading, 1);
    let (session, main) = (fixture.second_session(), fixture.main_session());
    assert_ne!(session, main);
    let tools = fixture.tools(&session.0);
    assert_eq!(tools.as_array().unwrap().len(), 1);
    assert_eq!(tools[0]["name"], "contribute");
    release(&fixture.discussion);
    fixture.quiet();
    let first = fixture.input(&reading);
    assert!(first.contains("<peerspec_companion>"), "{first}");
    assert!(first.contains("How?"));

    let reply = fixture.ask_second("And you?");
    fixture.running(Purpose::Reply, 1);
    assert_eq!(
        fixture.tools(&session.0),
        tools,
        "one tool list in every run"
    );
    let refused = fixture.call_tools(
        &session.0,
        "tools/call",
        serde_json::json!({"name":"contribute","arguments":{"text":"Twice."}}),
    );
    assert_eq!(refused["isError"], true, "the final text is the answer");
    release(&fixture.discussion);
    fixture.quiet();
    let second = fixture.input(&reply);
    assert!(second.contains("And you?"));
    for held in [
        "How?",
        "Use retries.",
        "<peerspec_companion>",
        "<peerspec_instructions>",
    ] {
        assert!(!second.contains(held), "{held}: {second}");
    }

    fixture.ask("How many?");
    fixture.quiet();
    let third = fixture.input(&fixture.runs(Purpose::Reading)[1].run_id);
    for new in ["How many?", "Three."] {
        assert_eq!(third.matches(new).count(), 1, "{new}: {third}");
    }
    for held in [
        "Ask the owner.",
        "And you?",
        "Use retries.",
        "<peerspec_companion>",
    ] {
        assert!(!third.contains(held), "{held}: {third}");
    }
    assert_eq!(fixture.second_session(), session);
    assert_eq!(fixture.main_session(), main);
}

/// A lost session is replaced, and the new one receives the discussion: at once for a message of the
/// person, otherwise with the next answer.
#[test]
fn a_lost_session_starts_anew_with_the_discussion() {
    let fixture = Fixture::new(
        [say("Use retries."), say("Three."), say("Yes.")],
        [
            say("Unbounded?"),
            Line::Lost,
            Line::Silence,
            Line::Lost,
            say("Here."),
        ],
    );
    fixture.ask("How?");
    fixture.quiet();
    assert_eq!(fixture.runs(Purpose::Reading).len(), 2, "not repeated");
    fixture.ask("Sure?");
    fixture.quiet();
    let readings = fixture.runs(Purpose::Reading);
    assert_eq!(readings.len(), 3);
    assert_ne!(readings[1].context_id, readings[2].context_id);
    let input = fixture.input(&readings[2].run_id);
    for text in [
        "How?",
        "Use retries.",
        "Unbounded?",
        "Three.",
        "<peerspec_companion>",
    ] {
        assert_eq!(input.matches(text).count(), 1, "{text}: {input}");
    }
    assert!(input.contains("\"from\":\"you\""), "{input}");
    assert!(
        !fixture.state().can_continue,
        "the person's message ended the exchange"
    );

    fixture.ask_second("Are you there?");
    fixture.quiet();
    assert_eq!(fixture.messages().last().unwrap().1, "Here.");
    let replies = fixture.runs(Purpose::Reply);
    assert_eq!(replies.len(), 2);
    assert_eq!(
        fixture.input(&replies[1].run_id).matches("Three.").count(),
        1
    );
    assert_eq!(fixture.state().failed_run, None);

    // A session that cannot be opened at all is not tried again.
    let fixture = Fixture::new([say("Yes.")], [Line::Lost]);
    fixture.ask("Right?");
    fixture.quiet();
    assert_eq!(fixture.runs(Purpose::Reading).len(), 1);
}

/// What a stopped or discarded reading received is not sent again and nothing is lost; the agent
/// learns that its message was not posted.
#[test]
fn a_stopped_or_discarded_reading_keeps_the_session() {
    // The person's message to the second agent stops its reading and goes first.
    let fixture = Fixture::new([say("Yes.")], [hold(say("never")), say("Fine.")]);
    fixture.ask("Right?");
    let reading = fixture.running(Purpose::Reading, 1);
    let session = fixture.second_session();
    let reply = fixture.ask_second("What do you think?");
    fixture.quiet();
    assert_eq!(
        fixture.app().agent_run(&reading).unwrap().status,
        AgentRunStatus::Stopped
    );
    assert_eq!(
        fixture.who(),
        ["person", "main", "person to second", "second"]
    );
    assert_eq!(fixture.second_session(), session);
    let input = fixture.input(&reply);
    assert!(!input.contains("Yes."), "it has the answer: {input}");
    assert!(!input.contains("was not posted"), "{input}");

    let fixture = Fixture::new(
        [say("Yes."), say("Later.")],
        [hold(say("No.")), Line::Silence],
    );
    fixture.ask("Right?");
    fixture.running(Purpose::Reading, 1);
    let session = fixture.second_session();
    fixture
        .database()
        .execute("UPDATE discussion_companions SET exchange='newer'", [])
        .unwrap();
    release(&fixture.discussion);
    fixture.quiet();
    assert_eq!(fixture.who(), ["person", "main"]);
    fixture.ask("And then?");
    fixture.quiet();
    assert_eq!(fixture.second_session(), session);
    let input = fixture.input(&fixture.runs(Purpose::Reading)[1].run_id);
    assert!(
        input.contains("Your last contribution was not posted"),
        "{input}"
    );
    assert!(!input.contains("Yes."), "{input}");
    assert_eq!(input.matches("Later.").count(), 1, "{input}");
}

/// Continue after Stop reads the answer the session holds already without sending it again.
#[test]
fn an_answer_the_session_holds_is_not_sent_again() {
    let fixture = Fixture::new(
        [say("Yes."), say("Fair point.")],
        [say("No."), hold(say("never")), Line::Silence],
    );
    fixture.ask("Right?");
    let reading = fixture.running(Purpose::Reading, 2);
    fixture.stop(&reading);
    fixture
        .app()
        .continue_exchange(&fixture.discussion)
        .unwrap();
    fixture.quiet();
    let input = fixture.input(&fixture.runs(Purpose::Reading)[2].run_id);
    assert!(!input.contains("Fair point."), "{input}");
    assert!(input.contains("You already have it."), "{input}");
    assert!(input.contains("Suppose the person does exactly what the answer says."));
}

/// The guard: a message without content, or one it wrote before, is silence, and nobody is told.
#[test]
fn a_message_that_says_nothing_new_is_silence() {
    let fixture = Fixture::new(
        [say("Yes."), say("Still yes."), say("Really.")],
        [say("No."), say("No."), say("Nothing to add.")],
    );
    fixture.ask("Right?");
    fixture.quiet();
    assert_eq!(fixture.who(), ["person", "main", "second", "main"]);
    assert!(!fixture.state().can_continue, "silence ended the exchange");
    fixture.ask("Sure?");
    fixture.quiet();
    assert_eq!(fixture.who()[4..], ["person", "main"]);
    let input = fixture.input(&fixture.runs(Purpose::Reading)[2].run_id);
    assert!(!input.contains("not posted"), "{input}");
}

/// Calls `happens` the next time a request is prepared on this thread.
fn in_the_meantime(happens: impl FnOnce() + 'static) {
    MEANWHILE.with(|hook| *hook.borrow_mut() = Some(Box::new(happens)));
}

/// Lets the held line of `fixture` go once a request is being prepared, and waits until the main
/// agent works by itself on what the second one then said.
fn released_in_the_meantime(fixture: &Fixture) {
    let database = fixture.root.join("state/workbench.sqlite");
    let discussion = fixture.discussion.clone();
    in_the_meantime(move || {
        release(&discussion);
        let database = Connection::open(database).unwrap();
        wait(|| {
            database
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM exchange_turns x JOIN agent_runs r ON r.id=x.run_id
                         WHERE json_extract(r.snapshot,'$.status')='Running')",
                    [],
                    |row| row.get(0),
                )
                .unwrap()
        });
    });
}

/// A reading that ends while the person's message is prepared starts the main agent's automatic
/// answer. That one is stopped: the message is neither refused, nor queued behind it, nor steered
/// into it, and nothing is posted after it but its answer.
#[test]
fn an_automatic_answer_that_starts_meanwhile_gives_way_to_the_person() {
    for (way, last) in [
        ("main", ["person", "main"]),
        ("second", ["person to second", "second"]),
        ("follow-up", ["person", "main"]),
        ("steer", ["person", "main"]),
    ] {
        let fixture = Fixture::new(
            [say("Yes."), hold(say("never")), say("Then a queue.")],
            [hold(say("No.")), say("Here.")],
        );
        fixture.ask("Right?");
        fixture.running(Purpose::Reading, 1);
        match way {
            "main" | "second" => {
                let to = if way == "main" {
                    ComposerRecipient::OwnAgent
                } else {
                    ComposerRecipient::SecondAgent
                };
                let request = fixture.request("Drop it.", to, true);
                released_in_the_meantime(&fixture);
                started(fixture.app().submit_and_act(request).unwrap());
            }
            _ => {
                let mut request = fixture.follow_up_request("Drop it.");
                request.steer = way == "steer";
                released_in_the_meantime(&fixture);
                let receipt = fixture.app().queue_follow_up(request).unwrap();
                assert!(
                    matches!(receipt, FollowUpReceipt::Submitted { .. }),
                    "{way}: {receipt:?}"
                );
            }
        }
        assert!(MEANWHILE.with(|hook| hook.borrow().is_none()), "{way}");
        fixture.quiet();
        let expected = [&["person", "main", "second"][..], &last].concat();
        assert_eq!(fixture.who()[..5], expected, "{way}");
        assert_eq!(
            fixture.runs(Purpose::Exchange)[0].status,
            AgentRunStatus::Stopped,
            "{way}"
        );
    }
}

/// A follow-up that was already accepted is answered with the same receipt, although its draft is
/// gone.
#[test]
fn a_repeated_follow_up_needs_no_draft() {
    let fixture = Fixture::alone([hold(say("One.")), say("Two.")]);
    fixture.ask("First?");
    fixture.running(Purpose::Ordinary, 1);
    let request = fixture.follow_up_request("Second?");
    let app = fixture.app();
    let receipt = app.queue_follow_up(request.clone()).unwrap();
    let again = app.queue_follow_up(request).unwrap();
    assert_eq!(format!("{again:?}"), format!("{receipt:?}"));
    release(&fixture.discussion);
    fixture.quiet();
    assert_eq!(fixture.who(), ["person", "main", "person", "main"]);
}

/// A refused request stops nothing: the two agents go on.
#[test]
fn a_refused_message_leaves_the_exchange_alone() {
    let fixture = Fixture::new([say("Yes.")], [hold(say("No."))]);
    fixture.ask("Right?");
    let reading = fixture.running(Purpose::Reading, 1);
    let mut stale = fixture.request("Wait.", ComposerRecipient::OwnAgent, true);
    stale.draft_revision -= 1;
    assert!(fixture.app().submit_and_act(stale).is_err());
    assert_eq!(
        fixture.app().agent_run(&reading).unwrap().status,
        AgentRunStatus::Running
    );
    release(&fixture.discussion);
    fixture.quiet();
    assert_eq!(fixture.who()[..3], ["person", "main", "second"]);
}

/// The second agent is itself by its identity: one brought in after another was removed is told that
/// those messages are an earlier one's, and never runs an answer prepared for that one.
#[test]
fn a_second_agent_is_not_the_one_before_it() {
    let fixture = Fixture::new([say("Yes."), say("Still.")], [say("No."), Line::Silence]);
    fixture.ask("Right?");
    fixture.quiet();
    let app = fixture.app();
    app.remove_companion(&fixture.discussion).unwrap();
    app.set_companion(&fixture.discussion, choice()).unwrap();
    rehearse(&fixture.discussion, [], [say("Hello.")]);
    let run = fixture.ask_second("Who are you?");
    fixture.quiet();
    let input = fixture.input(&run);
    assert!(input.contains("No."), "{input}");
    assert!(!input.contains("\"from\":\"you\""), "{input}");

    let request = fixture.request("Still there?", ComposerRecipient::SecondAgent, true);
    let before = fixture.who();
    let database = fixture.root.join("state/workbench.sqlite");
    in_the_meantime(move || {
        Connection::open(database)
            .unwrap()
            .execute("UPDATE discussion_companions SET id='another'", [])
            .unwrap();
    });
    let refused = app.submit_and_act(request);
    assert!(
        matches!(refused, Err(WorkbenchError::Conflict(_))),
        "{refused:?}"
    );
    assert_eq!(fixture.who(), before, "the message stays a draft");
}

/// Retry of the second agent's failed answer is that agent's answer. Nobody answers for it when it is
/// gone, and an automatic run is never retried by hand.
#[test]
fn a_failed_answer_of_the_second_agent_is_retried_by_it() {
    let fixture = Fixture::new(
        [say("Yes."), Line::Fail],
        [Line::Fail, say("Here."), Line::Fail, say("No.")],
    );
    let app = fixture.app();
    let failed = fixture.ask_second("Are you there?");
    fixture.quiet();
    assert_eq!(fixture.state().failed_run, failure(&failed, true));
    let listed = app.conversation_work_steps(&fixture.discussion).unwrap();
    assert!(
        listed.iter().any(|run| run.run_id == failed),
        "one to retry"
    );
    app.retry_failed_run(&failed, &id()).unwrap();
    fixture.quiet();
    assert_eq!(fixture.who(), ["person to second", "second"]);
    assert_eq!(fixture.runs(Purpose::Reply).len(), 2);
    assert!(fixture.runs(Purpose::Ordinary).is_empty());
    assert_eq!(fixture.state().failed_run, None);
    assert!(app.retry_failed_run(&failed, &id()).is_err(), "it answered");

    let failed = fixture.ask_second("And now?");
    fixture.quiet();
    app.dismiss_run_failure(&failed).unwrap();
    assert_eq!(fixture.state().failed_run, None, "the person has seen it");

    fixture.ask("Right?");
    fixture.quiet();
    let automatic = &fixture.runs(Purpose::Exchange)[0];
    assert_eq!(automatic.status, AgentRunStatus::Failed);
    assert!(app.retry_failed_run(&automatic.run_id, &id()).is_err());

    app.remove_companion(&fixture.discussion).unwrap();
    let before = fixture.who();
    assert!(app.retry_failed_run(&failed, &id()).is_err());
    fixture.quiet();
    assert_eq!(fixture.who(), before);
}

/// What the second agent reads afterwards does not hide that it still owes the person an answer.
#[test]
fn a_failed_answer_is_offered_again_after_a_silent_reading() {
    let fixture = Fixture::new([say("Yes.")], [Line::Fail, Line::Silence, say("Here.")]);
    let app = fixture.app();
    let failed = fixture.ask_second("Are you there?");
    fixture.quiet();
    fixture.ask("Right?");
    fixture.quiet();
    assert_eq!(fixture.runs(Purpose::Reading).len(), 1);
    assert_eq!(fixture.state().failed_run, failure(&failed, true));
    app.retry_failed_run(&failed, &id()).unwrap();
    fixture.quiet();
    assert_eq!(fixture.who().last(), Some(&"second"));
    assert_eq!(fixture.state().failed_run, None);
}

/// Retry ends an exchange that waits for the person, as posting the message again would.
#[test]
fn a_retried_answer_ends_a_paused_exchange() {
    let fixture = Fixture::new(
        [say("Yes."), hold(say("never"))],
        [Line::Fail, say("No."), say("Here.")],
    );
    let app = fixture.app();
    let failed = fixture.ask_second("Are you there?");
    fixture.quiet();
    fixture.ask("Right?");
    let turn = fixture.running(Purpose::Exchange, 1);
    fixture.stop(&turn);
    fixture.quiet();
    assert!(fixture.state().can_continue);
    app.retry_failed_run(&failed, &id()).unwrap();
    fixture.quiet();
    assert_eq!(
        fixture.who(),
        ["person to second", "person", "main", "second", "second"]
    );
    assert!(!fixture.state().can_continue);
}

/// Continue changes nothing when the two cannot go on, and is not on offer while one of them works by
/// itself.
#[test]
fn a_refused_continue_changes_nothing() {
    let fixture = Fixture::new(
        [say("Yes."), hold(say("never")), hold(say("Sure."))],
        [say("No.")],
    );
    fixture.ask("Right?");
    let turn = fixture.running(Purpose::Exchange, 1);
    assert!(!fixture.state().can_continue);
    fixture.stop(&turn);
    assert!(fixture.state().can_continue);
    let row = || -> String {
        fixture
            .database()
            .query_row(
                "SELECT exchange||exchange_state||rounds FROM discussion_companions",
                [],
                |row| row.get(0),
            )
            .unwrap()
    };
    let before = row();
    fixture.eligible(false);
    let app = fixture.app();
    assert!(app.continue_exchange(&fixture.discussion).is_err());
    assert_eq!(row(), before);
    fixture.eligible(true);
    app.continue_exchange(&fixture.discussion).unwrap();
    fixture.running(Purpose::Exchange, 2);
    assert!(!fixture.state().can_continue, "it goes on");
    assert!(app.continue_exchange(&fixture.discussion).is_err());
    release(&fixture.discussion);
    fixture.quiet();
}

/// A second agent that cannot read an answer, as after its provider was turned off, does not go
/// unnoticed: the exchange waits, and continuing it says why or reads the answer.
#[test]
fn a_reading_that_cannot_start_waits_for_the_person() {
    let fixture = Fixture::new([say("Yes.")], [say("No.")]);
    let app = fixture.app();
    let model = |id: &str| {
        fixture
            .database()
            .execute(
                "UPDATE discussion_companions SET model=json_set(model,'$.model_id',?1)",
                [id],
            )
            .unwrap();
    };
    model("gone");
    fixture.ask("Right?");
    fixture.quiet();
    assert!(fixture.runs(Purpose::Reading).is_empty());
    assert!(fixture.state().can_continue);
    assert!(app.continue_exchange(&fixture.discussion).is_err());
    assert!(fixture.state().can_continue, "it still waits");
    model(fake::MODEL);
    app.continue_exchange(&fixture.discussion).unwrap();
    fixture.quiet();
    assert_eq!(fixture.who()[..3], ["person", "main", "second"]);

    let fixture = Fixture::new([say("Yes.")], []);
    fixture.eligible(false);
    let run = fixture.ask("Right?");
    fixture.quiet();
    fixture.eligible(true);
    fixture
        .submit("A note.", ComposerRecipient::Chat, false)
        .unwrap();
    fixture
        .database()
        .execute(
            "UPDATE discussion_companions SET model=json_set(model,'$.model_id','gone')",
            [],
        )
        .unwrap();
    fixture.app().settle_exchange(&run);
    assert!(!fixture.state().can_continue, "nothing to read any more");
}

/// A run that never starts ends the exchange like any failed one.
#[test]
fn a_run_that_cannot_start_pauses_the_exchange() {
    let fixture = Fixture::new([say("Yes."), hold(say("never"))], [say("No.")]);
    fixture.ask("Right?");
    let turn = fixture.running(Purpose::Exchange, 1);
    fixture.stop(&turn);
    REFUSED_THREADS.set(1);
    fixture
        .app()
        .continue_exchange(&fixture.discussion)
        .unwrap();
    assert_eq!(REFUSED_THREADS.get(), 0);
    fixture.quiet();
    assert_eq!(
        fixture.runs(Purpose::Exchange)[1].status,
        AgentRunStatus::Failed
    );
    assert!(fixture.state().can_continue);
}

/// Opening the delete dialog stops nothing, and what the two do by themselves meanwhile does not
/// change what the person confirmed.
#[test]
fn the_delete_dialog_stops_nothing() {
    let fixture = Fixture::new(
        [say("Yes."), hold(say("never"))],
        [hold(Line::Silence), say("No.")],
    );
    let app = fixture.app();
    let token = || {
        app.preview_discussion_deletion(&fixture.discussion)
            .unwrap()
            .revision_token
    };
    fixture.ask("Right?");
    let reading = fixture.running(Purpose::Reading, 1);
    let shown = token();
    assert_eq!(
        app.agent_run(&reading).unwrap().status,
        AgentRunStatus::Running
    );
    release(&fixture.discussion);
    fixture.quiet();
    assert_eq!(token(), shown);
    app.delete_discussion(&fixture.discussion, &shown).unwrap();
}

/// Closing the project and a repository operation end what the two do by themselves first, in its own
/// discussions and in those of its specifications.
#[test]
fn project_and_repository_operations_end_automatic_runs() {
    use crate::Cancellation;
    for held in [Purpose::Reading, Purpose::Exchange] {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-spec-companion-{}", id()));
        let repository = root.join("repository");
        std::fs::create_dir_all(repository.join(".specs/shared")).unwrap();
        std::fs::write(repository.join(".specs/shared/README.md"), "# Shared\n").unwrap();
        for arguments in [
            &["init", "--initial-branch=main"][..],
            &["add", "."],
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@example.com",
                "commit",
                "-m",
                "One",
            ],
        ] {
            let status = std::process::Command::new("git")
                .current_dir(&repository)
                .args(arguments)
                .output()
                .unwrap()
                .status;
            assert!(status.success());
        }
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let project = app
            .add_project(
                repository.to_str().unwrap(),
                "Repository",
                crate::ProjectTrust::Trusted,
            )
            .unwrap()
            .project_id;
        let specification = app.list_catalog().unwrap().projects[0].specifications[0]
            .id
            .clone();
        app.configure_agent(choice()).unwrap();
        let discussions = [
            discussion_of(&app, &DiscussionOwner::project(&project)),
            discussion(&app, &specification),
        ];
        for discussion in &discussions {
            let (main, second) = match held {
                Purpose::Reading => (
                    vec![say("Yes."), say("Yes.")],
                    vec![hold(say("a")), hold(say("b"))],
                ),
                _ => (
                    vec![say("Yes."), hold(say("a")), say("Yes."), hold(say("b"))],
                    vec![say("No."), say("Not yet.")],
                ),
            };
            rehearse(discussion, main, second);
            app.set_companion(discussion, choice()).unwrap();
        }
        let mut fixture = Fixture {
            root,
            app: Some(app),
            discussion: String::new(),
        };
        let both_at_work = |fixture: &mut Fixture, count: usize| {
            discussions.clone().map(|discussion| {
                fixture.discussion = discussion;
                fixture.ask("Right?");
                fixture.running(held, count)
            })
        };
        let first = both_at_work(&mut fixture, 1);
        let app = fixture.app();
        let generation = |app: &Workbench| {
            let catalog = app.list_catalog().unwrap();
            let project = catalog.projects.iter().find(|row| row.id == project);
            project.unwrap().catalog_generation
        };
        let revision = app
            .repository_snapshot(&project, &Cancellation::new())
            .unwrap()
            .unwrap()
            .revision;
        app.switch_repository_branch(
            &project,
            generation(app),
            &revision,
            "refs/heads/main",
            Some("another"),
            &crate::OperationId::new(&id()).unwrap(),
            &Cancellation::new(),
        )
        .unwrap();
        for run in first {
            assert_eq!(app.agent_run(&run).unwrap().status, AgentRunStatus::Stopped);
        }

        let second = both_at_work(&mut fixture, 2);
        let app = fixture.app();
        app.remove_project(&project, generation(app)).unwrap();
        for run in second {
            assert_eq!(app.agent_run(&run).unwrap().status, AgentRunStatus::Stopped);
        }
    }
}

/// A next message meant for the second agent goes to the person's own agent once it is removed.
#[test]
fn remove_takes_back_the_saved_recipient() {
    let fixture = Fixture::new([], [say("Here.")]);
    fixture.ask_second("Are you there?");
    fixture.quiet();
    let connection = fixture.database();
    let saved = || {
        crate::conversations::preferences::for_conversation(&connection, &fixture.discussion)
            .unwrap()
            .to
    };
    connection
        .execute(
            "UPDATE conversations SET composer_preferences=json_set(composer_preferences,'$.to',json_object('kind','second_agent'))
             WHERE id=?1",
            [&fixture.discussion],
        )
        .unwrap();
    assert_eq!(saved(), ComposerRecipient::SecondAgent);
    fixture.app().remove_companion(&fixture.discussion).unwrap();
    assert_eq!(saved(), ComposerRecipient::OwnAgent);
}

/// While Settings allow none, a discussion is one with one agent, whatever the two were doing; once
/// allowed again, its second agent goes on in the same session.
#[test]
fn settings_that_allow_no_second_agent_end_its_part_until_they_do() {
    for held in [Purpose::Reading, Purpose::Exchange, Purpose::Reply] {
        let (main, second) = match held {
            Purpose::Exchange => (
                vec![say("Yes."), hold(say("never")), say("Later."), say("Now.")],
                vec![say("No."), Line::Silence],
            ),
            _ => (
                vec![say("Yes."), say("Later."), say("Now.")],
                vec![hold(say("never")), Line::Silence],
            ),
        };
        let mut fixture = Fixture::new(main, second);
        if held == Purpose::Reply {
            fixture.ask_second("Are you there?");
        } else {
            fixture.ask("Right?");
        }
        fixture.running(held, 1);
        let before = fixture.who();
        fixture.app().set_second_agent_allowed(false).unwrap();
        fixture.quiet();
        assert_eq!(fixture.runs(held)[0].status, AgentRunStatus::Stopped);
        assert_eq!(fixture.who(), before);

        fixture.reopen();
        let app = fixture.app();
        assert!(!app.second_agent_allowed().unwrap(), "kept over a restart");
        let state = fixture.state();
        assert_eq!(
            (state.companion, state.may_add, state.can_continue),
            (None, false, false)
        );
        assert_eq!(state.failed_run, None);
        assert!(app.set_companion(&fixture.discussion, choice()).is_err());
        assert!(app.continue_exchange(&fixture.discussion).is_err());
        assert!(matches!(
            fixture.submit("And you?", ComposerRecipient::SecondAgent, true),
            Err(WorkbenchError::Conflict(_))
        ));
        let readings = fixture.runs(Purpose::Reading).len();
        fixture.ask("Later?");
        fixture.quiet();
        assert_eq!(fixture.runs(Purpose::Reading).len(), readings);
        let main = fixture.main_session().0;
        assert!(!is_with_main_agent(&fixture.database(), &main).unwrap());

        let session = fixture.second_session();
        app.set_second_agent_allowed(true).unwrap();
        assert_eq!(fixture.state().companion, Some(choice()));
        assert!(is_with_main_agent(&fixture.database(), &main).unwrap());
        fixture.ask("Now?");
        fixture.quiet();
        assert_eq!(fixture.runs(Purpose::Reading).len(), readings + 1);
        assert_eq!(fixture.second_session().0, session.0);
    }
}

/// Ask on a held follow-up goes before an automatic answer, like every request of the person.
#[test]
fn a_held_follow_up_is_asked_before_an_automatic_answer() {
    let fixture = Fixture::new(
        [
            hold(say("never")),
            say("Yes."),
            hold(say("never")),
            say("Two."),
        ],
        [say("No."), Line::Silence],
    );
    let app = fixture.app();
    let first = fixture.ask("First?");
    fixture.running(Purpose::Ordinary, 1);
    fixture.follow_up("Second?");
    fixture.stop(&first);
    fixture.ask("Right?");
    fixture.running(Purpose::Exchange, 1);
    let held = app.list_follow_ups(&fixture.discussion).unwrap().follow_ups[0].clone();
    let asked = app.ask_follow_up_now(&held.id, held.version).unwrap();
    assert!(
        matches!(asked, crate::agent::FollowUpAsked::Sent(_)),
        "{asked:?}"
    );
    fixture.quiet();
    assert_eq!(
        fixture.who(),
        ["person", "person", "main", "second", "person", "main"]
    );
}

/// The exchange is not on offer while the main agent works on something the person asked for
/// without writing.
#[test]
fn an_exchange_is_not_continued_beside_a_turn() {
    let fixture = Fixture::new(
        [say("Yes."), hold(say("never")), hold(say("Sure."))],
        [say("No."), Line::Silence],
    );
    let app = fixture.app();
    fixture.ask("Right?");
    let turn = fixture.running(Purpose::Exchange, 1);
    fixture.stop(&turn);
    assert!(fixture.state().can_continue);
    act_again(&fixture).unwrap();
    fixture.running(Purpose::Ordinary, 2);
    assert!(!fixture.state().can_continue);
    assert!(app.continue_exchange(&fixture.discussion).is_err());
    release(&fixture.discussion);
    fixture.quiet();
}

/// Play: the main agent acts on the person's latest message.
fn act_again(fixture: &Fixture) -> Result<AgentRun, WorkbenchError> {
    let app = fixture.app();
    let message = app
        .latest_human_message(&fixture.discussion)
        .unwrap()
        .unwrap();
    act_on(fixture, &message.id)
}

fn act_on(fixture: &Fixture, message_id: &str) -> Result<AgentRun, WorkbenchError> {
    let app = fixture.app();
    let version = app
        .read_conversation(&fixture.discussion)
        .unwrap()
        .message_version;
    app.begin_agent_action(
        &fixture.discussion,
        &id(),
        version,
        message_id,
        crate::agent::AgentActionIntent::Answer,
        None,
    )
}

/// The main agent never acts on what the person asked the second one, also once that one is gone; it
/// reads it as part of the discussion.
#[test]
fn a_question_to_the_second_agent_is_only_history_to_the_main_one() {
    let fixture = Fixture::new([say("Sure.")], [say("Here."), Line::Silence]);
    let app = fixture.app();
    let before = app.latest_human_message(&fixture.discussion).unwrap();
    fixture.ask_second("Delete the last chapter?");
    fixture.quiet();
    let question = app
        .list_messages(&fixture.discussion, 0)
        .unwrap()
        .into_iter()
        .find(|message| message.body.contains("chapter"))
        .unwrap();
    for removed in [false, true] {
        if removed {
            app.remove_companion(&fixture.discussion).unwrap();
        }
        let latest = app.latest_human_message(&fixture.discussion).unwrap();
        assert_eq!(latest.map(|m| m.id), before.as_ref().map(|m| m.id.clone()));
        let refused = act_on(&fixture, &question.id);
        assert!(refused.is_err(), "{refused:?}");
    }
    let run = act_again(&fixture).unwrap().run_id;
    fixture.quiet();
    let input = fixture.input(&run);
    assert_eq!(input.matches("last chapter").count(), 1, "{input}");
    assert!(input.contains("\"to\":\"the second agent\""), "{input}");
}

/// A message reaches the agent it was written to, with the model it had then, or nobody: not one
/// that took its place while a reading was being stopped for the message.
#[test]
fn a_message_is_bound_to_the_second_agent_it_was_written_to() {
    for change in ["id='another'", "reasoning_effort='other'"] {
        let fixture = Fixture::new([say("Yes.")], [hold(say("never")), say("Here.")]);
        fixture.ask("Right?");
        fixture.running(Purpose::Reading, 1);
        // A message starts the count of rounds again, the stop of the reading does not.
        fixture
            .database()
            .execute_batch(&format!(
                "UPDATE discussion_companions SET rounds=1;
                 CREATE TRIGGER another AFTER UPDATE OF exchange ON discussion_companions
                 WHEN NEW.rounds=1 BEGIN UPDATE discussion_companions SET {change}; END;"
            ))
            .unwrap();
        let refused = fixture.submit("Are you there?", ComposerRecipient::SecondAgent, true);
        assert!(
            matches!(refused, Err(WorkbenchError::Conflict(_))),
            "{change}: {refused:?}"
        );
        fixture
            .database()
            .execute_batch("DROP TRIGGER another")
            .unwrap();
        fixture.quiet();
        assert_eq!(fixture.who(), ["person", "main"], "{change}");
        assert_eq!(
            fixture.runs(Purpose::Reading)[0].status,
            AgentRunStatus::Stopped,
            "{change}"
        );
    }
}

/// The person's question is repeated after a lost session only while nothing newer was asked and no
/// other try was made.
#[test]
fn a_late_repetition_of_a_failed_answer_starts_nothing() {
    use super::exchange::Step;
    let fixture = Fixture::new(
        [],
        [Line::Fail, Line::Fail, say("Here."), say("Here again.")],
    );
    let app = fixture.app();
    let repeat = |failed: &AgentRun| -> Step {
        let connection = fixture.database();
        let companion = participant::taking_part(&connection, &fixture.discussion)
            .unwrap()
            .unwrap();
        Step {
            purpose: Purpose::Reply,
            conversation_id: fixture.discussion.clone(),
            companion_id: companion.id,
            message_id: running::answered_turn(&connection, &failed.run_id).unwrap(),
            exchange: Some(companion.exchange),
            failed_run_id: Some(failed.run_id.clone()),
        }
    };
    fixture.ask_second("Are you there?");
    fixture.quiet();
    let first = repeat(&fixture.runs(Purpose::Reply)[0]);
    app.retry_failed_run(first.failed_run_id.as_ref().unwrap(), &id())
        .unwrap();
    fixture.quiet();
    assert!(!app.start_step(&first).unwrap(), "it was tried again");

    let second = repeat(&fixture.runs(Purpose::Reply)[1]);
    fixture
        .submit("Never mind.", ComposerRecipient::Chat, false)
        .unwrap();
    assert!(!app.start_step(&second).unwrap(), "the person went on");
    assert_eq!(fixture.runs(Purpose::Reply).len(), 2);
    assert!(
        app.start_step(&repeat(&fixture.runs(Purpose::Reply)[1]))
            .unwrap()
    );
    fixture.quiet();
}

/// Ending a run that has just handed over ends what it handed over to, and waits for that.
#[test]
fn the_end_of_an_exchange_covers_the_run_it_went_on_to() {
    let fixture = Fixture::new([say("Yes."), hold(say("never"))], [say("No.")]);
    let app = fixture.app();
    fixture.ask("Right?");
    let turn = fixture.running(Purpose::Exchange, 1);
    let reading = fixture.runs(Purpose::Reading)[0].run_id.clone();
    app.end_automatic_runs(&[reading]).unwrap();
    assert_eq!(
        app.agent_run(&turn).unwrap().status,
        AgentRunStatus::Stopped
    );
    let working = |run: &crate::agent::ActiveRun| !run.worker.is_finished();
    assert!(
        !crate::execution::recover_lock(&app.agents.active)
            .values()
            .any(working)
    );
}

/// The worker of an automatic answer that has ended is still in the way of the person's message until
/// it settled the discussion, but never in its own.
#[test]
fn an_automatic_answer_is_in_the_way_until_it_settled() {
    use crate::agent::{ActiveRun, RunLane, WorkerPhase};
    let fixture = Fixture::new([], []);
    let app = fixture.app();
    let phase = std::sync::Arc::new(WorkerPhase::default());
    let (finish, finished) = std::sync::mpsc::channel::<()>();
    let handle = app.handle();
    let discussion = fixture.discussion.clone();
    let (checked, own) = std::sync::mpsc::channel();
    let (go, start) = std::sync::mpsc::channel::<()>();
    let worker = std::thread::spawn(move || {
        start.recv().unwrap();
        let app = handle.workbench().unwrap();
        let in_the_way =
            app.require_no_automatic_run(&*app.core.reads()?, |run| run.is_turn_of(&discussion));
        checked.send(in_the_way.is_ok()).unwrap();
        let _ = finished.recv();
        Ok(())
    });
    crate::execution::recover_lock(&app.agents.active).insert(
        id(),
        ActiveRun {
            conversation_id: fixture.discussion.clone(),
            specification_id: None,
            project_id: None,
            lane: RunLane::Turn,
            answer: true,
            automatic: true,
            cancellation: crate::Cancellation::new(),
            commands: std::sync::mpsc::sync_channel(1).0,
            worker,
            phase: phase.clone(),
        },
    );
    let free = || {
        app.require_no_automatic_run(&*app.core.reads().unwrap(), |run| {
            run.is_turn_of(&fixture.discussion)
        })
        .is_ok()
    };
    assert!(!free());
    go.send(()).unwrap();
    assert!(own.recv().unwrap(), "not in its own way");
    phase.settled();
    assert!(free());
    finish.send(()).unwrap();
}

/// The second agent's session is no worker context, so its compaction is no event of one.
#[test]
fn only_a_workers_compaction_is_a_worker_event() {
    let fixture = Fixture::new([], [say("Here.")]);
    fixture.ask_second("Are you there?");
    fixture.quiet();
    let run = &fixture.runs(Purpose::Reply)[0];
    let connection = fixture.database();
    let events = || -> i64 {
        crate::agent::scheduling::worker_context_compacted(&connection, run).unwrap();
        connection
            .query_row("SELECT COUNT(*) FROM editing_context_events", [], |row| {
                row.get(0)
            })
            .unwrap()
    };
    assert_eq!(events(), 0);
    connection
        .execute(
            "INSERT INTO editing_jobs(id,specification_id,conversation_id,mode,generation,ordinal,input,digest)
             VALUES(?1,?2,?3,'SingleWorker',0,0,'','')",
            [&run.run_id, run.specification_id.as_ref().unwrap(), &run.conversation_id],
        )
        .unwrap();
    assert_eq!(events(), 1);
}

/// A queued request whose discussion an automatic answer took in the meantime keeps its place.
#[test]
fn a_queued_request_waits_for_an_automatic_answer() {
    let fixture = Fixture::new([say("Yes."), say("Sure.")], [say("No."), Line::Silence]);
    let app = fixture.app();
    fixture.ask("Right?");
    fixture.quiet();
    let turn = fixture.runs(Purpose::Exchange).remove(0);
    let specification = turn.specification_id.unwrap();
    // The queue's own dispatcher stays away.
    let _lease = crate::agent::RunLease::acquire(app.core.directory(), &specification)
        .unwrap()
        .unwrap();
    let connection = fixture.database();
    // The other runs are only their reservations.
    connection.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
    let reserve = |run: &str, conversation: &str| {
        format!(
            "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id)
             VALUES('{run}','{conversation}','{specification}','test')"
        )
    };
    let release_all = || {
        fixture
            .database()
            .execute("DELETE FROM agent_reservations", [])
            .unwrap();
    };
    for run in 0..crate::agent::AGENT_CAPACITY {
        let run = format!("other-{run}");
        connection.execute(&reserve(&run, &run), []).unwrap();
    }
    let request = fixture.request("And then?", ComposerRecipient::OwnAgent, true);
    let action = app.submit_and_act(request).unwrap().action;
    assert!(matches!(action, SubmitAction::Queued { .. }), "{action:?}");
    release_all();

    let taken = reserve(&turn.run_id, &fixture.discussion);
    in_the_meantime(move || {
        connection.execute(&taken, []).unwrap();
    });
    assert!(app.dispatch_editing_head(&specification).unwrap());
    let state: String = fixture
        .database()
        .query_row("SELECT state FROM editing_jobs", [], |row| row.get(0))
        .unwrap();
    assert_eq!(state, "Queued");
    release_all();
}

/// The transcript is told whose run each one is.
#[test]
fn the_second_agents_runs_are_marked_in_the_work_listing() {
    let fixture = Fixture::new([say("Yes."), say("Sure.")], [say("No."), Line::Silence]);
    fixture.ask("Right?");
    fixture.quiet();
    let marked: Vec<bool> = fixture
        .app()
        .conversation_work_steps(&fixture.discussion)
        .unwrap()
        .into_iter()
        .map(|run| run.by_second_agent)
        .collect();
    assert_eq!(marked, [false, true, false]);
}

/// Whatever the person decides about the two agents, and every start and end of their runs, is
/// announced as a change of the discussion.
#[test]
fn every_step_of_the_exchange_announces_the_discussion() {
    let fixture = Fixture::alone([say("Yes."), hold(say("never")), hold(say("Sure."))]);
    let app = fixture.app();
    let announced = |after: u64| {
        app.core.changes().notices_after(after).into_iter().any(|notice| {
            matches!(&notice.kind, crate::ChangeKind::ConversationChanged { conversation_id, .. }
                if *conversation_id == fixture.discussion)
        })
    };
    let now = || app.core.changes().latest_sequence();
    let expect = |what: &str, change: &dyn Fn()| {
        let before = now();
        change();
        assert!(announced(before), "{what}");
    };
    rehearse(
        &fixture.discussion,
        [],
        [hold(say("No.")), hold(Line::Silence)],
    );
    expect("set", &|| {
        app.set_companion(&fixture.discussion, choice()).unwrap();
    });
    fixture.ask("Right?");
    let main = fixture.runs(Purpose::Ordinary)[0].run_id.clone();
    wait(|| app.agent_run(&main).unwrap().status == AgentRunStatus::Completed);
    // Its posted answer was the last change before the reading started.
    let answered = now();
    let reading = fixture.running(Purpose::Reading, 1);
    wait(|| fixture.state().working_run_id.as_deref() == Some(reading.as_str()));
    let started: Vec<_> = app.core.changes().notices_after(answered);
    assert!(
        started.iter().any(|notice| matches!(&notice.kind,
            crate::ChangeKind::RunChanged { run_id, .. } if *run_id == reading)),
        "the start of a reading"
    );
    expect("a contribution and the end of its reading", &|| {
        release(&fixture.discussion);
        fixture.running(Purpose::Exchange, 1);
        assert_eq!(fixture.state().working_run_id, None);
    });
    expect("the end of an automatic answer", &|| {
        let run = fixture.running(Purpose::Exchange, 1);
        app.stop_agent(&run).unwrap();
        fixture.quiet();
        assert!(fixture.state().can_continue);
    });
    expect("continue", &|| {
        app.continue_exchange(&fixture.discussion).unwrap();
    });
    fixture.running(Purpose::Exchange, 2);
    release(&fixture.discussion);
    fixture.running(Purpose::Reading, 2);
    expect("the end of a silent reading", &|| {
        release(&fixture.discussion);
        fixture.quiet();
    });
    expect("remove", &|| {
        app.remove_companion(&fixture.discussion).unwrap();
    });
}

/// A reading that was stopped, or was running when the app closed, did not fail.
#[test]
fn a_stopped_reading_is_no_failure() {
    let mut fixture = Fixture::new(
        [say("Yes."), say("Still.")],
        [hold(say("a")), hold(say("b"))],
    );
    fixture.ask("Right?");
    let reading = fixture.running(Purpose::Reading, 1);
    fixture.stop(&reading);
    assert_eq!(fixture.state().failed_run, None);
    fixture.ask("Sure?");
    fixture.running(Purpose::Reading, 2);
    fixture.reopen();
    fixture.quiet();
    assert_eq!(fixture.state().failed_run, None);
}
