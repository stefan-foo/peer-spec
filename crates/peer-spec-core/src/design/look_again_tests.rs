//! The look-again pass (SPEC-024 T5.3, REQ-185): eligibility, the host's answer through the
//! seam with fake captures, the hold on the discussion's follow-ups and turns, the skips (busy,
//! timeout, stop, restart), no chaining and the look-again turn's proposal. Runs use the
//! test-only fake provider, whose answer is a JSON edit script of the agent's copy.
use super::*;
use crate::ProjectTrust;
use crate::agent::{
    AgentActionIntent, AgentAnswer, AgentRun, AgentRunStatus, FollowUpReceipt, FollowUpRequest,
    ModelRef, ProviderKind,
};
use crate::conversations::{Actor, ComposerPreferences, ComposerRecipient, DiscussionVisibility};
use crate::design::requests::{
    DesignDraftInput, DesignPlaceBox, DesignPlaceDetails, DesignPlaceInput, DesignPlaceTarget,
    DesignSubmitRequest,
};
use crate::preferences::InlineChatDefaults;
use crate::review::ProposalStatus;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;

const WINDOW: &str = "main";
const DESIGN: &str = "designs/checkout.html";
const SOURCE: &str = "<!doctype html>
<html>
<head><title>Checkout</title></head>
<body>
<main class=\"page\">
<button class=\"pay\">Pay now</button>
</main>
</body>
</html>
";

/// A trusted project with the specification `specs/checkout` and its design, whose default model
/// is the fake provider's.
struct Fixture {
    root: PathBuf,
    app: Workbench,
    specification_id: String,
}

