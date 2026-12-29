//! Exercises production setup against disposable JSONL processes; model output is not simulated as live acceptance.
use super::*;
use crate::review::test_support::ProposalFixture;

/// The approval policy and reviewer a discussion turn requests with auto review off.
const PERSON: (&str, &str) = ("on-request", "user");
/// The approval policy and reviewer a discussion turn requests with auto review on.
/// The approval policy of a refinement thread, which sets no reviewer (Codex reports its default).
const NEVER: (&str, &str) = ("never", "user");

/// Each spawn is a distinct process; the script records RPCs and echoes the requested execution
/// boundary, except the approval policy and reviewer, which it reports as fixed. `mode` varies the
/// thread response: `stall`, `reject` (resume), `wrong-id`, `write`, `wrong-cwd` or `named`.
struct Provider {
    path: std::path::PathBuf,
    log: std::path::PathBuf,
    requests: std::path::PathBuf,
}
impl Provider {
    /// A provider whose threads report the approvals of a turn with auto review off.
    fn new(root: &Path, mode: &str) -> Self {
        Self::with_approvals(root, mode, PERSON, PERSON)
    }
    /// A provider whose `thread/start` reports the approval policy and reviewer `start` and whose
    /// `thread/resume` reports `resume`.
    fn with_approvals(root: &Path, mode: &str, start: (&str, &str), resume: (&str, &str)) -> Self {
        let log = root.join(format!("calls-{mode}"));
        let requests = root.join(format!("requests-{mode}"));
        let thread = |method: &str, id: Value, (approval_policy, reviewer): (&str, &str)| {
            let mut result = json!({"model": "${/params/model}", "reasoningEffort": "high",
                "modelProvider": "fixture", "approvalPolicy": approval_policy,
                "activePermissionProfile": {"id": "peer-ask", "extends": null},
                "cwd": "${/params/cwd}", "runtimeWorkspaceRoots": "${/params/runtimeWorkspaceRoots}",
                "instructionSources": [], "approvalsReviewer": reviewer,
                "thread": {"id": id, "ephemeral": false, "cwd": "${/params/cwd}",
                    "environments": [{"environmentId": "local", "cwd": "${/params/cwd}",
                        "runtimeWorkspaceRoots": "${/params/runtimeWorkspaceRoots}"}]}});
            match mode {
                "write" => result["activePermissionProfile"]["id"] = json!("peer-iterate"),
                "reads" => result["sandbox"] = json!({"type": "readOnly"}),
                "wrong-cwd" => result["thread"]["cwd"] = json!("/wrong"),
                "named" => result["thread"]["name"] = json!("Codex review title"),
                _ => {}
            }
            let steps = match (mode, method) {
                ("stall", _) => json!([]),
                ("missing", "thread/resume") => {
                    json!([{"error": {"code": -32600, "message": "no rollout found for thread id fixture-thread"}}])
                }
                ("reject", "thread/resume") => {
                    json!([{"error": {"code": -1, "message": "unavailable"}}])
                }
                _ => json!([{"respond": result}]),
            };
            json!({"method": method, "steps": steps})
        };
        let (start_id, resume_id) = match mode {
            "wrong-id" => (json!("wrong-thread"), json!("wrong-thread")),
            _ => (json!("fixture-thread"), json!("${/params/threadId}")),
        };
        let path = crate::test_support::fake_provider::install(
            root,
            &format!("provider-{mode}"),
            &json!({"log": log, "requests": requests, "rules": [
                {"method": "config/read",
                    "steps": [{"respond": {"config": {"features": {}, "web_search": "disabled"}}}]},
                {"method": "skills/list", "steps": [{"respond": {"data": []}}]},
                thread("thread/start", start_id, start),
                thread("thread/resume", resume_id, resume)
            ]}),
        );
        Self {
            path,
            log,
            requests,
        }
    }
    /// The thread requests received so far: only a resume names a thread, and neither carries
    /// history or a rollout path.
    fn assert_thread_requests(&self) {
        for line in std::fs::read_to_string(&self.requests)
            .unwrap_or_default()
            .lines()
        {
            let frame: Value = serde_json::from_str(line).unwrap();
            let method = frame["method"].as_str().unwrap_or_default();
            if matches!(method, "thread/start" | "thread/resume") {
                let params = &frame["params"];
                assert_eq!(params.get("threadId").is_some(), method == "thread/resume");
                assert!(params.get("history").is_none() && params.get("path").is_none());
            }
        }
    }
    fn spawn(&self, capture: &Capture) -> Transport {
        Transport::spawn(
            &self.path,
            &capture.repository.working_directory,
            &capture.scratch,
            &[],
            &(&Cancellation::new()).into(),
            false,
        )
        .unwrap()
    }
}
fn configuration() -> AgentConfiguration {
    AgentConfiguration {
        executable_path: "/fixture/provider".into(),
        model: crate::agent::ModelRef::codex("fixture"),
        reasoning_effort: "high".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    }
}
fn captured(app: &Workbench, run: &AgentRun) -> Capture {
    let state = app.writer().unwrap();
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
    app.writer()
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
/// The containment policy of `run`'s context, as a turn resolves it.
fn context_policy(app: &Workbench, run: &AgentRun) -> ContainmentPolicy {
    let version =
        continuity::policy_version(&app.writer().unwrap().store.connection, &run.context_id)
            .unwrap();
    ContainmentPolicy::for_version(version, app.core.directory()).unwrap()
}
fn establish(
    app: &Workbench,
    run: &AgentRun,
    capture: &Capture,
    provider: &Provider,
) -> Result<Value, WorkbenchError> {
    establish_with(app, run, capture, provider, true, policy::Approvals::Person)
}
fn establish_with(
    app: &Workbench,
    run: &AgentRun,
    capture: &Capture,
    provider: &Provider,
    web: bool,
    approvals: policy::Approvals,
) -> Result<Value, WorkbenchError> {
    let policy = &context_policy(app, run);
    let mut transport = provider.spawn(capture);
    let settings =
        policy::verify_integrations(&mut transport, &capture.repository.working_directory)?;
    let opened = open_thread(
        &app.core,
        run,
        &configuration(),
        capture,
        &capture.place(),
        &[],
        &settings.boundary,
        Some(&[]),
        policy,
        web,
        approvals,
        &mut transport,
    );
    provider.assert_thread_requests();
    opened.map(|(response, _)| response)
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
        continuity::load(&app.writer().unwrap().store.connection, &run).is_ok(),
        "validated setup without a user turn remains resumable"
    );
    continuity::pending(&app.writer().unwrap().store.connection, &run).unwrap();
    continuity::acknowledged(&app.writer().unwrap().store.connection, &run, &capture).unwrap();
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
    assert!(
        fresh
            .turn_prompt()
            .unwrap()
            .contains("Only this new follow-up")
    );
    let calls = std::fs::read_to_string(provider.log).unwrap();
    assert_eq!(calls.matches("thread/start").count(), 1);
    assert_eq!(calls.matches("thread/resume").count(), 1);
}

