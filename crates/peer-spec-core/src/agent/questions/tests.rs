//! Storage/queue boundary tests; these do not substitute for a live provider clarification test.
use super::*;
use crate::Cancellation;
use crate::agent::{ActiveRun, AgentQuestion, AgentRunStatus};
use std::{path::PathBuf, sync::mpsc, time::Duration};

struct Fixture {
    /// Absent only while `restart` releases the data directory.
    app: Option<Workbench>,
    root: PathBuf,
    run: AgentRun,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("peer-question-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::write(root.join("spec/README.md"), "# Clarification fixture\n").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let spec = app
            .open_specification(root.join("spec").to_str().unwrap())
            .unwrap();
        let draft = app
            .start_chat_draft(
                &crate::conversations::DiscussionOwner::specification(&spec.id),
                &uuid::Uuid::new_v4().to_string(),
            )
            .unwrap();
        let draft = app
            .save_draft(
                &draft.id,
                draft.revision,
                "Question",
                "Explain this specification",
            )
            .unwrap();
        let receipt = app
            .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let run = AgentRun {
            run_id: uuid::Uuid::new_v4().to_string(),
            conversation_id: receipt.conversation_id,
            specification_id: Some(spec.id),
            project_id: None,
            captured_message_version: 1,
            context_id: uuid::Uuid::new_v4().to_string(),
            excluded_files: Vec::new(),
            discarded_files: Vec::new(),
            workspace_notes: Vec::new(),
            trailer_issue: None,
            context_refused: false,
            correction: None,
            status: AgentRunStatus::WaitingForAnswers,
            requested_model: crate::agent::ModelRef::codex("fixture"),
            requested_reasoning_effort: "high".into(),
            effective_model: None,
            effective_reasoning_effort: None,
            provisional_text: String::new(),
            provisional_html: None,
            failure_kind: None,
            capacity_retry: None,
            error: None,
            question_request: Some(AgentQuestionRequest {
                request_id: "request-1".into(),
                is_blocking: true,
                is_async_message: false,
                approval: None,
                questions: ["scope", "format"]
                    .map(|id| AgentQuestion {
                        id: id.into(),
                        header: id.into(),
                        question: format!("Choose {id}"),
                        options: vec![],
                        is_secret: false,
                        is_other: true,
                    })
                    .to_vec(),
            }),
            capture: crate::agent::AgentCaptureState::Ready {
                digest: "fixture-not-a-provider-capture".into(),
            },
        };
        {
            let state = app.writer().unwrap();
            let tx = state.store.connection.unchecked_transaction().unwrap();
            tx.execute(
                "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
                params![
                    run.run_id,
                    run.conversation_id,
                    serde_json::to_string(&run).unwrap()
                ],
            )
            .unwrap();
            record(&tx, &run).unwrap();
            tx.commit().unwrap();
        }
        Self {
            app: Some(app),
            root,
            run,
        }
    }
    fn app(&self) -> &Workbench {
        self.app.as_ref().expect("the fixture holds a workbench")
    }
    /// Releases the data directory before reopening it, as a process restart does; a directory
    /// admits one workbench at a time.
    fn restart(&mut self) {
        self.app = None;
        self.app = Some(Workbench::new(self.root.join("state").to_str().unwrap()).unwrap());
    }

    fn answers(&self) -> Vec<AgentAnswer> {
        vec![
            AgentAnswer {
                question_id: "format".into(),
                answers: vec!["Markdown 🚀".into()],
            },
            AgentAnswer {
                question_id: "scope".into(),
                answers: vec!["This specification only".into()],
            },
        ]
    }

    fn save(&self) -> AgentQuestionDraft {
        self.app()
            .save_agent_question_draft(&self.run.run_id, "request-1", 0, self.answers())
            .unwrap()
    }