impl Fixture {
    fn new() -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-look-again-{}", uuid::Uuid::new_v4()));
        let project = root.join("project");
        for (path, contents) in [
            ("specs/checkout/README.md", "# Checkout\n"),
            ("specs/checkout/designs/checkout.html", SOURCE),
        ] {
            let path = project.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        let app = open(&root);
        let added = app
            .add_project(project.to_str().unwrap(), "Shop", ProjectTrust::Trusted)
            .unwrap();
        let specification_id = added
            .catalog
            .projects
            .iter()
            .find(|candidate| candidate.id == added.project_id)
            .unwrap()
            .specifications
            .iter()
            .find(|specification| specification.relative_path.ends_with("checkout"))
            .unwrap()
            .id
            .clone();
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
            model: ModelRef {
                provider: ProviderKind::Fake,
                model_id: "fake-model".into(),
            },
            reasoning_effort: "standard".into(),
        })
        .unwrap();
        Self {
            root,
            app,
            specification_id,
        }
    }

    /// Sends a design request with one place on the design's button, as its own discussion; no
    /// agent runs yet. Returns the discussion and the request message.
    fn send_request(&self, look_again: bool) -> (String, String) {
        self.send_request_as(DesignAction::Describe, look_again)
    }

    /// [`Self::send_request`] as `action`.
    fn send_request_as(&self, action: DesignAction, look_again: bool) -> (String, String) {
        let place = DesignPlaceInput {
            target: DesignPlaceTarget::Element {
                offset: SOURCE.find("<button").unwrap() as u64,
                stand_in: None,
            },
            specification_id: self.specification_id.clone(),
            screen_path: DESIGN.into(),
            screen_node: None,
            source_revision: crate::files::digest(SOURCE.as_bytes()),
            words: "Make it blue".into(),
            details: DesignPlaceDetails {
                bounds: Some(DesignPlaceBox {
                    x: 22.0,
                    y: 410.0,
                    width: 108.0,
                    height: 64.0,
                }),
                viewport: viewport(),
                styles: BTreeMap::new(),
                role: "button".into(),
                name: "Pay now".into(),
            },
        };
        let expected = self
            .app
            .open_design_draft(&self.specification_id, DESIGN)
            .unwrap()
            .map(|draft| draft.revision);
        let draft = self
            .app
            .save_design_draft(
                &self.specification_id,
                DESIGN,
                expected,
                DesignDraftInput {
                    body: String::new(),
                    preferences: ComposerPreferences::default(),
                    visibility: DiscussionVisibility::Everyone,
                    viewport: viewport(),
                    look_again,
                    places: vec![place],
                },
            )
            .unwrap();
        let receipt = self
            .app
            .submit_design_request(
                WINDOW,
                DesignSubmitRequest {
                    draft_id: draft.id.clone(),
                    draft_revision: draft.revision,
                    discussion_draft: None,
                    current_place: None,
                    action,
                    action_detail: None,
                    view_ids: Vec::new(),
                    submission_id: id(),
                    content_digest: format!("design-{}-{}", draft.id, draft.revision),
                    to: ComposerRecipient::Chat,
                    answer_only: false,
                    choice: None,
                    refinement_id: None,
                },
                Vec::new(),
            )
            .unwrap();
        (receipt.conversation_id, receipt.message_id)
    }

    /// Admits a Request edit turn on `message_id` and waits for the fake's question.
    fn begin(&self, conversation_id: &str, message_id: &str) -> Result<AgentRun, WorkbenchError> {
        let run = self.app.begin_agent_action(
            conversation_id,
            &id(),
            self.app
                .read_conversation(conversation_id)
                .unwrap()
                .message_version,
            message_id,
            AgentActionIntent::RequestEdit,
            None,
        )?;
        Ok(await_question(&self.app, &run.run_id))
    }

    /// A design request whose turn ran to its end with the edit `script`.
    fn requested_turn(&self, look_again: bool, script: Value) -> (String, AgentRun) {
        let (conversation_id, message_id) = self.send_request(look_again);
        let run = self.begin(&conversation_id, &message_id).unwrap();
        (conversation_id, answer(&self.app, run, script))
    }

    /// A design request whose turn changed the design: its check is pending.
    fn pending_check(&self) -> (String, AgentRun) {
        let (conversation_id, run) = self.requested_turn(true, edit_design("blue"));
        assert!(
            self.app.look_again_check(&run.run_id).unwrap().is_some(),
            "the run is checked"
        );
        (conversation_id, run)
    }

    /// The look-again turn the posted check of `run_id` started.
    fn look_again_turn(&self, run_id: &str) -> AgentRun {
        let turn: String = self.query(
            "SELECT t.run_id FROM design_checks c JOIN design_checks t
                 ON t.kind='Turn' AND t.posted_message_id=c.posted_message_id
             WHERE c.run_id=?1 AND c.kind='Check'",
            run_id,
        );
        self.app.agent_run(&turn).unwrap()
    }

    /// The check row of `run_id`: state, reason, Peer Spec message.
    fn check_row(&self, run_id: &str) -> (String, Option<String>, Option<String>) {
        self.app
            .writer()
            .unwrap()
            .store
            .connection
            .query_row(
                "SELECT state,reason,posted_message_id FROM design_checks
                 WHERE run_id=?1 AND kind='Check'",
                [run_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap()
    }

    fn query<T: rusqlite::types::FromSql>(&self, sql: &str, parameter: &str) -> T {
        self.app
            .writer()
            .unwrap()
            .store
            .connection
            .query_row(sql, [parameter], |row| row.get(0))
            .unwrap()
    }

    /// The Peer Spec messages of the discussion, oldest first.
    fn peer_spec_messages(&self, conversation_id: &str) -> Vec<crate::conversations::Message> {
        self.app
            .list_messages(conversation_id, 0)
            .unwrap()
            .into_iter()
            .filter(|message| message.author == Actor::PeerSpec)
            .collect()
    }

    /// Queues a follow-up of the discussion; its follow-up id.
    fn queue(&self, conversation_id: &str, text: &str) -> String {
        let draft = self.app.start_reply_draft(conversation_id, &id()).unwrap();
        let draft = self
            .app
            .save_draft(&draft.id, draft.revision, &draft.title, text)
            .unwrap();
        match self
            .app
            .queue_follow_up(FollowUpRequest {
                draft_id: draft.id.clone(),
                draft_revision: draft.revision,
                submission_id: id(),
                content_digest: crate::files::digest(draft.body.as_bytes()),
                answer_only: false,
                choice: None,
                steer: false,
            })
            .unwrap()
        {
            FollowUpReceipt::Queued { follow_up_id, .. } => follow_up_id,
            other => panic!("expected a waiting follow-up: {other:?}"),
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.app.close();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn open(root: &std::path::Path) -> Workbench {
    Workbench::new(root.join("state").to_str().unwrap()).unwrap()
}

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn viewport() -> DesignViewport {
    DesignViewport {
        width: 393,
        height: 852,
        name: Some("iPhone 16".into()),
    }
}

/// The fake's edit script that rewrites the design's button in `colour`.
fn edit_design(colour: &str) -> Value {
    json!({"write": [{"path": DESIGN, "text": SOURCE.replace(
        "class=\"pay\"",
        &format!("class=\"pay\" style=\"background:{colour}\""),
    )}]})
}

fn edit_readme() -> Value {
    json!({"write": [{"path": "README.md", "text": "# Checkout\nRevised\n"}]})
}

/// Polls the run snapshot, as an interface does after a `RunChanged` notice, within a bound.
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

fn await_question(app: &Workbench, run_id: &str) -> AgentRun {
    await_run(app, run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    })
}

/// Answers the fake's question of the waiting `run` with `reply` and waits for its end and for
/// every worker (with it the look-again decision and the follow-up settlement) to finish.
fn answer(app: &Workbench, run: AgentRun, reply: Value) -> AgentRun {
    let ended = answer_and_end(app, run, reply);
    settle(app);
    ended
}

/// [`answer`] without waiting for the workers: for a run whose end starts the next turn (a
/// waiting follow-up), whose worker then waits for its question.
fn answer_and_end(app: &Workbench, run: AgentRun, reply: Value) -> AgentRun {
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
                question_id: request.questions[0].id.clone(),
                answers: vec![reply.to_string()],
            }],
        )
        .unwrap();
    app.answer_agent_questions(&run.run_id, &request.request_id, draft.revision)
        .unwrap();
    let ended = await_run(app, &run.run_id, |run| !run.status.is_active());
    assert_eq!(ended.status, AgentRunStatus::Completed, "{:?}", ended.error);
    ended
}