/// SPEC-026 D6 (probe 4): every thread opening sets web search explicitly, and web off also
/// turns apps off; switching it between turns resumes the same context. The approval policy and
/// reviewer are set per thread and verified.
#[test]
fn web_access_is_set_per_thread_and_switching_it_keeps_the_context() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let capture = captured(&app, &run);
    let provider = Provider::with_approvals(&fixture.root, "ok", PERSON, PERSON);
    let first = establish_with(
        &app,
        &run,
        &capture,
        &provider,
        true,
        policy::Approvals::Person,
    )
    .unwrap();
    continuity::pending(&app.writer().unwrap().store.connection, &run).unwrap();
    continuity::acknowledged(&app.writer().unwrap().store.connection, &run, &capture).unwrap();
    let off = next(&app, &run);
    let off_capture = captured(&app, &off);
    let resumed = establish_with(
        &app,
        &off,
        &off_capture,
        &provider,
        false,
        policy::Approvals::Person,
    )
    .unwrap();
    assert_eq!(first["thread"]["id"], resumed["thread"]["id"]);
    let configs: Vec<(String, Value, Value, Value)> = std::fs::read_to_string(&provider.requests)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|frame| {
            matches!(
                frame["method"].as_str(),
                Some("thread/start" | "thread/resume")
            )
        })
        .map(|frame| {
            (
                frame["method"].as_str().unwrap().to_owned(),
                frame["params"]["config"].clone(),
                frame["params"]["approvalPolicy"].clone(),
                frame["params"]["approvalsReviewer"].clone(),
            )
        })
        .collect();
    assert_eq!(
        configs,
        [
            (
                "thread/start".to_owned(),
                json!({"web_search": "live"}),
                json!("on-request"),
                json!("user")
            ),
            (
                "thread/resume".to_owned(),
                json!({"web_search": "disabled", "features": {"apps": false}}),
                json!("on-request"),
                json!("user")
            ),
        ]
    );
}

/// SPEC-026 D6: a refinement thread carries the same web `config` as a discussion thread: web
/// search live with the switch on, disabled with apps off when it is off.
#[test]
fn a_refinement_thread_follows_the_web_switch() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    let capture = captured(&app, &run);
    let provider = Provider::with_approvals(&fixture.root, "ok", NEVER, NEVER);
    for web in [true, false] {
        let mut transport = provider.spawn(&capture);
        let thread_id = crate::agent::providers::codex::refinement::start_thread(
            &mut transport,
            &configuration(),
            &capture.repository.working_directory,
            &capture.repository.root,
            &capture.directory,
            web,
        )
        .unwrap();
        assert_eq!(thread_id, "fixture-thread");
    }
    let configs: Vec<Value> = std::fs::read_to_string(&provider.requests)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|frame| frame["method"] == "thread/start")
        .map(|frame| frame["params"]["config"].clone())
        .collect();
    assert_eq!(
        configs,
        [
            json!({"web_search": "live"}),
            json!({"web_search": "disabled", "features": {"apps": false}})
        ]
    );
}

