//! Exercises production setup against disposable JSONL processes; model output is not simulated as live acceptance.
use super::*;
use crate::review::test_support::ProposalFixture;
use std::os::unix::fs::PermissionsExt;

/// Each spawn is a distinct process; the script records RPCs and echoes the requested execution boundary.
struct Provider {
    path: std::path::PathBuf,
    log: std::path::PathBuf,
}
impl Provider {
    fn new(root: &Path, mode: &str) -> Self {
        let path = root.join(format!("provider-{mode}"));
        let log = root.join(format!("calls-{mode}"));
        let script = r#"#!/usr/bin/python3
import json, sys
mode, log = MODE, LOG
for line in sys.stdin:
    request = json.loads(line)
    method = request.get('method')
    if 'id' not in request: continue
    with open(log, 'a') as f: f.write(method + '\n')
    params = request.get('params', {})
    if method == 'config/read': result = {'config': {'features': {}, 'web_search': 'disabled'}}
    elif method == 'skills/list': result = {'data': []}
    elif method in ['thread/start', 'thread/resume']:
        if method == 'thread/resume' and mode == 'reject':
            print(json.dumps({'id':request['id'], 'error':{'code':-1, 'message':'unavailable'}}), flush=True)
            continue
        assert ('threadId' in params) == (method == 'thread/resume')
        assert 'history' not in params and 'path' not in params
        ident = params.get('threadId', 'fixture-thread')
        if mode == 'wrong-id': ident = 'wrong-thread'
        result = {'model':params['model'], 'reasoningEffort':'high', 'modelProvider':'fixture',
            'approvalPolicy':'never', 'activePermissionProfile':{'id':'peer-ask','extends':None},
            'cwd':params['cwd'], 'runtimeWorkspaceRoots':params['runtimeWorkspaceRoots'],
            'instructionSources':[], 'approvalsReviewer':'user',
            'thread':{'id':ident,'ephemeral':False,'cwd':params['cwd'],
                'environments':[{'environmentId':'local','cwd':params['cwd'],'runtimeWorkspaceRoots':params['runtimeWorkspaceRoots']} ]}}
        if mode == 'write': result['activePermissionProfile']['id'] = 'peer-iterate'
        if mode == 'wrong-cwd': result['thread']['cwd'] = '/wrong'
    else: result = {}
    print(json.dumps({'id':request['id'], 'result':result}), flush=True)
"#.replace("MODE", &serde_json::to_string(mode).unwrap()).replace("LOG", &serde_json::to_string(&log).unwrap());
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        Self { path, log }
    }
    fn spawn(&self, capture: &Capture) -> Transport {
        Transport::spawn(
            &self.path,
            &capture.repository.working_directory,
            &capture.scratch,
            &[],
            &Cancellation::new(),
        )
        .unwrap()
    }
}
fn configuration() -> AgentConfiguration {
    AgentConfiguration {
        executable_path: "/fixture/provider".into(),
        model: "fixture".into(),
        reasoning_effort: "high".into(),
    }
}
fn captured(app: &Workbench, run: &AgentRun) -> Capture {
    let state = app.state().unwrap();
    capture::prepare(
        &state,
        &run.conversation_id,
        run.captured_message_version,
        &run.run_id,
        &configuration(),
    )
    .unwrap()
}
fn bind_context(app: &Workbench, run: &AgentRun) {
    app.state()
        .unwrap()
        .store
        .connection
        .execute(
            "INSERT INTO agent_contexts(conversation_id,context_id) VALUES(?1,?2)",
            params![run.conversation_id, run.context_id],
        )
        .unwrap();
}
fn next(app: &Workbench, run: &AgentRun) -> AgentRun {
    let draft = app
        .start_reply_draft(&run.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(
            &draft.id,
            draft.revision,
            &draft.title,
            "Only this new follow-up",
        )
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let mut next = run.clone();
    next.run_id = uuid::Uuid::new_v4().to_string();
    next.captured_message_version = app
        .read_conversation(&run.conversation_id)
        .unwrap()
        .message_version;
    next
}
fn establish(
    app: &Workbench,
    run: &AgentRun,
    capture: &Capture,
    provider: &Provider,
) -> Result<Value, WorkbenchError> {
    let mut transport = provider.spawn(capture);
    open_thread(
        &app.state,
        run,
        &configuration(),
        capture,
        &[],
        &mut transport,
        &Cancellation::new(),
    )
}

#[test]
fn persistent_thread_resumes_after_reopen_with_only_new_content_and_immutable_audit() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let capture = captured(&app, &run);
    let provider = Provider::new(&fixture.root, "ok");
    let first = establish(&app, &run, &capture, &provider).unwrap();
    assert!(
        continuity::load(&app.state().unwrap().store.connection, &run).is_err(),
        "unacknowledged turn must not replay"
    );
    continuity::acknowledged(&app.state().unwrap().store.connection, &run, &capture).unwrap();
    let before = std::fs::read(capture.directory.join("context.json")).unwrap();
    drop(app);
    let app = fixture.app();
    let next = next(&app, &run);
    let fresh = captured(&app, &next);
    let resumed = establish(&app, &next, &fresh, &provider).unwrap();
    assert_eq!(first["thread"]["id"], resumed["thread"]["id"]);
    let input: Value =
        serde_json::from_slice(&std::fs::read(fresh.directory.join("turn-context.json")).unwrap())
            .unwrap();
    assert_eq!(input["messages"].as_array().unwrap().len(), 1);
    assert_eq!(input["messages"][0]["body"], "Only this new follow-up");
    assert_eq!(
        std::fs::read(capture.directory.join("context.json")).unwrap(),
        before
    );
    let audit: Value = serde_json::from_str(&fresh.manifest).unwrap();
    assert_eq!(audit["messages"].as_array().unwrap().len(), 2);
    assert!(!fresh.prompt.contains("Suggest exact changes"));
    let calls = std::fs::read_to_string(provider.log).unwrap();
    assert_eq!(calls.matches("thread/start").count(), 1);
    assert_eq!(calls.matches("thread/resume").count(), 1);
}