/// The discussion's first run other than `known`, once its turn started (within a bound).
fn next_run(app: &Workbench, conversation_id: &str, known: &[&str]) -> AgentRun {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(next) = app
            .list_agent_runs(conversation_id)
            .unwrap()
            .into_iter()
            .find(|candidate| !known.contains(&candidate.run_id.as_str()))
        {
            return await_question(app, &next.run_id);
        }
        assert!(Instant::now() < deadline, "the next turn starts");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Waits until every worker finished.
fn settle(app: &Workbench) {
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(20))
            .unwrap()
    );
}

/// A PNG header of `width` × `height` pixels: what the core reads of an image.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    bytes.extend(width.to_be_bytes());
    bytes.extend(height.to_be_bytes());
    bytes.extend([8, 6, 0, 0, 0, 0x12, 0x34, 0x56, 0x78]);
    bytes.resize(bytes.len() + 32, 0);
    bytes
}

fn captured() -> Vec<CapturedPicture> {
    vec![CapturedPicture {
        screen_path: DESIGN.into(),
        variant: None,
        place: None,
        result: CaptureResult::Captured(png(786, 1704)),
    }]
}

/// REQ-185.1: a completed turn whose proposal changed a screen of a request with the switch on
/// is checked at the request's size; the notice names it and the host finds it pending.
#[test]
fn a_turn_that_changed_a_requested_screen_is_checked() {
    let fixture = Fixture::new();
    let cursor = fixture.app.latest_change_sequence();
    let (conversation_id, run) = fixture.pending_check();
    let check = fixture.app.look_again_check(&run.run_id).unwrap().unwrap();
    assert_eq!(
        check,
        LookAgainCheck {
            run_id: run.run_id.clone(),
            conversation_id: conversation_id.clone(),
            specification_id: fixture.specification_id.clone(),
            viewport: viewport(),
            screens: vec![LookAgainScreen {
                screen_path: DESIGN.into(),
                variant: None,
            }],
        }
    );
    assert_eq!(fixture.app.pending_look_again_checks().unwrap(), [check]);
    let notices = crate::execution::tests::block_on(
        fixture.app.wait_for_changes(cursor, Duration::from_secs(5)),
    )
    .unwrap();
    assert!(notices.iter().any(|notice| matches!(
        &notice.kind,
        ChangeKind::LookAgainRequested { run_id } if run_id == &run.run_id
    )));
    assert_eq!(fixture.check_row(&run.run_id).0, "Pending");
}

/// REQ-185.1: a request with the switch off, and a turn whose proposal changed neither a screen
/// nor a file the request loaded, are not checked.
#[test]
fn ineligible_turns_are_not_checked() {
    let fixture = Fixture::new();
    let (_, switched_off) = fixture.requested_turn(false, edit_design("blue"));
    let (_, elsewhere) = fixture.requested_turn(true, edit_readme());
    for run in [switched_off, elsewhere] {
        assert_eq!(fixture.app.look_again_check(&run.run_id).unwrap(), None);
        assert_eq!(
            fixture.query::<i64>(
                "SELECT COUNT(*) FROM design_checks WHERE run_id=?1",
                &run.run_id
            ),
            0
        );
    }
    assert!(fixture.app.pending_look_again_checks().unwrap().is_empty());
}