#[test]
fn persistent_context_resumes_after_run_working_files_are_cleared() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let capture = captured(&app, &run);
    let provider = Provider::new(&fixture.root, "ok");
    let first = establish(&app, &run, &capture, &provider).unwrap();
    continuity::pending(&app.writer().unwrap().store.connection, &run).unwrap();
    continuity::acknowledged(&app.writer().unwrap().store.connection, &run, &capture).unwrap();
    let result = app.clear_temporary_storage(&Cancellation::new()).unwrap();
    assert_eq!(result.removed_items, 1);
    assert!(!capture.directory.exists());
    drop(app);

    let app = fixture.app();
    let followup = next(&app, &run);
    let fresh = captured(&app, &followup);
    let resumed = establish(&app, &followup, &fresh, &provider).unwrap();
    assert_eq!(first["thread"]["id"], resumed["thread"]["id"]);
    assert!(
        fresh
            .turn_prompt()
            .unwrap()
            .contains("Only this new follow-up")
    );
    assert_eq!(app.list_messages(&run.conversation_id, 0).unwrap().len(), 2);
}

#[test]
fn provider_name_replaces_only_the_initial_fallback_title() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let capture = captured(&app, &run);
    let reply = app
        .start_reply_draft(&run.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let saved_reply = app
        .start_reply_draft(&run.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let saved_reply = app
        .save_draft(
            &saved_reply.id,
            saved_reply.revision,
            &saved_reply.title,
            "Pending reply",
        )
        .unwrap();
    establish(&app, &run, &capture, &Provider::new(&fixture.root, "named")).unwrap();
    let imported = app.read_conversation(&run.conversation_id).unwrap();
    assert_eq!(imported.title, "Codex review title");
    assert_eq!(app.read_draft(&reply.id).unwrap().title, imported.title);
    assert_eq!(
        app.start_reply_draft(&run.conversation_id, &reply.id)
            .unwrap()
            .title,
        imported.title
    );
    let loaded_reply = app.read_draft(&saved_reply.id).unwrap();
    assert_eq!(loaded_reply.title, imported.title);
    assert_eq!(loaded_reply.body, "Pending reply");
    assert_eq!(loaded_reply.revision, saved_reply.revision);
    assert!(
        app.list_drafts(
            &crate::conversations::DiscussionOwner::specification(
                imported.specification_id.clone().unwrap()
            ),
            ""
        )
        .unwrap()
        .iter()
        .filter(|draft| draft.conversation_id.as_deref() == Some(&run.conversation_id))
        .all(|draft| draft.title == imported.title)
    );

    let renamed = app
        .rename_conversation(&run.conversation_id, &imported.title, "Human title")
        .unwrap();
    assert_eq!(renamed.title, "Human title");
    {
        let state = app.writer().unwrap();
        assert!(
            crate::conversations::adopt_provider_title(
                &state.store.connection,
                &run.conversation_id,
                "Different Codex title",
            )
            .unwrap()
            .is_none()
        );
    }
    assert_eq!(
        app.read_conversation(&run.conversation_id).unwrap().title,
        "Human title"
    );
}

#[test]
fn rejected_resume_and_changed_thread_boundary_never_fall_back_to_start() {
    for mode in ["reject", "missing", "wrong-id", "write", "wrong-cwd"] {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = app.agent_run(&fixture.run_id).unwrap();
        bind_context(&app, &run);
        let capture = captured(&app, &run);
        establish(&app, &run, &capture, &Provider::new(&fixture.root, "ok")).unwrap();
        continuity::pending(&app.writer().unwrap().store.connection, &run).unwrap();
        continuity::acknowledged(&app.writer().unwrap().store.connection, &run, &capture).unwrap();
        let next = next(&app, &run);
        let fresh = captured(&app, &next);
        let provider = Provider::new(&fixture.root, mode);
        let error = establish(&app, &next, &fresh, &provider).unwrap_err();
        assert!(
            error.to_string().contains(if mode == "reject" {
                "rejected thread/resume"
            } else {
                "The agent session could not be resumed"
            }),
            "{error}"
        );
        if mode == "missing" {
            assert!(matches!(error, WorkbenchError::ContextRefused(_)));
        }
        let calls = std::fs::read_to_string(provider.log).unwrap();
        assert_eq!(calls.matches("thread/resume").count(), 1);
        assert!(!calls.contains("thread/start"));
        let loaded = continuity::load(&app.writer().unwrap().store.connection, &next);
        if matches!(mode, "reject" | "missing") {
            assert!(
                loaded.is_ok(),
                "a definitive rejection must not poison delivery"
            );
        } else {
            assert!(loaded.is_err());
        }
        assert!(fresh.directory.join("context.json").exists());
        app.reset_agent_context(&run.conversation_id).unwrap();
        assert_eq!(app.list_messages(&run.conversation_id, 0).unwrap().len(), 2);
        assert!(app.agent_run(&run.run_id).is_ok());
    }
}

#[test]
fn unverified_provider_ids_and_uncertain_starts_require_a_new_context() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let state = app.writer().unwrap();
    let db = &state.store.connection;
    db.execute(
        "UPDATE agent_contexts SET provider_thread_id='unverified'",
        [],
    )
    .unwrap();
    assert!(continuity::load(db, &run).is_err());
    db.execute("UPDATE agent_contexts SET provider_thread_id=NULL", [])
        .unwrap();
    continuity::pending(db, &run).unwrap();
    assert!(continuity::load(db, &run).is_err());
}

