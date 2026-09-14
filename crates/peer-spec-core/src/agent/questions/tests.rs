//! Storage/queue boundary tests; these do not substitute for a live provider clarification test.
use super::*;
use crate::Cancellation;
use crate::agent::{ActiveRun, AgentQuestion};
use std::{path::PathBuf, sync::mpsc, time::Duration};

struct Fixture {
    app: Workbench,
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
            .start_chat_draft(&spec.id, &uuid::Uuid::new_v4().to_string())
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
            specification_id: spec.id,
            captured_message_version: 1,
            context_id: uuid::Uuid::new_v4().to_string(),
            status: AgentRunStatus::WaitingForAnswers,
            requested_model: "fixture".into(),
            requested_reasoning_effort: "high".into(),
            effective_model: None,
            effective_reasoning_effort: None,
            provisional_text: String::new(),
            error: None,
            question_request: Some(AgentQuestionRequest {
                request_id: "request-1".into(),
                questions: ["scope", "format"]
                    .map(|id| AgentQuestion {
                        id: id.into(),
                        header: id.into(),
                        question: format!("Choose {id}"),
                        options: vec![],
                        is_secret: false,
                    })
                    .to_vec(),
            }),
            capture: crate::agent::AgentCaptureState::Ready {
                digest: "fixture-not-a-provider-capture".into(),
            },
        };
        {
            let state = app.state().unwrap();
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
        Self { app, root, run }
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
        self.app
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
        self.app.agents.active.lock().unwrap().insert(
            self.run.run_id.clone(),
            ActiveRun {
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
        self.app.stop_all_agents().unwrap();
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn drafts_reject_stale_overwrite_and_survive_interruption_without_delivery() {
    let f = Fixture::new();
    let saved = f.save();
    assert_eq!(saved.revision, 1);
    assert!(!saved.submitted);
    assert!(matches!(
        f.app
            .save_agent_question_draft(&f.run.run_id, "request-1", 0, vec![]),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(
        f.app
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
        f.app
            .read_agent_question_draft(&f.run.run_id, "request-1")
            .unwrap()
            .answers,
        saved.answers
    );
    let restarted = Workbench::new(f.root.join("state").to_str().unwrap()).unwrap();
    let retained = restarted
        .latest_agent_question_draft(&f.run.run_id)
        .unwrap()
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
        f.app
            .answer_agent_questions(&f.run.run_id, "request-1", 0)
            .is_err()
    );
    f.app
        .answer_agent_questions(&f.run.run_id, "request-1", saved.revision)
        .unwrap();
    f.app
        .answer_agent_questions(&f.run.run_id, "request-1", saved.revision)
        .unwrap();
    assert!(
        matches!(queue.try_recv().unwrap(), runner::Command::Answers { request_id, .. } if request_id == "request-1")
    );
    assert!(matches!(queue.try_recv(), Err(mpsc::TryRecvError::Empty)));
    assert!(
        f.app
            .read_agent_question_draft(&f.run.run_id, "request-1")
            .unwrap()
            .submitted
    );
    assert!(
        f.app
            .save_agent_question_draft(&f.run.run_id, "request-1", saved.revision, vec![])
            .is_err()
    );
    {
        let state = f.app.state().unwrap();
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
    f.app
        .answer_agent_questions(&f.run.run_id, "request-1", saved.revision)
        .unwrap();
    assert!(matches!(queue.try_recv(), Err(mpsc::TryRecvError::Empty)));
    assert_eq!(
        f.app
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
        let state = f.app.state().unwrap();
        state.store.connection.execute_batch("CREATE TABLE question_admission_fault (run_id TEXT REFERENCES agent_runs(id) DEFERRABLE INITIALLY DEFERRED);
            CREATE TRIGGER reject_question_commit AFTER INSERT ON agent_answers BEGIN
            INSERT INTO question_admission_fault(run_id) VALUES('missing-run'); END;").unwrap();
    }
    assert!(
        f.app
            .answer_agent_questions(&f.run.run_id, "request-1", saved.revision)
            .is_err()
    );
    {
        let state = f.app.state().unwrap();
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
        !f.app
            .read_agent_question_draft(&f.run.run_id, "request-1")
            .unwrap()
            .submitted
    );
    f.app
        .answer_agent_questions(&f.run.run_id, "request-1", saved.revision)
        .unwrap();
    // Consume the abandoned command only after the retry has committed its new receipt.
    let runner::Command::Answers {
        request_id,
        admission_id: abandoned_id,
    } = queue.try_recv().unwrap();
    let runner::Command::Answers {
        admission_id: committed_id,
        ..
    } = queue.try_recv().unwrap();
    {
        let state = f.app.state().unwrap();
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
        f.app
            .read_agent_question_draft(&f.run.run_id, "request-1")
            .unwrap()
            .submitted
    );
}