/// REQ-185.1: the screens are the request's screens the proposal changed, all of them when it
/// changed a file the request's views loaded, at most four (three in three variants for a
/// variation result). Loaded paths are relative to the project, or to the specification for a
/// standalone specification and a guest's replica (REQ-188.3), whose folder is `None`.
#[test]
fn the_screens_follow_the_proposal_the_loaded_files_and_the_limits() {
    let screens: Vec<String> = (1..=6).map(|n| format!("designs/s{n}.html")).collect();
    let request = |action, loaded: &[&str]| CheckedRequest {
        message_id: "m".into(),
        conversation_id: "c".into(),
        action,
        viewport: viewport(),
        look_again: true,
        loaded_paths: loaded.iter().map(|path| (*path).to_owned()).collect(),
        screens: screens.clone(),
    };
    let paths = |checked: Vec<LookAgainScreen>| -> Vec<(String, Option<u8>)> {
        checked
            .into_iter()
            .map(|screen| (screen.screen_path, screen.variant))
            .collect()
    };
    let folder = SpecPath::parse("specs/checkout").unwrap();
    let describe = request(DesignAction::Describe, &["specs/checkout/designs/app.css"]);

    assert_eq!(
        paths(
            describe
                .screens_to_check(&["designs/s2.html".into()], Some(&folder), &[])
                .unwrap()
        ),
        [("designs/s2.html".to_owned(), None)]
    );
    assert!(
        describe
            .screens_to_check(&["README.md".into()], Some(&folder), &[])
            .unwrap()
            .is_empty()
    );
    let all = describe
        .screens_to_check(&["designs/app.css".into()], Some(&folder), &[])
        .unwrap();
    assert_eq!(all.len(), MAXIMUM_LOOK_AGAIN_SCREENS);
    assert_eq!(all[0].screen_path, "designs/s1.html");
    // The same paths read on a replica or a standalone specification: no folder in between.
    let replica = request(DesignAction::Describe, &["designs/app.css"]);
    assert_eq!(
        replica
            .screens_to_check(&["designs/app.css".into()], None, &[])
            .unwrap()
            .len(),
        MAXIMUM_LOOK_AGAIN_SCREENS
    );
    assert!(
        describe
            .screens_to_check(&["designs/app.css".into()], None, &[])
            .unwrap()
            .is_empty(),
        "a project-relative loaded path is not a specification path"
    );

    let variations = request(DesignAction::Variations, &[]);
    let changed = screens[..5].to_vec();
    let checked = paths(
        variations
            .screens_to_check(&changed, Some(&folder), &changed)
            .unwrap(),
    );
    assert_eq!(checked.len(), MAXIMUM_VARIATION_SCREENS * 3);
    assert_eq!(checked[0], ("designs/s1.html".to_owned(), Some(1)));
    assert_eq!(checked[2], ("designs/s1.html".to_owned(), Some(3)));
    assert_eq!(checked[8], ("designs/s3.html".to_owned(), Some(3)));
    // Only the screens holding variations are shown in their alternatives.
    let checked = paths(
        variations
            .screens_to_check(&changed, Some(&folder), &changed[1..2])
            .unwrap(),
    );
    assert_eq!(
        checked,
        (1..=3)
            .map(|variant| ("designs/s2.html".to_owned(), Some(variant)))
            .collect::<Vec<_>>()
    );
    // A Variations result without markup is checked as an ordinary one.
    let checked = variations.screens_to_check(&changed, Some(&folder), &[]).unwrap();
    assert_eq!(checked.len(), MAXIMUM_LOOK_AGAIN_SCREENS);
    assert!(checked.iter().all(|screen| screen.variant.is_none()));
}

/// REQ-185.2, design §10: while the check is pending a follow-up waits and a new turn of the
/// discussion is refused as behind a running turn; the pictures post a Peer Spec message and
/// start one look-again turn in the same context; it is not checked again, and the waiting
/// follow-up runs after it.
#[test]
fn the_pictures_start_one_look_again_turn_before_the_waiting_follow_ups() {
    let fixture = Fixture::new();
    let (conversation_id, run) = fixture.pending_check();
    let follow_up = fixture.queue(&conversation_id, "Then tighten the spacing");
    let request_message: String = fixture.query(
        "SELECT message_id FROM design_checks WHERE run_id=?1",
        &run.run_id,
    );
    let refused = fixture
        .begin(&conversation_id, &request_message)
        .unwrap_err();
    assert!(
        matches!(&refused, WorkbenchError::Conflict(text) if text.contains("looking")),
        "{refused:?}"
    );

    fixture
        .app
        .attach_look_again_pictures(&run.run_id, captured())
        .unwrap();
    let (state, reason, posted) = fixture.check_row(&run.run_id);
    assert_eq!((state.as_str(), reason), ("Posted", None));
    let messages = fixture.peer_spec_messages(&conversation_id);
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].body, "How it looks at 393 × 852");
    assert_eq!(Some(&messages[0].id), posted.as_ref());
    assert_eq!(
        fixture.query::<i64>(
            "SELECT COUNT(*) FROM design_pictures WHERE message_id=?1 AND role='LookAgain'",
            &messages[0].id
        ),
        1
    );
    assert_eq!(fixture.app.look_again_check(&run.run_id).unwrap(), None);
    assert!(matches!(
        fixture
            .app
            .attach_look_again_pictures(&run.run_id, captured()),
        Err(WorkbenchError::NotFound(_))
    ));

    let turn = fixture.look_again_turn(&run.run_id);
    assert_eq!(turn.context_id, run.context_id, "the same agent context");
    assert_eq!(turn.requested_model, run.requested_model);
    let waiting = fixture.app.list_follow_ups(&conversation_id).unwrap();
    assert_eq!(waiting.follow_ups[0].id, follow_up, "it waits for the turn");

    let turn = answer_and_end(
        &fixture.app,
        await_question(&fixture.app, &turn.run_id),
        edit_design("navy"),
    );
    // The follow-up is delivered after the look-again turn and starts its own turn; its start
    // also shows the turn's worker decided on a check before it settled the follow-ups.
    let next = next_run(&fixture.app, &conversation_id, &[&run.run_id, &turn.run_id]);
    // No chaining: the look-again turn changed the screen again and is not checked.
    assert_eq!(fixture.app.look_again_check(&turn.run_id).unwrap(), None);
    assert_eq!(
        fixture.query::<String>(
            "SELECT kind FROM design_checks WHERE run_id=?1",
            &turn.run_id
        ),
        "Turn"
    );
    assert!(
        fixture
            .app
            .list_follow_ups(&conversation_id)
            .unwrap()
            .follow_ups
            .is_empty()
    );
    let next = answer(&fixture.app, next, edit_readme());
    assert_eq!(fixture.app.look_again_check(&next.run_id).unwrap(), None);
    assert!(fixture.peer_spec_messages(&conversation_id).len() == 1);
}