/// Continuity records the provider-reported instruction sources without reading them (A-10,
/// F-07): a changed, missing or blocking instruction file neither fails setup nor resume.
#[test]
fn model_and_instruction_updates_preserve_context_but_repository_changes_do_not() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let capture = captured(&app, &run);
    let policy = context_policy(&app, &run);
    let requested = boundary::requested(&configuration(), &capture.place(), &[], &policy).unwrap();
    let mut response =
        establish(&app, &run, &capture, &Provider::new(&fixture.root, "ok")).unwrap();
    let instructions = fixture.root.join("AGENTS.md");
    std::fs::write(&instructions, "Original instruction").unwrap();
    response["instructionSources"] = json!([instructions]);
    let boundary = Boundary::from_response(
        requested.clone(),
        &response,
        &configuration(),
        &capture.place(),
        policy::Approvals::Person,
    )
    .unwrap();
    boundary.verify_requested(&requested).unwrap();
    let mut restricted_request = requested.clone();
    for entry in restricted_request["overrides"].as_array_mut().unwrap() {
        if entry[0] == "permissions" {
            entry[1] = json!(
                entry[1]
                    .as_str()
                    .unwrap()
                    .replace("\":root\"=\"read\"", "\":root\"=\"deny\"")
            );
        }
    }
    let restricted_boundary = Boundary::from_response(
        restricted_request.clone(),
        &response,
        &configuration(),
        &capture.place(),
        policy::Approvals::Person,
    )
    .unwrap();
    assert!(restricted_boundary.verify_requested(&requested).is_err());
    assert!(boundary.verify_requested(&restricted_request).is_err());
    let mut different = requested.clone();
    different["configuration"]["model"] = json!("another-model");
    different["configuration"]["reasoning_effort"] = json!("low");
    different["configuration"]["executable_path"] = json!("/updated/codex");
    assert!(boundary.verify_requested(&different).is_ok());
    // The per-turn settings are not part of the boundary: auto review changes the approval
    // overrides, which it leaves out, and the web setting the profile's network, which it
    // records as off. A record that still holds approval overrides compares without them.
    let reviewed_request = boundary::requested(
        &configuration(),
        &capture.place(),
        &[
            ("approval_policy".into(), "\"on-request\"".into()),
            ("approvals_reviewer".into(), "\"auto_review\"".into()),
        ],
        &policy,
    )
    .unwrap();
    assert_eq!(reviewed_request, requested);
    let mut reviewed = requested.clone();
    for (key, value) in [
        ("approval_policy", "\"on-request\""),
        ("approvals_reviewer", "\"auto_review\""),
    ] {
        reviewed["overrides"]
            .as_array_mut()
            .unwrap()
            .push(json!([key, value]));
    }
    assert!(boundary.verify_requested(&reviewed).is_ok());
    let with_network = boundary::requested(
        &configuration(),
        &capture.place(),
        &[(
            "permissions".into(),
            "{peer-ask={network={enabled=true}}}".into(),
        )],
        &policy,
    )
    .unwrap();
    assert_eq!(with_network, requested);
    let mut different = requested.clone();
    different["repository"]["identity"] = json!("replaced");
    assert!(boundary.verify_requested(&different).is_err());
    std::fs::write(&instructions, "Changed instruction").unwrap();
    assert!(boundary.verify_requested(&requested).is_ok());
    std::fs::remove_file(&instructions).unwrap();
    Boundary::from_response(
        requested.clone(),
        &response,
        &configuration(),
        &capture.place(),
        policy::Approvals::Person,
    )
    .unwrap();
    // An instruction file whose read would block is not opened. Only Unix can create one.
    if crate::platform::fixtures::create_fifo(&instructions) {
        let started = Instant::now();
        Boundary::from_response(
            requested,
            &response,
            &configuration(),
            &capture.place(),
            policy::Approvals::Person,
        )
        .unwrap();
        assert!(started.elapsed() < Duration::from_secs(1));
    }
    // A working directory in the context's workspace is another boundary (SPEC-016 REQ-105.1).
    let mut in_workspace = captured(&app, &run);
    in_workspace.workspace = Some(fixture.root.join("workspace"));
    let elsewhere =
        boundary::requested(&configuration(), &in_workspace.place(), &[], &policy).unwrap();
    assert!(boundary.verify_requested(&elsewhere).is_err());
}