    fn attach_queue(&self) -> mpsc::Receiver<runner::Command> {
        let (commands, receiver) = mpsc::sync_channel(4);
        let cancellation = Cancellation::new();
        let worker_cancel = cancellation.clone();
        let worker = std::thread::spawn(move || {
            while worker_cancel.check().is_ok() {
                std::thread::sleep(Duration::from_millis(2));
            }
            Ok(())
        });
        self.app().agents.active.lock().unwrap().insert(
            self.run.run_id.clone(),
            ActiveRun {
                side_ask: false,
                answer: false,
                editing_worker: false,
                phase: Default::default(),
                conversation_id: self.run.conversation_id.clone(),
                specification_id: self.run.specification_id.clone(),
                cancellation,
                commands,
                worker,
            },
        );
        receiver
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.app().stop_all_agents().unwrap();
        assert!(
            self.app()
                .wait_for_agents_to_stop(std::time::Duration::from_secs(10))
                .unwrap()
        );
        // Close the workbench first: Windows cannot remove files that are still open.
        self.app = None;
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn drafts_reject_stale_overwrite_and_survive_interruption_without_delivery() {
    let mut f = Fixture::new();
    let saved = f.save();
    assert_eq!(saved.revision, 1);
    assert!(!saved.submitted);
    assert!(matches!(
        f.app()
            .save_agent_question_draft(&f.run.run_id, "request-1", 0, vec![]),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(
        f.app()
            .save_agent_question_draft(
                &f.run.run_id,
                "request-1",
                1,
                vec![AgentAnswer {
                    question_id: "another-question".into(),
                    answers: vec![]
                }]
            )
            .is_err()
    );
    assert_eq!(
        f.app()
            .read_agent_question_draft(&f.run.run_id, "request-1")
            .unwrap()
            .answers,
        saved.answers
    );
    f.restart();
    let restarted = f.app();
    let retained = restarted
        .read_agent_question_draft(&f.run.run_id, "request-1")
        .unwrap();
    assert_eq!(retained.request.questions.len(), 2);
    assert_eq!(retained.answers, saved.answers);
    assert_eq!(
        restarted.agent_run(&f.run.run_id).unwrap().status,
        AgentRunStatus::Interrupted
    );
    assert!(matches!(
        restarted.answer_agent_questions(&f.run.run_id, "request-1", saved.revision),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(!retained.submitted);
}

#[test]
fn exact_saved_answers_are_admitted_once_and_late_retry_only_reconciles() {
    let f = Fixture::new();
    let queue = f.attach_queue();
    let saved = f.save();
    assert!(
        f.app()
            .answer_agent_questions(&f.run.run_id, "request-1", 0)
            .is_err()
    );
    f.app()
        .answer_agent_questions(&f.run.run_id, "request-1", saved.revision)
        .unwrap();
    f.app()
        .answer_agent_questions(&f.run.run_id, "request-1", saved.revision)
        .unwrap();
    assert!(
        matches!(queue.try_recv().unwrap(), runner::Command::Answers { request_id, .. } if request_id == "request-1")
    );
    assert!(matches!(queue.try_recv(), Err(mpsc::TryRecvError::Empty)));
    assert!(
        f.app()
            .read_agent_question_draft(&f.run.run_id, "request-1")
            .unwrap()
            .submitted
    );
    assert!(
        f.app()
            .save_agent_question_draft(&f.run.run_id, "request-1", saved.revision, vec![])
            .is_err()
    );
    {
        let state = f.app().writer().unwrap();
        assert_eq!(
            submitted_answers(&state.store.connection, &f.run.run_id, "request-1")
                .unwrap()
                .unwrap(),
            saved.answers
        );
        let mut stopped = f.run.clone();
        stopped.status = AgentRunStatus::Stopped;
        stopped.question_request = None;
        persistence::save(&state.store.connection, &stopped).unwrap();
    }
    f.app()
        .answer_agent_questions(&f.run.run_id, "request-1", saved.revision)
        .unwrap();
    assert!(matches!(queue.try_recv(), Err(mpsc::TryRecvError::Empty)));
    assert_eq!(
        f.app()
            .list_messages(&f.run.conversation_id, 0)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_queued_command_without_a_committed_receipt_cannot_authorize_delivery() {
    let f = Fixture::new();
    let queue = f.attach_queue();
    let saved = f.save();
    {
        let state = f.app().writer().unwrap();
        state.store.connection.execute_batch("CREATE TABLE question_admission_fault (run_id TEXT REFERENCES agent_runs(id) DEFERRABLE INITIALLY DEFERRED);
            CREATE TRIGGER reject_question_commit AFTER INSERT ON agent_answers BEGIN
            INSERT INTO question_admission_fault(run_id) VALUES('missing-run'); END;").unwrap();
    }
    assert!(
        f.app()
            .answer_agent_questions(&f.run.run_id, "request-1", saved.revision)
            .is_err()
    );
    {
        let state = f.app().writer().unwrap();
        assert!(
            submitted_answers(&state.store.connection, &f.run.run_id, "request-1")
                .unwrap()
                .is_none()
        );
        state
            .store
            .connection
            .execute_batch("DROP TRIGGER reject_question_commit")
            .unwrap();
    }
    assert!(
        !f.app()
            .read_agent_question_draft(&f.run.run_id, "request-1")
            .unwrap()
            .submitted
    );
    f.app()
        .answer_agent_questions(&f.run.run_id, "request-1", saved.revision)
        .unwrap();
    // Consume the abandoned command only after the retry has committed its new receipt.
    let runner::Command::Answers {
        request_id,
        admission_id: abandoned_id,
    } = queue.try_recv().unwrap()
    else {
        panic!("expected an answer command");
    };
    let runner::Command::Answers {
        admission_id: committed_id,
        ..
    } = queue.try_recv().unwrap()
    else {
        panic!("expected an answer command");
    };
    {
        let state = f.app().writer().unwrap();
        assert!(
            admitted_answers(
                &state.store.connection,
                &f.run.run_id,
                &request_id,
                &abandoned_id
            )
            .unwrap()
            .is_none()
        );
        assert_eq!(
            admitted_answers(
                &state.store.connection,
                &f.run.run_id,
                &request_id,
                &committed_id
            )
            .unwrap(),
            Some(saved.answers)
        );
    }
    assert!(
        f.app()
            .read_agent_question_draft(&f.run.run_id, "request-1")
            .unwrap()
            .submitted
    );
}

#[test]
fn concurrent_questions_remain_independent_while_agent_runs() {
    let f = Fixture::new();
    let queue = f.attach_queue();
    let saved = f.save();
    {
        let state = f.app().writer().unwrap();
        let mut run = f.run.clone();
        run.status = AgentRunStatus::Running;
        let request = run.question_request.as_mut().unwrap();
        request.request_id = "request-2".into();
        request.is_blocking = false;
        record(&state.store.connection, &run).unwrap();
        persistence::save(&state.store.connection, &run).unwrap();
    }
    let drafts = f.app().list_agent_question_drafts(&f.run.run_id).unwrap();
    assert_eq!(drafts.len(), 2);
    assert!(drafts.iter().all(|draft| draft.is_live));
    assert!(!drafts[1].request.is_blocking);
    // The first request remains answerable after a second request becomes the run snapshot's latest.
    f.app()
        .answer_agent_questions(&f.run.run_id, "request-1", saved.revision)
        .unwrap();
    assert!(
        matches!(queue.try_recv().unwrap(), runner::Command::Answers { request_id, .. } if request_id == "request-1")
    );
    {
        let state = f.app().writer().unwrap();
        resolve(&state.store.connection, &f.run.run_id, "request-2").unwrap();
    }
    let second = f
        .app()
        .save_agent_question_draft(&f.run.run_id, "request-2", 0, f.answers())
        .unwrap();
    assert!(!second.is_live);
    assert!(!second.submitted);
    assert!(matches!(
        f.app()
            .answer_agent_questions(&f.run.run_id, "request-2", second.revision),
        Err(WorkbenchError::Conflict(_))
    ));
    {
        let state = f.app().writer().unwrap();
        finish(&state.store.connection, &f.run.run_id).unwrap();
    }
    let drafts = f.app().list_agent_question_drafts(&f.run.run_id).unwrap();
    assert!(drafts.iter().all(|draft| !draft.is_live));
    assert_eq!(drafts[1].answers, second.answers);
}

#[test]
fn legacy_question_metadata_keeps_blocking_and_freeform_semantics() {
    let request: AgentQuestionRequest = serde_json::from_value(serde_json::json!({
        "request_id":"old", "questions":[{"id":"q","header":"Q","question":"Question?","options":[],"is_secret":false}]
    })).unwrap();
    assert!(request.is_blocking);
    assert!(request.questions[0].is_other);
}

/// A completed asynchronous question with the immutable action capture a real run retains.
fn terminal_async_fixture() -> Fixture {
    let f = Fixture::new();
    let configuration = crate::agent::AgentConfiguration {
        executable_path: crate::test_support::absolute("/missing/peer-question-codex"),
        model: f.run.requested_model.clone(),
        reasoning_effort: "high".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    };
    std::fs::write(
        f.root.join("state/settings.toml"),
        format!(
            r#"[provider]
model_provider = "codex"
model = "fixture"
reasoning_effort = "high"
[provider.codex]
enabled = true
executable_path = {:?}
"#,
            configuration.executable_path
        ),
    )
    .unwrap();
    {
        let state = f.app().writer().unwrap();
        let mut run = f.run.clone();
        let request = run.question_request.as_mut().unwrap();
        request.request_id = "async:item-1".into();
        request.is_async_message = true;
        request.is_blocking = false;
        record(&state.store.connection, &run).unwrap();
        let captured = capture::prepare(
            &state,
            &run.conversation_id,
            run.captured_message_version,
            &run.run_id,
            &configuration,
        )
        .unwrap();
        run.capture = crate::agent::AgentCaptureState::Ready {
            digest: captured.digest.clone(),
        };
        run.status = AgentRunStatus::Completed;
        run.question_request = None;
        persistence::save(&state.store.connection, &run).unwrap();
        finish(&state.store.connection, &run.run_id).unwrap();
    }
    f
}

#[test]
fn terminal_async_answers_start_the_next_turn_once() {
    for status in [AgentRunStatus::Completed, AgentRunStatus::Stopped] {
        assert_terminal_answers_start_once(status);
    }
}

fn assert_terminal_answers_start_once(status: AgentRunStatus) {
    let f = terminal_async_fixture();
    let mut original = f.app().agent_run(&f.run.run_id).unwrap();
    original.status = status;
    persistence::save(&f.app().writer().unwrap().store.connection, &original).unwrap();
    let saved = f
        .app()
        .save_agent_question_draft(&f.run.run_id, "async:item-1", 0, f.answers())
        .unwrap();
    assert!(!saved.is_live);
    f.app()
        .answer_agent_questions(&f.run.run_id, "async:item-1", saved.revision)
        .unwrap();
    f.app()
        .answer_agent_questions(&f.run.run_id, "async:item-1", saved.revision)
        .unwrap();
    let posted = f
        .app()
        .read_agent_question_draft(&f.run.run_id, "async:item-1")
        .unwrap();
    assert!(posted.submitted);
    assert_eq!(posted.delivery, Some(AgentAnswerDelivery::Posted));
    let messages = f.app().list_messages(&f.run.conversation_id, 0).unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(
        posted.answer_message_id.as_deref(),
        Some(messages[1].id.as_str())
    );
    assert_eq!(messages[1].actor, "local-human");
    assert!(messages[1].body.contains("Choose scope"));
    assert!(messages[1].body.contains("Markdown 🚀"));
    let next = f
        .app()
        .writer()
        .unwrap()
        .store
        .connection
        .query_row(
            "SELECT id FROM agent_runs WHERE conversation_id=?1 AND id<>?2",
            params![f.run.conversation_id, f.run.run_id],
            |row| row.get::<_, String>(0),
        )
        .unwrap();
    let action = f.app().agent_action(&next).unwrap();
    assert_eq!(action.trigger_message_id, messages[1].id);
    assert_eq!(action.intent, crate::agent::AgentActionIntent::Answer);
    let batch = f
        .app()
        .conversation_work_steps(&f.run.conversation_id)
        .unwrap();
    let answered = &batch
        .iter()
        .find(|run| run.run_id == f.run.run_id)
        .unwrap()
        .question_answers;
    assert_eq!(answered.len(), 1);
    assert_eq!(answered[0].message_id, messages[1].id);
    assert_eq!(answered[0].questions[0].question, "Choose scope");
    assert_eq!(
        answered[0].questions[0].answers,
        ["This specification only"]
    );
    assert_eq!(answered[0].questions[1].answers, ["Markdown 🚀"]);
    assert_eq!(f.app().agent_run(&f.run.run_id).unwrap().status, status);
}

#[test]
fn a_refused_continuation_keeps_the_question_unsubmitted_and_posts_nothing() {
    let f = terminal_async_fixture();
    let saved = f
        .app()
        .save_agent_question_draft(&f.run.run_id, "async:item-1", 0, f.answers())
        .unwrap();
    f.app()
        .save_provider_program(
            crate::agent::ProviderKind::Codex,
            crate::agent::ProviderProgram {
                enabled: false,
                executable_path: None,
            },
        )
        .unwrap();
    assert!(
        f.app()
            .answer_agent_questions(&f.run.run_id, "async:item-1", saved.revision)
            .is_err()
    );
    let retained = f
        .app()
        .read_agent_question_draft(&f.run.run_id, "async:item-1")
        .unwrap();
    assert!(!retained.submitted);
    assert_eq!(retained.answers, saved.answers);
    assert_eq!(
        f.app()
            .list_messages(&f.run.conversation_id, 0)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn live_async_answers_post_and_queue_atomically_then_record_delivery() {
    let f = Fixture::new();
    let queue = f.attach_queue();
    {
        let state = f.app().writer().unwrap();
        let mut run = f.run.clone();
        run.status = AgentRunStatus::Running;
        let request = run.question_request.as_mut().unwrap();
        request.request_id = "async:item-2".into();
        request.is_async_message = true;
        request.is_blocking = false;
        record(&state.store.connection, &run).unwrap();
        persistence::save(&state.store.connection, &run).unwrap();
    }
    let saved = f
        .app()
        .save_agent_question_draft(&f.run.run_id, "async:item-2", 0, f.answers())
        .unwrap();
    f.app()
        .answer_agent_questions(&f.run.run_id, "async:item-2", saved.revision)
        .unwrap();
    let pending = f
        .app()
        .read_agent_question_draft(&f.run.run_id, "async:item-2")
        .unwrap();
    assert_eq!(pending.delivery, Some(AgentAnswerDelivery::Queued));
    assert!(
        matches!(queue.try_recv().unwrap(), runner::Command::Answers { request_id, .. } if request_id == "async:item-2")
    );
    let state = f.app().writer().unwrap();
    let body = formatted_answers(&state.store.connection, &f.run.run_id, "async:item-2").unwrap();
    assert!(body.contains("This specification only"));
    mark_answer_delivery(
        &state.store.connection,
        &f.run.run_id,
        "async:item-2",
        AgentAnswerDelivery::Delivered,
    )
    .unwrap();
    finish(&state.store.connection, &f.run.run_id).unwrap();
    let draft = load(&state.store.connection, &f.run.run_id, "async:item-2").unwrap();
    assert_eq!(draft.delivery, Some(AgentAnswerDelivery::Delivered));
}

#[test]
fn unconsumed_async_answers_remain_retryable_after_stop_and_continuation_refusal() {
    let f = terminal_async_fixture();
    let queue = f.attach_queue();
    let mut run = f.app().agent_run(&f.run.run_id).unwrap();
    run.status = AgentRunStatus::Running;
    persistence::save(&f.app().writer().unwrap().store.connection, &run).unwrap();
    let saved = f
        .app()
        .save_agent_question_draft(&run.run_id, "async:item-1", 0, f.answers())
        .unwrap();
    f.app()
        .answer_agent_questions(&run.run_id, "async:item-1", saved.revision)
        .unwrap();
    // Provider terminal cleanup can precede the shared runner's final command drain.
    finish(&f.app().writer().unwrap().store.connection, &run.run_id).unwrap();
    runner::close_commands(&f.app().core, &run.run_id, queue).unwrap();
    assert_eq!(
        f.app()
            .read_agent_question_draft(&run.run_id, "async:item-1")
            .unwrap()
            .delivery,
        Some(AgentAnswerDelivery::Posted)
    );
    // A second answer cannot commit into the now-closed channel while the snapshot still runs.
    let mut request_run = run.clone();
    let mut request = f.run.question_request.clone().unwrap();
    request.request_id = "async:late".into();
    request.is_async_message = true;
    request_run.question_request = Some(request);
    record(&f.app().writer().unwrap().store.connection, &request_run).unwrap();
    let late = f
        .app()
        .save_agent_question_draft(&run.run_id, "async:late", 0, f.answers())
        .unwrap();
    assert!(
        f.app()
            .answer_agent_questions(&run.run_id, "async:late", late.revision)
            .is_err()
    );
    assert!(
        !f.app()
            .read_agent_question_draft(&run.run_id, "async:late")
            .unwrap()
            .submitted
    );
    run.status = AgentRunStatus::Stopped;
    persistence::save(&f.app().writer().unwrap().store.connection, &run).unwrap();
    f.app()
        .agents
        .active
        .lock()
        .unwrap()
        .get(&run.run_id)
        .unwrap()
        .phase
        .settling();
    f.app()
        .resume_posted_question_answers(&run.run_id, true)
        .unwrap();
    assert!(
        f.app()
            .read_agent_question_draft(&run.run_id, "async:item-1")
            .unwrap()
            .continuation_pending
    );
    f.app()
        .save_provider_program(
            crate::agent::ProviderKind::Codex,
            crate::agent::ProviderProgram {
                enabled: false,
                executable_path: None,
            },
        )
        .unwrap();
    assert!(
        f.app()
            .answer_agent_questions(&run.run_id, "async:item-1", saved.revision)
            .is_err()
    );
    let pending = f
        .app()
        .read_agent_question_draft(&run.run_id, "async:item-1")
        .unwrap();
    assert!(pending.continuation_pending);
    assert_eq!(
        f.app()
            .list_messages(&run.conversation_id, 0)
            .unwrap()
            .len(),
        2
    );
    f.app()
        .save_provider_program(
            crate::agent::ProviderKind::Codex,
            crate::agent::ProviderProgram {
                enabled: true,
                executable_path: Some(crate::test_support::absolute(
                    "/missing/peer-question-codex",
                )),
            },
        )
        .unwrap();
    f.app()
        .answer_agent_questions(&run.run_id, "async:item-1", saved.revision)
        .unwrap();
    assert!(
        !f.app()
            .read_agent_question_draft(&run.run_id, "async:item-1")
            .unwrap()
            .continuation_pending
    );
    assert_eq!(
        f.app()
            .list_messages(&run.conversation_id, 0)
            .unwrap()
            .len(),
        2
    );
}

/// A definitely-unsent receipt already posted by the live-answer admission boundary.
fn posted_unsent_fixture() -> (Fixture, AgentQuestionDraft) {
    let f = terminal_async_fixture();
    let saved = f
        .app()
        .save_agent_question_draft(&f.run.run_id, "async:item-1", 0, f.answers())
        .unwrap();
    {
        let state = f.app().writer().unwrap();
        let transaction = state.store.connection.unchecked_transaction().unwrap();
        let message = uuid::Uuid::new_v4().to_string();
        crate::conversations::post_question_answer(
            &transaction,
            &f.run.conversation_id,
            &message,
            &answer_text(&saved.request, &saved.answers),
        )
        .unwrap();
        transaction.execute("INSERT INTO agent_answers(run_id,request_id,answers,admission_id,delivery,message_id) VALUES(?1,?2,?3,?4,'posted',?5)",
            params![f.run.run_id, saved.request.request_id, serde_json::to_string(&saved.answers).unwrap(), uuid::Uuid::new_v4().to_string(), message]).unwrap();
        transaction.commit().unwrap();
    }
    (f, saved)
}

#[test]
fn continuation_waits_for_existing_design_check_and_resumes_at_its_settlement() {
    let (f, _) = posted_unsent_fixture();
    let trigger = f.app().list_messages(&f.run.conversation_id, 0).unwrap()[0]
        .id
        .clone();
    f.app().writer().unwrap().store.connection.execute(
        "INSERT INTO design_checks(run_id,message_id,kind,state) VALUES(?1,?2,'Check','Pending')", params![f.run.run_id, trigger]).unwrap();
    f.app()
        .settle_follow_ups(&f.run.run_id, false, &super::super::WorkerPhase::default());
    {
        let state = f.app().writer().unwrap();
        let check: String = state
            .store
            .connection
            .query_row(
                "SELECT state FROM design_checks WHERE run_id=?1",
                [&f.run.run_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            check, "Pending",
            "answer continuation must not skip the design check"
        );
        assert_eq!(
            state
                .store
                .connection
                .query_row(
                    "SELECT count(*) FROM agent_runs WHERE conversation_id=?1",
                    [&f.run.conversation_id],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
            1
        );
        // The normal design skip/completion path settles follow-ups after its check is no longer pending.
        state.store.connection.execute("UPDATE design_checks SET state='Skipped',reason='Fixture screenshot unavailable' WHERE run_id=?1", [&f.run.run_id]).unwrap();
    }
    f.app()
        .settle_follow_ups(&f.run.run_id, false, &super::super::WorkerPhase::default());
    assert!(
        !f.app()
            .read_agent_question_draft(&f.run.run_id, "async:item-1")
            .unwrap()
            .continuation_pending
    );
    assert_eq!(
        f.app()
            .writer()
            .unwrap()
            .store
            .connection
            .query_row(
                "SELECT count(*) FROM agent_runs WHERE conversation_id=?1",
                [&f.run.conversation_id],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        2
    );
}

#[test]
fn another_admitted_turn_claims_posted_answers_without_replaying_them() {
    let (f, saved) = posted_unsent_fixture();
    let messages = f.app().list_messages(&f.run.conversation_id, 0).unwrap();
    assert!(
        f.app()
            .read_agent_question_draft(&f.run.run_id, "async:item-1")
            .unwrap()
            .continuation_pending
    );
    let conversation = f.app().read_conversation(&f.run.conversation_id).unwrap();
    f.app()
        .begin_agent_action(
            &f.run.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            conversation.message_version,
            &messages[0].id,
            crate::agent::AgentActionIntent::Answer,
            None,
        )
        .unwrap();
    let retained = f
        .app()
        .read_agent_question_draft(&f.run.run_id, "async:item-1")
        .unwrap();
    assert!(!retained.continuation_pending);
    f.app()
        .answer_agent_questions(&f.run.run_id, "async:item-1", saved.revision)
        .unwrap();
    assert_eq!(
        f.app()
            .writer()
            .unwrap()
            .store
            .connection
            .query_row(
                "SELECT count(*) FROM agent_runs WHERE conversation_id=?1",
                [&f.run.conversation_id],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        2
    );
}