/// A look-again capture keeps its priority without claiming an explicit, definitely-unsent
/// answer continuation merely because that answer is present in its context.
#[test]
fn posted_question_answers_wait_for_the_actual_look_again_turn_before_continuing() {
    let fixture = Fixture::new();
    let (conversation_id, run) = fixture.pending_check();
    let request_id = "async:retained-choice";
    let answer_message = id();
    let continuation_id = id();
    let request = crate::agent::AgentQuestionRequest {
        request_id: request_id.into(),
        is_blocking: false,
        is_async_message: true,
        approval: None,
        questions: vec![crate::agent::AgentQuestion {
            id: "scope".into(),
            header: "Scope".into(),
            question: "Which scope should the next change use?".into(),
            options: Vec::new(),
            is_secret: false,
            is_other: true,
        }],
    };
    let answers = vec![AgentAnswer {
        question_id: "scope".into(),
        answers: vec!["This screen only".into()],
    }];
    // Retain the receipt a live answer admitted but never delivered before terminal settlement.
    // The origin already has its normal pending check, which must keep its existing priority.
    {
        let state = fixture.app.writer().unwrap();
        let transaction = state.store.connection.unchecked_transaction().unwrap();
        transaction
            .execute(
                "INSERT INTO agent_question_drafts(run_id,request_id,request,answers,resolved)
                 VALUES(?1,?2,?3,?4,1)",
                params![
                    run.run_id,
                    request_id,
                    serde_json::to_string(&request).unwrap(),
                    serde_json::to_string(&answers).unwrap()
                ],
            )
            .unwrap();
        crate::conversations::post_question_answer(
            &transaction,
            &conversation_id,
            &answer_message,
            "Answers to the agent's questions:\n\nWhich scope should the next change use?\nThis screen only\n",
        )
        .unwrap();
        transaction
            .execute(
                "INSERT INTO agent_answers(run_id,request_id,answers,admission_id,delivery,message_id)
                 VALUES(?1,?2,?3,?4,'posted',?5)",
                params![
                    run.run_id,
                    request_id,
                    serde_json::to_string(&answers).unwrap(),
                    continuation_id,
                    answer_message
                ],
            )
            .unwrap();
        transaction.commit().unwrap();
    }
    fixture
        .app
        .settle_follow_ups(&run.run_id, false, &crate::agent::WorkerPhase::default());
    assert_eq!(fixture.check_row(&run.run_id).0, "Pending");
    assert_eq!(
        fixture.app.list_agent_runs(&conversation_id).unwrap().len(),
        1
    );
    assert!(
        fixture
            .app
            .read_agent_question_draft(&run.run_id, request_id)
            .unwrap()
            .continuation_pending
    );

    fixture
        .app
        .attach_look_again_pictures(&run.run_id, captured())
        .unwrap();
    assert_eq!(fixture.check_row(&run.run_id).0, "Posted");
    let check_turn = await_question(&fixture.app, &fixture.look_again_turn(&run.run_id).run_id);
    assert_eq!(check_turn.context_id, run.context_id);
    assert_eq!(
        fixture.app.list_agent_runs(&conversation_id).unwrap().len(),
        2
    );
    assert!(
        fixture
            .app
            .find_agent_run(&continuation_id)
            .unwrap()
            .is_none()
    );
    // The real automatic turn captures the posted answer as context. That must not claim the
    // person's still-pending continuation or remove its explicit intent.
    let check_input: String = fixture.query(
        "SELECT input FROM agent_admissions WHERE run_id=?1",
        &check_turn.run_id,
    );
    let check_input: Value = serde_json::from_str(&check_input).unwrap();
    assert!(
        check_input["manifest"]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|message| { message["id"].as_str() == Some(answer_message.as_str()) })
    );
    assert!(
        fixture
            .app
            .read_agent_question_draft(&run.run_id, request_id)
            .unwrap()
            .continuation_pending
    );

    let check_turn = answer_and_end(&fixture.app, check_turn, edit_design("navy"));
    let continuation = next_run(
        &fixture.app,
        &conversation_id,
        &[&run.run_id, &check_turn.run_id],
    );
    assert_eq!(continuation.run_id, continuation_id);
    assert_eq!(continuation.requested_model, run.requested_model);
    assert_eq!(
        continuation.requested_reasoning_effort,
        run.requested_reasoning_effort
    );
    let action = fixture.app.agent_action(&continuation.run_id).unwrap();
    assert_eq!(action.intent, AgentActionIntent::RequestEdit);
    assert_eq!(action.trigger_message_id, answer_message);
    assert_eq!(fixture.check_row(&run.run_id).0, "Posted");
    assert_eq!(
        fixture.app.look_again_check(&check_turn.run_id).unwrap(),
        None
    );
    assert!(
        !fixture
            .app
            .read_agent_question_draft(&run.run_id, request_id)
            .unwrap()
            .continuation_pending
    );
    answer(&fixture.app, continuation, json!({}));
    fixture
        .app
        .answer_agent_questions(&run.run_id, request_id, 0)
        .unwrap();
    fixture.app.settle_follow_ups(
        &check_turn.run_id,
        false,
        &crate::agent::WorkerPhase::default(),
    );
    assert_eq!(
        fixture.app.list_agent_runs(&conversation_id).unwrap().len(),
        3
    );
    assert_eq!(
        fixture
            .app
            .list_messages(&conversation_id, 0)
            .unwrap()
            .iter()
            .filter(|message| message.id == answer_message)
            .count(),
        1,
        "the retained answer is never reposted"
    );
    assert_eq!(fixture.peer_spec_messages(&conversation_id).len(), 1);
}