/// A resumed thread reports the directories Codex recorded, in its own spelling: under a
/// virtualized application-data folder the text differs from the requested path while naming the
/// same directory. The boundary compares directories by identity; another directory is refused.
#[test]
fn reported_directories_in_another_spelling_keep_the_boundary_but_other_directories_do_not() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let capture = captured(&app, &run);
    let requested = boundary::requested(
        &configuration(),
        &capture.place(),
        &[],
        &context_policy(&app, &run),
    )
    .unwrap();
    let response = establish(&app, &run, &capture, &Provider::new(&fixture.root, "ok")).unwrap();
    let respelled = |response: &Value, spell: &dyn Fn(&str) -> String| {
        let mut response = response.clone();
        let respell = |value: &mut Value| *value = json!(spell(value.as_str().unwrap()));
        respell(&mut response["cwd"]);
        respell(&mut response["thread"]["cwd"]);
        respell(&mut response["thread"]["environments"][0]["cwd"]);
        let roots = |value: &mut Value| value.as_array_mut().unwrap().iter_mut().for_each(respell);
        roots(&mut response["runtimeWorkspaceRoots"]);
        roots(&mut response["thread"]["environments"][0]["runtimeWorkspaceRoots"]);
        response
    };
    let mut spellings: Vec<Box<dyn Fn(&str) -> String>> = vec![Box::new(|path| {
        format!("{path}{}.", std::path::MAIN_SEPARATOR)
    })];
    if cfg!(windows) {
        spellings.push(Box::new(|path| format!(r"\\?\{path}")));
    }
    for spell in &spellings {
        let response = respelled(&response, spell.as_ref());
        Boundary::from_response(
            requested.clone(),
            &response,
            &configuration(),
            &capture.place(),
            policy::Approvals::Person,
        )
        .unwrap();
    }
    let other = fixture.root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let mut elsewhere = response.clone();
    elsewhere["thread"]["environments"][0]["cwd"] = json!(other);
    assert!(
        Boundary::from_response(
            requested.clone(),
            &elsewhere,
            &configuration(),
            &capture.place(),
            policy::Approvals::Person,
        )
        .is_err()
    );
    let mut missing = response.clone();
    missing["thread"]["cwd"] = json!(fixture.root.join("missing"));
    assert!(
        Boundary::from_response(
            requested,
            &missing,
            &configuration(),
            &capture.place(),
            policy::Approvals::Person,
        )
        .is_err()
    );
}

/// Opens a thread on `provider` and stops the setup 200 ms into `thread/start` or
/// `thread/resume`.
fn stopped_during_thread_setup(
    app: &Workbench,
    run: &AgentRun,
    capture: &Capture,
    provider: &Provider,
) -> WorkbenchError {
    let cancellation = Cancellation::new();
    let mut transport = Transport::spawn(
        &provider.path,
        &capture.repository.working_directory,
        &capture.scratch,
        &[],
        &(&cancellation).into(),
        false,
    )
    .unwrap();
    let settings =
        policy::verify_integrations(&mut transport, &capture.repository.working_directory).unwrap();
    let stopper = cancellation.clone();
    let stop = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        stopper.cancel();
    });
    let error = open_thread(
        &app.core,
        run,
        &configuration(),
        capture,
        &capture.place(),
        &[],
        &settings.boundary,
        Some(&[]),
        &context_policy(app, run),
        true,
        policy::Approvals::Person,
        &mut transport,
    )
    .unwrap_err();
    stop.join().unwrap();
    error
}

