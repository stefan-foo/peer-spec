//! Disposable completed-run fixtures shared by source-review and provider-result tests.
use super::*;
use crate::agent::{AgentRun, AgentRunStatus};
use crate::anchors::Utf16Range;
use crate::spec_path::SpecPath;
use serde_json::json;
use std::path::PathBuf;

/// One file's new text for [`publish_edits`], made from the file at `expected_revision`.
#[derive(Clone, Debug)]
pub(crate) struct ProposedEdit {
    pub relative_path: String,
    pub expected_revision: String,
    pub after_source: String,
}

pub(crate) struct ProposalFixture {
    pub(crate) root: PathBuf,
    pub(crate) specification_id: String,
    pub(crate) draft_id: String,
    pub(crate) conversation_id: String,
    pub(crate) run_id: String,
}
impl ProposalFixture {
    pub(crate) fn new() -> Self {
        Self::new_with_inline_discussion(false)
    }

    /// Creates the same disposable captured-run fixture with one verified README passage anchor.
    pub(crate) fn new_inline() -> Self {
        Self::new_with_inline_discussion(true)
    }

    fn new_with_inline_discussion(inline: bool) -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-spec-review-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::write(root.join("spec/README.md"), "# Original\r\nCafé 🚀\r\n").unwrap();
        std::fs::write(root.join("spec/rules.yaml"), "enabled: false\n").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let spec = app
            .open_specification(root.join("spec").to_str().unwrap())
            .unwrap();
        let draft_id = uuid::Uuid::new_v4().to_string();
        let draft = if inline {
            let document = app.read_document(&spec.id, "README.md").unwrap();
            let selected = "Café 🚀";
            let start = "# Original\r\n".encode_utf16().count() as u64;
            let end = start + selected.encode_utf16().count() as u64;
            app.start_discussion_draft(
                &spec.id,
                &draft_id,
                "README.md",
                &document.revision,
                Utf16Range::new(start, end),
            )
            .unwrap()
        } else {
            app.start_chat_draft(
                &crate::conversations::DiscussionOwner::specification(&spec.id),
                &draft_id,
            )
            .unwrap()
        };
        let draft = app
            .save_draft(&draft.id, draft.revision, "Review", "Suggest exact changes")
            .unwrap();
        let receipt = app
            .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let run_id = uuid::Uuid::new_v4().to_string();
        // A captured run's folder, as a real capture leaves it (without a specification copy).
        std::fs::create_dir_all(root.join("state/agent-runs").join(&run_id).join("capture"))
            .unwrap();
        let descriptor = files::open_root(&root.join("spec"), None).unwrap();
        let mut sources = Vec::new();
        for name in ["README.md", "rules.yaml"] {
            let file = files::read_verified_file_with_cancellation(
                &descriptor,
                &SpecPath::name(name).unwrap(),
                files::TEXT_LIMIT,
                &Cancellation::new(),
            )
            .unwrap();
            sources.push(SourceEntry {
                relative_path: name.into(),
                digest: files::digest(&file.bytes),
                identity: file.identity,
                size: file.bytes.len(),
            });
        }
        let manifest=serde_json::to_string(&json!({"specification_id":spec.id,"conversation_id":receipt.conversation_id,"sources":sources,"proposal_id":uuid::Uuid::new_v4().to_string(),"prior_proposals":[],"action":{"intent":"RequestEdit","trigger_message_id":receipt.message_id,"trigger_message_version":1}})).unwrap();
        let run = AgentRun {
            run_id: run_id.clone(),
            conversation_id: receipt.conversation_id.clone(),
            specification_id: Some(spec.id.clone()),
            project_id: None,
            captured_message_version: 1,
            context_id: uuid::Uuid::new_v4().to_string(),
            excluded_files: Vec::new(),
            discarded_files: Vec::new(),
            workspace_notes: Vec::new(),
            trailer_issue: None,
            context_refused: false,
            correction: None,
            status: AgentRunStatus::Completed,
            requested_model: crate::agent::ModelRef::codex("fixture"),
            requested_reasoning_effort: "high".into(),
            effective_model: None,
            effective_reasoning_effort: None,
            provisional_text: "Suggested change".into(),
            provisional_html: None,
            provisional_step: None,
            failure_kind: None,
            capacity_retry: None,
            retry_attempt: 0,
            error: None,
            question_request: None,
            capture: crate::agent::AgentCaptureState::Ready {
                digest: files::digest(manifest.as_bytes()),
            },
        };
        let state = app.writer().unwrap();
        state
            .store
            .connection
            .execute(
                "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
                params![
                    run_id,
                    receipt.conversation_id,
                    serde_json::to_string(&run).unwrap()
                ],
            )
            .unwrap();
        state
            .store
            .connection
            .execute(
                "INSERT INTO agent_captures(run_id,manifest,digest) VALUES(?1,?2,?3)",
                params![run_id, manifest, run.capture.digest().unwrap()],
            )
            .unwrap();
        Self {
            root,
            specification_id: spec.id,
            draft_id,
            conversation_id: receipt.conversation_id,
            run_id,
        }
    }
    pub(crate) fn app(&self) -> Workbench {
        Workbench::new(self.root.join("state").to_str().unwrap()).unwrap()
    }
    pub(crate) fn edits(&self) -> Vec<ProposedEdit> {
        vec![
            ProposedEdit {
                relative_path: "README.md".into(),
                expected_revision: files::digest(b"# Original\r\nCaf\xc3\xa9 \xf0\x9f\x9a\x80\r\n"),
                after_source: "# Revised\r\nCafé 🚀\r\n".into(),
            },
            ProposedEdit {
                relative_path: "rules.yaml".into(),
                expected_revision: files::digest(b"enabled: false\n"),
                after_source: "enabled: true\n".into(),
            },
        ]
    }
    /// Prepares `run`'s workspace as a turn start does, held by the run, and writes the fixture's
    /// edits into it as an agent's own tools would. Returns the workspace.
    pub(crate) fn edit_workspace(&self, app: &Workbench, run: &AgentRun) -> PathBuf {
        let workspace = crate::agent::workspace::prepare_held_for_test(&app.core, run);
        for edit in self.edits() {
            std::fs::write(workspace.join(&edit.relative_path), edit.after_source).unwrap();
        }
        workspace
    }
    /// A new turn of `intent` in the fixture's discussion and agent context `context_id`, running.
    pub(crate) fn turn(&self, app: &Workbench, context_id: &str, intent: &str) -> AgentRun {
        let mut run = app.agent_run(&self.run_id).unwrap();
        run.run_id = uuid::Uuid::new_v4().to_string();
        run.context_id = context_id.into();
        run.status = AgentRunStatus::Running;
        // The turn answers the discussion's newest message, which its answer replies to.
        let trigger =
            crate::conversations::newest_message_id(&self.database(), &self.conversation_id);
        let manifest = json!({"specification_id": self.specification_id,
            "conversation_id": self.conversation_id, "sources": [],
            "proposal_id": uuid::Uuid::new_v4().to_string(), "prior_proposals": [],
            "action": {"intent": intent, "trigger_message_id": trigger, "trigger_message_version": 1}})
        .to_string();
        run.capture = crate::agent::AgentCaptureState::Ready {
            digest: files::digest(manifest.as_bytes()),
        };
        let database = self.database();
        database
            .execute(
                "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
                params![
                    run.run_id,
                    run.conversation_id,
                    serde_json::to_string(&run).unwrap()
                ],
            )
            .unwrap();
        database
            .execute(
                "INSERT INTO agent_captures(run_id,manifest,digest) VALUES(?1,?2,?3)",
                params![run.run_id, manifest, run.capture.digest().unwrap()],
            )
            .unwrap();
        run
    }

    /// Publishes the proposal a Request edit turn derives after `change` edits its workspace
    /// (SPEC-016 DD-03), so a test gets `Added`, `Deleted` and renamed files as an agent makes
    /// them. Panics when the change publishes nothing.
    pub(crate) fn propose_workspace(
        &self,
        app: &Workbench,
        change: impl FnOnce(&std::path::Path),
    ) -> ProposalDetail {
        let context_id = app.agent_run(&self.run_id).unwrap().context_id;
        let run = self.turn(app, &context_id, "RequestEdit");
        change(&crate::agent::workspace::prepare_held_for_test(
            &app.core, &run,
        ));
        crate::agent::output::FinalOutput::parse("Revised the files. The changes are in review.")
            .unwrap()
            .commit(&app.core, &run)
            .unwrap();
        let summary = app.agent_run_proposal(&run.run_id).unwrap().unwrap();
        app.read_proposal(&summary.proposal_id).unwrap()
    }

    pub(crate) fn propose(&self, app: &Workbench) -> ProposalDetail {
        publish_edits(
            app,
            &self.run_id,
            &uuid::Uuid::new_v4().to_string(),
            None,
            "Align wording and configuration",
            self.edits(),
        )
        .unwrap()
    }
    pub(crate) fn accept(
        &self,
        app: &Workbench,
        proposal: &ProposalDetail,
    ) -> Result<ProposalDetail, WorkbenchError> {
        app.accept_proposal(
            &proposal.summary.proposal_id,
            &proposal.summary.group_digest,
            &proposal.summary.base_revision,
        )
    }
    pub(crate) fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.root.join("state/workbench.sqlite")).unwrap()
    }
}
impl Drop for ProposalFixture {
    fn drop(&mut self) {
        // A failed test can leave its provider running, and Windows cannot delete a running
        // executable; a second panic here would abort the whole test binary.
        if let Err(error) = std::fs::remove_dir_all(&self.root)
            && !std::thread::panicking()
        {
            panic!("{}: {error}", self.root.display());
        }
    }
}