/// REQ-185.2: the look-again turn's edits revise the pending proposal; after the first proposal
/// was decided they form a new one.
#[test]
fn look_again_edits_revise_the_pending_proposal_or_form_a_new_one() {
    let fixture = Fixture::new();
    let (_, run) = fixture.pending_check();
    let first = fixture
        .app
        .agent_run_proposal(&run.run_id)
        .unwrap()
        .unwrap();
    fixture
        .app
        .attach_look_again_pictures(&run.run_id, captured())
        .unwrap();
    let turn = fixture.look_again_turn(&run.run_id);
    let turn = answer(
        &fixture.app,
        await_question(&fixture.app, &turn.run_id),
        edit_design("navy"),
    );
    let revised = fixture
        .app
        .agent_run_proposal(&turn.run_id)
        .unwrap()
        .unwrap();
    assert_eq!(
        revised.predecessor_id.as_deref(),
        Some(first.proposal_id.as_str())
    );

    let (_, run) = fixture.pending_check();
    let first = fixture
        .app
        .agent_run_proposal(&run.run_id)
        .unwrap()
        .unwrap();
    fixture
        .app
        .reject_proposal(
            &first.proposal_id,
            &first.group_digest,
            &first.base_revision,
        )
        .unwrap();
    fixture
        .app
        .attach_look_again_pictures(&run.run_id, captured())
        .unwrap();
    let turn = fixture.look_again_turn(&run.run_id);
    let turn = answer(
        &fixture.app,
        await_question(&fixture.app, &turn.run_id),
        edit_design("navy"),
    );
    let fresh = fixture
        .app
        .agent_run_proposal(&turn.run_id)
        .unwrap()
        .unwrap();
    assert_eq!(fresh.predecessor_id, None);
    assert_eq!(fresh.status, ProposalStatus::Pending);
}

/// REQ-185.3: a check whose screens could not be captured, one the host skips and one it does
/// not answer in time each post "Couldn't look at the result: ‹reason›" and start no turn; the
/// waiting follow-ups then run as at the run's end.
#[test]
fn skips_post_the_reason_and_release_the_follow_ups() {
    let fixture = Fixture::new();

    let (conversation_id, run) = fixture.pending_check();
    fixture
        .app
        .attach_look_again_pictures(
            &run.run_id,
            vec![CapturedPicture {
                screen_path: DESIGN.into(),
                variant: None,
                place: None,
                result: CaptureResult::Failed("The frame did not load".into()),
            }],
        )
        .unwrap();
    assert_eq!(
        fixture.check_row(&run.run_id).1.as_deref(),
        Some("The frame did not load")
    );
    assert_eq!(
        fixture.peer_spec_messages(&conversation_id)[0].body,
        "Couldn't look at the result: The frame did not load"
    );

    // A blank or over-long failure answers the check too, with a default or cut reason.
    let (_, run) = fixture.pending_check();
    let failed = |reason: String| {
        vec![CapturedPicture {
            screen_path: DESIGN.into(),
            variant: None,
            place: None,
            result: CaptureResult::Failed(reason),
        }]
    };
    fixture
        .app
        .attach_look_again_pictures(&run.run_id, failed("  ".into()))
        .unwrap();
    assert_eq!(
        fixture.check_row(&run.run_id).1.as_deref(),
        Some("The capture failed")
    );
    let (_, run) = fixture.pending_check();
    fixture
        .app
        .attach_look_again_pictures(&run.run_id, failed("é".repeat(300)))
        .unwrap();
    assert_eq!(
        fixture.check_row(&run.run_id).1.as_deref(),
        Some("é".repeat(256).as_str())
    );

    let (conversation_id, run) = fixture.pending_check();
    assert!(matches!(
        fixture.app.skip_look_again(&run.run_id, "  "),
        Err(WorkbenchError::InvalidInput(_))
    ));
    fixture
        .app
        .skip_look_again(&run.run_id, "This platform cannot capture")
        .unwrap();
    assert_eq!(
        fixture.peer_spec_messages(&conversation_id)[0].body,
        "Couldn't look at the result: This platform cannot capture"
    );
    assert!(matches!(
        fixture.app.skip_look_again(&run.run_id, "Again"),
        Err(WorkbenchError::NotFound(_))
    ));

    // Timeout: the follow-up queued behind the check runs once it expired.
    fixture
        .app
        .agents
        .look_again
        .set_timeout(Duration::from_millis(50));
    // The follow-up is queued while the turn runs, so it waits whatever the timing.
    let (conversation_id, message_id) = fixture.send_request(true);
    let run = fixture.begin(&conversation_id, &message_id).unwrap();
    fixture.queue(&conversation_id, "Then tighten the spacing");
    let run = answer_and_end(&fixture.app, run, edit_design("blue"));
    // The expiry releases the follow-up, whose turn then starts.
    let next = next_run(&fixture.app, &conversation_id, &[&run.run_id]);
    assert_eq!(fixture.check_row(&run.run_id).1.as_deref(), Some(NO_WINDOW));
    assert_eq!(
        fixture.peer_spec_messages(&conversation_id)[0].body,
        format!("Couldn't look at the result: {NO_WINDOW}")
    );
    answer(&fixture.app, next, edit_readme());
    assert_eq!(
        fixture.query::<i64>(
            "SELECT COUNT(*) FROM design_checks WHERE kind='Turn' AND ?1=?1",
            ""
        ),
        0,
        "no skip starts a turn"
    );
}

