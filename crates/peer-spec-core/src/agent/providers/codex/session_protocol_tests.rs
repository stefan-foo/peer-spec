//! Exercise real JSONL routing with deterministic child processes, including ordering races.
use super::*;
use crate::agent::runner::{finish, persist};
use crate::review::test_support::ProposalFixture;
use std::time::{Duration, Instant};

#[track_caller]
fn wait_for(mut condition: impl FnMut() -> bool) {
    // Generous: the full suite runs many process-heavy tests at once.
    let deadline = Instant::now() + Duration::from_secs(30);
    while !condition() {
        assert!(
            Instant::now() < deadline,
            "protocol fixture did not reach its expected state"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn streamed_answer_stays_provisional_until_completion_and_start_ack() {
    streamed_answer_case(false);
}

#[test]
fn stopping_a_stream_retains_its_preview_without_publishing() {
    streamed_answer_case(true);
}

fn streamed_answer_case(stop: bool) {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    let config = AgentConfiguration {
        executable_path: "/fixture".into(),
        model: crate::agent::ModelRef::codex("fixture"),
        reasoning_effort: "high".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    };
    let capture = {
        let guard = app.writer().unwrap();
        capture::prepare(
            &guard,
            &run.conversation_id,
            run.captured_message_version,
            &run.run_id,
            &config,
        )
        .unwrap()
    };
    run.capture = AgentCaptureState::Ready {
        digest: capture.digest.clone(),
    };
    capture
        .write_turn_context(
            &crate::agent::continuity::Continuation::new_context(),
            false,
            true,
            &[],
        )
        .unwrap();
    let events_sent = fixture.root.join("pre-ack-events-sent");
    let release_final = fixture.root.join("release-final");
    let release_ack = fixture.root.join("release-start-ack");
    let requests = fixture.root.join("pre-ack-requests");
    let (thread, turn) = ("fixture-thread", "fixture-turn");
    let final_item = json!({"id": "final", "type": "agentMessage", "phase": "final_answer",
        "text": "Completed before acknowledgement"});
    let executable = crate::test_support::fake_provider::install(
        &fixture.root,
        "pre-ack-provider",
        &json!({"requests": requests, "default": [], "rules": [
            {"method": "initialize", "steps": [{"respond": {}}]},
            {"method": "turn/start", "steps": [
                {"emit": {"method": "turn/started", "params": {"threadId": thread, "turn": {"id": turn}}}},
                {"emit": {"method": "item/started", "params": {"threadId": thread, "turnId": turn,
                    "item": {"id": "final", "type": "agentMessage", "phase": "final_answer", "text": ""}}}},
                {"emit": {"method": "item/agentMessage/delta", "params": {"threadId": thread,
                    "turnId": turn, "itemId": "final", "delta": "Completed before"}}},
                {"wait_file": release_final},
                {"emit": {"method": "item/completed", "params": {"threadId": thread, "turnId": turn, "item": final_item}}},
                {"emit": {"method": "turn/completed", "params": {"threadId": thread,
                    "turn": {"id": turn, "status": "completed"}}}},
                {"emit": {"id": 991, "method": "fixture/terminalBarrier", "params": {"threadId": thread, "turnId": turn}}},
                {"read": true},
                {"touch": events_sent},
                {"wait_file": release_ack},
                {"respond": {"turn": {"id": turn}}}
            ]}
        ]}),
    );
    let cancellation = Cancellation::new();
    let mut transport = Transport::spawn(
        &executable,
        &fixture.root,
        &capture.scratch,
        &[],
        &(&cancellation).into(),
        false,
    )
    .unwrap();
    {
        let guard = app.writer().unwrap();
        continuity::pending(&guard.store.connection, &run).unwrap();
    }
    let rpc = transport
        .begin_request("turn/start", json!({"input":[]}))
        .unwrap();
    let initial_messages = app.list_messages(&run.conversation_id, 0).unwrap().len();
    let (_sender, receiver) = mpsc::sync_channel(1);
    let state = app.core.clone();
    let worker_state = state.clone();
    let cancel = cancellation.clone();
    let worker = std::thread::spawn(move || {
        let outcome = drive_turn(
            &worker_state,
            &mut run,
            &capture,
            &crate::agent::stop::StopCheckpoint::from(&cancel),
            &receiver,
            transport,
            "fixture-thread".into(),
            rpc,
            json!({}),
        )
        .and_then(|(output, _)| finish(&worker_state, &run, &output));
        (run, outcome)
    });

    wait_for(|| app.agent_run(&fixture.run_id).unwrap().provisional_text == "Completed before");
    assert_eq!(
        app.agent_run(&fixture.run_id).unwrap().status,
        AgentRunStatus::Running
    );
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        initial_messages
    );
    assert!(!worker.is_finished());

    if stop {
        cancellation.cancel();
        wait_for(|| worker.is_finished());
        let (run, outcome) = worker.join().unwrap();
        assert!(matches!(outcome, Err(WorkbenchError::Cancelled(_))));
        assert_eq!(run.provisional_text, "Completed before");
        assert_eq!(
            app.list_messages(&fixture.conversation_id, 0)
                .unwrap()
                .len(),
            initial_messages
        );
        return;
    }

    std::fs::write(&release_final, []).unwrap();
    wait_for(|| events_sent.exists());
    // The live preview is persisted on its own interval, so it may trail the events.
    wait_for(|| {
        app.agent_run(&fixture.run_id).unwrap().provisional_text
            == "Completed before acknowledgement"
    });
    assert!(
        !worker.is_finished(),
        "terminal output published before turn/start ACK"
    );
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        initial_messages,
        "terminal output entered the conversation before turn/start ACK"
    );

    // The server request sent after the terminal events was rejected as unsupported.
    let rejection = std::fs::read_to_string(&requests)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|frame| frame["id"] == 991)
        .unwrap();
    assert_eq!(rejection["error"]["code"], -32601);

    std::fs::write(&release_ack, []).unwrap();
    wait_for(|| worker.is_finished());
    let (_run, outcome) = worker.join().unwrap();
    outcome.unwrap();
    assert_eq!(
        app.agent_run(&fixture.run_id).unwrap().status,
        AgentRunStatus::Completed
    );
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        initial_messages + 1
    );
}