/// Publishes `edits` as a proposal of the completed Request edit run `run_id` through the derived
/// publication path ([`publish_derived`], SPEC-016 DD-03), as if the run's turn had made them in
/// its workspace: each edit is a `Modified` entry against the current file, which must still be at
/// its `expected_revision` (`Conflict` otherwise). For tests that need several proposals of one
/// run or exact texts; [`ProposalFixture::propose_workspace`] derives from a real workspace.
pub(crate) fn publish_edits(
    app: &Workbench,
    run_id: &str,
    proposal_id: &str,
    predecessor_id: Option<String>,
    rationale: &str,
    edits: Vec<ProposedEdit>,
) -> Result<ProposalDetail, WorkbenchError> {
    let run = app.agent_run(run_id)?;
    let specification_id = run.require_specification()?.to_owned();
    let row = crate::specification(&app.core.catalog(), &specification_id)?;
    let root_identity = crate::storage::spec_identity(&*app.core.reads()?, &specification_id)?;
    let root = files::open_root(std::path::Path::new(&row.path), Some(&root_identity))?;
    let objects = app.core.objects();
    let mut inventory = Vec::new();
    let mut entries = Vec::new();
    for edit in edits {
        let current = files::read_verified_file_with_cancellation(
            &root,
            &SpecPath::parse(&edit.relative_path)?,
            files::TEXT_LIMIT,
            &Cancellation::new(),
        )?;
        let digest = files::digest(&current.bytes);
        if digest != edit.expected_revision {
            return Err(WorkbenchError::Conflict(
                "The edit does not name the current file revision.".into(),
            ));
        }
        objects.install(&digest, &current.bytes)?;
        entries.push(peer_replacement(
            objects,
            edit.relative_path.clone(),
            &digest,
            &current.bytes,
            &edit.after_source,
        )?);
        inventory.push(SourceEntry {
            relative_path: edit.relative_path,
            digest,
            identity: current.identity,
            size: current.bytes.len(),
        });
    }
    inventory.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    entries.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    let id = {
        let state = app.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let id = publish_derived(
            &transaction,
            DerivedPublication {
                run_id: run_id.into(),
                proposal_id: proposal_id.into(),
                predecessor_id,
                rationale: rationale.into(),
                root_identity,
                inventory,
                entries,
            },
        )?;
        transaction.commit()?;
        crate::conversations::publish_groups(
            &state,
            &crate::conversations::DiscussionOwner::specification(specification_id),
            Some(&run.conversation_id),
        )?;
        id
    };
    app.read_proposal(&id)
}

/// The journal step that starts replacing one file on this platform: the exchange intent, or the
/// original-move intent of the move-aside path.
pub(crate) fn replacement_intent() -> crate::journal::StepKind {
    match crate::platform::SOURCE_REPLACEMENT {
        crate::platform::SourceReplacement::Exchange => crate::journal::StepKind::SwapIntent,
        crate::platform::SourceReplacement::MoveAsideThenInstall => {
            crate::journal::StepKind::OriginalMoveIntent
        }
    }
}

/// The completion row recorded once one file is installed on this platform.
pub(crate) fn installed_completion() -> crate::journal::StepKind {
    match crate::platform::SOURCE_REPLACEMENT {
        crate::platform::SourceReplacement::Exchange => crate::journal::StepKind::Swapped,
        crate::platform::SourceReplacement::MoveAsideThenInstall => {
            crate::journal::StepKind::Installed
        }
    }
}