/// REQ-185.3: with four checks pending a fifth is skipped "Busy" at once.
#[test]
fn a_check_beyond_the_pending_limit_is_skipped_busy() {
    let fixture = Fixture::new();
    let (_, other_request) = fixture.send_request(true);
    {
        let state = fixture.app.writer().unwrap();
        for _ in 0..MAXIMUM_PENDING_CHECKS {
            state
                .store
                .connection
                .execute(
                    "INSERT INTO design_checks(run_id,message_id,kind,state)
                     VALUES(?1,?2,'Check','Pending')",
                    params![id(), other_request],
                )
                .unwrap();
        }
    }
    let (conversation_id, run) = fixture.requested_turn(true, edit_design("blue"));
    assert_eq!(
        fixture.check_row(&run.run_id),
        (
            "Skipped".to_owned(),
            Some(BUSY.to_owned()),
            fixture
                .peer_spec_messages(&conversation_id)
                .first()
                .map(|message| message.id.clone())
        )
    );
    assert_eq!(
        fixture.peer_spec_messages(&conversation_id)[0].body,
        "Couldn't look at the result: Busy"
    );
}

/// REQ-185.3: stopping the checked run cancels its pending check.
#[test]
fn stopping_the_run_cancels_its_check() {
    let fixture = Fixture::new();
    let (conversation_id, run) = fixture.pending_check();
    fixture.app.stop_agent(&run.run_id).unwrap();
    assert_eq!(fixture.check_row(&run.run_id).1.as_deref(), Some(STOPPED));
    assert_eq!(fixture.app.look_again_check(&run.run_id).unwrap(), None);
    assert!(matches!(
        fixture
            .app
            .attach_look_again_pictures(&run.run_id, captured()),
        Err(WorkbenchError::NotFound(_))
    ));
    assert_eq!(
        fixture.peer_spec_messages(&conversation_id)[0].body,
        format!("Couldn't look at the result: {STOPPED}")
    );
}

/// REQ-185.4 (SCN-581, core): a check pending when the app closed is skipped at the next start
/// with no turn; a look-again turn is still not checked after a restart.
#[test]
fn a_check_pending_at_close_is_skipped_at_the_next_start() {
    let mut fixture = Fixture::new();
    let (_, answered) = fixture.pending_check();
    fixture
        .app
        .attach_look_again_pictures(&answered.run_id, captured())
        .unwrap();
    let turn = fixture.look_again_turn(&answered.run_id);
    let turn = answer(
        &fixture.app,
        await_question(&fixture.app, &turn.run_id),
        edit_design("navy"),
    );
    let (conversation_id, run) = fixture.pending_check();

    fixture.app.close().unwrap();
    fixture.app = open(&fixture.root);
    assert_eq!(fixture.check_row(&run.run_id).1.as_deref(), Some(CLOSED));
    assert_eq!(
        fixture.peer_spec_messages(&conversation_id)[0].body,
        format!("Couldn't look at the result: {CLOSED}")
    );
    assert!(fixture.app.pending_look_again_checks().unwrap().is_empty());
    assert_eq!(
        fixture.query::<i64>(
            "SELECT COUNT(*) FROM design_checks WHERE kind='Turn' AND ?1=?1",
            ""
        ),
        1,
        "only the answered check started a turn"
    );

    // No chaining after the restart either: the look-again turn is never checked.
    fixture.app.look_again_after_run(&turn.run_id);
    assert_eq!(fixture.app.look_again_check(&turn.run_id).unwrap(), None);
    settle(&fixture.app);
}