/// SCN-170 (C-09): a stop during `thread/start` or `thread/resume` clears the continuity fence,
/// so the next turn in the discussion continues its context instead of requiring a new one.
#[test]
fn stop_during_thread_setup_lets_the_next_turn_continue_the_context() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let capture = captured(&app, &run);

    // A first turn stopped during thread/start leaves no fence; a new thread starts next.
    let stalled = Provider::new(&fixture.root, "stall");
    let error = stopped_during_thread_setup(&app, &run, &capture, &stalled);
    assert!(matches!(error, WorkbenchError::Cancelled(_)), "{error}");
    assert!(continuity::load(&app.writer().unwrap().store.connection, &run).is_ok());
    let provider = Provider::new(&fixture.root, "ok");
    let started = next(&app, &run);
    let started_capture = captured(&app, &started);
    let first = establish(&app, &started, &started_capture, &provider).unwrap();
    continuity::pending(&app.writer().unwrap().store.connection, &started).unwrap();
    continuity::acknowledged(
        &app.writer().unwrap().store.connection,
        &started,
        &started_capture,
    )
    .unwrap();

    // A later turn stopped during thread/resume keeps the bound thread resumable.
    let stopped = next(&app, &run);
    let stopped_capture = captured(&app, &stopped);
    let error = stopped_during_thread_setup(&app, &stopped, &stopped_capture, &stalled);
    assert!(matches!(error, WorkbenchError::Cancelled(_)), "{error}");
    assert!(
        continuity::load(&app.writer().unwrap().store.connection, &stopped).is_ok(),
        "a stopped resume must not require a new context"
    );
    let again = next(&app, &run);
    let again_capture = captured(&app, &again);
    let resumed = establish(&app, &again, &again_capture, &provider).unwrap();
    assert_eq!(first["thread"]["id"], resumed["thread"]["id"]);
}

/// SPEC-016 DD-08: a context with a workspace starts its thread there. The workspace is a
/// runtime root and the profile's write entry (symbolic in the recorded boundary, with the real
/// path recorded as `cwd`), and the context resumes in it.
#[test]
fn a_workspace_context_starts_and_resumes_its_thread_in_the_workspace() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let workspace = fixture.root.join("workspace");
    let mut capture = captured(&app, &run);
    capture.workspace = Some(workspace.clone());
    let provider = Provider::new(&fixture.root, "ok");
    let started = establish(&app, &run, &capture, &provider).unwrap();
    assert_eq!(started["thread"]["cwd"], json!(workspace));
    assert!(
        started["runtimeWorkspaceRoots"]
            .as_array()
            .unwrap()
            .contains(&json!(workspace))
    );
    let requested = boundary::requested(
        &configuration(),
        &capture.place(),
        &[],
        &context_policy(&app, &run),
    )
    .unwrap();
    assert_eq!(requested["cwd"], json!(workspace));
    let permissions = requested["overrides"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry[0] == "permissions")
        .unwrap()[1]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        permissions.contains(r#""/peer-workspace"="write""#),
        "{permissions}"
    );
    continuity::pending(&app.writer().unwrap().store.connection, &run).unwrap();
    continuity::acknowledged(&app.writer().unwrap().store.connection, &run, &capture).unwrap();
    let followup = next(&app, &run);
    let mut followup_capture = captured(&app, &followup);
    followup_capture.workspace = Some(workspace.clone());
    let resumed = establish(&app, &followup, &followup_capture, &provider).unwrap();
    assert_eq!(started["thread"]["id"], resumed["thread"]["id"]);
    assert_eq!(resumed["thread"]["cwd"], json!(workspace));
}

/// SPEC-026 D4, REQ-150.1: the developer instructions are not part of the boundary, so a
/// rewording never refuses a context; a changed repository or permission setting does.
#[test]
fn only_a_security_change_refuses_the_context() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let capture = captured(&app, &run);
    let policy = context_policy(&app, &run);
    let requested = boundary::requested(&configuration(), &capture.place(), &[], &policy).unwrap();
    assert!(requested.get("developerInstructions").is_none());
    let response = establish(&app, &run, &capture, &Provider::new(&fixture.root, "ok")).unwrap();
    let mut earlier = requested.clone();
    earlier["repository"] = json!("elsewhere");
    let recorded = Boundary::from_response(
        earlier,
        &response,
        &configuration(),
        &capture.place(),
        policy::Approvals::Person,
    )
    .unwrap();
    let error = recorded.verify_requested(&requested).unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::ContextRefused(message)
            if message.contains("permission settings changed")),
        "{error}"
    );
}

