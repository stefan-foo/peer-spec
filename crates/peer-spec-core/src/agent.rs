//! Product-owned Codex conversations, live repository access and immutable specification/discussion captures.
//! Native views submit explicit commands; navigation and stored message text never invoke a provider.
mod capture;
mod continuity;
mod output;
mod ownership;
mod persistence;
mod policy;
mod questions;
mod repository;
mod runner;
mod transport;
mod types;
use crate::{Cancellation, Workbench, WorkbenchError};
pub(crate) use continuity::upgrade as upgrade_continuity;
pub(crate) use persistence::{recover, upgrade, upgrade_admissions};
pub(crate) use questions::upgrade as upgrade_questions;
use rusqlite::{OptionalExtension, params};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, mpsc};
use std::thread::JoinHandle;
pub use types::*;

/// Owns bounded live processes independently of presentation. Drop cancels and joins every worker.
#[derive(Default)]
pub(crate) struct AgentRuntime {
    active: Mutex<HashMap<String, ActiveRun>>,
}
/// One worker exclusively owns its provider transport; commands are bounded and run-bound.
struct ActiveRun {
    conversation_id: String,
    specification_id: String,
    cancellation: Cancellation,
    commands: mpsc::SyncSender<runner::Command>,
    worker: JoinHandle<Result<(), WorkbenchError>>,
}
impl Drop for AgentRuntime {
    fn drop(&mut self) {
        if let Ok(active) = self.active.get_mut() {
            for run in active.values() {
                run.cancellation.cancel();
            }
            for (_, run) in active.drain() {
                let _ = run.worker.join();
            }
        }
    }
}
impl Workbench {
    /// Reads the saved personal selection without discovering or starting a provider process.
    pub fn agent_configuration(&self) -> Result<Option<AgentConfiguration>, WorkbenchError> {
        persistence::configuration(&self.state()?.store.connection)
    }

    /// Explicit setup discovers supported models without starting a model turn.
    pub fn discover_agent(&self) -> Result<AgentSetup, WorkbenchError> {
        let (configuration, directory) = {
            let state = self.state()?;
            (
                persistence::configuration(&state.store.connection)?,
                state.store.directory.join("agent-setup"),
            )
        };
        std::fs::create_dir_all(&directory)?;
        let directory = directory.canonicalize()?;
        let executable = configuration
            .as_ref()
            .map(|c| std::path::PathBuf::from(&c.executable_path))
            .unwrap_or_else(policy::default_executable);
        let discovery = policy::discover(&executable, &directory, &directory, &Cancellation::new());
        let (available, diagnostic, models) = match discovery {
            Ok(result) => (true, None, result.models),
            Err(error) => (false, Some(error.to_string()), Vec::new()),
        };
        Ok(AgentSetup {
            executable_path: executable.to_string_lossy().into_owned(),
            available,
            diagnostic,
            models,
            configuration,
        })
    }
    /// Validates explicit selection against actual discovery before storing it. Active runs keep their capture.
    pub fn configure_agent(&self, configuration: AgentConfiguration) -> Result<(), WorkbenchError> {
        let directory = { self.state()?.store.directory.join("agent-setup") };
        std::fs::create_dir_all(&directory)?;
        let directory = directory.canonicalize()?;
        let discovery = policy::discover(
            Path::new(&configuration.executable_path),
            &directory,
            &directory,
            &Cancellation::new(),
        )?;
        policy::validate_selection(&configuration, &discovery.models)?;
        self.state()?.store.connection.execute("INSERT INTO agent_settings(id,configuration) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET configuration=excluded.configuration",[serde_json::to_string(&configuration)?])?;
        Ok(())
    }
    /// Starts one idempotent Ask after a saved human submission. Its UUID cannot target another capture.
    /// A repeated UUID returns its original outcome and never starts another provider turn.
    pub fn begin_ask(
        &self,
        conversation_id: &str,
        run_id: &str,
        expected_message_version: i64,
    ) -> Result<AgentRun, WorkbenchError> {
        self.begin_captured_action(
            conversation_id,
            run_id,
            expected_message_version,
            None,
            None,
        )
    }