/// REQ-185.1 (SPEC-024 T5.4): while a check is pending, an agent-copy view serves the design and
/// the specification's other files from the run's private copy, not from disk; it is refused for
/// a variation of a copy without variation markup, another specification and once the check was
/// answered.
#[test]
fn an_agent_copy_view_serves_the_runs_copy_only_while_its_check_is_pending() {
    use crate::{Cancellation, DesignBody, DesignViewRequest, DesignViewSource};
    const ORIGIN: &str = "http://peerspec-design.localhost";
    let fixture = Fixture::new();
    let (_, run) = fixture.pending_check();
    let request = |variant: Option<u8>, specification_id: &str| DesignViewRequest {
        specification_id: specification_id.to_owned(),
        relative_path: DESIGN.into(),
        source: DesignViewSource::AgentCopy {
            run_id: run.run_id.clone(),
            variant,
        },
        replaces: None,
    };
    let register = |request| {
        fixture
            .app
            .register_design_view(WINDOW, ORIGIN, request, &Cancellation::new())
    };
    let get = |path: &str| {
        fixture
            .app
            .design_resource(WINDOW, path, None, &Cancellation::new())
            .unwrap()
            .body
    };

    let view = register(request(None, &fixture.specification_id)).unwrap();
    let design_path = view.url.strip_prefix(ORIGIN).unwrap().to_owned();
    match get(&design_path) {
        DesignBody::Document(text) => assert!(text.contains("background:blue"), "{text}"),
        other => panic!("expected the served copy: {other:?}"),
    }
    let readme = design_path.replace(DESIGN, "README.md");
    let copied = fixture.root.join("state");
    let workspace =
        crate::agent::workspace::working_directory(&copied, &run.context_id).unwrap();
    std::fs::write(workspace.join("README.md"), "# In the copy\n").unwrap();
    match get(&readme) {
        DesignBody::File { bytes, .. } => assert_eq!(bytes, b"# In the copy\n"),
        other => panic!("expected the copy's file: {other:?}"),
    }
    let on_disk = std::fs::read_to_string(
        fixture
            .root
            .join("project/specs/checkout/designs/checkout.html"),
    )
    .unwrap();
    assert!(!on_disk.contains("background:blue"), "the disk is unchanged");

    assert!(matches!(
        register(request(Some(1), &fixture.specification_id)),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(
        register(request(None, &id())).is_err(),
        "another specification shows no agent copy"
    );
    fixture
        .app
        .skip_look_again(&run.run_id, "the test answered")
        .unwrap();
    assert!(matches!(
        register(request(None, &fixture.specification_id)),
        Err(WorkbenchError::Unavailable(_))
    ));
    settle(&fixture.app);
}

/// SPEC-024 design §19: the look-again pass of a variation result renders the changed screen in
/// each of its three alternatives, and each agent-copy view serves only that alternative.
#[test]
fn a_variation_result_is_looked_at_in_all_three_alternatives() {
    use crate::{Cancellation, DesignBody, DesignViewRequest, DesignViewSource};
    const ORIGIN: &str = "http://peerspec-design.localhost";
    let fixture = Fixture::new();
    let varied = SOURCE.replace(
        "<button class=\"pay\">Pay now</button>",
        "<div data-ps-variants><button data-ps-variant=\"1\">One</button><button data-ps-variant=\"2\">Two</button><button data-ps-variant=\"3\">Three</button></div>",
    );
    let (conversation_id, message_id) = fixture.send_request_as(DesignAction::Variations, true);
    let run = fixture.begin(&conversation_id, &message_id).unwrap();
    let run = answer(
        &fixture.app,
        run,
        json!({"write": [{"path": DESIGN, "text": varied}]}),
    );
    let check = fixture.app.look_again_check(&run.run_id).unwrap().unwrap();
    let screens: Vec<_> = check
        .screens
        .iter()
        .map(|screen| (screen.screen_path.as_str(), screen.variant))
        .collect();
    assert_eq!(
        screens,
        [(DESIGN, Some(1)), (DESIGN, Some(2)), (DESIGN, Some(3))]
    );
    for (variant, shown) in [(1, "One"), (2, "Two"), (3, "Three")] {
        let view = fixture
            .app
            .register_design_view(
                WINDOW,
                ORIGIN,
                DesignViewRequest {
                    specification_id: fixture.specification_id.clone(),
                    relative_path: DESIGN.into(),
                    source: DesignViewSource::AgentCopy {
                        run_id: run.run_id.clone(),
                        variant: Some(variant),
                    },
                    replaces: None,
                },
                &Cancellation::new(),
            )
            .unwrap();
        let body = fixture
            .app
            .design_resource(
                WINDOW,
                view.url.strip_prefix(ORIGIN).unwrap(),
                None,
                &Cancellation::new(),
            )
            .unwrap()
            .body;
        let DesignBody::Document(text) = body else {
            panic!("expected the served copy: {body:?}");
        };
        let others = ["One", "Two", "Three"].into_iter().filter(|other| *other != shown);
        assert!(text.contains(&format!(">{shown}</button>")), "{text}");
        for other in others {
            assert!(!text.contains(&format!(">{other}<")), "{text}");
        }
        assert!(!text.contains("data-ps-variant"));
        fixture.app.end_design_view(WINDOW, &view.view_id);
    }
    fixture
        .app
        .skip_look_again(&run.run_id, "the test answered")
        .unwrap();
    settle(&fixture.app);
}