/// SPEC-026 D4, SCN-419 with Codex: after a rewording the context resumes and its next turn gives
/// the current instructions once as an application entry (`turn/start` `additionalContext`); the
/// turn after it does not repeat them.
#[test]
fn changed_instructions_resume_the_codex_context_and_are_sent_once() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let provider = Provider::new(&fixture.root, "ok");
    let capture = captured(&app, &run);
    let first = establish(&app, &run, &capture, &provider).unwrap();
    let update = |capture: &Capture| {
        capture
            .additional_context(
                crate::agent::providers::EditingMeans::ConfinedCommands,
                None,
            )
            .unwrap()
            .get("peerspec_instructions")
            .cloned()
    };
    assert_eq!(update(&capture), None);
    continuity::pending(&app.writer().unwrap().store.connection, &run).unwrap();
    continuity::acknowledged(&app.writer().unwrap().store.connection, &run, &capture).unwrap();
    // A PeerSpec update reworded the instructions this context received.
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE agent_continuity SET delivered=json_set(delivered,'$.instructions_digest','sha256:earlier') WHERE context_id=?1",
            [&run.context_id],
        )
        .unwrap();
    let reworded = next(&app, &run);
    let reworded_capture = captured(&app, &reworded);
    let resumed = establish(&app, &reworded, &reworded_capture, &provider).unwrap();
    assert_eq!(first["thread"]["id"], resumed["thread"]["id"]);
    let entry = update(&reworded_capture).unwrap();
    assert_eq!(entry["kind"], "application");
    assert_eq!(
        entry["value"],
        format!(
            "PeerSpec's instructions for this discussion are now:
{}",
            continuity::DEVELOPER_INSTRUCTIONS
        )
    );
    continuity::pending(&app.writer().unwrap().store.connection, &reworded).unwrap();
    continuity::acknowledged(
        &app.writer().unwrap().store.connection,
        &reworded,
        &reworded_capture,
    )
    .unwrap();
    let after = next(&app, &reworded);
    let after_capture = captured(&app, &after);
    establish(&app, &after, &after_capture, &provider).unwrap();
    assert_eq!(update(&after_capture), None);
}

/// Extension-owned MCP overrides can change through a new session; all other containment
/// settings still require an explicit reset. Without tools the old boundary stays readable.
#[test]
fn extension_tool_changes_preserve_other_codex_security_checks() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let capture = captured(&app, &run);
    let policy = context_policy(&app, &run);
    let switch_off = vec![("mcp_servers".to_owned(), "{}".to_owned())];
    let mut with_tools = switch_off.clone();
    policy::add_mcp_servers(
        &mut with_tools,
        &[crate::agent::extensions::McpServer::stdio(
            "peerspec-flow".into(),
            "/extensions/flow/event-demo".into(),
            vec!["mcp".into(), "--root".into(), "/copy".into()],
        )],
        false,
    )
    .unwrap();
    let mut unchanged = switch_off.clone();
    policy::add_mcp_servers(&mut unchanged, &[], false).unwrap();
    let requested = |overrides: &[(String, String)]| {
        let mut requested =
            boundary::requested(&configuration(), &capture.place(), overrides, &policy).unwrap();
        if overrides == with_tools {
            requested["extension_mcp_servers"] = json!([{"name":"peerspec-flow",
                "command":"/extensions/flow/event-demo", "args":["mcp","--root","/copy"]}]);
        }
        requested
    };
    assert_eq!(requested(&unchanged), requested(&switch_off));
    let response = establish(&app, &run, &capture, &Provider::new(&fixture.root, "ok")).unwrap();
    let recorded = |overrides: &[(String, String)]| {
        Boundary::from_response(
            requested(overrides),
            &response,
            &configuration(),
            &capture.place(),
            policy::Approvals::Person,
        )
        .unwrap()
    };
    recorded(&switch_off)
        .verify_requested(&requested(&switch_off))
        .unwrap();
    for (bound, next) in [(&switch_off, &with_tools), (&with_tools, &switch_off)] {
        assert!(recorded(bound).needs_replacement(&requested(next)).unwrap());
        let mut unsafe_next = requested(next);
        unsafe_next["cwd"] = json!("/different");
        assert!(matches!(
            recorded(bound).needs_replacement(&unsafe_next),
            Err(WorkbenchError::ContextRefused(_))
        ));
        let mut user_server_changed = requested(next);
        user_server_changed["overrides"]
            .as_array_mut()
            .unwrap()
            .push(json!([
                "mcp_servers.user-docs",
                "{command=\"/another-provider\",args=[]}"
            ]));
        assert!(matches!(
            recorded(bound).needs_replacement(&user_server_changed),
            Err(WorkbenchError::ContextRefused(_))
        ));
    }
    // SPEC-035 D2: turning full access on or off replaces the context too, and a resume with
    // it changed is refused.
    let mut full = requested(&switch_off);
    full["full_access"] = json!(true);
    assert!(recorded(&switch_off).needs_replacement(&full).unwrap());
    assert!(recorded(&switch_off).verify_requested(&full).is_err());
}

