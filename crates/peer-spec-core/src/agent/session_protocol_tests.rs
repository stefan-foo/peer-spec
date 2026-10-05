//! Exercise real JSONL routing with deterministic child processes, including ordering races.
use super::*;
use crate::review::test_support::ProposalFixture;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

fn wait_for(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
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
        model: "fixture".into(),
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
    capture.write_turn_context(&json!([]), false).unwrap();
    let executable = fixture.root.join("pre-ack-provider.py");
    let events_sent = fixture.root.join("pre-ack-events-sent");
    let release_final = fixture.root.join("release-final");
    let release_ack = fixture.root.join("release-start-ack");
    std::fs::write(
        &executable,
        r#"#!/usr/bin/python3
import json,os,sys,time
thread='fixture-thread'; turn='fixture-turn'
root=os.path.dirname(__file__)
def emit(v): print(json.dumps(v),flush=True)
for line in sys.stdin:
    request=json.loads(line)
    if request.get('method')=='initialize':
        emit({'id':request['id'],'result':{}})
    elif request.get('method')=='turn/start':
        emit({'method':'turn/started','params':{'threadId':thread,'turn':{'id':turn}}})
        emit({'method':'item/started','params':{'threadId':thread,'turnId':turn,'item':{'id':'final','type':'agentMessage','phase':'final_answer','text':''}}})
        emit({'method':'item/agentMessage/delta','params':{'threadId':thread,'turnId':turn,'itemId':'final','delta':'{"answer":"Completed before'}})
        while not os.path.exists(os.path.join(root,'release-final')):
            time.sleep(0.01)
        item={'id':'final','type':'agentMessage','phase':'final_answer','text':json.dumps({'answer':'Completed before acknowledgement','proposal':None})}
        emit({'method':'item/completed','params':{'threadId':thread,'turnId':turn,'item':item}})
        emit({'method':'turn/completed','params':{'threadId':thread,'turn':{'id':turn,'status':'completed'}}})
        emit({'id':991,'method':'fixture/terminalBarrier','params':{'threadId':thread,'turnId':turn}})
        rejection=json.loads(sys.stdin.readline())
        assert rejection['id']==991
        assert rejection['error']['code']==-32601
        open(os.path.join(root,'pre-ack-events-sent'),'w').close()
        while not os.path.exists(os.path.join(root,'release-start-ack')):
            time.sleep(0.01)
        emit({'id':request['id'],'result':{'turn':{'id':turn}}})
"#,
    )
    .unwrap();
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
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
        )
        .and_then(|output| finish(&worker_state, &run, &output));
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
    wait_for(|| {
        app.agent_run(&fixture.run_id).unwrap().provisional_text
            == "Completed before acknowledgement"
    });
    assert_eq!(
        app.agent_run(&fixture.run_id).unwrap().provisional_text,
        "Completed before acknowledgement"
    );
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
        model: "fixture".into(),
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
    capture.write_turn_context(&json!([]), false).unwrap();
    let executable = fixture.root.join("protocol.py");
    std::fs::write(&executable,r#"#!/usr/bin/python3
import json,sys
thread='fixture-thread'; turn='fixture-turn'
def emit(v): print(json.dumps(v),flush=True)
def event(method,params): emit({'method':method,'params':dict(threadId=thread,**params)})
def question(i,blocking): emit({'id':i,'method':'item/tool/requestUserInput','params':{'threadId':thread,'turnId':turn,'itemId':str(i),'isBlocking':blocking,'questions':[{'id':'choice','header':'Choice','question':'Choose a format','isOther':True,'isSecret':False,'options':[{'label':'Brief','description':'A short answer'}]}]}})
for line in sys.stdin:
    r=json.loads(line); method=r.get('method')
    if method=='initialize': emit({'id':r['id'],'result':{}})
    elif method=='turn/start':
        text=r['params']['input'][0]['text']
        assert text == 'Answer the following comment.\n\nSuggest exact changes'
        context=r['params']['additionalContext']
        assert context['peerspec_action']['kind']=='application'
        assert 'Action: Answer' in context['peerspec_action']['value']
        assert 'peerspec_discussion' not in context
        assert 'peerspec_inline_source' not in context
        emit({'id':r['id'],'result':{'turn':{'id':turn}}})
        emit({'method':'thread/name/updated','params':{'threadId':'other-thread','threadName':'Wrong discussion'}})
        event('thread/name/updated',{'threadName':None})
        event('thread/name/updated',{'threadName':'  '})
        event('thread/name/updated',{'threadName':'Provider thread title'})
        event('error',{'turnId':turn,'willRetry':True,'error':{'message':'transient fixture failure'}})
        question(10,False); question(11,False); question(12,True)
        event('serverRequest/resolved',{'requestId':11})
        event('item/completed',{'turnId':turn,'item':{'id':'async-progress','type':'agentMessage','delivery':'async','text':'Working while you decide','questions':None}})
        item={'id':'async-choice','type':'agentMessage','delivery':'async','text':'Choose without blocking','questions':[{'title':'Async format','options':['Brief','Detailed']}]}
        event('item/started',{'turnId':turn,'item':item})
        event('item/agentMessage/delta',{'turnId':turn,'itemId':'async-choice','delta':'Not a final answer'})
        event('item/completed',{'turnId':turn,'item':item})
    elif method=='turn/steer':
        assert r['params']['expectedTurnId']==turn
        text=r['params']['input'][0]['text']
        is_async='Async format' in text
        assert ('Brief' in text) if is_async else (text == 'Steer this earlier comment')
        if is_async != ASYNC_TERMINAL:
            emit({'id':r['id'],'result':{'turnId':turn}})
            continue
        event('item/completed',{'turnId':turn,'item':{'id':'final','type':'agentMessage','phase':'final_answer','text':json.dumps({'answer':'Completed after steering','proposal':None})}})
        event('turn/completed',{'turn':{'id':turn,'status':'completed'}})
        if not ACKNOWLEDGE: sys.exit(0)
        emit({'id':r['id'],'result':{'turnId':turn}})
    elif 'result' in r:
        assert r['id'] in [10,12]
        assert r['result']['answers']['choice']['answers']==['Brief']
        event('serverRequest/resolved',{'requestId':r['id']})
"#.replace("ACKNOWLEDGE", if acknowledge { "True" } else { "False" }).replace("ASYNC_TERMINAL", if async_terminal { "True" } else { "False" })).unwrap();
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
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
            json!({"input":[{"type":"text","text":capture.turn_prompt().unwrap()}],"additionalContext":capture.additional_context().unwrap()}),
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
        );
        if outcome.is_ok() {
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
            match finish(&state, &run, outcome.as_ref().unwrap()) {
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
            editing_worker: false,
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
    // Post two comments; explicitly steer the earlier one. Posting alone emits no RPC.
    let draft = app.read_draft(&fixture.draft_id).unwrap();
    let draft = app
        .save_draft(
            &draft.id,
            draft.revision,
            &draft.title,
            "Steer this earlier comment",
        )
        .unwrap();
    let posted = app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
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
        .steer_agent(&run.run_id, &request, &posted.message_id, 1)
        .unwrap();
    assert_eq!(first.status, AgentSteeringStatus::Queued);
    app.steer_agent(&run.run_id, &request, &posted.message_id, 1)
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
    assert_eq!(
        app.agent_steering(&request).unwrap().unwrap().status,
        if acknowledge || async_terminal {
            AgentSteeringStatus::Delivered
        } else {
            AgentSteeringStatus::Uncertain
        }
    );
    assert_eq!(
        app.steer_agent(&run.run_id, &request, &posted.message_id, 1)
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
        app.steer_agent(
            &run.run_id,
            &uuid::Uuid::new_v4().to_string(),
            &posted.message_id,
            1
        )
        .is_err()
    );
}
