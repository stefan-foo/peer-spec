//! Project trust (D39, SCN-259): an untrusted project stays readable, but agent runs,
//! refinement and network Git are refused before any provider or Git process starts.
use peer_spec_core::{
    Cancellation, OperationId, ProjectTrust, Workbench, WorkbenchError,
    agent::{AgentActionIntent, AgentConfiguration, AgentRunStatus, SubmitRequest},
    conversations::{ComposerRecipient, DiscussionOwner},
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// A project folder with one specification and a disposable data directory.
struct Fixture {
    root: PathBuf,
    state: PathBuf,
    app: Option<Workbench>,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("peer-trust-{}", id()));
        std::fs::create_dir_all(root.join("project/specs/Review")).unwrap();
        std::fs::write(
            root.join("project/specs/Review/README.md"),
            "# Review\n\nReadable while untrusted.\n",
        )
        .unwrap();
        let initialized = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(root.join("project"))
            .status()
            .unwrap();
        assert!(initialized.success());
        let state = root.join("state");
        let app = Workbench::new(state.to_str().unwrap()).unwrap();
        Self {
            root,
            state,
            app: Some(app),
        }
    }
    fn app(&self) -> &Workbench {
        self.app.as_ref().unwrap()
    }
    /// A configuration whose executable does not exist: a provider start would fail visibly.
    fn inject_configuration(&self) {
        let db = rusqlite::Connection::open(self.state.join("workbench.sqlite")).unwrap();
        db.execute(
            "INSERT INTO agent_settings(id,configuration) VALUES(1,?1)",
            [serde_json::to_string(&AgentConfiguration {
                executable_path: "/missing/codex".into(),
                model: peer_spec_core::agent::ModelRef::codex("gpt-6-astra"),
                reasoning_effort: "low".into(),
                mcp_servers_enabled: true,
                plugins_enabled: true,
                skills_enabled: true,
                debug_diagnostics: false,
            })
            .unwrap()],
        )
        .unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(app) = &self.app {
            let _ = app.stop_all_agents();
        }
        self.app = None;
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[test]
fn an_untrusted_project_is_readable_but_refuses_agents_and_fetch_until_trusted() {
    let f = Fixture::new();
    f.inject_configuration();
    let added = f
        .app()
        .add_project(
            f.root.join("project").to_str().unwrap(),
            "Project",
            ProjectTrust::Untrusted,
        )
        .unwrap();
    let project = &added.catalog.projects[0];
    assert_eq!(project.trust, ProjectTrust::Untrusted);
    let specification_id = project.specifications[0].id.clone();

    // Reading and passive Git inspection stay available.
    let document = f
        .app()
        .read_document(&specification_id, "README.md")
        .unwrap();
    assert!(document.source.contains("Readable while untrusted."));
    assert!(
        f.app()
            .repository_snapshot(&added.project_id, &Cancellation::new())
            .unwrap()
            .is_some()
    );

    // A posted message can be read, but asking an agent about it is refused before admission.
    let draft = f
        .app()
        .start_chat_draft(
            &peer_spec_core::conversations::DiscussionOwner::specification(&specification_id),
            &id(),
        )
        .unwrap();
    let draft = f
        .app()
        .save_draft(&draft.id, draft.revision, "Question", "Is this ready?")
        .unwrap();
    let conversation_id = f
        .app()
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap()
        .conversation_id;
    let trigger = f
        .app()
        .latest_human_message(&conversation_id)
        .unwrap()
        .unwrap();
    let ask = |run_id: &str| {
        f.app().begin_agent_action(
            &conversation_id,
            run_id,
            1,
            &trigger.id,
            AgentActionIntent::Answer,
            None,
        )
    };
    let refused = ask(&id()).unwrap_err();
    assert_eq!(refused.code(), "project_not_trusted");
    assert!(refused.to_string().contains("Trust project"), "{refused}");
    // Request edit goes to the editing queue, which accepts no job either.
    assert!(matches!(
        f.app().begin_agent_action(
            &conversation_id,
            &id(),
            1,
            &trigger.id,
            AgentActionIntent::RequestEdit,
            None,
        ),
        Err(WorkbenchError::ProjectNotTrusted(_))
    ));
    assert!(
        f.app()
            .list_agent_runs(&conversation_id)
            .unwrap()
            .is_empty()
    );

    assert!(matches!(
        f.app().refine_prompt(
            &DiscussionOwner::specification(&specification_id),
            "Tighten this",
            &Cancellation::new()
        ),
        Err(WorkbenchError::ProjectNotTrusted(_))
    ));
    // Skill discovery starts Codex in the project, so it is refused too.
    assert!(matches!(
        f.app().discover_skills(
            &DiscussionOwner::specification(&specification_id),
            &Cancellation::new()
        ),
        Err(WorkbenchError::ProjectNotTrusted(_))
    ));

    // SCN-273: a project discussion's Ask runs from the repository root, so an untrusted project
    // refuses it before any provider starts; nothing is posted and no run exists. Its skill
    // discovery is refused the same way.
    let project_owner = DiscussionOwner::project(&added.project_id);
    let project_draft = f.app().start_chat_draft(&project_owner, &id()).unwrap();
    let project_draft = f
        .app()
        .save_draft(
            &project_draft.id,
            project_draft.revision,
            "",
            "What should we specify next?",
        )
        .unwrap();
    let refused = f
        .app()
        .submit_and_act(SubmitRequest {
            draft_id: project_draft.id.clone(),
            draft_revision: project_draft.revision,
            submission_id: id(),
            content_digest: "fixture-digest".into(),
            to: ComposerRecipient::OwnAgent,
            answer_only: true,
            choice: None,
            refinement_id: None,
        })
        .unwrap_err();
    assert!(
        matches!(refused, WorkbenchError::ProjectNotTrusted(_)),
        "{refused:?}"
    );
    assert_eq!(
        f.app()
            .read_draft(&project_draft.id)
            .unwrap()
            .conversation_id,
        None
    );
    assert!(matches!(
        f.app()
            .discover_skills(&project_owner, &Cancellation::new()),
        Err(WorkbenchError::ProjectNotTrusted(_))
    ));
    // Refine in a project discussion starts Codex at the repository root (SPEC-014 T5).
    assert!(matches!(
        f.app()
            .refine_prompt(&project_owner, "Tighten this", &Cancellation::new()),
        Err(WorkbenchError::ProjectNotTrusted(_))
    ));
    assert!(matches!(
        f.app().fetch_repository_branches(
            &added.project_id,
            &OperationId::new(id()).unwrap(),
            &Cancellation::new()
        ),
        Err(WorkbenchError::ProjectNotTrusted(_))
    ));

    // Trusting the project from its menu admits the same request; the run then fails only because
    // the configured executable is missing.
    let catalog = f
        .app()
        .set_project_trust(&added.project_id, ProjectTrust::Trusted)
        .unwrap();
    assert_eq!(catalog.projects[0].trust, ProjectTrust::Trusted);
    let run = ask(&id()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    let run = loop {
        let current = f.app().agent_run(&run.run_id).unwrap();
        if !current.status.is_active() {
            break current;
        }
        assert!(Instant::now() < deadline, "the run did not settle");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(run.status, AgentRunStatus::Failed);
}

#[test]
fn reopening_a_project_applies_the_new_trust_answer() {
    let f = Fixture::new();
    let path = f.root.join("project");
    let added = f
        .app()
        .add_project(path.to_str().unwrap(), "Project", ProjectTrust::Trusted)
        .unwrap();
    f.app()
        .remove_project(
            &added.project_id,
            added.catalog.projects[0].catalog_generation,
        )
        .unwrap();
    let reopened = f
        .app()
        .add_project(path.to_str().unwrap(), "Project", ProjectTrust::Untrusted)
        .unwrap();
    assert_eq!(reopened.project_id, added.project_id);
    assert_eq!(reopened.catalog.projects[0].trust, ProjectTrust::Untrusted);
}