#[test]
fn native_full_access_replaces_old_full_context_without_resuming_it() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let capture = captured(&app, &run);
    let policy = context_policy(&app, &run);
    let mut place = capture.place();
    let config = configuration();
    let scoped = boundary::requested(
        &config,
        &place,
        &[("default_permissions".into(), r#""peer-ask""#.into())],
        &policy,
    )
    .unwrap();
    let mut legacy_full = scoped.clone();
    legacy_full["full_access"] = json!(true);
    place.access = Access::FULL;
    let full = boundary::requested(
        &config,
        &place,
        &[(
            "default_permissions".into(),
            r#"":danger-full-access""#.into(),
        )],
        &policy,
    )
    .unwrap();
    assert_eq!(full["native_execution"], true);
    let record = |requested: &Value| {
        serde_json::from_value::<Boundary>(json!({
            "requested": requested, "effective": {}, "instruction_sources": []
        }))
        .unwrap()
    };
    assert!(record(&legacy_full).needs_replacement(&full).unwrap());
    assert!(record(&scoped).needs_replacement(&full).unwrap());
    assert!(record(&full).needs_replacement(&scoped).unwrap());
    assert!(!record(&full).needs_replacement(&full).unwrap());
    let mut changed = full.clone();
    changed["cwd"] = json!("/other");
    assert!(record(&legacy_full).needs_replacement(&changed).is_err());
}

#[test]
fn replacing_extension_tools_replays_the_discussion_and_clears_old_receipts() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    bind_context(&app, &run);
    let provider = Provider::new(&fixture.root, "ok");
    let capture = captured(&app, &run);
    establish(&app, &run, &capture, &provider).unwrap();
    {
        let state = app.writer().unwrap();
        let db = &state.store.connection;
        continuity::pending(db, &run).unwrap();
        continuity::acknowledged(db, &run, &capture).unwrap();
        let mut boundary: Value = serde_json::from_str(
            &db.query_row(
                "SELECT boundary FROM agent_continuity WHERE context_id=?1",
                [&run.context_id],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        )
        .unwrap();
        // Represent an earlier turn that held extension tools, then remove them on the next one.
        boundary["requested"]["extension_mcp_servers"] = json!([{"name":"peerspec-flow",
            "command":"/extensions/flow", "args":["mcp","--root","/copy"]}]);
        boundary["requested"]["overrides"]
            .as_array_mut()
            .unwrap()
            .push(json!([
                "mcp_servers.peerspec-flow",
                "{command=\"/extensions/flow\",args=[]}"
            ]));
        db.execute(
            "UPDATE agent_contexts SET provider_thread_id='earlier-session' WHERE context_id=?1",
            [&run.context_id],
        )
        .unwrap();
        db.execute("UPDATE agent_continuity SET provider_thread_id='earlier-session', boundary=?2 WHERE context_id=?1",
            params![run.context_id, serde_json::to_string(&boundary).unwrap()]).unwrap();
    }
    let next = next(&app, &run);
    let fresh = captured(&app, &next);
    establish(&app, &next, &fresh, &provider).unwrap();
    let input: Value =
        serde_json::from_slice(&std::fs::read(fresh.directory.join("turn-context.json")).unwrap())
            .unwrap();
    assert_eq!(input["messages"].as_array().unwrap().len(), 2);
    let loaded = continuity::load(&app.writer().unwrap().store.connection, &next).unwrap();
    assert_eq!(loaded.thread_id.as_deref(), Some("fixture-thread"));
    assert_eq!(loaded.sent_messages, json!([]));
    assert_eq!(loaded.delivered, continuity::Delivered::default());
    let calls = std::fs::read_to_string(&provider.requests).unwrap();
    let methods: Vec<_> = calls
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter_map(|frame| frame["method"].as_str().map(str::to_owned))
        .filter(|method| method.starts_with("thread/"))
        .collect();
    assert_eq!(methods, ["thread/start", "thread/start"]);
}

/// A context's turns that only read (the main agent's answers to the second one) and the second
/// agent's own runs resume the thread they have; none opens another.
#[test]
fn a_turn_that_only_reads_resumes_the_thread_and_leaves_it_resumable() {
    for reads_only in [[false, true, false], [true, true, true]] {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        bind_context(&app, &run);
        let ordinary = Provider::new(&fixture.root, "ok");
        let reading = Provider::with_approvals(&fixture.root, "reads", PERSON, PERSON);
        for (turn, reads_only) in reads_only.into_iter().enumerate() {
            if turn > 0 {
                run = next(&app, &run);
            }
            let mut capture = captured(&app, &run);
            let provider = if reads_only {
                capture.access = capture.access.reading_only();
                &reading
            } else {
                &ordinary
            };
            establish_with(
                &app,
                &run,
                &capture,
                provider,
                true,
                policy::Approvals::for_turn(capture.access),
            )
            .unwrap();
            let state = app.writer().unwrap();
            continuity::pending(&state.store.connection, &run).unwrap();
            continuity::acknowledged(&state.store.connection, &run, &capture).unwrap();
        }
        let calls: String = [&ordinary, &reading]
            .map(|provider| std::fs::read_to_string(&provider.log).unwrap_or_default())
            .concat();
        assert_eq!(calls.matches("thread/start").count(), 1);
        assert_eq!(calls.matches("thread/resume").count(), 2);
    }
}