    /// Captures the exact selected version as refinement input. A resulting proposal must name it
    /// as predecessor; an answer without a proposal remains valid. This never decides source changes.
    pub fn begin_refining_ask(
        &self,
        conversation_id: &str,
        run_id: &str,
        expected_message_version: i64,
        proposal_id: &str,
    ) -> Result<AgentRun, WorkbenchError> {
        crate::conversations::valid_id(proposal_id)?;
        self.begin_captured_action(
            conversation_id,
            run_id,
            expected_message_version,
            Some(proposal_id),
            None,
        )
    }

    /// Admits an explicit action from a posted human comment and the displayed conversation revision.
    /// Returns Preparing/Pending after freezing its input; owned source capture continues off-lock.
    /// Later comments are excluded. An admitted UUID retry returns its original outcome without restart.
    pub fn begin_agent_action(
        &self,
        conversation_id: &str,
        run_id: &str,
        expected_message_version: i64,
        trigger_message_id: &str,
        intent: AgentActionIntent,
        refinement_proposal_id: Option<&str>,
    ) -> Result<AgentRun, WorkbenchError> {
        crate::conversations::valid_id(trigger_message_id)?;
        if let Some(id) = refinement_proposal_id {
            crate::conversations::valid_id(id)?;
            if intent != AgentActionIntent::RequestEdit {
                return Err(WorkbenchError::InvalidInput(
                    "Only Request edit can refine a proposal.".into(),
                ));
            }
        }
        self.begin_captured_action(
            conversation_id,
            run_id,
            expected_message_version,
            refinement_proposal_id,
            Some((intent, trigger_message_id)),
        )
    }

    /// Reads retained action attribution without starting a provider. Historical Ask returns None.
    pub fn agent_action(&self, run_id: &str) -> Result<Option<AgentAction>, WorkbenchError> {
        let state = self.state()?;
        let run = persistence::load(&state.store.connection, run_id)?
            .ok_or_else(|| transport::unavailable("Agent run is unavailable."))?;
        Ok(capture::identity(&state, &run)?.action)
    }