#[test]
fn async_answers_admitted_after_terminal_continue_once_without_steering() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    let original_model = run.requested_model.clone();
    let original_effort = run.requested_reasoning_effort.clone();
    let configuration = AgentConfiguration {
        executable_path: crate::test_support::absolute("/missing/peer-question-continuation"),
        model: original_model.clone(),
        reasoning_effort: original_effort.clone(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    };
    std::fs::write(
        fixture.root.join("state/settings.toml"),
        format!(
            r#"[provider]
model_provider = "codex"
model = "different-default"
reasoning_effort = "low"
[provider.codex]
enabled = true
executable_path = {:?}
"#,
            configuration.executable_path
        ),
    )
    .unwrap();
    let capture = {
        let guard = app.writer().unwrap();
        capture::prepare(
            &guard,
            &run.conversation_id,
            run.captured_message_version,
            &run.run_id,
            &configuration,
        )
        .unwrap()
    };
    run.capture = AgentCaptureState::Ready {
        digest: capture.digest.clone(),
    };
    capture
        .write_turn_context(&continuity::Continuation::new_context(), false, true, &[])
        .unwrap();
    let events_sent = fixture.root.join("async-terminal-events-sent");
    let release_ack = fixture.root.join("async-terminal-release-ack");
    let requests = fixture.root.join("async-terminal-requests");
    let (thread, turn) = ("fixture-thread", "fixture-turn");
    let event = |method: &str, mut params: Value| {
        params["threadId"] = json!(thread);
        json!({"emit": {"method": method, "params": params}})
    };
    let question = |id: &str, title: &str| {
        event(
            "item/completed",
            json!({"turnId": turn, "item": {"id": id, "type": "agentMessage",
                "delivery": "async", "text": "Answer when ready",
                "questions": [{"title": title, "options": ["Brief", "Detailed"]}]}}),
        )
    };
    let executable = crate::test_support::fake_provider::install(
        &fixture.root,
        "async-terminal-provider",
        &json!({"requests": requests, "default": [], "rules": [
            {"method": "initialize", "steps": [{"respond": {}}]},
            {"method": "turn/start", "steps": [
                event("turn/started", json!({"turn": {"id": turn}})),
                question("scope-choice", "Scope"),
                question("format-choice", "Format"),
                event("item/completed", json!({"turnId": turn, "item": {"id": "final",
                    "type": "agentMessage", "phase": "final_answer", "text": "Finished before answers"}})),
                event("turn/completed", json!({"turn": {"id": turn, "status": "completed"}})),
                {"emit": {"id": 991, "method": "fixture/terminalBarrier",
                    "params": {"threadId": thread, "turnId": turn}}},
                {"read": true},
                {"touch": events_sent},
                {"wait_file": release_ack},
                {"respond": {"turn": {"id": turn}}}
            ]}
        ]}),
    );
    let cancellation = Cancellation::new();
    let mut transport = Transport::spawn(
        &executable,
        &fixture.root,
        &capture.scratch,
        &[],
        &(&cancellation).into(),
        false,
    )
    .unwrap();
    {
        let guard = app.writer().unwrap();
        continuity::pending(&guard.store.connection, &run).unwrap();
    }
    let rpc = transport
        .begin_request("turn/start", json!({"input": []}))
        .unwrap();
    let initial_messages = app.list_messages(&run.conversation_id, 0).unwrap().len();
    let (sender, receiver) = mpsc::sync_channel(4);
    let state = app.core.clone();
    let cancel = cancellation.clone();
    let worker_run = run.clone();
    let worker = std::thread::spawn(move || {
        let mut run = worker_run;
        drive_turn(
            &state,
            &mut run,
            &capture,
            &StopCheckpoint::from(&cancel),
            &receiver,
            transport,
            "fixture-thread".into(),
            rpc,
            json!({"input": []}),
        )
        .and_then(|(completed, _)| finish(&state, &run, &completed))
    });
    let phase = Arc::new(WorkerPhase::default());
    app.agents.active.lock().unwrap().insert(
        run.run_id.clone(),
        ActiveRun {
            lane: crate::agent::RunLane::Turn,
            project_id: None,
            automatic: false,
            answer: true,
            phase: phase.clone(),
            conversation_id: run.conversation_id.clone(),
            specification_id: run.specification_id.clone(),
            cancellation,
            commands: sender,
            worker,
        },
    );
    wait_for(|| events_sent.exists());
    let mut submitted = Vec::new();
    for request_id in ["async:scope-choice", "async:format-choice"] {
        let saved = app
            .save_agent_question_draft(
                &run.run_id,
                request_id,
                0,
                vec![AgentAnswer {
                    question_id: "0".into(),
                    answers: vec!["Brief".into()],
                }],
            )
            .unwrap();
        app.answer_agent_questions(&run.run_id, request_id, saved.revision)
            .unwrap();
        wait_for(|| {
            app.read_agent_question_draft(&run.run_id, request_id)
                .unwrap()
                .delivery
                == Some(AgentAnswerDelivery::Posted)
        });
        submitted.push((request_id, saved.revision));
    }
    let answer_messages: Vec<String> = app
        .list_agent_question_drafts(&run.run_id)
        .unwrap()
        .into_iter()
        .map(|draft| draft.answer_message_id.unwrap())
        .collect();
    let continuation_id: String = app
        .writer()
        .unwrap()
        .store
        .connection
        .query_row(
            "SELECT admission_id FROM agent_answers WHERE run_id=?1 AND request_id='async:format-choice'",
            [&run.run_id],
            |row| row.get(0),
        )
        .unwrap();
    std::fs::write(&release_ack, []).unwrap();
    wait_for(|| {
        app.agents.active.lock().unwrap()[&run.run_id]
            .worker
            .is_finished()
    });
    let worker = app
        .agents
        .active
        .lock()
        .unwrap()
        .remove(&run.run_id)
        .unwrap();
    worker.worker.join().unwrap().unwrap();
    assert_eq!(
        app.agent_run(&run.run_id).unwrap().status,
        AgentRunStatus::Completed
    );
    phase.settling();
    app.resume_posted_question_answers(&run.run_id, true)
        .unwrap();
    let continuation = app.agent_run(&continuation_id).unwrap();
    assert_eq!(continuation.requested_model, original_model);
    assert_eq!(continuation.requested_reasoning_effort, original_effort);
    let action = app.agent_action(&continuation_id).unwrap();
    assert_eq!(action.intent, AgentActionIntent::Answer);
    assert_eq!(action.trigger_message_id, answer_messages[1]);
    let input: String = app
        .writer()
        .unwrap()
        .store
        .connection
        .query_row(
            "SELECT input FROM agent_admissions WHERE run_id=?1",
            [&continuation_id],
            |row| row.get(0),
        )
        .unwrap();
    let input: Value = serde_json::from_str(&input).unwrap();
    for message_id in &answer_messages {
        assert!(
            input["manifest"]["messages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|message| { message["id"].as_str() == Some(message_id.as_str()) })
        );
    }
    app.resume_posted_question_answers(&run.run_id, true)
        .unwrap();
    for (request_id, revision) in submitted {
        app.answer_agent_questions(&run.run_id, request_id, revision)
            .unwrap();
    }
    assert_eq!(app.list_agent_runs(&run.conversation_id).unwrap().len(), 2);
    assert_eq!(
        app.list_messages(&run.conversation_id, 0).unwrap().len(),
        initial_messages + 3
    );
    let frames: Vec<Value> = std::fs::read_to_string(&requests)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(
        frames
            .iter()
            .any(|frame| frame["id"] == 991 && frame["error"]["code"] == -32601)
    );
    assert!(!frames.iter().any(|frame| frame["method"] == "turn/steer"));
}

#[test]
fn steering_and_overlapping_async_dialogs_survive_terminal_before_ack() {
    steering_terminal_case(true, false);
    steering_terminal_case(false, false);
    steering_terminal_case(true, true);
    steering_terminal_case(false, true);
}

fn steering_terminal_case(acknowledge: bool, async_terminal: bool) {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    let config = AgentConfiguration {
        executable_path: "/fixture".into(),
        model: crate::agent::ModelRef::codex("fixture"),
        reasoning_effort: "high".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    };
    let capture = {
        let guard = app.writer().unwrap();
        capture::prepare(
            &guard,
            &run.conversation_id,
            run.captured_message_version,
            &run.run_id,
            &config,
        )
        .unwrap()
    };
    run.capture = AgentCaptureState::Ready {
        digest: capture.digest.clone(),
    };
    capture
        .write_turn_context(
            &crate::agent::continuity::Continuation::new_context(),
            false,
            true,
            &[],
        )
        .unwrap();
    let requests = fixture.root.join("protocol-requests");
    let executable = crate::test_support::fake_provider::install(
        &fixture.root,
        "protocol",
        &steering_provider(&requests, acknowledge, async_terminal),
    );
    let cancellation = Cancellation::new();
    let mut transport = Transport::spawn(
        &executable,
        &fixture.root,
        &capture.scratch,
        &[],
        &(&cancellation).into(),
        false,
    )
    .unwrap();
    {
        let guard = app.writer().unwrap();
        continuity::pending(&guard.store.connection, &run).unwrap();
    }
    let rpc = transport
        .begin_request(
            "turn/start",
            json!({"input":[{"type":"text","text":capture.turn_prompt().unwrap()}],"additionalContext":capture.additional_context(crate::agent::providers::EditingMeans::ConfinedCommands, None).unwrap()}),
        )
        .unwrap();
    let (sender, receiver) = mpsc::sync_channel(4);
    let state = app.core.clone();
    let cancel = cancellation.clone();
    let worker_run = run.clone();
    let worker = std::thread::spawn(move || {
        let mut run = worker_run;
        let outcome = drive_turn(
            &state,
            &mut run,
            &capture,
            &crate::agent::stop::StopCheckpoint::from(&cancel),
            &receiver,
            transport,
            "fixture-thread".into(),
            rpc,
            json!({}),
        )
        .map(|(answer, _)| answer);
        if let Ok(completed) = &outcome {
            let guard = state.writer().unwrap();
            let saved = persistence::load(&guard.store.connection, &run.run_id)
                .unwrap()
                .unwrap();
            assert_eq!(saved.status, AgentRunStatus::Running);
            assert!(
                saved.question_request.is_none(),
                "Terminal publication must see cleared live question metadata"
            );
            drop(guard);
            match finish(&state, &run, completed) {
                Ok(()) => return Ok(()),
                Err(error) => {
                    run.status = AgentRunStatus::Failed;
                    run.error = Some(error.to_string());
                }
            }
        } else {
            run.status = AgentRunStatus::Failed;
            run.error = Some(format!("{:?}", outcome.err()));
        }
        persist(&state, &run)
    });
    app.agents.active.lock().unwrap().insert(
        run.run_id.clone(),
        ActiveRun {
            lane: crate::agent::RunLane::Turn,
            project_id: None,
            automatic: false,
            answer: false,
            phase: Default::default(),
            conversation_id: run.conversation_id.clone(),
            specification_id: run.specification_id.clone(),
            cancellation,
            commands: sender,
            worker,
        },
    );
    wait_for(|| app.list_agent_question_drafts(&run.run_id).unwrap().len() == 4);
    wait_for(|| {
        !app.read_agent_question_draft(&run.run_id, "11")
            .unwrap()
            .is_live
    });
    assert_eq!(
        app.agent_run(&run.run_id).unwrap().status,
        AgentRunStatus::WaitingForAnswers
    );
    let answer = vec![AgentAnswer {
        question_id: "choice".into(),
        answers: vec!["Brief".into()],
    }];
    let saved = app
        .save_agent_question_draft(&run.run_id, "12", 0, answer.clone())
        .unwrap();
    app.answer_agent_questions(&run.run_id, "12", saved.revision)
        .unwrap();
    wait_for(|| app.agent_run(&run.run_id).unwrap().status == AgentRunStatus::Running);
    let saved = app
        .save_agent_question_draft(&run.run_id, "10", 0, answer)
        .unwrap();
    app.answer_agent_questions(&run.run_id, "10", saved.revision)
        .unwrap();
    let answer_async = || {
        let saved = app
            .save_agent_question_draft(
                &run.run_id,
                "async:async-choice",
                0,
                vec![AgentAnswer {
                    question_id: "0".into(),
                    answers: vec!["Brief".into()],
                }],
            )
            .unwrap();
        app.answer_agent_questions(&run.run_id, "async:async-choice", saved.revision)
            .unwrap();
    };
    if !async_terminal {
        answer_async();
        wait_for(|| {
            app.read_agent_question_draft(&run.run_id, "async:async-choice")
                .unwrap()
                .delivery
                == Some(AgentAnswerDelivery::Delivered)
        });
    }
    // Post a comment, then steer a follow-up in. Posting alone emits no RPC.
    let draft = app.read_draft(&fixture.draft_id).unwrap();
    let draft = app
        .save_draft(
            &draft.id,
            draft.revision,
            &draft.title,
            "Question for another person; do not steer",
        )
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    assert_eq!(
        app.agent_run(&run.run_id).unwrap().status,
        AgentRunStatus::Running
    );
    let request = uuid::Uuid::new_v4().to_string();
    let first = app
        .steer_text(&run.run_id, &request, "Steer this earlier comment")
        .unwrap();
    assert_eq!(first.status, AgentSteeringStatus::Queued);
    app.steer_text(&run.run_id, &request, "Steer this earlier comment")
        .unwrap();
    if async_terminal {
        wait_for(|| {
            app.agent_steering(&request).unwrap().unwrap().status == AgentSteeringStatus::Delivered
        });
        answer_async();
    }
    wait_for(|| !app.agent_run(&run.run_id).unwrap().status.is_active());
    run = app.agent_run(&run.run_id).unwrap();
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    assert_eq!(
        app.read_conversation(&run.conversation_id).unwrap().title,
        "Provider thread title"
    );
    let receipt = app.agent_steering(&request).unwrap().unwrap();
    let evidence = app.conversation_work_steps(&run.conversation_id).unwrap();
    assert_eq!(
        evidence
            .iter()
            .any(|run| run.steered_messages.contains(&receipt.message_id)),
        acknowledge || async_terminal,
    );
    assert_eq!(
        app.agent_steering(&request).unwrap().unwrap().status,
        if acknowledge || async_terminal {
            AgentSteeringStatus::Delivered
        } else {
            AgentSteeringStatus::Uncertain
        }
    );
    assert_eq!(
        app.steer_text(&run.run_id, &request, "Steer this earlier comment")
            .unwrap()
            .status,
        if acknowledge || async_terminal {
            AgentSteeringStatus::Delivered
        } else {
            AgentSteeringStatus::Uncertain
        }
    );
    assert_eq!(
        app.read_agent_question_draft(&run.run_id, "async:async-choice")
            .unwrap()
            .delivery,
        Some(if !async_terminal || acknowledge {
            AgentAnswerDelivery::Delivered
        } else {
            AgentAnswerDelivery::Uncertain
        })
    );
    for request_id in ["10", "12"] {
        assert_eq!(
            app.read_agent_question_draft(&run.run_id, request_id)
                .unwrap()
                .delivery,
            Some(AgentAnswerDelivery::Delivered)
        );
    }
    let answer_message = app
        .read_agent_question_draft(&run.run_id, "async:async-choice")
        .unwrap()
        .answer_message_id
        .unwrap();
    let sent: String = fixture
        .database()
        .query_row(
            "SELECT sent_messages FROM agent_continuity WHERE context_id=?1",
            [&run.context_id],
            |row| row.get(0),
        )
        .unwrap();
    let receipts: Vec<(String, i64)> = serde_json::from_str(&sent).unwrap();
    assert_eq!(
        receipts.contains(&(answer_message, 1)),
        !async_terminal || acknowledge
    );
    assert!(
        app.list_agent_question_drafts(&run.run_id)
            .unwrap()
            .iter()
            .all(|q| !q.is_live)
    );
    assert!(
        app.steer_text(
            &run.run_id,
            &uuid::Uuid::new_v4().to_string(),
            "Steer this earlier comment"
        )
        .is_err()
    );
    assert_steering_requests(&requests);
}

/// The steering fixture: answers the turn, then emits title updates, a retried error, three
/// questions (one resolved elsewhere) and an async choice. A steer whose kind (async answer or
/// comment) matches `async_terminal` completes the turn, acknowledged only when `acknowledge`;
/// the other is acknowledged at once. Every received line is recorded in `requests`.
fn steering_provider(requests: &Path, acknowledge: bool, async_terminal: bool) -> Value {
    let (thread, turn) = ("fixture-thread", "fixture-turn");
    let event = |method: &str, mut params: Value| {
        params["threadId"] = json!(thread);
        json!({"emit": {"method": method, "params": params}})
    };
    let question = |id: u64, blocking: bool| {
        json!({"emit": {"id": id, "method": "item/tool/requestUserInput", "params": {
            "threadId": thread, "turnId": turn, "itemId": id.to_string(), "isBlocking": blocking,
            "questions": [{"id": "choice", "header": "Choice", "question": "Choose a format",
                "isOther": true, "isSecret": false,
                "options": [{"label": "Brief", "description": "A short answer"}]}]}}})
    };
    let async_item = json!({"id": "async-choice", "type": "agentMessage", "delivery": "async",
        "text": "Choose without blocking",
        "questions": [{"title": "Async format", "options": ["Brief", "Detailed"]}]});
    let turn_start = json!([
        {"respond": {"turn": {"id": turn}}},
        {"emit": {"method": "thread/name/updated",
            "params": {"threadId": "other-thread", "threadName": "Wrong discussion"}}},
        event("thread/name/updated", json!({"threadName": null})),
        event("thread/name/updated", json!({"threadName": "  "})),
        event("thread/name/updated", json!({"threadName": "Provider thread title"})),
        event("error", json!({"turnId": turn, "willRetry": true,
            "error": {"message": "transient fixture failure"}})),
        question(10, false),
        question(11, false),
        question(12, true),
        event("serverRequest/resolved", json!({"requestId": 11})),
        event("item/completed", json!({"turnId": turn, "item": {"id": "async-progress",
            "type": "agentMessage", "delivery": "async", "text": "Working while you decide",
            "questions": null}})),
        event("item/started", json!({"turnId": turn, "item": async_item})),
        event("item/agentMessage/delta", json!({"turnId": turn, "itemId": "async-choice",
            "delta": "Not a final answer"})),
        event("item/completed", json!({"turnId": turn, "item": async_item})),
    ]);
    let acknowledged = json!([{"respond": {"turnId": turn}}]);
    let mut terminal = vec![
        event(
            "item/completed",
            json!({"turnId": turn, "item": {"id": "final",
            "type": "agentMessage", "phase": "final_answer",
            "text": "Completed after steering"}}),
        ),
        event(
            "turn/completed",
            json!({"turn": {"id": turn, "status": "completed"}}),
        ),
    ];
    terminal.push(if acknowledge {
        json!({"respond": {"turnId": turn}})
    } else {
        json!({"exit": 0})
    });
    let terminal = Value::Array(terminal);
    let (async_steer, comment_steer) = if async_terminal {
        (terminal, acknowledged)
    } else {
        (acknowledged, terminal)
    };
    json!({"requests": requests, "default": [], "rules": [
        {"method": "initialize", "steps": [{"respond": {}}]},
        {"method": "turn/start", "steps": turn_start},
        {"method": "turn/steer", "when": [{"pointer": "/params/input/0/text", "contains": "Async format"}],
            "steps": async_steer},
        {"method": "turn/steer", "steps": comment_steer},
        {"reply": true, "steps": [event("serverRequest/resolved", json!({"requestId": "${/id}"}))]}
    ]})
}

/// What the steering fixture received: the turn's prompt and context, steers against the active
/// turn, and answers only to the two questions that stayed open.
fn assert_steering_requests(requests: &Path) {
    let frames: Vec<Value> = std::fs::read_to_string(requests)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let start = frames.iter().find(|f| f["method"] == "turn/start").unwrap();
    assert_eq!(start["params"]["input"][0]["text"], "Suggest exact changes");
    assert!(
        start["params"].get("outputSchema").is_none(),
        "only reconciliation constrains the final message (SPEC-026 D1)"
    );
    let context = &start["params"]["additionalContext"];
    assert_eq!(context["peerspec_action"]["kind"], "application");
    assert!(
        context["peerspec_action"]["value"]
            .as_str()
            .unwrap()
            .contains("/ask: answer only")
    );
    assert!(context.get("peerspec_discussion").is_none());
    assert!(context.get("peerspec_inline_source").is_none());
    for steer in frames.iter().filter(|f| f["method"] == "turn/steer") {
        assert_eq!(steer["params"]["expectedTurnId"], "fixture-turn");
        let text = steer["params"]["input"][0]["text"].as_str().unwrap();
        if text.contains("Async format") {
            assert!(text.contains("Brief"), "{text}");
        } else {
            assert_eq!(text, "Steer this earlier comment");
        }
    }
    for reply in frames
        .iter()
        .filter(|f| f.get("method").is_none() && f.get("result").is_some())
    {
        assert!([json!(10), json!(12)].contains(&reply["id"]), "{reply}");
        assert_eq!(
            reply["result"]["answers"]["choice"]["answers"],
            json!(["Brief"])
        );
    }
}

/// SPEC-026 D7: a context compaction Codex reports during a turn clears what the context has
/// received, recorded when the item completes, so the next turn states it all again.
#[test]
fn a_reported_compaction_clears_what_the_context_received() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    let config = AgentConfiguration {
        executable_path: "/fixture".into(),
        model: crate::agent::ModelRef::codex("fixture"),
        reasoning_effort: "high".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    };
    let capture = {
        let guard = app.writer().unwrap();
        capture::prepare(
            &guard,
            &run.conversation_id,
            run.captured_message_version,
            &run.run_id,
            &config,
        )
        .unwrap()
    };
    run.capture = AgentCaptureState::Ready {
        digest: capture.digest.clone(),
    };
    capture
        .write_turn_context(
            &crate::agent::continuity::Continuation::new_context(),
            false,
            true,
            &[],
        )
        .unwrap();
    let (thread, turn) = ("fixture-thread", "fixture-turn");
    let final_item = json!({"id": "final", "type": "agentMessage", "phase": "final_answer",
        "text": "Answered after compaction"});
    let executable = crate::test_support::fake_provider::install(
        &fixture.root,
        "compaction-provider",
        &json!({"default": [], "rules": [
            {"method": "initialize", "steps": [{"respond": {}}]},
            {"method": "turn/start", "steps": [
                {"respond": {"turn": {"id": turn}}},
                {"emit": {"method": "turn/started", "params": {"threadId": thread, "turn": {"id": turn}}}},
                {"emit": {"method": "item/started", "params": {"threadId": thread, "turnId": turn,
                    "item": {"id": "compaction", "type": "contextCompaction"}}}},
                {"emit": {"method": "item/completed", "params": {"threadId": thread, "turnId": turn,
                    "item": {"id": "compaction", "type": "contextCompaction"}}}},
                {"emit": {"method": "item/started", "params": {"threadId": thread, "turnId": turn,
                    "item": {"id": "final", "type": "agentMessage", "phase": "final_answer", "text": ""}}}},
                {"emit": {"method": "item/completed", "params": {"threadId": thread, "turnId": turn, "item": final_item}}},
                {"emit": {"method": "turn/completed", "params": {"threadId": thread,
                    "turn": {"id": turn, "status": "completed"}}}}
            ]}
        ]}),
    );
    let cancellation = Cancellation::new();
    let mut transport = Transport::spawn(
        &executable,
        &fixture.root,
        &capture.scratch,
        &[],
        &(&cancellation).into(),
        false,
    )
    .unwrap();
    {
        let guard = app.writer().unwrap();
        continuity::pending(&guard.store.connection, &run).unwrap();
    }
    let rpc = transport
        .begin_request("turn/start", json!({"input":[]}))
        .unwrap();
    let (_sender, receiver) = mpsc::sync_channel(1);
    drive_turn(
        &app.core,
        &mut run,
        &capture,
        &crate::agent::stop::StopCheckpoint::from(&cancellation),
        &receiver,
        transport,
        thread.into(),
        rpc,
        json!({}),
    )
    .unwrap();
    let delivered: Option<String> = app
        .writer()
        .unwrap()
        .store
        .connection
        .query_row(
            "SELECT delivered FROM agent_continuity WHERE context_id=?1",
            [&run.context_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(delivered, None, "the acknowledged record is cleared");
}

/// Generated design pictures are listed for optional viewing, rather than sent as `localImage`
/// input, whether the selected Codex model supports images or only text.
#[test]
fn a_design_picture_is_optional_for_codex_regardless_of_model_image_support() {
    use crate::agent::capture::attachments::tests::{png, post_design_request};
    for (modalities, as_image) in [(json!(["text", "image"]), true), (json!(["text"]), false)] {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        post_design_request(&app, &fixture, &[], &png(393, 852));
        let run = app.agent_run(&fixture.run_id).unwrap();
        let version = app
            .read_conversation(&run.conversation_id)
            .unwrap()
            .message_version;
        let requests = fixture.root.join("design-requests");
        let executable = crate::test_support::fake_provider::install(
            &fixture.root,
            "design-provider",
            &json!({"requests": requests, "rules": [
                {"method": "model/list", "steps": [{"respond": {
                    "data": [{"model": "fixture", "displayName": "Fixture", "description": "",
                        "supportedReasoningEfforts": [{"reasoningEffort": "high"}],
                        "defaultReasoningEffort": "high", "hidden": false,
                        "inputModalities": modalities}],
                    "nextCursor": null}}]},
                {"method": "turn/start", "steps": [{"respond": {"turn": {"id": "fixture-turn"}}}]}
            ], "default": [{"respond": {"config": {"windows": {"sandbox": "elevated"}}}}]}),
        );
        let config = AgentConfiguration {
            executable_path: executable.to_string_lossy().into_owned(),
            model: ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: false,
            debug_diagnostics: false,
        };
        let capture = {
            let guard = app.writer().unwrap();
            capture::prepare(&guard, &run.conversation_id, version, &run.run_id, &config).unwrap()
        };
        assert!(!capture.images_pending);
        let cancellation = Cancellation::new();
        let stop = StopCheckpoint::from(&cancellation);
        let models = policy::discover(
            &executable,
            &fixture.root,
            &capture.scratch,
            &crate::agent::SessionSwitches::default(),
            &stop,
        )
        .unwrap()
        .models;
        let image_input = opening::selected_image_input(&models, &config.model);
        assert_eq!(image_input == InputSupport::Supported, as_image);
        capture
            .write_turn_context(
                &crate::agent::continuity::Continuation::new_context(),
                false,
                true,
                &[],
            )
            .unwrap();
        let mut transport = Transport::spawn(
            &executable,
            &fixture.root,
            &capture.scratch,
            &[],
            &stop,
            false,
        )
        .unwrap();
        let input = turn_input(
            &capture.turn_prompt().unwrap(),
            &capture.image_inputs().unwrap(),
            &[],
        );
        let context = capture
            .additional_context(
                crate::agent::providers::EditingMeans::ConfinedCommands,
                None,
            )
            .unwrap();
        transport
            .request(
                "turn/start",
                json!({"threadId": "fixture-thread", "input": input, "additionalContext": context}),
            )
            .unwrap();
        let sent = std::fs::read_to_string(&requests)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .find(|frame| frame["method"] == "turn/start")
            .unwrap();
        let images: Vec<&Value> = sent["params"]["input"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["type"] == "localImage")
            .collect();
        let entry: Value = serde_json::from_str(
            sent["params"]["additionalContext"]["peerspec_design_request"]["value"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        let picture = &entry["images"][0];
        assert_eq!(picture["given_as_image"], false, "{modalities}");
        assert!(
            picture["path"]
                .as_str()
                .unwrap()
                .ends_with("1-screen-1.png"),
            "{picture}"
        );
        assert!(images.is_empty(), "{sent}");
    }
}

#[test]
fn capacity_retry_runs_after_its_countdown_and_then_waits_longer() {
    capacity_retry_case("automatic");
}

#[test]
fn capacity_retry_now_consumes_only_the_current_countdown() {
    capacity_retry_case("manual");
}

#[test]
fn capacity_retry_countdown_can_be_stopped_without_another_request() {
    capacity_retry_case("stop");
}

#[test]
fn capacity_retry_can_complete_successfully() {
    capacity_retry_case("success");
}

#[test]
fn async_answers_queued_during_capacity_retry_continue_without_replaying_delivered_answers() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    let configuration = AgentConfiguration {
        executable_path: crate::test_support::absolute("/missing/peer-capacity-continuation"),
        model: run.requested_model.clone(),
        reasoning_effort: run.requested_reasoning_effort.clone(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    };
    std::fs::write(fixture.root.join("state/settings.toml"), format!(
        "[provider]\nmodel_provider = \"codex\"\nmodel = \"fixture\"\nreasoning_effort = \"high\"\n[provider.codex]\nenabled = true\nexecutable_path = {:?}\n",
        configuration.executable_path)).unwrap();
    let capture = {
        let guard = app.writer().unwrap();
        capture::prepare(
            &guard,
            &run.conversation_id,
            run.captured_message_version,
            &run.run_id,
            &configuration,
        )
        .unwrap()
    };
    run.capture = AgentCaptureState::Ready {
        digest: capture.digest.clone(),
    };
    capture
        .write_turn_context(&continuity::Continuation::new_context(), false, true, &[])
        .unwrap();
    let requests = fixture.root.join("capacity-answer-requests");
    let first_seen = fixture.root.join("capacity-answer-first-seen");
    let retry_started = fixture.root.join("capacity-answer-retry-started");
    let release_retry = fixture.root.join("capacity-answer-release-retry");
    let thread = "fixture-thread";
    let question = |id: &str| {
        json!({"emit":{"method":"item/completed","params":{"threadId":thread,
            "turnId":"first-turn","item":{"id":id,"type":"agentMessage",
                "delivery":"async","text":"Answer when ready",
                "questions":[{"title":id,"options":["Brief","Detailed"]}]}}}})
    };
    let error = json!({"message":"The model `fixture` is currently at capacity. Please try again later.",
        "codexErrorInfo":"serverOverloaded"});
    let executable = crate::test_support::fake_provider::install(
        &fixture.root,
        "capacity-answer-provider",
        &json!({"requests":requests,"default":[],"rules":[
            {"method":"initialize","steps":[{"respond":{}}]},
            {"method":"turn/start","when":[{"exists":first_seen}],"steps":[
                {"respond":{"turn":{"id":"retry-turn"}}},
                {"touch":retry_started},
                {"wait_file":release_retry},
                {"emit":{"method":"item/completed","params":{"threadId":thread,
                    "turnId":"retry-turn","item":{"id":"final","type":"agentMessage",
                        "phase":"final_answer","text":"Retry succeeded."}}}},
                {"emit":{"method":"turn/completed","params":{"threadId":thread,
                    "turn":{"id":"retry-turn","status":"completed"}}}}
            ]},
            {"method":"turn/start","steps":[
                {"respond":{"turn":{"id":"first-turn"}}},
                question("delivered-choice"), question("countdown-choice"),
                {"read":"frame"}, {"respond":{"turnId":"first-turn"}},
                {"emit":{"method":"error","params":{"threadId":thread,"turnId":"first-turn",
                    "willRetry":false,"error":error}}},
                {"emit":{"method":"turn/completed","params":{"threadId":thread,
                    "turn":{"id":"first-turn","status":"failed","error":error}}}},
                {"touch":first_seen}
            ]}
        ]}),
    );
    let cancellation = Cancellation::new();
    let mut transport = Transport::spawn(
        &executable,
        &fixture.root,
        &capture.scratch,
        &[],
        &(&cancellation).into(),
        false,
    )
    .unwrap();
    app.writer().unwrap().store.connection.execute(
        "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,'fixture-owner')",
        rusqlite::params![run.run_id, run.conversation_id, run.specification_id],
    ).unwrap();
    continuity::pending(&app.writer().unwrap().store.connection, &run).unwrap();
    let start = json!({"threadId":thread,"input":[],"clientUserMessageId":run.run_id});
    let rpc = transport
        .begin_request("turn/start", start.clone())
        .unwrap();
    let (sender, receiver) = mpsc::sync_channel(4);
    let state = app.core.clone();
    let cancel = cancellation.clone();
    let worker_run = run.clone();
    let worker = std::thread::spawn(move || {
        let mut run = worker_run;
        let (completed, _) = drive_turn(
            &state,
            &mut run,
            &capture,
            &StopCheckpoint::from(&cancel),
            &receiver,
            transport,
            thread.into(),
            rpc,
            start,
        )?;
        crate::agent::runner::close_commands(&state, &run.run_id, receiver)?;
        finish(&state, &run, &completed)
    });
    app.agents.active.lock().unwrap().insert(
        run.run_id.clone(),
        ActiveRun {
            lane: crate::agent::RunLane::Turn,
            project_id: None,
            automatic: false,
            answer: true,
            phase: Default::default(),
            conversation_id: run.conversation_id.clone(),
            specification_id: run.specification_id.clone(),
            cancellation,
            commands: sender,
            worker,
        },
    );
    wait_for(|| app.list_agent_question_drafts(&run.run_id).unwrap().len() == 2);
    let submit = |request_id: &str| {
        let saved = app
            .save_agent_question_draft(
                &run.run_id,
                request_id,
                0,
                vec![AgentAnswer {
                    question_id: "0".into(),
                    answers: vec!["Brief".into()],
                }],
            )
            .unwrap();
        app.answer_agent_questions(&run.run_id, request_id, saved.revision)
            .unwrap();
        saved.revision
    };
    submit("async:delivered-choice");
    wait_for(|| app.agent_run(&run.run_id).unwrap().capacity_retry.is_some());
    assert_eq!(
        app.read_agent_question_draft(&run.run_id, "async:delivered-choice")
            .unwrap()
            .delivery,
        Some(AgentAnswerDelivery::Delivered)
    );
    let revision = submit("async:countdown-choice");
    assert_eq!(
        app.read_agent_question_draft(&run.run_id, "async:countdown-choice")
            .unwrap()
            .delivery,
        Some(AgentAnswerDelivery::Queued)
    );
    app.retry_capacity_run(&run.run_id).unwrap();
    wait_for(|| retry_started.exists());
    // Keep the retried provider turn open: the session itself must consume and retain the
    // stale command, rather than let the shared terminal drain recover it by chance.
    wait_for(|| {
        app.read_agent_question_draft(&run.run_id, "async:countdown-choice")
            .unwrap()
            .delivery
            == Some(AgentAnswerDelivery::Posted)
    });
    assert!(app.agent_run(&run.run_id).unwrap().status.is_active());
    std::fs::write(&release_retry, []).unwrap();
    wait_for(|| {
        app.agents.active.lock().unwrap()[&run.run_id]
            .worker
            .is_finished()
    });
    let worker = app
        .agents
        .active
        .lock()
        .unwrap()
        .remove(&run.run_id)
        .unwrap();
    worker.worker.join().unwrap().unwrap();
    let pending = app
        .read_agent_question_draft(&run.run_id, "async:countdown-choice")
        .unwrap();
    assert_eq!(pending.delivery, Some(AgentAnswerDelivery::Posted));
    assert!(pending.continuation_pending);
    let answer_message = pending.answer_message_id.unwrap();
    let continuation_id: String = app.writer().unwrap().store.connection.query_row(
        "SELECT admission_id FROM agent_answers WHERE run_id=?1 AND request_id='async:countdown-choice'",
        [&run.run_id], |row| row.get(0)).unwrap();
    app.settle_follow_ups(&run.run_id, false, &WorkerPhase::default());
    let continuation = app.agent_run(&continuation_id).unwrap();
    assert_eq!(continuation.requested_model, run.requested_model);
    assert_eq!(
        continuation.requested_reasoning_effort,
        run.requested_reasoning_effort
    );
    let action = app.agent_action(&continuation_id).unwrap();
    assert_eq!(action.intent, AgentActionIntent::Answer);
    assert_eq!(action.trigger_message_id, answer_message);
    app.answer_agent_questions(&run.run_id, "async:countdown-choice", revision)
        .unwrap();
    app.settle_follow_ups(&run.run_id, false, &WorkerPhase::default());
    assert_eq!(app.list_agent_runs(&run.conversation_id).unwrap().len(), 2);
    assert_eq!(
        app.read_agent_question_draft(&run.run_id, "async:delivered-choice")
            .unwrap()
            .delivery,
        Some(AgentAnswerDelivery::Delivered)
    );
    let frames: Vec<Value> = std::fs::read_to_string(&requests)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(
        frames
            .iter()
            .filter(|frame| frame["method"] == "turn/start")
            .count(),
        2
    );
    let steers: Vec<_> = frames
        .iter()
        .filter(|frame| frame["method"] == "turn/steer")
        .collect();
    assert_eq!(
        steers.len(),
        1,
        "only the answer delivered before capacity is steered"
    );
    assert!(
        steers[0]["params"]["input"][0]["text"]
            .as_str()
            .unwrap()
            .contains("delivered-choice")
    );
}

/// The second agent's session holds the messages that Codex acknowledged, so they are not sent to it
/// once more.
#[test]
fn a_turn_of_the_second_agent_is_not_sent_again() {
    capacity_retry_case("second agent");
}

fn capacity_retry_case(mode: &str) {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    let config = AgentConfiguration {
        executable_path: "/fixture".into(),
        model: ModelRef::codex("fixture"),
        reasoning_effort: "high".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    };
    let mut capture = {
        let guard = app.writer().unwrap();
        capture::prepare(
            &guard,
            &run.conversation_id,
            run.captured_message_version,
            &run.run_id,
            &config,
        )
        .unwrap()
    };
    if mode == "second agent" {
        capture.purpose = crate::agent::companion::Purpose::Reply;
    }
    run.capture = AgentCaptureState::Ready {
        digest: capture.digest.clone(),
    };
    capture
        .write_turn_context(&continuity::Continuation::new_context(), false, true, &[])
        .unwrap();
    let message = "The model `fixture` is currently at capacity. Please try again later.";
    let requests = fixture.root.join("capacity-requests");
    let first_seen = fixture.root.join("capacity-first-seen");
    let thread = "fixture-thread";
    let failed = |turn: &str| {
        let mut steps = vec![json!({"respond":{"turn":{"id":turn}}})];
        if mode == "manual" && turn == "first-turn" {
            steps.push(
                json!({"emit":{"id":91,"method":"item/tool/requestUserInput","params":{
                    "threadId":thread,"turnId":turn,"itemId":"question","questions":[{
                        "id":"choice","header":"Choice","question":"Continue?","options":null
                    }]
                }}}),
            );
        }
        steps.extend([
            json!({"emit":{"method":"error","params":{"threadId":thread,"turnId":turn,"willRetry":false,"error":{"message":message,"codexErrorInfo":"serverOverloaded"}}}}),
            json!({"emit":{"method":"turn/completed","params":{"threadId":thread,"turn":{"id":turn,"status":"failed","error":{"message":message,"codexErrorInfo":"serverOverloaded"}}}}}),
            json!({"touch":first_seen}),
        ]);
        json!(steps)
    };
    let second = if mode == "success" {
        json!([
            {"respond":{"turn":{"id":"retry-turn"}}},
            {"emit":{"method":"item/completed","params":{"threadId":thread,"turnId":"retry-turn","item":{"id":"final","type":"agentMessage","phase":"final_answer","text":"Retry succeeded."}}}},
            {"emit":{"method":"turn/completed","params":{"threadId":thread,"turn":{"id":"retry-turn","status":"completed"}}}}
        ])
    } else {
        failed("retry-turn")
    };
    let executable = crate::test_support::fake_provider::install(
        &fixture.root,
        "capacity-provider",
        &json!({
            "requests":requests,"default":[],"rules":[
                {"method":"initialize","steps":[{"respond":{}}]},
                {"method":"turn/start","when":[{"exists":first_seen}],"steps":second},
                {"method":"turn/start","steps":failed("first-turn")}
            ]
        }),
    );
    let cancellation = Cancellation::new();
    let stop = crate::agent::stop::StopCheckpoint::from(&cancellation);
    let mut transport = Transport::spawn(
        &executable,
        &fixture.root,
        &capture.scratch,
        &[],
        &stop,
        false,
    )
    .unwrap();
    continuity::pending(&app.writer().unwrap().store.connection, &run).unwrap();
    let params = json!({"threadId":thread,"input":[],"clientUserMessageId":run.run_id});
    let rpc = transport
        .begin_request("turn/start", params.clone())
        .unwrap();
    let (_sender, receiver) = mpsc::sync_channel(1);
    let core = app.core.clone();
    let worker = std::thread::spawn(move || {
        let outcome = drive_turn(
            &core,
            &mut run,
            &capture,
            &stop,
            &receiver,
            transport,
            thread.into(),
            rpc,
            params,
        )
        .map(|(answer, _)| answer);
        (run, outcome)
    });
    if mode == "second agent" {
        let (run, outcome) = worker.join().unwrap();
        assert!(outcome.is_err());
        assert_eq!(run.retry_attempt, 0);
        let sent = std::fs::read_to_string(&requests).unwrap();
        assert_eq!(sent.matches("\"turn/start\"").count(), 1);
        return;
    }
    wait_for(|| {
        app.agent_run(&fixture.run_id)
            .unwrap()
            .capacity_retry
            .is_some()
    });
    let waiting = app.agent_run(&fixture.run_id).unwrap();
    let countdown = waiting.capacity_retry.unwrap();
    assert_eq!(countdown.message, message);
    assert_eq!(countdown.remaining_seconds, 5);
    assert_eq!(waiting.retry_attempt, 1);
    assert_eq!(waiting.status, AgentRunStatus::Running);
    assert!(waiting.question_request.is_none());
    let began = Instant::now();
    match mode {
        "stop" => cancellation.cancel(),
        "automatic" => {}
        _ => {
            app.retry_capacity_run(&fixture.run_id).unwrap();
            app.retry_capacity_run(&fixture.run_id).unwrap();
        }
    }
    if matches!(mode, "automatic" | "manual") {
        // The failed retry is followed by the next one, which waits twice as long.
        wait_for(|| {
            let run = app.agent_run(&fixture.run_id).unwrap();
            run.retry_attempt == 2 && run.capacity_retry.is_some()
        });
        let next = app.agent_run(&fixture.run_id).unwrap();
        assert_eq!(next.capacity_retry.unwrap().remaining_seconds, 10);
        cancellation.cancel();
    }
    let (run, outcome) = worker.join().unwrap();
    assert!(run.capacity_retry.is_none());
    if mode == "automatic" {
        assert!(began.elapsed() >= Duration::from_secs(4));
    } else {
        assert!(began.elapsed() < Duration::from_secs(5));
    }
    match mode {
        "success" => assert!(outcome.is_ok(), "{:?}", outcome.err()),
        _ => assert!(matches!(outcome, Err(crate::WorkbenchError::Cancelled(_)))),
    }
    let frames: Vec<Value> = std::fs::read_to_string(&requests)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let starts: Vec<_> = frames
        .iter()
        .filter(|frame| frame["method"] == "turn/start")
        .collect();
    assert_eq!(starts.len(), if mode == "stop" { 1 } else { 2 });
    if starts.len() == 2 {
        assert_eq!(starts[0]["params"]["input"], starts[1]["params"]["input"]);
        assert_ne!(
            starts[0]["params"]["clientUserMessageId"],
            starts[1]["params"]["clientUserMessageId"]
        );
    }
}

/// Codex gives up on a stream it was reconnecting without naming a category. The turn, which had
/// already shown work, is sent again on the same thread and its answer completes the run. The same
/// failure without the reconnection, or after an item completed since, is not sent again.
#[test]
fn a_connection_codex_could_not_restore_is_retried_on_the_same_thread() {
    let thread = "fixture-thread";
    let reconnecting = json!({"emit":{"method":"error","params":{"threadId":thread,"turnId":"first-turn",
        "willRetry":true,"error":{"message":"Reconnecting... 5/5",
            "codexErrorInfo":{"responseStreamDisconnected":{"httpStatusCode":null}}}}}});
    let command = json!({"emit":{"method":"item/completed","params":{"threadId":thread,
        "turnId":"first-turn","item":{"id":"command","type":"commandExecution",
            "command":"ls","status":"completed","exitCode":0}}}});
    for (events, retried) in [
        (vec![&command, &reconnecting], true),
        (vec![&reconnecting, &command], false),
        (vec![&command], false),
    ] {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        let config = AgentConfiguration {
            executable_path: "/fixture".into(),
            model: ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let capture = {
            let guard = app.writer().unwrap();
            capture::prepare(
                &guard,
                &run.conversation_id,
                run.captured_message_version,
                &run.run_id,
                &config,
            )
            .unwrap()
        };
        run.capture = AgentCaptureState::Ready {
            digest: capture.digest.clone(),
        };
        capture
            .write_turn_context(&continuity::Continuation::new_context(), false, true, &[])
            .unwrap();
        let first_seen = fixture.root.join("connection-first-seen");
        let error = json!({"message":"stream disconnected before completion: SECRET",
            "codexErrorInfo":"other"});
        let mut first = vec![json!({"respond":{"turn":{"id":"first-turn"}}})];
        first.extend(events.into_iter().cloned());
        first.extend([
            json!({"emit":{"method":"error","params":{"threadId":thread,"turnId":"first-turn",
                "willRetry":false,"error":error}}}),
            json!({"emit":{"method":"turn/completed","params":{"threadId":thread,
                "turn":{"id":"first-turn","status":"failed","error":error}}}}),
            json!({"touch":first_seen}),
        ]);
        let executable = crate::test_support::fake_provider::install(
            &fixture.root,
            "connection-provider",
            &json!({"default":[],"rules":[
                {"method":"initialize","steps":[{"respond":{}}]},
                {"method":"turn/start","when":[{"exists":first_seen}],"steps":[
                    {"respond":{"turn":{"id":"retry-turn"}}},
                    {"emit":{"method":"item/completed","params":{"threadId":thread,
                        "turnId":"retry-turn","item":{"id":"final","type":"agentMessage",
                            "phase":"final_answer","text":"Back online."}}}},
                    {"emit":{"method":"turn/completed","params":{"threadId":thread,
                        "turn":{"id":"retry-turn","status":"completed"}}}}
                ]},
                {"method":"turn/start","steps":first}
            ]}),
        );
        let stop = StopCheckpoint::from(&Cancellation::new());
        let mut transport = Transport::spawn(
            &executable,
            &fixture.root,
            &capture.scratch,
            &[],
            &stop,
            false,
        )
        .unwrap();
        continuity::pending(&app.writer().unwrap().store.connection, &run).unwrap();
        let params = json!({"threadId":thread,"input":[],"clientUserMessageId":run.run_id});
        let rpc = transport
            .begin_request("turn/start", params.clone())
            .unwrap();
        let (_sender, receiver) = mpsc::sync_channel(1);
        let core = app.core.clone();
        let worker = std::thread::spawn(move || {
            drive_turn(
                &core,
                &mut run,
                &capture,
                &stop,
                &receiver,
                transport,
                thread.into(),
                rpc,
                params,
            )
            .map(|(answer, _)| answer)
        });
        if retried {
            wait_for(|| {
                app.agent_run(&fixture.run_id)
                    .unwrap()
                    .capacity_retry
                    .is_some()
            });
            let waiting = app.agent_run(&fixture.run_id).unwrap();
            let message = waiting.capacity_retry.unwrap().message;
            assert!(message.contains("lost its connection"), "{message}");
            assert!(!message.contains("SECRET"));
            assert_eq!(waiting.retry_attempt, 1);
            app.retry_capacity_run(&fixture.run_id).unwrap();
            let outcome = worker.join().unwrap();
            assert!(outcome.is_ok(), "{:?}", outcome.err());
        } else {
            let failure = worker.join().unwrap().err().unwrap();
            assert!(!crate::agent::RunFailureKind::of(&failure).retries_automatically());
            assert_eq!(app.agent_run(&fixture.run_id).unwrap().retry_attempt, 0);
        }
    }
}
