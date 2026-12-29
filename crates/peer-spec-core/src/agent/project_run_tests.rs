//! Project discussions use the selected project directly, keep their project ownership and
//! preserve the ordinary turn lifecycle. Historical repository resolution and skill discovery
//! still read the enclosing Git root. Direct edit/delete tests protect canonical filesystem
//! effects, normal catalog naming and private-copy proposal retention for concurrent spec turns.
use super::*;
use crate::conversations::{ComposerRecipient, DiscussionOwner};
use std::path::PathBuf;

/// A project folder below a Git repository root, with a disposable data directory. The project
/// holds no specification yet.
struct ProjectRepository {
    base: PathBuf,
    app: Option<Workbench>,
    project_id: String,
}

impl ProjectRepository {
    fn new(trust: crate::ProjectTrust) -> Self {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-project-run-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(base.join("repo/.git")).unwrap();
        // A `.git` directory marks a repository only with a HEAD file.
        std::fs::write(base.join("repo/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::create_dir_all(base.join("repo/product")).unwrap();
        std::fs::write(base.join("repo/product/notes.md"), "# Notes\n").unwrap();
        let app = Workbench::new(base.join("state").to_str().unwrap()).unwrap();
        let project_id = app
            .add_project(
                base.join("repo/product").to_str().unwrap(),
                "Product",
                trust,
            )
            .unwrap()
            .project_id;
        Self {
            base,
            app: Some(app),
            project_id,
        }
    }

    fn app(&self) -> &Workbench {
        self.app.as_ref().unwrap()
    }

    fn owner(&self) -> DiscussionOwner {
        DiscussionOwner::project(&self.project_id)
    }

    fn repository_root(&self) -> PathBuf {
        crate::platform::canonicalize(&self.base.join("repo")).unwrap()
    }

    /// Settings whose default model is the fake provider's.
    fn configure_fake(&self) {
        self.app()
            .save_provider_program(
                crate::agent::ProviderKind::Codex,
                crate::agent::ProviderProgram {
                    enabled: true,
                    executable_path: Some(crate::test_support::absolute(
                        "/missing/peer-spec-project-codex",
                    )),
                },
            )
            .unwrap();
        self.app()
            .configure_agent(InlineChatDefaults {
                model: ModelRef {
                    provider: ProviderKind::Fake,
                    model_id: providers::fake::MODEL.into(),
                },
                reasoning_effort: "standard".into(),
            })
            .unwrap();
    }

    /// A saved project draft with `body`.
    fn draft(&self, body: &str) -> crate::conversations::Draft {
        let draft = self
            .app()
            .start_chat_draft(&self.owner(), &uuid::Uuid::new_v4().to_string())
            .unwrap();
        self.app()
            .save_draft(&draft.id, draft.revision, "", body)
            .unwrap()
    }
}

impl Drop for ProjectRepository {
    fn drop(&mut self) {
        if let Some(app) = self.app.take() {
            let _ = app.stop_all_agents();
            let _ = app.wait_for_agents_to_stop(Duration::from_secs(10));
        }
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn submit(
    draft: &crate::conversations::Draft,
    to: ComposerRecipient,
    answer_only: bool,
) -> SubmitRequest {
    SubmitRequest {
        draft_id: draft.id.clone(),
        draft_revision: draft.revision,
        submission_id: uuid::Uuid::new_v4().to_string(),
        content_digest: "fixture-digest".into(),
        to,
        answer_only,
        choice: None,
        refinement_id: None,
    }
}

/// Polls the run snapshot until `ready`, as an interface does after a `RunChanged` notice.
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

fn started_run(action: &SubmitAction) -> String {
    match action {
        SubmitAction::TurnStarted { run_id } | SubmitAction::StartedNewTurn { run_id, .. } => {
            run_id.clone()
        }
        other => panic!("expected a started turn, got {other:?}"),
    }
}

/// Answers the fake provider's question of `run`.
fn answer(app: &Workbench, run: &AgentRun) {
    answer_with(app, run, "README");
}

fn answer_with(app: &Workbench, run: &AgentRun, text: &str) {
    let request = run.question_request.clone().unwrap();
    let draft = app
        .read_agent_question_draft(&run.run_id, &request.request_id)
        .unwrap();
    let draft = app
        .save_agent_question_draft(
            &run.run_id,
            &request.request_id,
            draft.revision,
            vec![AgentAnswer {
                question_id: providers::fake::QUESTION.into(),
                answers: vec![text.into()],
            }],
        )
        .unwrap();
    app.answer_agent_questions(&run.run_id, &request.request_id, draft.revision)
        .unwrap();
}

#[test]
fn a_project_ask_retains_the_repository_context_with_no_captured_source() {
    let fixture = ProjectRepository::new(crate::ProjectTrust::Trusted);
    fixture.configure_fake();
    let app = fixture.app();

    let draft = fixture.draft("What should we specify first?");
    let receipt = app
        .submit_and_act(submit(&draft, ComposerRecipient::OwnAgent, true))
        .unwrap();
    let conversation_id = receipt.conversation_id.clone();
    let first = started_run(&receipt.action);
    let waiting = await_run(app, &first, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    assert_eq!(waiting.owner().unwrap(), fixture.owner());
    assert_eq!(waiting.specification_id, None);

    // Repository context still describes the enclosing Git root. Direct project authority
    // separately names the selected project; no source is copied and the lease names the project.
    let (manifest, reserved_project): (String, Option<String>) = {
        let state = app.writer().unwrap();
        (
            state
                .store
                .connection
                .query_row(
                    "SELECT manifest FROM agent_captures WHERE run_id=?1",
                    [&first],
                    |row| row.get(0),
                )
                .unwrap(),
            state
                .store
                .connection
                .query_row(
                    "SELECT project_id FROM agent_reservations WHERE run_id=?1",
                    [&first],
                    |row| row.get(0),
                )
                .unwrap(),
        )
    };
    let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    let root = fixture.repository_root();
    assert_eq!(
        PathBuf::from(
            manifest["repository"]["working_directory"]
                .as_str()
                .unwrap()
        ),
        root
    );
    assert_eq!(
        PathBuf::from(manifest["repository"]["root"].as_str().unwrap()),
        root
    );
    assert_eq!(manifest["sources"], serde_json::json!([]));
    assert_eq!(manifest["specification_id"], serde_json::Value::Null);
    assert_eq!(
        manifest["project"]["project_id"],
        fixture.project_id.as_str()
    );
    assert_eq!(
        manifest["project"]["roots"],
        serde_json::json!(crate::projects::DEFAULT_ROOTS)
    );
    assert_eq!(manifest["access"], serde_json::json!({"mode": "ask"}));
    assert_eq!(
        reserved_project.as_deref(),
        Some(fixture.project_id.as_str())
    );
    let run_directory = fixture.base.join("state/agent-runs").join(&first);
    assert!(!run_directory.join("capture/specification").exists());

    // A follow-up waits for the running turn and preserves the project discussion.
    let reply = app
        .start_reply_draft(&conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let reply = app
        .save_draft(
            &reply.id,
            reply.revision,
            &reply.title,
            "And the export format?",
        )
        .unwrap();
    let follow_up = |mode| FollowUpRequest {
        draft_id: reply.id.clone(),
        draft_revision: reply.revision,
        submission_id: uuid::Uuid::new_v4().to_string(),
        content_digest: "follow-up-digest".into(),
        answer_only: mode == FollowUpMode::Ask,
        choice: None,
        steer: false,
    };
    assert!(matches!(
        app.queue_follow_up(follow_up(FollowUpMode::Ask)).unwrap(),
        FollowUpReceipt::Queued { .. }
    ));

    // The question is answered; the run completes with the agent's reply in the discussion and
    // the waiting follow-up starts the next turn.
    answer(app, &waiting);
    let completed = await_run(app, &first, |run| !run.status.is_active());
    assert_eq!(
        completed.status,
        AgentRunStatus::Completed,
        "{:?}",
        completed.error
    );
    let messages = app.list_messages(&conversation_id, 0).unwrap();
    assert!(
        messages
            .iter()
            .any(|message| message.body == "Fake answer for README")
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    let second = loop {
        let runs = app.list_agent_runs(&conversation_id).unwrap();
        if runs.len() == 2 {
            break runs[0].run_id.clone();
        }
        assert!(Instant::now() < deadline, "the follow-up was not delivered");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(
        app.list_follow_ups(&conversation_id)
            .unwrap()
            .follow_ups
            .is_empty()
    );

    // Stop ends the turn as Stopped.
    await_run(app, &second, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    app.stop_agent(&second).unwrap();
    let stopped = await_run(app, &second, |run| !run.status.is_active());
    assert_eq!(stopped.status, AgentRunStatus::Stopped);

    // Steer now after the turn ended starts a new Ask turn in the same discussion.
    let steer = app
        .start_reply_draft(&conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let steer = app
        .save_draft(&steer.id, steer.revision, &steer.title, "Focus on CSV")
        .unwrap();
    let steered = app
        .queue_follow_up(crate::agent::FollowUpRequest {
            draft_id: steer.id.clone(),
            draft_revision: steer.revision,
            submission_id: uuid::Uuid::new_v4().to_string(),
            content_digest: "fixture-digest".into(),
            answer_only: true,
            choice: None,
            steer: true,
        })
        .unwrap();
    let crate::agent::FollowUpReceipt::Submitted { receipt: steered } = steered else {
        panic!("an ended turn takes no follow-up: {steered:?}");
    };
    let third = started_run(&steered.action);
    let third_run = await_run(app, &third, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    assert_eq!(third_run.owner().unwrap(), fixture.owner());
    app.stop_agent(&third).unwrap();
    await_run(app, &third, |run| !run.status.is_active());

    // No editing job exists for a project run (REQ-080.9).
    let jobs: i64 = app
        .writer()
        .unwrap()
        .store
        .connection
        .query_row("SELECT COUNT(*) FROM editing_jobs", [], |row| row.get(0))
        .unwrap();
    assert_eq!(jobs, 0);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

/// A project discussion's context (`peerspec_project`) reaches each provider context on its
/// first turn, is not repeated while its text is unchanged, and is stated again after a
/// compaction (which clears what the context holds).
#[test]
fn the_project_context_reaches_a_context_once_until_it_compacts() {
    let fixture = ProjectRepository::new(crate::ProjectTrust::Trusted);
    fixture.configure_fake();
    let app = fixture.app();
    let receipt = app
        .submit_and_act(submit(
            &fixture.draft("What should we specify first?"),
            ComposerRecipient::OwnAgent,
            true,
        ))
        .unwrap();
    let first = started_run(&receipt.action);
    let waiting = await_run(app, &first, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let configuration = AgentConfiguration {
        executable_path: "/unused".into(),
        model: ModelRef::codex("fixture"),
        reasoning_effort: "high".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    };
    let turn = |delivered: continuity::Delivered| {
        let capture = capture::prepare(
            &app.writer().unwrap(),
            &receipt.conversation_id,
            waiting.captured_message_version,
            &uuid::Uuid::new_v4().to_string(),
            &configuration,
        )
        .unwrap();
        capture
            .write_turn_context(
                &continuity::Continuation {
                    delivered,
                    ..continuity::Continuation::new_context()
                },
                true,
                true,
                &[],
            )
            .unwrap();
        let context = capture
            .additional_context(providers::EditingMeans::ConfinedCommands, None)
            .unwrap();
        (
            capture.delivered().unwrap().clone(),
            context["peerspec_project"]["value"].clone(),
        )
    };

    let (held, sent) = turn(continuity::Delivered::default());
    assert!(
        sent.as_str()
            .is_some_and(|text| text.contains("Specification roots, relative to this project")),
        "{sent}"
    );
    assert!(held.project_digest.is_some());
    let (unchanged, sent) = turn(held.clone());
    assert_eq!(sent, serde_json::Value::Null);
    assert_eq!(unchanged, held);
    let (_, sent) = turn(continuity::Delivered::default());
    assert!(sent.is_string(), "a compacted context is told again");

    answer(app, &waiting);
    await_run(app, &first, |run| !run.status.is_active());
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

/// Waits until a group notice naming `project_id` as the owner (no specification) is published
/// after `after`, as an interface's long-poll does.
fn await_project_group_notice(app: &Workbench, after: u64, project_id: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut cursor = after;
    loop {
        let notices = crate::execution::tests::block_on(
            app.wait_for_changes(cursor, Duration::from_millis(200)),
        )
        .unwrap();
        if notices.iter().any(|notice| {
            notice.kind
                == crate::ChangeKind::DiscussionGroupChanged {
                    project_id: Some(project_id.to_owned()),
                    specification_id: None,
                }
        }) {
            return;
        }
        cursor = notices.last().map_or(cursor, |notice| notice.sequence);
        assert!(
            Instant::now() < deadline,
            "no group notice for the project discussion"
        );
    }
}

/// SCN-270 and SCN-268 with project rows (SPEC-014 T4c): a project run that stops on a question
/// moves its discussion to Needs input in the inbox and the bell, announced by a group notice
/// that names the project; answering it leaves Needs input and keeps only the unread reply.
#[test]
fn a_project_question_reaches_the_inbox_and_the_bell_through_an_owner_notice() {
    let fixture = ProjectRepository::new(crate::ProjectTrust::Trusted);
    fixture.configure_fake();
    let app = fixture.app();
    let before = app.latest_change_sequence();
    let draft = fixture.draft("Which exports should we specify?");
    let receipt = app
        .submit_and_act(submit(&draft, ComposerRecipient::OwnAgent, true))
        .unwrap();
    let conversation_id = receipt.conversation_id.clone();
    let run_id = started_run(&receipt.action);
    let waiting = await_run(app, &run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    await_project_group_notice(app, before, &fixture.project_id);

    let inbox = app
        .discussion_inbox(
            Some(&fixture.project_id),
            crate::conversations::DiscussionInboxFilter::Open,
            None,
        )
        .unwrap();
    assert_eq!(inbox.items.len(), 1);
    let row = &inbox.items[0];
    assert_eq!(row.discussion.id, conversation_id);
    assert_eq!(
        row.discussion.group,
        Some(crate::conversations::DiscussionGroup::NeedsInput)
    );
    assert_eq!(row.project_id.as_deref(), Some(fixture.project_id.as_str()));
    assert_eq!(row.project_title.as_deref(), Some("Product"));
    assert_eq!(
        (
            row.specification_id.as_deref(),
            row.specification_title.as_deref()
        ),
        (None, None)
    );
    assert_eq!(inbox.waiting_for_you_count, 1);
    let bell = app.bell(10).unwrap();
    assert_eq!(bell.attention_count, 1);
    assert_eq!(
        bell.items
            .iter()
            .map(|row| row.discussion.id.as_str())
            .collect::<Vec<_>>(),
        [conversation_id.as_str()]
    );

    let before = app.latest_change_sequence();
    answer(app, &waiting);
    let completed = await_run(app, &run_id, |run| !run.status.is_active());
    assert_eq!(completed.status, AgentRunStatus::Completed);
    await_project_group_notice(app, before, &fixture.project_id);
    let bell = app.bell(10).unwrap();
    assert_eq!(bell.attention_count, 0);
    assert_eq!(bell.items.len(), 1);
    assert!(bell.items[0].discussion.has_unread_agent_reply);
    assert_eq!(
        bell.items[0].discussion.group,
        Some(crate::conversations::DiscussionGroup::Unread)
    );
}

/// Startup recovery marks an unowned project run Interrupted, as it does a specification's.
#[test]
fn startup_recovery_interrupts_an_unowned_project_run() {
    let fixture = ProjectRepository::new(crate::ProjectTrust::Trusted);
    let app = fixture.app();
    let draft = fixture.draft("A project question");
    let conversation_id = app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap()
        .conversation_id;
    let run = AgentRun {
        run_id: uuid::Uuid::new_v4().to_string(),
        conversation_id: conversation_id.clone(),
        specification_id: None,
        project_id: Some(fixture.project_id.clone()),
        captured_message_version: 1,
        context_id: uuid::Uuid::new_v4().to_string(),
        excluded_files: Vec::new(),
        discarded_files: Vec::new(),
        workspace_notes: Vec::new(),
        trailer_issue: None,
        context_refused: false,
        correction: None,
        status: AgentRunStatus::Running,
        requested_model: ModelRef::codex("fixture"),
        requested_reasoning_effort: "low".into(),
        effective_model: None,
        effective_reasoning_effort: None,
        provisional_text: String::new(),
        provisional_html: None,
        provisional_step: None,
        failure_kind: None,
        capacity_retry: None,
        retry_attempt: 0,
        error: None,
        question_request: None,
        capture: AgentCaptureState::Pending,
    };
    {
        let state = app.writer().unwrap();
        state
            .store
            .connection
            .execute(
                "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
                rusqlite::params![
                    run.run_id,
                    conversation_id,
                    serde_json::to_string(&run).unwrap()
                ],
            )
            .unwrap();
        state
            .store
            .connection
            .execute(
                "INSERT INTO agent_reservations(run_id,conversation_id,project_id,owner_id) VALUES(?1,?2,?3,'gone')",
                rusqlite::params![run.run_id, conversation_id, fixture.project_id],
            )
            .unwrap();
        let recovery = persistence::recover(&state.store).unwrap();
        assert_eq!(recovery.interrupted, [run.run_id.clone()]);
        assert!(recovery.failures.is_empty());
    }
    let recovered = app.agent_run(&run.run_id).unwrap();
    assert_eq!(recovered.status, AgentRunStatus::Interrupted);
    assert_eq!(
        recovered.project_id.as_deref(),
        Some(fixture.project_id.as_str())
    );
}

/// SCN-272 core part: a project discussion discovers skills at the repository root (Codex reports
/// that repository's skills and the personal ones), and a `$` mention of one validates at send.
#[test]
fn project_skills_are_discovered_at_the_repository_root_and_mentions_validate() {
    let fixture = ProjectRepository::new(crate::ProjectTrust::Trusted);
    let app = fixture.app();
    let root = fixture.repository_root();
    let skill = |directory: &str, name: &str| {
        let folder = root.join(directory);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: A test skill\n---\nBody.\n"),
        )
        .unwrap();
        crate::files::path_string(&folder.join("SKILL.md")).unwrap()
    };
    let project_skill = skill(".agents/skills/exports", "exports");
    // A personal skill inside the permitted read roots (the repository root is one of them).
    let personal_skill = skill("personal/review", "review");
    let response = serde_json::json!({"data": [{
        "cwd": root,
        "skills": [
            {"name": "exports", "description": "A test skill", "path": project_skill,
                "scope": "repo", "enabled": true},
            {"name": "review", "description": "A test skill", "path": personal_skill,
                "scope": "user", "enabled": true}
        ],
        "errors": []
    }]});
    let executable = crate::test_support::fake_provider::install(
        &fixture.base,
        "skills-provider",
        &serde_json::json!({
            "rules": [{"method": "initialize", "steps": [{"respond": {}}]}],
            "default": [{"respond": response}]
        }),
    );
    app.save_provider_program(
        crate::agent::ProviderKind::Codex,
        crate::agent::ProviderProgram {
            enabled: true,
            executable_path: Some(executable.to_string_lossy().into_owned()),
        },
    )
    .unwrap();
    for switch in [
        crate::agent::SessionSwitch::McpServersEnabled,
        crate::agent::SessionSwitch::PluginsEnabled,
    ] {
        app.save_session_switch(switch, false).unwrap();
    }

    let catalog = app
        .discover_skills(
            &fixture.owner(),
            Some(crate::agent::ProviderKind::Codex),
            &Cancellation::new(),
        )
        .unwrap();
    let listed: Vec<_> = catalog
        .skills
        .iter()
        .map(|skill| (skill.name.as_str(), skill.origin.as_str(), skill.is_project))
        .collect();
    assert_eq!(
        listed,
        [("exports", "Product", true), ("review", "Personal", false)],
        "{:?}",
        catalog.diagnostics
    );
    let body = format!("Use {} for this.", catalog.skills[0].mention);
    let codex = Some(crate::agent::ProviderKind::Codex);
    assert_eq!(
        app.prepare_skill_mentions(&fixture.owner(), codex, &body, &Cancellation::new())
            .unwrap(),
        body
    );
    // A typed name of a Codex skill is pinned like the chosen one.
    assert_eq!(
        app.prepare_skill_mentions(
            &fixture.owner(),
            codex,
            "Use $exports for this.",
            &Cancellation::new()
        )
        .unwrap(),
        body
    );
    std::fs::write(root.join(".agents/skills/exports/SKILL.md"), "changed").unwrap();
    assert!(
        app.prepare_skill_mentions(&fixture.owner(), codex, &body, &Cancellation::new())
            .is_err()
    );
}

#[test]
fn a_project_composer_offers_every_mode_and_judges_the_provider_at_the_repository_root() {
    use crate::conversations::ComposerPreferences;
    let fixture = ProjectRepository::new(crate::ProjectTrust::Trusted);
    let app = fixture.app();
    let draft = fixture.draft("What should we specify first?");

    // A new project discussion goes to your agent (SPEC-020 D3), never queued; its turn
    // makes requested changes directly in its selected project.
    let state = app.composer_state_for_draft(&draft.id).unwrap();
    assert_eq!(state.to, ComposerRecipient::OwnAgent);
    assert_eq!(state.agent_mode_unavailable, None);
    assert!(!state.next_submission_queued);
    assert_eq!(state.waiting_job_id, None);

    // Your agent needs the provider, judged as for a specification's discussion.
    let preferences = ComposerPreferences {
        to: ComposerRecipient::OwnAgent,
        model: None,
        mode: None,
        commands_allowed: false,
        app_screenshots_allowed: false,
    };
    app.save_composer_preferences(&draft.id, preferences)
        .unwrap();
    assert_eq!(
        app.composer_state_for_draft(&draft.id)
            .unwrap()
            .send_unavailable,
        Some(SendUnavailableReason::ProviderNotConfigured)
    );
    fixture.configure_fake();
    assert_eq!(
        app.composer_state_for_draft(&draft.id)
            .unwrap()
            .send_unavailable,
        None
    );

    // Once posted, the discussion's composer answers the same way.
    let comment = fixture.draft("A first note");
    let receipt = app
        .submit_and_act(submit(&comment, ComposerRecipient::Chat, false))
        .unwrap();
    let state = app.composer_state(&receipt.conversation_id).unwrap();
    assert_eq!(state.agent_mode_unavailable, None);
    assert_eq!(state.send_unavailable, None);

    // Never queued: a project has no editing queue.
    let state = app.composer_state_for_draft(&draft.id).unwrap();
    assert_eq!(state.to, ComposerRecipient::OwnAgent);
    assert!(!state.next_submission_queued);
    assert_eq!(state.send_unavailable, None);
}

/// Direct root turns use the selected nested project, not its enclosing repository. Creation
/// follows ordinary catalog discovery and never changes the discussion's owner.
#[test]
fn direct_project_turns_edit_create_and_delete_without_creation_review() {
    let fixture = ProjectRepository::new(crate::ProjectTrust::Trusted);
    fixture.configure_fake();
    let app = fixture.app();
    let project = fixture.base.join("repo/product");
    app.save_agent_instructions("Use British spelling.".into())
        .unwrap();
    std::fs::create_dir_all(project.join("obsolete/nested")).unwrap();
    std::fs::write(project.join("obsolete/nested/file.txt"), "old").unwrap();
    std::fs::write(fixture.base.join("repo/outside.md"), "outside").unwrap();
    let draft = fixture.draft("Create a specification and remove the obsolete folder");
    let receipt = app
        .submit_and_act(submit(&draft, ComposerRecipient::OwnAgent, false))
        .unwrap();
    let id = started_run(&receipt.action);
    let waiting = await_run(app, &id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let script = serde_json::json!({"write":[
        {"path":"notes.md", "text":"Updated directly\n"},
        {"path":".specs/SPEC-folder-name/requirements.md", "text":"# A completely different heading\n"},
        {"path":".specs/SPEC-folder-name/design.md", "text":"# Design\n"}
    ], "delete":["obsolete"], "answer":"Created the specification and removed the obsolete folder."});
    answer_with(app, &waiting, &script.to_string());
    let completed = await_run(app, &id, |run| !run.status.is_active());
    assert_eq!(
        completed.status,
        AgentRunStatus::Completed,
        "{:?}",
        completed.error
    );
    assert_eq!(
        std::fs::read_to_string(project.join("notes.md")).unwrap(),
        "Updated directly\n"
    );
    assert!(!project.join("obsolete").exists());
    assert_eq!(
        std::fs::read_to_string(fixture.base.join("repo/outside.md")).unwrap(),
        "outside"
    );
    assert!(
        app.list_creation_proposals(&receipt.conversation_id)
            .unwrap()
            .is_empty()
    );
    assert!(app.agent_run_proposal(&id).unwrap().is_none());
    assert_eq!(
        app.read_conversation(&receipt.conversation_id)
            .unwrap()
            .owner()
            .unwrap(),
        fixture.owner()
    );
    let catalog = app.refresh_project(&fixture.project_id).unwrap();
    let spec = catalog.projects[0]
        .specifications
        .iter()
        .find(|spec| spec.relative_path == ".specs/SPEC-folder-name")
        .unwrap();
    assert_eq!(spec.title, "SPEC-folder-name");
    app.rename_specification(&spec.id, "My manual name")
        .unwrap();
    assert_eq!(
        app.refresh_project(&fixture.project_id).unwrap().projects[0].specifications[0].title,
        "My manual name"
    );
    let manifest: String = app
        .core
        .reads()
        .unwrap()
        .query_row(
            "SELECT manifest FROM agent_captures WHERE run_id=?1",
            [&id],
            |row| row.get(0),
        )
        .unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    assert_eq!(
        manifest["project"]["write_directory"],
        serde_json::json!(crate::platform::canonicalize(&project).unwrap())
    );
    assert!(
        manifest["rendered_prompt"]
            .as_str()
            .unwrap()
            .starts_with("Use British spelling.\n\n")
    );
    assert!(
        !fixture
            .base
            .join("state/agent-workspaces")
            .join(&completed.context_id)
            .join("new-specification")
            .exists()
    );
}

#[test]
fn direct_project_ask_does_not_apply_a_requested_edit_script() {
    let fixture = ProjectRepository::new(crate::ProjectTrust::Trusted);
    fixture.configure_fake();
    let app = fixture.app();
    let draft = fixture.draft("/ask What would you change?");
    let receipt = app
        .submit_and_act(submit(&draft, ComposerRecipient::OwnAgent, true))
        .unwrap();
    let id = started_run(&receipt.action);
    let waiting = await_run(app, &id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    answer_with(app, &waiting, &serde_json::json!({"write":[{"path":"notes.md","text":"Should not be written"}],"delete":["notes.md"],"answer":"I would revise the notes."}).to_string());
    let completed = await_run(app, &id, |run| !run.status.is_active());
    assert_eq!(completed.status, AgentRunStatus::Completed);
    assert_eq!(
        std::fs::read_to_string(fixture.base.join("repo/product/notes.md")).unwrap(),
        "# Notes\n"
    );
    assert!(
        app.list_creation_proposals(&receipt.conversation_id)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn direct_project_edits_remain_discoverable_after_an_empty_reply_fails_the_run() {
    let fixture = ProjectRepository::new(crate::ProjectTrust::Trusted);
    fixture.configure_fake();
    let app = fixture.app();
    let receipt = app
        .submit_and_act(submit(
            &fixture.draft("Create a specification"),
            ComposerRecipient::OwnAgent,
            false,
        ))
        .unwrap();
    let id = started_run(&receipt.action);
    let waiting = await_run(app, &id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    answer_with(app, &waiting, &serde_json::json!({"write":[{"path":".specs/Created/requirements.md","text":"# Requirements\n"}], "answer":""}).to_string());
    let failed = await_run(app, &id, |run| !run.status.is_active());
    assert_eq!(failed.status, AgentRunStatus::Failed);
    assert!(failed.error.is_some());
    let catalog = app.refresh_project(&fixture.project_id).unwrap();
    assert_eq!(catalog.projects[0].specifications[0].title, "Created");
    assert!(
        app.list_creation_proposals(&receipt.conversation_id)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn direct_project_deletion_keeps_a_running_workers_private_copy_proposal() {
    concurrent_project_deletion(ConcurrentTurn::PrivateWorker);
}

#[test]
fn direct_project_deletion_leaves_no_undo_for_an_in_place_turn() {
    concurrent_project_deletion(ConcurrentTurn::InPlace);
}

#[test]
fn direct_project_replacement_preserves_the_new_folder_without_crediting_the_in_place_turn() {
    concurrent_project_deletion(ConcurrentTurn::ReplacedFolder);
}

#[derive(Clone, Copy)]
enum ConcurrentTurn {
    PrivateWorker,
    InPlace,
    ReplacedFolder,
}

/// The same project deletion while a specification's turn is running. The worker owns its
/// private evidence. An in-place turn's baseline belongs only to the original folder.
fn concurrent_project_deletion(turn: ConcurrentTurn) {
    let fixture = ProjectRepository::new(crate::ProjectTrust::Trusted);
    fixture.configure_fake();
    let app = fixture.app();
    let folder = fixture.base.join("repo/product/.specs/Concurrent");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("requirements.md"), "# Before\n").unwrap();
    let spec = app.open_specification(folder.to_str().unwrap()).unwrap();
    app.refresh_project(&fixture.project_id).unwrap();
    if matches!(turn, ConcurrentTurn::PrivateWorker) {
        let activity = app.editing_activity(&spec.id).unwrap();
        app.select_editing_mode(
            &spec.id,
            scheduling::EditingMode::SingleWorker,
            activity.revision,
        )
        .unwrap();
    }
    let draft = app
        .start_chat_draft(
            &DiscussionOwner::specification(&spec.id),
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "", "Revise requirements")
        .unwrap();
    let spec_receipt = app
        .submit_and_act(submit(&draft, ComposerRecipient::OwnAgent, false))
        .unwrap();
    let spec_id = match (&spec_receipt.action, turn) {
        (SubmitAction::Queued { job_id, .. }, ConcurrentTurn::PrivateWorker) => job_id.clone(),
        (action, _) => started_run(action),
    };
    let spec_waiting = await_run(app, &spec_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    if !matches!(turn, ConcurrentTurn::PrivateWorker) {
        // The write happened under the original identity before the project deleted it.
        std::fs::write(
            folder.join("requirements.md"),
            "# Written during the turn\n",
        )
        .unwrap();
    }
    // Create this directory before deletion, so the filesystem cannot reuse the old identity.
    let replacement = fixture.base.join("replacement");
    if matches!(turn, ConcurrentTurn::ReplacedFolder) {
        std::fs::create_dir(&replacement).unwrap();
        std::fs::write(replacement.join("requirements.md"), "# New specification\n").unwrap();
    }
    let root_receipt = app
        .submit_and_act(submit(
            &fixture.draft("Delete the Concurrent specification"),
            ComposerRecipient::OwnAgent,
            false,
        ))
        .unwrap();
    let root_id = started_run(&root_receipt.action);
    let root_waiting = await_run(app, &root_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    answer_with(
        app,
        &root_waiting,
        &serde_json::json!({"delete":[".specs/Concurrent"],"answer":"Deleted Concurrent."})
            .to_string(),
    );
    assert_eq!(
        await_run(app, &root_id, |run| !run.status.is_active()).status,
        AgentRunStatus::Completed
    );
    let catalog = app.refresh_project(&fixture.project_id).unwrap();
    assert!(
        !catalog.projects[0]
            .specifications
            .iter()
            .find(|row| row.id == spec.id)
            .unwrap()
            .available
    );
    if !matches!(turn, ConcurrentTurn::PrivateWorker) {
        if matches!(turn, ConcurrentTurn::ReplacedFolder) {
            std::fs::rename(&replacement, &folder).unwrap();
        }
        answer_with(app, &spec_waiting, r#"{"answer":"Finished."}"#);
        let settled = await_run(app, &spec_id, |run| {
            !run.status.is_active()
                && run
                    .error
                    .as_deref()
                    .is_some_and(|message| message.contains("cannot be undone here"))
        });
        assert_eq!(settled.status, AgentRunStatus::Completed);
        assert!(app.agent_run_proposal(&spec_id).unwrap().is_none());
        assert!(
            app.list_proposals(&spec_receipt.conversation_id, 0)
                .unwrap()
                .is_empty()
        );
        if matches!(turn, ConcurrentTurn::ReplacedFolder) {
            assert_eq!(
                std::fs::read(folder.join("requirements.md")).unwrap(),
                b"# New specification\n"
            );
        } else {
            assert!(!folder.exists());
        }
        return;
    }
    answer_with(app, &spec_waiting, &serde_json::json!({"write":[{"path":"requirements.md","text":"# Proposed revision\n"}],"answer":"Prepared a revision."}).to_string());
    let completed = await_run(app, &spec_id, |run| !run.status.is_active());
    assert_eq!(
        completed.status,
        AgentRunStatus::Completed,
        "{:?}",
        completed.error
    );
    let proposal = app
        .agent_run_proposal(&spec_id)
        .unwrap()
        .expect("private-copy proposal retained");
    let (_, entries) = app.proposal_entries(&proposal.proposal_id).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        crate::review::captured_object(
            app.core.directory(),
            entries[0].after_digest.as_deref().unwrap()
        )
        .unwrap(),
        b"# Proposed revision\n"
    );
    assert!(
        app.accept_proposal(
            &proposal.proposal_id,
            &proposal.group_digest,
            &proposal.base_revision
        )
        .is_err()
    );
    assert!(!folder.exists());
    assert_eq!(
        app.list_proposals(&spec_receipt.conversation_id, 0)
            .unwrap()
            .len(),
        1
    );
}

/// `/design` in a project chat freezes the project's design guide, so the turn writes a new
/// specification with its screens and canvas; the message keeps its visible command.
#[test]
fn a_project_design_command_receives_the_guide_that_creates_its_specification() {
    let fixture = ProjectRepository::new(crate::ProjectTrust::Trusted);
    fixture.configure_fake();
    let app = fixture.app();
    let body = "/design A checkout flow with payment failure and retry";
    let draft = fixture.draft(body);
    let receipt = app
        .submit_and_act(submit(&draft, ComposerRecipient::OwnAgent, false))
        .unwrap();
    let id = started_run(&receipt.action);
    await_run(app, &id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let manifest: String = app
        .core
        .reads()
        .unwrap()
        .query_row(
            "SELECT manifest FROM agent_captures WHERE run_id=?1",
            [&id],
            |row| row.get(0),
        )
        .unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    assert_eq!(manifest["design_request"]["project"], true);
    assert_eq!(manifest["design_request"]["action"], "NewScreen");
    assert_eq!(
        app.latest_human_message(&receipt.conversation_id)
            .unwrap()
            .unwrap()
            .body,
        body
    );
    app.stop_agent(&id).unwrap();
    await_run(app, &id, |run| !run.status.is_active());
}