    fn begin_captured_action(
        &self,
        conversation_id: &str,
        run_id: &str,
        expected_message_version: i64,
        refinement_proposal_id: Option<&str>,
        action_request: Option<(AgentActionIntent, &str)>,
    ) -> Result<AgentRun, WorkbenchError> {
        crate::conversations::valid_id(run_id)?;
        let state = self.state()?;
        persistence::recover(&state.store)?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        crate::conversations::deletion::require_live(&transaction, conversation_id)?;
        if let Some(run) = persistence::load(&transaction, run_id)? {
            let identity = capture::identity(&state, &run)?;
            if identity
                .action
                .as_ref()
                .map(|action| (action.intent, action.trigger_message_id.as_str()))
                != action_request
                || run.conversation_id != conversation_id
                || run.captured_message_version != expected_message_version
                || identity.selected_refinement_proposal_id.as_deref() != refinement_proposal_id
            {
                return Err(WorkbenchError::Conflict(
                    "This agent request identity belongs to another captured submission.".into(),
                ));
            }
            return Ok(run);
        }
        let lease=ownership::RunLease::acquire(&state.store.directory,run_id)?.ok_or_else(|| transport::unavailable("This run identity is currently being admitted by another owner. Retry the same request."))?;
        let count: i64 =
            transaction.query_row("SELECT COUNT(*) FROM agent_reservations", [], |row| {
                row.get(0)
            })?;
        if count >= 4 {
            return Err(transport::unavailable(
                "Four agent conversations are already active. Finish or stop a turn first.",
            ));
        }
        let busy: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE conversation_id=?1)",
            [conversation_id],
            |row| row.get(0),
        )?;
        if busy {
            return Err(WorkbenchError::Conflict(
                "This discussion already has an active agent turn.".into(),
            ));
        }
        let mut active = self
            .agents
            .active
            .lock()
            .map_err(|_| transport::unavailable("Agent lifecycle state is unavailable."))?;
        active.retain(|_, run| !run.worker.is_finished());
        if active
            .values()
            .any(|run| run.conversation_id == conversation_id)
        {
            return Err(WorkbenchError::Conflict("This discussion already has an active agent turn. Stop or finish it before another Ask.".into()));
        }
        if active.len() >= 4 {
            return Err(WorkbenchError::Unavailable(
                "Four agent conversations are already active. Finish or stop a turn first.".into(),
            ));
        }
        let configuration =
            persistence::configuration(&state.store.connection)?.ok_or_else(|| {
                transport::unavailable("Configure Codex and select a model before Ask.")
            })?;
        let frozen = capture::freeze(
            &state,
            conversation_id,
            expected_message_version,
            &configuration,
            refinement_proposal_id,
            action_request,
        )?;
        let context_id = transaction
            .query_row(
                "SELECT context_id FROM agent_contexts WHERE conversation_id=?1",
                [conversation_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        transaction.execute(
            "INSERT OR IGNORE INTO agent_contexts(conversation_id,context_id) VALUES(?1,?2)",
            params![conversation_id, context_id],
        )?;
        let conversation =
            crate::conversations::required_conversation(&transaction, conversation_id)?;
        let mut run = AgentRun {
            run_id: run_id.into(),
            conversation_id: conversation_id.into(),
            specification_id: conversation.specification_id.clone(),
            captured_message_version: expected_message_version,
            context_id,
            status: AgentRunStatus::Preparing,
            requested_model: configuration.model.clone(),
            requested_reasoning_effort: configuration.reasoning_effort.clone(),
            effective_model: None,
            effective_reasoning_effort: None,
            provisional_text: String::new(),
            error: None,
            question_request: None,
            capture: AgentCaptureState::Pending,
        };
        transaction.execute(
            "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
            params![run_id, conversation_id, serde_json::to_string(&run)?],
        )?;
        let input = serde_json::to_string(&frozen)?;
        transaction.execute(
            "INSERT INTO agent_admissions(run_id,input,digest) VALUES(?1,?2,?3)",
            params![run_id, input, crate::files::digest(input.as_bytes())],
        )?;
        transaction.execute("INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,?4)",params![run_id,conversation_id,conversation.specification_id,lease.token])?;
        transaction.commit()?;
        let storage_directory = state.store.directory.clone();
        let cancellation = Cancellation::new();
        let (commands, receiver) = mpsc::sync_channel(4);
        let worker_state = self.state.clone();
        let worker_run = run.clone();
        let worker_cancel = cancellation.clone();
        #[cfg(test)]
        let capture_hook = capture::AFTER_SOURCE_COPY.with(|hook| hook.borrow_mut().take());
        let worker = std::thread::Builder::new()
            .name("peer-codex-turn".into())
            .spawn(move || {
                #[cfg(test)]
                capture::AFTER_SOURCE_COPY.with(|hook| *hook.borrow_mut() = capture_hook);
                prepare_run(
                    worker_state,
                    worker_run,
                    frozen,
                    storage_directory,
                    lease,
                    worker_cancel,
                    receiver,
                )
            });
        let worker = match worker {
            Ok(worker) => worker,
            Err(error) => {
                run.status = AgentRunStatus::Failed;
                run.error = Some(format!("The Codex worker could not start: {error}"));
                persistence::save(&state.store.connection, &run)?;
                return Ok(run);
            }
        };
        active.insert(
            run_id.into(),
            ActiveRun {
                conversation_id: conversation_id.into(),
                specification_id: conversation.specification_id,
                cancellation,
                commands,
                worker,
            },
        );
        Ok(run)
    }
    /// Reads optional admission state after any current admission writer finishes. Absence is valid;
    /// storage errors propagate. This does not reserve the UUID against a future submission.
    pub fn find_agent_run(&self, run_id: &str) -> Result<Option<AgentRun>, WorkbenchError> {
        crate::conversations::valid_id(run_id)?;
        let state = self.state()?;
        // The writer fence covers separate Workbench instances as well as this instance's mutex.
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        persistence::load(&transaction, run_id)
    }

    pub fn agent_run(&self, run_id: &str) -> Result<AgentRun, WorkbenchError> {
        persistence::load(&self.state()?.store.connection, run_id)?
            .ok_or_else(|| transport::unavailable("Agent run is unavailable."))
    }
    pub fn list_agent_runs(&self, conversation_id: &str) -> Result<Vec<AgentRun>, WorkbenchError> {
        let state = self.state()?;
        crate::conversations::required_conversation(&state.store.connection, conversation_id)?;
        let mut query=state.store.connection.prepare("SELECT snapshot FROM agent_runs WHERE conversation_id=?1 ORDER BY ordinal DESC LIMIT 100")?;
        query
            .query_map([conversation_id], |r| r.get::<_, String>(0))?
            .map(|item| Ok(serde_json::from_str(&item?)?))
            .collect()
    }
    /// Requests durable cancellation. Locally owned workers are joined; a foreign owner remains
    /// active in the returned snapshot until it confirms its terminal outcome.
    pub fn stop_agent(&self, run_id: &str) -> Result<AgentRun, WorkbenchError> {
        {
            let state = self.state()?;
            persistence::recover(&state.store)?;
            state.store.connection.execute(
                "UPDATE agent_reservations SET cancel_requested=1 WHERE run_id=?1",
                [run_id],
            )?;
        }
        let active = {
            self.agents
                .active
                .lock()
                .map_err(|_| transport::unavailable("Agent lifecycle state is unavailable."))?
                .remove(run_id)
        };
        if let Some(active) = active {
            active.cancellation.cancel();
            active.worker.join().map_err(|_| {
                transport::unavailable(
                    "Provider worker stopped unexpectedly; restart to reconcile its retained run.",
                )
            })??;
        }
        self.agent_run(run_id)
    }
    /// Requests cancellation across instances and joins local workers. Returns an error while
    /// a foreign owner is still stopping; success confirms that no durable reservation remains.
    pub fn stop_all_agents(&self) -> Result<(), WorkbenchError> {
        {
            let state = self.state()?;
            persistence::recover(&state.store)?;
            state
                .store
                .connection
                .execute("UPDATE agent_reservations SET cancel_requested=1", [])?;
        }
        let active = {
            self.agents
                .active
                .lock()
                .map_err(|_| transport::unavailable("Agent lifecycle state is unavailable."))?
                .drain()
                .map(|(_, run)| run)
                .collect::<Vec<_>>()
        };
        for run in &active {
            run.cancellation.cancel();
        }
        for run in active {
            run.worker
                .join()
                .map_err(|_| transport::unavailable("Provider worker stopped unexpectedly."))??;
        }
        let state = self.state()?;
        let remaining: bool = state.store.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_reservations)",
            [],
            |row| row.get(0),
        )?;
        if remaining {
            return Err(WorkbenchError::Conflict(
                "Another workbench instance is still stopping its agent turn.".into(),
            ));
        }
        Ok(())
    }
    /// Explicitly resets provider continuity while retaining the local discussion and every previous run.
    pub fn reset_agent_context(&self, conversation_id: &str) -> Result<(), WorkbenchError> {
        let state = self.state()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let reserved: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE conversation_id=?1)",
            [conversation_id],
            |row| row.get(0),
        )?;
        if reserved {
            return Err(WorkbenchError::Conflict(
                "Stop the active turn before starting a new agent context.".into(),
            ));
        }
        transaction.execute(
            "DELETE FROM agent_contexts WHERE conversation_id=?1",
            [conversation_id],
        )?;
        transaction.commit()?;
        Ok(())
    }
    pub(crate) fn require_no_agent_for_specifications(
        &self,
        specification_ids: &[String],
        store: &crate::storage::Store,
    ) -> Result<(), WorkbenchError> {
        for id in specification_ids {
            let reserved: bool = store.connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE specification_id=?1)",
                [id],
                |row| row.get(0),
            )?;
            if reserved {
                return Err(WorkbenchError::Conflict(
                    "Stop this project's active agent turns before closing it.".into(),
                ));
            }
        }
        let active = self
            .agents
            .active
            .lock()
            .map_err(|_| transport::unavailable("Agent lifecycle state is unavailable."))?;
        if active
            .values()
            .any(|r| specification_ids.contains(&r.specification_id) && !r.worker.is_finished())
        {
            return Err(WorkbenchError::Conflict(
                "Stop this project's active agent turns before closing it.".into(),
            ));
        }
        Ok(())
    }
}