#[test]
fn rejected_resume_and_changed_thread_boundary_never_fall_back_to_start() {
    for mode in ["reject", "wrong-id", "write", "wrong-cwd"] {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = app.agent_run(&fixture.run_id).unwrap();
        bind_context(&app, &run);
        let capture = captured(&app, &run);
        establish(&app, &run, &capture, &Provider::new(&fixture.root, "ok")).unwrap();
        continuity::acknowledged(&app.state().unwrap().store.connection, &run, &capture).unwrap();
        let next = next(&app, &run);
        let fresh = captured(&app, &next);
        let provider = Provider::new(&fixture.root, mode);
        let error = establish(&app, &next, &fresh, &provider).unwrap_err();
        assert!(
            error.to_string().contains("Start a new agent context"),
            "{error}"
        );
        let calls = std::fs::read_to_string(provider.log).unwrap();
        assert_eq!(calls.matches("thread/resume").count(), 1);
        assert!(!calls.contains("thread/start"));
        assert!(continuity::load(&app.state().unwrap().store.connection, &next).is_err());
        assert!(fresh.directory.join("context.json").exists());
        app.reset_agent_context(&run.conversation_id).unwrap();
        assert_eq!(app.list_messages(&run.conversation_id, 0).unwrap().len(), 2);
        assert!(app.agent_run(&run.run_id).is_ok());
    }
}

#[test]
fn legacy_ids_and_uncertain_start_require_explicit_new_context() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let state = app.state().unwrap();
    let db = &state.store.connection;
    db.execute("UPDATE agent_contexts SET provider_thread_id='legacy'", [])
        .unwrap();
    assert!(continuity::load(db, &run).is_err());
    db.execute("UPDATE agent_contexts SET provider_thread_id=NULL", [])
        .unwrap();
    continuity::pending(db, &run).unwrap();
    assert!(continuity::load(db, &run).is_err());
}

#[test]
fn changed_model_repository_and_instructions_require_new_context() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let capture = captured(&app, &run);
    let requested = continuity::requested(&configuration(), &capture, &[]).unwrap();
    let mut response =
        establish(&app, &run, &capture, &Provider::new(&fixture.root, "ok")).unwrap();
    let instructions = fixture.root.join("AGENTS.md");
    std::fs::write(&instructions, "Original instruction").unwrap();
    response["instructionSources"] = json!([instructions]);
    let boundary = continuity::Boundary::from_response(
        requested.clone(),
        &response,
        &configuration(),
        &capture,
    )
    .unwrap();
    boundary.verify_requested(&requested).unwrap();
    let mut different = requested.clone();
    different["configuration"]["model"] = json!("another-model");
    assert!(boundary.verify_requested(&different).is_err());
    let mut different = requested.clone();
    different["repository"]["identity"] = json!("replaced");
    assert!(boundary.verify_requested(&different).is_err());
    std::fs::write(&instructions, "Changed instruction").unwrap();
    assert!(boundary.verify_requested(&requested).is_err());
}

#[test]
fn v13_upgrade_preserves_unverified_legacy_binding_and_makes_a_backup() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    app.state()
        .unwrap()
        .store
        .connection
        .execute("UPDATE agent_contexts SET provider_thread_id='legacy'", [])
        .unwrap();
    drop(app);
    let database = fixture.database();
    database
        .execute_batch("DROP TABLE agent_continuity; PRAGMA user_version=13;")
        .unwrap();
    drop(database);
    let app = fixture.app();
    assert!(continuity::load(&app.state().unwrap().store.connection, &run).is_err());
    assert_eq!(
        app.agent_run(&run.run_id).unwrap().context_id,
        run.context_id
    );
    let database = fixture.database();
    assert_eq!(
        database
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        14
    );
    assert_eq!(
        database
            .query_row("SELECT provider_thread_id FROM agent_contexts", [], |row| {
                row.get::<_, String>(0)
            })
            .unwrap(),
        "legacy"
    );
    assert!(
        std::fs::read_dir(fixture.root.join("state/migration-backups"))
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("v13-"))
    );
}
