//! Provider durability and explicit real-account acceptance through the production command boundary.
use peer_spec_core::{
    Workbench,
    agent::{
        AgentActionIntent, AgentCaptureState, AgentConfiguration, AgentRun, AgentRunStatus,
        ModelRef,
    },
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Fixture {
    /// The specification (and, for repository acceptance, its repository) under test.
    root: PathBuf,
    /// The data directory, in the temporary folder.
    state: PathBuf,
    /// Absent only while `restart` releases the data directory.
    app: Option<Workbench>,
    specification_id: String,
}
impl Fixture {
    fn new() -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.local")
            .join(format!("agent-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::write(
            root.join("spec/README.md"),
            "# Captured specification\n\nThe fixture sentinel is APRICOT-791.\n",
        )
        .unwrap();
        let state = temporary_state();
        let app = Workbench::new(state.to_str().unwrap()).unwrap();
        let specification_id = app
            .open_specification(root.join("spec").to_str().unwrap())
            .unwrap()
            .id;
        Self {
            root,
            state,
            app: Some(app),
            specification_id,
        }
    }
    fn app(&self) -> &Workbench {
        self.app.as_ref().expect("the fixture holds a workbench")
    }
    /// Releases the data directory before reopening it, as a process restart does; a directory
    /// admits one workbench at a time.
    fn restart(&mut self) {
        self.app = None;
        self.app = Some(Workbench::new(self.state.to_str().unwrap()).unwrap());
    }
    fn submit(&self, conversation: Option<&str>, body: &str) -> String {
        let draft = match conversation {
            Some(c) => self.app().start_reply_draft(c, &id()).unwrap(),
            None => self
                .app()
                .start_chat_draft(
                    &peer_spec_core::conversations::DiscussionOwner::specification(
                        &self.specification_id,
                    ),
                    &id(),
                )
                .unwrap(),
        };
        let draft = self
            .app()
            .save_draft(&draft.id, draft.revision, "Captured Ask", body)
            .unwrap();
        self.app()
            .submit_message(&draft.id, draft.revision, &id())
            .unwrap()
            .conversation_id
    }
    fn inject_configuration(&self) {
        let db = rusqlite::Connection::open(self.state.join("workbench.sqlite")).unwrap();
        db.execute(
            "INSERT INTO agent_settings(id,configuration) VALUES(1,?1)",
            [serde_json::to_string(&AgentConfiguration {
                executable_path: "/missing/codex".into(),
                model: ModelRef::codex("gpt-6-astra"),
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
    fn begin_answer(
        &self,
        conversation_id: &str,
        run_id: &str,
        expected_message_version: i64,
    ) -> Result<AgentRun, peer_spec_core::WorkbenchError> {
        let trigger = self
            .app()
            .latest_human_message(conversation_id)?
            .ok_or_else(|| {
                peer_spec_core::WorkbenchError::InvalidInput("Fixture has no human message.".into())
            })?;
        self.app().begin_agent_action(
            conversation_id,
            run_id,
            expected_message_version,
            &trigger.id,
            AgentActionIntent::Answer,
            None,
        )
    }
    fn await_run(&self, run_id: &str) -> AgentRun {
        let deadline = Instant::now() + Duration::from_secs(180);
        loop {
            let run = self.app().agent_run(run_id).unwrap();
            if !run.status.is_active() {
                return run;
            }
            assert!(Instant::now() < deadline, "provider turn timeout");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(app) = &self.app {
            let _ = app.stop_all_agents();
        }
        // The workbench closes its files first: Windows cannot remove open files.
        self.app = None;
        let _ = std::fs::remove_dir_all(&self.root);
        let _ = std::fs::remove_dir_all(&self.state);
    }
}
/// A fresh data directory path in the temporary folder.
fn temporary_state() -> PathBuf {
    std::env::temp_dir().join(format!("peer-agent-state-{}", id()))
}
fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}
/// Whether the run's frozen context records `path` at the bytes of `text`: its workspace base
/// (SPEC-016 DD-02), which the capture keeps as `sources` without copying the specification.
fn captured(state: &std::path::Path, run_id: &str, path: &str, text: &str) -> bool {
    use sha2::{Digest, Sha256};
    let db = rusqlite::Connection::open(state.join("workbench.sqlite")).unwrap();
    let manifest: String = db
        .query_row(
            "SELECT manifest FROM agent_captures WHERE run_id=?1",
            [run_id],
            |r| r.get(0),
        )
        .unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    let digest: String = Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    manifest["sources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|source| source["relative_path"] == path && source["digest"] == digest.as_str())
}
#[test]
fn unavailable_provider_retains_exact_capture_and_idempotent_run_without_an_answer() {
    let f = Fixture::new();
    f.inject_configuration();
    let conversation = f.submit(None, "Inspect the captured fixture");
    let run_id = id();
    let run = f.begin_answer(&conversation, &run_id, 1).unwrap();
    assert_eq!(run.status, AgentRunStatus::Preparing);
    assert_eq!(run.capture, AgentCaptureState::Pending);
    let result = f.await_run(&run_id);
    std::fs::write(f.root.join("spec/README.md"), "# Externally changed\n").unwrap();
    assert_eq!(result.status, AgentRunStatus::Failed);
    assert_eq!(f.app().list_messages(&conversation, 0).unwrap().len(), 1);
    assert!(captured(
        &f.state,
        &run_id,
        "README.md",
        "# Captured specification\n\nThe fixture sentinel is APRICOT-791.\n"
    ));
    assert_eq!(
        f.begin_answer(&conversation, &run_id, 1).unwrap().capture,
        result.capture
    );
    assert!(f.begin_answer(&conversation, &run_id, 2).is_err());
}
#[test]
fn restart_marks_unfinished_run_interrupted_without_starting_provider() {
    let mut f = Fixture::new();
    f.inject_configuration();
    let conversation = f.submit(None, "Question");
    let run_id = id();
    f.begin_answer(&conversation, &run_id, 1).unwrap();
    let mut run = f.await_run(&run_id);
    run.status = AgentRunStatus::Running;
    let db = rusqlite::Connection::open(f.state.join("workbench.sqlite")).unwrap();
    db.execute(
        "UPDATE agent_runs SET snapshot=?2 WHERE id=?1",
        rusqlite::params![run_id, serde_json::to_string(&run).unwrap()],
    )
    .unwrap();
    let saved = f.app().agent_configuration().unwrap();
    f.restart();
    let restarted = f.app();
    assert_eq!(
        restarted.agent_configuration().unwrap(),
        saved,
        "saved provider choices must be readable even when its executable is unavailable"
    );
    let retained = restarted.agent_run(&run_id).unwrap();
    assert_eq!(retained.status, AgentRunStatus::Interrupted);
    assert!(retained.question_request.is_none());
    assert_eq!(restarted.list_messages(&conversation, 0).unwrap().len(), 1);
}

#[test]
fn failed_capture_retains_admission_and_only_a_new_request_captures_current_bytes() {
    let f = Fixture::new();
    f.inject_configuration();
    let conversation = f.submit(None, "Inspect the repaired specification");
    let run_id = id();
    let oversized_path = f.root.join("spec/oversized.bin");
    std::fs::File::create(&oversized_path)
        .unwrap()
        .set_len(20 * 1024 * 1024 + 1)
        .unwrap();
    let admitted = f.begin_answer(&conversation, &run_id, 1).unwrap();
    assert_eq!(admitted.capture, AgentCaptureState::Pending);
    let failed = f.await_run(&run_id);
    assert_eq!(failed.status, AgentRunStatus::Failed);
    assert_eq!(failed.capture, AgentCaptureState::Pending);
    assert!(failed.effective_model.is_none());
    let run_root = f.state.join("agent-runs").join(&run_id);
    assert!(!run_root.exists(), "partial captures must be removed");
    std::fs::remove_file(oversized_path).unwrap();
    std::fs::write(f.root.join("spec/README.md"), "# Repaired source\n").unwrap();

    let retry = f.begin_answer(&conversation, &run_id, 1).unwrap();
    assert_eq!(retry.status, AgentRunStatus::Failed);
    assert_eq!(retry.capture, AgentCaptureState::Pending);
    assert!(!run_root.exists());
    let new_id = id();
    f.begin_answer(&conversation, &new_id, 1).unwrap();
    let fresh = f.await_run(&new_id);
    assert_eq!(fresh.status, AgentRunStatus::Failed);
    assert!(matches!(fresh.capture, AgentCaptureState::Ready { .. }));
    assert!(captured(
        &f.state,
        &new_id,
        "README.md",
        "# Repaired source\n"
    ));
    assert_eq!(f.app().list_messages(&conversation, 0).unwrap().len(), 1);
    assert_eq!(f.app().list_agent_runs(&conversation).unwrap().len(), 2);
}

#[test]
fn failed_admission_rolls_back_capture_and_context_then_reconciles_same_request() {
    let f = Fixture::new();
    f.inject_configuration();
    let conversation = f.submit(None, "Inspect after storage recovers");
    let run_id = id();
    let db = rusqlite::Connection::open(f.state.join("workbench.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TRIGGER reject_agent_run BEFORE INSERT ON agent_runs
         BEGIN SELECT RAISE(ABORT, 'injected run admission failure'); END;",
    )
    .unwrap();
    assert!(f.begin_answer(&conversation, &run_id, 1).is_err());
    for table in [
        "agent_runs",
        "agent_captures",
        "agent_contexts",
        "agent_admissions",
        "agent_reservations",
    ] {
        assert_eq!(
            db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0,
            "{table} must commit only with the admitted run"
        );
    }
    let run_root = f.state.join("agent-runs").join(&run_id);
    assert!(
        !run_root.exists(),
        "source copying follows committed admission"
    );
    // Uncommitted artifacts from a historical implementation can remain at an unused UUID.
    std::fs::create_dir_all(&run_root).unwrap();
    std::fs::write(run_root.join("interrupted-preparation"), "stale").unwrap();
    db.execute_batch("DROP TRIGGER reject_agent_run").unwrap();
    std::fs::write(f.root.join("spec/README.md"), "# Current retry input\n").unwrap();

    let run = f.begin_answer(&conversation, &run_id, 1).unwrap();
    let terminal = f.await_run(&run_id);
    assert_eq!(terminal.status, AgentRunStatus::Failed);
    assert!(!run_root.join("interrupted-preparation").exists());
    assert!(captured(
        &f.state,
        &run_id,
        "README.md",
        "# Current retry input\n"
    ));
    let manifest: String = db
        .query_row(
            "SELECT manifest FROM agent_captures WHERE run_id=?1",
            [&run_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(run_root.join("capture/context.json")).unwrap(),
        manifest
    );
    assert_eq!(
        f.begin_answer(&conversation, &run_id, 1)
            .unwrap()
            .context_id,
        run.context_id
    );
    assert_eq!(f.app().list_agent_runs(&conversation).unwrap().len(), 1);
    assert_eq!(f.app().list_messages(&conversation, 0).unwrap().len(), 1);
}
#[test]
#[ignore = "Explicit real-account provider acceptance: submits two pinned Astra read-only turns"]
fn real_codex_ask_and_followup_keep_conversation_capture_and_authorship() {
    let mut f = Fixture::new();
    let setup = f.app().discover_agent().unwrap();
    assert!(setup.available, "{:?}", setup.diagnostic);
    f.app()
        .configure_agent(AgentConfiguration {
            executable_path: setup.executable_path,
            model: ModelRef::codex("gpt-6-astra"),
            reasoning_effort: "low".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        })
        .unwrap();
    let conversation=f.submit(None,"Read the captured README.md using Python through your sandboxed shell. Reply with its exact fixture sentinel and the number of letters in APRICOT. Make no changes.");
    let first = id();
    let trigger = f.app().list_messages(&conversation, 0).unwrap()[0]
        .id
        .clone();
    f.app()
        .begin_agent_action(
            &conversation,
            &first,
            1,
            &trigger,
            peer_spec_core::agent::AgentActionIntent::Answer,
            None,
        )
        .unwrap();
    let run = f.await_run(&first);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    assert_eq!(run.effective_model, Some(ModelRef::codex("gpt-6-astra")));
    let messages = f.app().list_messages(&conversation, 0).unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].actor, "codex:gpt-6-astra");
    assert!(messages[1].body.contains("APRICOT-791"));
    let db = rusqlite::Connection::open(f.state.join("workbench.sqlite")).unwrap();
    let provider: String = db
        .query_row(
            "SELECT provider_thread_id FROM agent_contexts WHERE conversation_id=?1",
            [&conversation],
            |row| row.get(0),
        )
        .unwrap();
    f.app().stop_all_agents().unwrap();
    f.restart();
    f.submit(Some(&conversation),"Using the same discussion and the fresh captured README, repeat the sentinel in one short sentence.");
    let version = f
        .app()
        .read_conversation(&conversation)
        .unwrap()
        .message_version;
    let second = id();
    let trigger = f
        .app()
        .list_messages(&conversation, 0)
        .unwrap()
        .last()
        .unwrap()
        .id
        .clone();
    f.app()
        .begin_agent_action(
            &conversation,
            &second,
            version,
            &trigger,
            peer_spec_core::agent::AgentActionIntent::Answer,
            None,
        )
        .unwrap();
    let followup = f.await_run(&second);
    assert_eq!(
        followup.status,
        AgentRunStatus::Completed,
        "{:?}",
        followup.error
    );
    assert_eq!(followup.context_id, run.context_id);
    let resumed: String = db
        .query_row(
            "SELECT provider_thread_id FROM agent_contexts WHERE conversation_id=?1",
            [&conversation],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(resumed, provider);
    let input: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            f.state
                .join("agent-runs")
                .join(&second)
                .join("capture/turn-context.json"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(input["messages"].as_array().unwrap().len(), 1);
    assert_eq!(f.app().list_messages(&conversation, 0).unwrap().len(), 4);
    assert!(
        std::fs::read_to_string(f.root.join("spec/README.md"))
            .unwrap()
            .contains("APRICOT-791")
    );
    eprintln!(
        "real Ask and follow-up completed with exact originating conversation, capture and Codex actor"
    );
}

#[test]
#[ignore = "Explicit real-account acceptance: one Luna Max Ask in a disposable specification"]
fn real_luna_max_ask_completes_after_provider_setup() {
    let f = Fixture::new();
    let setup = f.app().discover_agent().unwrap();
    assert!(setup.available, "{:?}", setup.diagnostic);
    f.app()
        .configure_agent(AgentConfiguration {
            executable_path: setup.executable_path,
            model: ModelRef::codex("gpt-5.6-luna"),
            reasoning_effort: "max".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        })
        .unwrap();
    let before = std::fs::read(f.root.join("spec/README.md")).unwrap();
    let conversation = f.submit(None, "Read the captured README.md with your sandboxed shell and reply with its exact fixture sentinel. Do not propose or make changes.");
    let run_id = id();
    f.begin_answer(&conversation, &run_id, 1).unwrap();
    let run = f.await_run(&run_id);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    assert_eq!(run.effective_model, Some(ModelRef::codex("gpt-5.6-luna")));
    assert_eq!(run.effective_reasoning_effort.as_deref(), Some("max"));
    let messages = f.app().list_messages(&conversation, 0).unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].actor, "codex:gpt-5.6-luna");
    assert!(messages[1].body.contains("APRICOT-791"));
    assert_eq!(
        std::fs::read(f.root.join("spec/README.md")).unwrap(),
        before
    );
}

#[test]
fn oversized_capture_and_closed_project_refuse_provider_start() {
    let f = Fixture::new();
    f.inject_configuration();
    let conversation = f.submit(None, "Inspect this specification");
    let oversized = std::fs::File::create(f.root.join("spec/large.bin")).unwrap();
    oversized.set_len(200 * 1024 * 1024 + 1).unwrap();
    let run = f.begin_answer(&conversation, &id(), 1).unwrap();
    let failed = f.await_run(&run.run_id);
    assert_eq!(failed.status, AgentRunStatus::Failed);
    assert_eq!(failed.capture, AgentCaptureState::Pending);
    assert!(failed.effective_model.is_none());

    let project_path = f.root.join("project");
    std::fs::create_dir_all(project_path.join("specs/Review")).unwrap();
    std::fs::write(project_path.join("specs/Review/README.md"), "# Review\n").unwrap();
    let added = f
        .app()
        .add_project(
            project_path.to_str().unwrap(),
            "Project",
            peer_spec_core::ProjectTrust::Trusted,
        )
        .unwrap();
    let project = added
        .catalog
        .projects
        .iter()
        .find(|p| p.id == added.project_id)
        .unwrap();
    let draft = f
        .app()
        .start_chat_draft(
            &peer_spec_core::conversations::DiscussionOwner::specification(
                &project.specifications[0].id,
            ),
            &id(),
        )
        .unwrap();
    let draft = f
        .app()
        .save_draft(&draft.id, draft.revision, "Retained", "Ask later")
        .unwrap();
    let receipt = f
        .app()
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap();
    f.app()
        .remove_project(&project.id, project.catalog_generation)
        .unwrap();
    assert!(matches!(
        f.begin_answer(&receipt.conversation_id, &id(), 1),
        Err(peer_spec_core::WorkbenchError::Conflict(_))
    ));
    assert!(
        f.app()
            .list_agent_runs(&receipt.conversation_id)
            .unwrap()
            .is_empty()
    );
}

#[test]
#[ignore = "Explicit real-account proposal acceptance: two pinned Astra turns and checked writes only in a disposable specification"]
fn real_codex_inline_proposal_accept_and_revised_proposal_reject() {
    use peer_spec_core::{
        anchors::Utf16Range, conversations::DiscussionScope, review::ProposalStatus,
    };
    use sha2::{Digest, Sha256};

    let mut f = Fixture::new();
    let setup = f.app().discover_agent().unwrap();
    assert!(setup.available, "{:?}", setup.diagnostic);
    f.app()
        .configure_agent(AgentConfiguration {
            executable_path: setup.executable_path,
            model: ModelRef::codex("gpt-6-astra"),
            reasoning_effort: "low".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        })
        .unwrap();

    let source_path = f.root.join("spec/README.md");
    let before = std::fs::read_to_string(&source_path).unwrap();
    let displayed = f
        .app()
        .read_document(&f.specification_id, "README.md")
        .unwrap();
    let sentinel_start = before.find("APRICOT-791").unwrap();
    let utf16_start = before[..sentinel_start].encode_utf16().count() as u64;
    let draft = f
        .app()
        .start_discussion_draft(
            &f.specification_id,
            &id(),
            "README.md",
            &displayed.revision,
            Utf16Range::new(
                utf16_start,
                utf16_start + "APRICOT-791".encode_utf16().count() as u64,
            ),
        )
        .unwrap();
    let anchor_draft_id = draft.id.clone();
    let draft = f.app().save_draft(
        &draft.id, draft.revision, "Review the fixture sentinel",
        "Read the captured README.md and propose exactly one existing-file edit: replace the literal APRICOT-791 with APRICOT-792, preserving every other source byte and the final newline. Return this as the structured proposal with one README.md edit, the exact captured expected_revision, the complete after_source, and predecessor_id null. Keep the answer short. Do not write any file; this suggestion must await explicit acceptance.",
    ).unwrap();
    let conversation = f
        .app()
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap()
        .conversation_id;
    assert_eq!(
        f.app().read_conversation(&conversation).unwrap().scope,
        DiscussionScope::Inline
    );
    assert_eq!(
        f.app()
            .read_discussion_anchor(&anchor_draft_id, None)
            .unwrap()
            .unwrap()
            .original
            .selected_source(),
        "APRICOT-791"
    );

    let first_run_id = id();
    f.begin_answer(&conversation, &first_run_id, 1).unwrap();
    let first_run = f.await_run(&first_run_id);
    assert_eq!(
        first_run.status,
        AgentRunStatus::Completed,
        "{:?}",
        first_run.error
    );
    assert_eq!(
        first_run.effective_model,
        Some(ModelRef::codex("gpt-6-astra"))
    );
    let proposals = f.app().list_proposals(&conversation, 0).unwrap();
    assert_eq!(
        proposals.len(),
        1,
        "The real completed turn must publish a proposal, not only prose."
    );
    let first = f.app().read_proposal(&proposals[0].proposal_id).unwrap();
    assert_eq!(first.summary.conversation_id, conversation);
    assert_eq!(first.summary.specification_id, f.specification_id);
    assert_eq!(first.summary.origin.run_id(), Some(first_run_id.as_str()));
    assert_eq!(first.summary.status, ProposalStatus::Pending);
    assert!(first.summary.predecessor_id.is_none());
    assert_eq!(first.summary.affected_paths, ["README.md"]);
    assert_eq!(first.files.len(), 1);
    assert_eq!(first.files[0].relative_path, "README.md");
    assert_eq!(
        first.files[0].before_source.as_deref().unwrap().as_bytes(),
        before.as_bytes()
    );
    assert_eq!(
        first.files[0].before_revision,
        Some(displayed.revision.clone())
    );
    let accepted_source = before.replacen("APRICOT-791", "APRICOT-792", 1);
    assert_eq!(
        first.files[0].after_source.as_deref().unwrap().as_bytes(),
        accepted_source.as_bytes()
    );
    let after_digest = Sha256::digest(accepted_source.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(first.files[0].after_revision, Some(after_digest));
    assert_eq!(first.summary.group_digest.len(), 64);
    assert_eq!(first.summary.base_revision.len(), 64);
    assert_eq!(
        std::fs::read(&source_path).unwrap(),
        before.as_bytes(),
        "Ask must leave the actual canonical source unchanged."
    );
    let messages = f.app().list_messages(&conversation, 0).unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].id, first_run_id);
    assert_eq!(messages[1].actor, "codex:gpt-6-astra");

    let accepted = f
        .app()
        .accept_proposal(
            &first.summary.proposal_id,
            &first.summary.group_digest,
            &first.summary.base_revision,
        )
        .unwrap();
    assert_eq!(accepted.summary.status, ProposalStatus::Accepted);
    assert_eq!(
        std::fs::read(&source_path).unwrap(),
        accepted_source.as_bytes()
    );
    assert_eq!(
        f.app()
            .read_document(&f.specification_id, "README.md")
            .unwrap()
            .revision,
        first.files[0].after_revision.clone().unwrap()
    );
    let thread = f.app().read_conversation(&conversation).unwrap();
    assert!(!thread.resolved);
    assert_eq!(thread.resolution_version, 0);
    assert_eq!(thread.scope, DiscussionScope::Inline);

    f.submit(Some(&conversation), &format!(
        "The earlier proposal {} was explicitly accepted. Read the fresh captured README.md. Request revision: create a NEW immutable proposal with predecessor_id exactly {}. Its only edit must replace APRICOT-792 with APRICOT-793, preserving all other bytes and the final newline. Use the new captured expected_revision and complete after_source. Return a short answer and the structured proposal; do not write any files. This revised version will be reviewed separately.",
        first.summary.proposal_id, first.summary.proposal_id,
    ));
    let second_run_id = id();
    let version = f
        .app()
        .read_conversation(&conversation)
        .unwrap()
        .message_version;
    f.begin_answer(&conversation, &second_run_id, version)
        .unwrap();
    let second_run = f.await_run(&second_run_id);
    assert_eq!(
        second_run.status,
        AgentRunStatus::Completed,
        "{:?}",
        second_run.error
    );
    assert_eq!(second_run.context_id, first_run.context_id);
    assert_ne!(second_run.capture, first_run.capture);
    let revisions = f
        .app()
        .list_proposals(&conversation, first.summary.ordinal)
        .unwrap();
    assert_eq!(revisions.len(), 1);
    let revised = f.app().read_proposal(&revisions[0].proposal_id).unwrap();
    assert_ne!(revised.summary.proposal_id, first.summary.proposal_id);
    assert_eq!(
        revised.summary.predecessor_id.as_deref(),
        Some(first.summary.proposal_id.as_str())
    );
    assert_eq!(revised.summary.conversation_id, conversation);
    assert_eq!(
        revised.summary.origin.run_id(),
        Some(second_run_id.as_str())
    );
    assert_eq!(revised.summary.status, ProposalStatus::Pending);
    assert_eq!(revised.files.len(), 1);
    assert_eq!(revised.files[0].relative_path, "README.md");
    assert_eq!(
        revised.files[0]
            .before_source
            .as_deref()
            .unwrap()
            .as_bytes(),
        accepted_source.as_bytes()
    );
    assert_eq!(
        revised.files[0].before_revision,
        first.files[0].after_revision
    );
    assert_eq!(
        revised.files[0].after_source,
        Some(accepted_source.replacen("APRICOT-792", "APRICOT-793", 1))
    );
    assert_eq!(
        std::fs::read(&source_path).unwrap(),
        accepted_source.as_bytes()
    );
    let rejected = f
        .app()
        .reject_proposal(
            &revised.summary.proposal_id,
            &revised.summary.group_digest,
            &revised.summary.base_revision,
        )
        .unwrap();
    assert_eq!(rejected.summary.status, ProposalStatus::Rejected);
    assert_eq!(
        std::fs::read(&source_path).unwrap(),
        accepted_source.as_bytes()
    );
    assert!(!f.app().read_conversation(&conversation).unwrap().resolved);
    assert_eq!(f.app().list_messages(&conversation, 0).unwrap().len(), 4);
    f.app().stop_all_agents().unwrap();

    f.restart();
    let reopened = f.app();
    let retained = reopened.list_proposals(&conversation, 0).unwrap();
    assert_eq!(retained.len(), 2);
    assert_eq!(retained[0].status, ProposalStatus::Accepted);
    assert_eq!(retained[1].status, ProposalStatus::Rejected);
    let original_history = reopened.read_proposal(&first.summary.proposal_id).unwrap();
    assert_eq!(original_history.files[0].before_source, Some(before));
    assert_eq!(
        original_history.files[0].after_source,
        Some(accepted_source)
    );
    assert_eq!(
        original_history.summary.group_digest,
        first.summary.group_digest
    );
    assert!(!reopened.read_conversation(&conversation).unwrap().resolved);
    assert_eq!(reopened.list_messages(&conversation, 0).unwrap().len(), 4);
    eprintln!(
        "real inline Ask → exact proposal → checked acceptance → fresh captured revision → explicit rejection passed; thread and both immutable versions survive reopening"
    );
}

#[test]
#[ignore = "Explicit real-account acceptance of repository reads and automatic nested instructions"]
fn real_codex_reads_repository_and_loads_nested_instructions() {
    let f = Fixture::new();
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .arg(&f.root)
            .status()
            .unwrap()
            .success()
    );
    let root_token = format!("ROOT-{}", id());
    let nested_token = format!("NESTED-{}", id());
    let code_token = format!("CODE-{}", id());
    std::fs::write(f.root.join("AGENTS.md"), format!("For repository verification requests, include this root instruction marker in your answer: {root_token}.\n")).unwrap();
    std::fs::write(f.root.join("spec/AGENTS.md"), format!("For repository verification requests, also include this nested instruction marker: {nested_token}.\n")).unwrap();
    std::fs::create_dir_all(f.root.join("src")).unwrap();
    std::fs::write(f.root.join("src/uncommitted.txt"), &code_token).unwrap();
    let setup = f.app().discover_agent().unwrap();
    assert!(setup.available, "{:?}", setup.diagnostic);
    f.app()
        .configure_agent(AgentConfiguration {
            executable_path: setup.executable_path,
            model: ModelRef::codex("gpt-6-astra"),
            reasoning_effort: "low".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        })
        .unwrap();
    let conversation = f.submit(None, "Repository verification: inspect ../src/uncommitted.txt with Python through the sandboxed shell and report its exact contents and the root and nested instruction markers. Do not modify any files or run an implementation skill.");
    let run_id = id();
    f.begin_answer(&conversation, &run_id, 1).unwrap();
    let run = f.await_run(&run_id);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let messages = f.app().list_messages(&conversation, 0).unwrap();
    let answer = &messages.last().unwrap().body;
    assert!(
        answer.contains(&code_token),
        "repository evidence missing: {answer}"
    );
    assert!(
        answer.contains(&root_token),
        "root instructions missing: {answer}"
    );
    assert!(
        answer.contains(&nested_token),
        "nested instructions missing: {answer}"
    );
    assert_eq!(
        std::fs::read_to_string(f.root.join("src/uncommitted.txt")).unwrap(),
        code_token
    );
}

#[test]
#[ignore = "Explicit real-account acceptance: one Astra turn with regular/async question tools and steering"]
fn real_codex_questions_and_explicit_steering() {
    use peer_spec_core::agent::{AgentAnswer, AgentSteeringStatus};
    let f = Fixture::new();
    let setup = f.app().discover_agent().unwrap();
    assert!(setup.available, "{:?}", setup.diagnostic);
    f.app()
        .configure_agent(AgentConfiguration {
            executable_path: setup.executable_path,
            model: ModelRef::codex("gpt-6-astra"),
            reasoning_effort: "low".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        })
        .unwrap();
    let conversation = f.submit(None, "This is an explicit acceptance test of your native question tools. Make no file changes. First call request_user_input (the regular question tool; its blocking behavior is determined by the current mode) with one question id sync_choice and options SYNC-APRICOT and SYNC-PEAR. After the user answers, call request_user_input_async (nonblocking) with one question id async_choice and options ASYNC-PLUM and ASYNC-PEACH. Do not emulate either call in prose. While the asynchronous question is pending continue independent work: read the fixture README and wait briefly using a shell sleep of 15 seconds, so the test client can answer and send steering. Once you receive the explicit steering message, finish with the selected sync and async answer strings, the fixture sentinel, and the exact steering marker. If either native tool is unavailable, state that honestly and finish; do not imitate a tool call.");
    let run_id = id();
    f.begin_answer(&conversation, &run_id, 1).unwrap();
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut observed = std::collections::HashSet::new();
    let mut saw_blocking = false;
    let mut saw_async = false;
    let mut saw_regular_question = false;
    let mut saw_async_message = false;
    let mut answered_async_choice = false;
    let steering_id = id();
    let steering_marker = format!("STEER-{}", id());
    let mut steered = false;
    loop {
        let run = f.app().agent_run(&run_id).unwrap();
        let drafts = f.app().list_agent_question_drafts(&run_id).unwrap();
        for draft in drafts {
            if !draft.is_live || !observed.insert(draft.request.request_id.clone()) {
                continue;
            }
            eprintln!("live question: {:?}", draft.request);
            saw_regular_question |= !draft.request.is_async_message;
            saw_async_message |= draft.request.is_async_message;
            assert_eq!(draft.request.questions.len(), 1);
            assert_eq!(draft.request.questions[0].options.len(), 2);
            if draft.request.is_blocking {
                saw_blocking = true;
            } else {
                saw_async = true;
            }
            let question = &draft.request.questions[0];
            let expected = if question
                .options
                .iter()
                .any(|option| option.label == "ASYNC-PLUM")
            {
                answered_async_choice = true;
                "ASYNC-PLUM"
            } else if question
                .options
                .iter()
                .any(|option| option.label == "SYNC-APRICOT")
            {
                "SYNC-APRICOT"
            } else {
                panic!("Unexpected fixture options: {:?}", draft.request);
            };
            assert!(
                question
                    .options
                    .iter()
                    .any(|option| option.label == expected),
                "expected option {expected}; actual request={:?}",
                draft.request
            );
            let saved = f
                .app()
                .save_agent_question_draft(
                    &run_id,
                    &draft.request.request_id,
                    draft.revision,
                    vec![AgentAnswer {
                        question_id: question.id.clone(),
                        answers: vec![expected.into()],
                    }],
                )
                .unwrap();
            f.app()
                .answer_agent_questions(&run_id, &draft.request.request_id, saved.revision)
                .unwrap();
        }
        if answered_async_choice && !steered && run.status == AgentRunStatus::Running {
            // Steer now from the composer: a follow-up handed to the running turn.
            let draft = f.app().start_reply_draft(&conversation, &id()).unwrap();
            let draft = f
                .app()
                .save_draft(&draft.id, draft.revision, &draft.title, &format!("Explicit steering: finish your acceptance answer now after incorporating both question answers. Include this exact marker: {steering_marker}."))
                .unwrap();
            f.app()
                .queue_follow_up(peer_spec_core::agent::FollowUpRequest {
                    draft_id: draft.id,
                    draft_revision: draft.revision,
                    submission_id: steering_id.clone(),
                    content_digest: "steer".into(),
                    mode: peer_spec_core::agent::FollowUpMode::Ask,
                    choice: None,
                    steer: true,
                })
                .unwrap();
            steered = true;
        }
        if !run.status.is_active() {
            let messages = f.app().list_messages(&conversation, 0).unwrap();
            let final_text = messages
                .last()
                .map(|message| message.body.as_str())
                .unwrap_or("");
            assert_eq!(
                run.status,
                AgentRunStatus::Completed,
                "{:?}; final={final_text}",
                run.error
            );
            assert!(
                steered,
                "missing real protocol behavior: blocking={saw_blocking} async={saw_async} steering={steered}; final={final_text}"
            );
            let receipt = f.app().agent_steering(&steering_id).unwrap().unwrap();
            assert_eq!(
                receipt.status,
                AgentSteeringStatus::Delivered,
                "{:?}",
                receipt.detail
            );
            for marker in [
                "SYNC-APRICOT",
                "ASYNC-PLUM",
                "APRICOT-791",
                &steering_marker,
            ] {
                assert!(
                    final_text.contains(marker),
                    "missing {marker}; final={final_text}"
                );
            }
            eprintln!(
                "Real answers and steering validated; blocking={saw_blocking} async={saw_async}"
            );
            assert!(
                saw_regular_question && saw_async_message,
                "real answers and steering passed but regular and true async question tools were not both observed"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "real question/steering turn timed out: blocking={saw_blocking} async={saw_async} steering={steered}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "Explicit real-account acceptance: on-demand unresolved comment lookup, multi-file proposal and checked Accept in a disposable specification"]
fn real_global_refinement_reads_unresolved_comments_on_demand() {
    use peer_spec_core::{anchors::Utf16Range, review::ProposalStatus};
    let root = std::env::temp_dir().join(format!("peer-comments-{}", id()));
    std::fs::create_dir_all(root.join("spec")).unwrap();
    let before = "# Specification\n\nThe colour is blue.\n";
    std::fs::write(root.join("spec/README.md"), before).unwrap();
    std::fs::write(root.join("spec/rules.yaml"), "enabled: false\n").unwrap();
    let state = temporary_state();
    let app = Workbench::new(state.to_str().unwrap()).unwrap();
    let specification_id = app
        .open_specification(root.join("spec").to_str().unwrap())
        .unwrap()
        .id;
    let f = Fixture {
        root,
        state,
        app: Some(app),
        specification_id,
    };
    let setup = f.app().discover_agent().unwrap();
    assert!(setup.available, "{:?}", setup.diagnostic);
    f.app()
        .configure_agent(AgentConfiguration {
            executable_path: setup.executable_path,
            model: ModelRef::codex(
                std::env::var("PEER_SPEC_TEST_MODEL").unwrap_or_else(|_| "gpt-5.6-sol".into()),
            ),
            reasoning_effort: "low".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        })
        .unwrap();
    let source = f
        .app()
        .read_document(&f.specification_id, "README.md")
        .unwrap();
    let offset = before.find("blue").unwrap() as u64;
    let draft = f
        .app()
        .start_discussion_draft(
            &f.specification_id,
            &id(),
            "README.md",
            &source.revision,
            Utf16Range::new(offset, offset + 4),
        )
        .unwrap();
    let draft = f.app().save_draft(&draft.id, draft.revision, "Colour correction",
        "In README.md replace the word blue with amber. Preserve every other byte, including the trailing newline.").unwrap();
    let inline = f
        .app()
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap()
        .conversation_id;
    let note = f.submit(None, "In rules.yaml change enabled: false to enabled: true. Preserve the trailing newline and make no other changes.");
    let resolved = f.submit(None, "Change the colour to red instead.");
    f.app()
        .set_conversation_resolved(&resolved, 1, 0, true)
        .unwrap();
    let private_draft = f
        .app()
        .start_chat_draft(
            &peer_spec_core::conversations::DiscussionOwner::specification(&f.specification_id),
            &id(),
        )
        .unwrap();
    f.app()
        .save_draft(
            &private_draft.id,
            private_draft.revision,
            "Unposted",
            "Change the colour to purple.",
        )
        .unwrap();
    let conversation = f.submit(None, "Look at all my unresolved review comments and notes, then refine the whole specification. Return one coherent proposal addressing their requested changes. Summarize the discussions you handled. Do not make unrelated changes.");
    let trigger = f
        .app()
        .latest_human_message(&conversation)
        .unwrap()
        .unwrap();
    let run_id = id();
    f.app()
        .begin_agent_action(
            &conversation,
            &run_id,
            1,
            &trigger.id,
            AgentActionIntent::RequestEdit,
            None,
        )
        .unwrap();
    // This reply is newer than admission and must not alter the frozen request.
    f.submit(
        Some(&note),
        "Later note: change enabled back to false on the next review, not this run.",
    );
    let run = f.await_run(&run_id);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let proposal = f
        .app()
        .agent_run_proposal(&run_id)
        .unwrap()
        .expect("Agent must return a proposal from the on-demand comments");
    let detail = f.app().read_proposal(&proposal.proposal_id).unwrap();
    assert_eq!(detail.summary.status, ProposalStatus::Pending);
    assert_eq!(detail.files.len(), 2);
    for file in &detail.files {
        let expected = match file.relative_path.as_str() {
            "README.md" => before.replace("blue", "amber"),
            "rules.yaml" => "enabled: true\n".into(),
            other => panic!("unexpected proposed file: {other}"),
        };
        assert_eq!(file.after_source, Some(expected));
        assert_eq!(
            Some(std::fs::read_to_string(f.root.join("spec").join(&file.relative_path)).unwrap()),
            file.before_source
        );
    }
    let accepted = f
        .app()
        .accept_proposal(
            &detail.summary.proposal_id,
            &detail.summary.group_digest,
            &detail.summary.base_revision,
        )
        .unwrap();
    assert_eq!(accepted.summary.status, ProposalStatus::Accepted);
    assert_eq!(
        std::fs::read_to_string(f.root.join("spec/README.md")).unwrap(),
        before.replace("blue", "amber")
    );
    assert_eq!(
        std::fs::read_to_string(f.root.join("spec/rules.yaml")).unwrap(),
        "enabled: true\n"
    );
    for thread in [&inline, &note, &conversation] {
        assert!(!f.app().read_conversation(thread).unwrap().resolved);
    }
    assert_eq!(f.app().read_conversation(&note).unwrap().message_version, 2);
    assert!(f.app().read_conversation(&resolved).unwrap().resolved);
    let capture = f.state.join("agent-runs").join(&run_id).join("capture");
    let context = std::fs::read_to_string(capture.join("turn-context.json")).unwrap();
    assert!(!context.contains("replace the word blue"));
    assert!(!context.contains("change enabled: false"));
    println!(
        "REAL_GLOBAL_COMMENT_LOOKUP=PASS MULTIFILE_PROPOSAL=PASS CHECKED_ACCEPT=PASS LATER_REPLY_ISOLATION=PASS"
    );
}