/// Owns the OS lease from durable admission through preparation and the provider's terminal result.
fn prepare_run(
    state: std::sync::Arc<Mutex<crate::State>>,
    mut run: AgentRun,
    frozen: capture::FrozenInput,
    directory: std::path::PathBuf,
    lease: ownership::RunLease,
    cancellation: Cancellation,
    commands: mpsc::Receiver<runner::Command>,
) -> Result<(), WorkbenchError> {
    let configuration = frozen.configuration.clone();
    let checkpoint = || {
        cancellation.check()?;
        let state = state
            .lock()
            .map_err(|_| transport::unavailable("Workbench storage is unavailable."))?;
        if persistence::cancellation_requested(&state.store.connection, &run.run_id)? {
            cancellation.cancel();
        }
        cancellation.check()
    };
    let prepared = (|| {
        capture::discard_pending(&directory, &run.run_id)?;
        let capture = capture::build(&directory, &run.run_id, frozen, &cancellation, &checkpoint)?;
        checkpoint()?;
        let state = state
            .lock()
            .map_err(|_| transport::unavailable("Workbench storage is unavailable."))?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        persistence::require_reservation(&transaction, &run.run_id, &lease.token)?;
        let saved = persistence::load(&transaction, &run.run_id)?
            .ok_or_else(|| transport::unavailable("Admitted run is unavailable."))?;
        if saved.status != AgentRunStatus::Preparing || saved.capture != AgentCaptureState::Pending
        {
            return Err(WorkbenchError::Conflict(
                "The run is no longer awaiting capture publication.".into(),
            ));
        }
        transaction.execute(
            "INSERT INTO agent_captures(run_id,manifest,digest) VALUES(?1,?2,?3)",
            params![run.run_id, capture.manifest, capture.digest],
        )?;
        let mut ready = run.clone();
        ready.capture = AgentCaptureState::Ready {
            digest: capture.digest.clone(),
        };
        persistence::save(&transaction, &ready)?;
        transaction.commit()?;
        Ok((ready, capture))
    })();
    match prepared {
        Ok((ready, capture)) => runner::execute(
            state.clone(),
            ready,
            configuration,
            capture,
            cancellation.clone(),
            commands,
        )?,
        Err(error) => {
            // If the outcome cannot be stored, retain the reservation for lease-based recovery.
            // Re-read before cleanup: a commit with an uncertain result may already be Ready.
            let cleanup = {
                let state = state
                    .lock()
                    .map_err(|_| transport::unavailable("Workbench storage is unavailable."))?;
                run = persistence::load(&state.store.connection, &run.run_id)?
                    .ok_or_else(|| transport::unavailable("Admitted run is unavailable."))?;
                drop(state);
                if run.capture == AgentCaptureState::Pending {
                    capture::discard_pending(&directory, &run.run_id).err()
                } else {
                    None
                }
            };
            let state = state
                .lock()
                .map_err(|_| transport::unavailable("Workbench storage is unavailable."))?;
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            run = persistence::load(&transaction, &run.run_id)?
                .ok_or_else(|| transport::unavailable("Admitted run is unavailable."))?;
            run.status = if cancellation.check().is_err()
                || persistence::cancellation_requested(&transaction, &run.run_id)?
            {
                AgentRunStatus::Stopped
            } else {
                AgentRunStatus::Failed
            };
            run.error = Some(format!("Agent preparation did not complete: {error}"));
            if let Some(cleanup) = cleanup {
                run.error = Some(format!(
                    "{error}. Incomplete capture cleanup failed: {cleanup}"
                ));
            }
            persistence::save(&transaction, &run)?;
            transaction.commit()?;
        }
    }
    drop(lease);
    Ok(())
}
