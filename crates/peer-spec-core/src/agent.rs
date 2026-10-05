//! Product-owned Codex conversations, live repository access and immutable specification/discussion captures.
//! Native views submit explicit commands; navigation and stored message text never invoke a provider.
mod capture;
mod continuity;
mod diagnostics;
mod output;
mod ownership;
mod persistence;
mod policy;
mod prompt_protocol;
pub mod prompts;
mod questions;
mod reconciliation;
pub mod refinement;
pub(crate) mod repository;
mod review_comments;
mod runner;
pub mod scheduling;
mod skill_steering;
pub mod skills;
pub(crate) mod steering;
mod text_edits;
mod transport;
mod types;
use crate::execution::recover_lock;
use crate::{Cancellation, Workbench, WorkbenchError};
pub(crate) use ownership::RunLease;
pub(crate) use persistence::recover;
use rusqlite::{OptionalExtension, params};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
pub use types::*;

/// Provider turns that may run at once, across personal and specification-worker sessions.
const AGENT_CAPACITY: i64 = 4;
/// How long [`AgentRuntime`]'s drop waits for cancelled workers before it reports that it is
/// still waiting; see its `Drop`.
const SHUTDOWN_REPORT_AFTER: Duration = Duration::from_secs(5);

pub(crate) fn install_schema(connection: &rusqlite::Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(persistence::SCHEMA)?;
    connection.execute_batch(questions::SCHEMA)?;
    connection.execute_batch(continuity::SCHEMA)?;
    connection.execute_batch(steering::SCHEMA)?;
    Ok(())
}

/// Owns bounded live processes independently of presentation. Drop cancels and joins every worker.
///
/// The `active` map is recovered after a panic poisoned it: its entries are revalidated on use
/// (finished workers are removed before capacity checks).
#[derive(Default)]
pub(crate) struct AgentRuntime {
    active: Mutex<HashMap<String, ActiveRun>>,
}
/// One worker exclusively owns its provider transport; commands are bounded and run-bound.
struct ActiveRun {
    conversation_id: String,
    specification_id: String,
    editing_worker: bool,
    cancellation: Cancellation,
    commands: mpsc::SyncSender<runner::Command>,
    worker: JoinHandle<Result<(), WorkbenchError>>,
}
impl Drop for AgentRuntime {
    /// Cancels every live worker and joins it, also after a panic poisoned the map.
    ///
    /// Every run worker can still write to the store until it exits, so none is ever detached.
    /// The join is bounded only in what it reports: workers are given [`SHUTDOWN_REPORT_AFTER`]
    /// to observe cancellation, after which the drop reports how many are still stopping and
    /// keeps waiting for them. A worker that ignored cancellation forever would therefore keep
    /// the core alive rather than leave a writer running against a closed store.
    fn drop(&mut self) {
        let active = self
            .active
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for run in active.values() {
            run.cancellation.cancel();
        }
        let started = Instant::now();
        while active.values().any(|run| !run.worker.is_finished())
            && started.elapsed() < SHUTDOWN_REPORT_AFTER
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        let stopping = active
            .values()
            .filter(|run| !run.worker.is_finished())
            .count();
        if stopping > 0 {
            eprintln!(
                "Peer Spec: waiting for {stopping} provider worker(s) to stop before closing local data."
            );
        }
        for (_, run) in active.drain() {
            let _ = run.worker.join();
        }
    }
}
impl Workbench {
    /// Reads the saved personal selection without discovering or starting a provider process.
    pub fn agent_configuration(&self) -> Result<Option<AgentConfiguration>, WorkbenchError> {
        persistence::configuration(&self.writer()?.store)
    }

    /// Explicit setup discovers supported models without starting a model turn.
    pub fn discover_agent(&self) -> Result<AgentSetup, WorkbenchError> {
        self.discover_agent_with_cancellation(&Cancellation::new())
    }

    /// [`Self::discover_agent`] with caller-owned cancellation. A cancelled discovery returns
    /// [`WorkbenchError::Cancelled`] instead of an unavailable setup.
    pub fn discover_agent_with_cancellation(
        &self,
        cancellation: &Cancellation,
    ) -> Result<AgentSetup, WorkbenchError> {
        cancellation.check()?;
        let _temporary_files = self.temporary_files_lease()?;
        let (mut configuration, directory) = {
            let state = self.writer()?;
            (
                persistence::configuration(&state.store)?,
                state.store.directory.join("agent-setup"),
            )
        };
        std::fs::create_dir_all(&directory)?;
        let directory = directory.canonicalize()?;
        let executable = policy::configured_executable(
            configuration
                .as_ref()
                .map(|c| Path::new(&c.executable_path)),
        );
        if let Some(configuration) = &mut configuration {
            configuration.executable_path = executable.to_string_lossy().into_owned();
        }
        let discovery = policy::discover(
            &executable,
            &directory,
            &directory,
            cancellation,
            configuration.as_ref().is_some_and(|c| c.debug_diagnostics),
        );
        if cancellation.is_cancelled() {
            return Err(Cancellation::cancelled());
        }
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
        let _temporary_files = self.temporary_files_lease()?;
        let directory = { self.writer()?.store.directory.join("agent-setup") };
        std::fs::create_dir_all(&directory)?;
        let directory = directory.canonicalize()?;
        let discovery = policy::discover(
            Path::new(&configuration.executable_path),
            &directory,
            &directory,
            &Cancellation::new(),
            configuration.debug_diagnostics,
        )?;
        policy::validate_selection(&configuration, &discovery.models)?;
        persistence::save_configuration(&self.writer()?.store, &configuration)?;
        Ok(())
    }
    /// Admits an explicit action from a posted human comment and the displayed conversation revision.
    /// Returns Preparing/Pending after freezing its input; owned source capture continues off-lock.
    /// Ordered requests coalesce a waiting session and refresh its authorized context at dispatch.
    /// Other actions freeze their posted versions; an admitted UUID retry retains its original outcome.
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
        {
            let state = self.writer()?;
            if let Some(run) = persistence::load(&state.store.connection, run_id)? {
                let identity = capture::identity(&state, &run)?;
                if run.conversation_id != conversation_id
                    || run.captured_message_version != expected_message_version
                    || identity.action.intent != intent
                    || identity.action.trigger_message_id != trigger_message_id
                    || identity.selected_refinement_proposal_id.as_deref() != refinement_proposal_id
                {
                    return Err(WorkbenchError::Conflict(
                        "This identity belongs to another captured request.".into(),
                    ));
                }
                return Ok(run);
            }
        }
        if intent == AgentActionIntent::RequestEdit
            && self
                .editing_activity_for_conversation(conversation_id)?
                .effective_mode
                != scheduling::EditingMode::ParallelSessions
        {
            return self.enqueue_editing_action(
                conversation_id,
                run_id,
                expected_message_version,
                trigger_message_id,
                refinement_proposal_id,
                None,
            );
        }
        self.begin_captured_action(
            conversation_id,
            run_id,
            expected_message_version,
            refinement_proposal_id,
            (intent, trigger_message_id),
            None,
            None,
        )
    }

    /// Reads explicit action attribution without starting a provider.
    pub fn agent_action(&self, run_id: &str) -> Result<AgentAction, WorkbenchError> {
        let state = self.writer()?;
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
        action_request: (AgentActionIntent, &str),
        queued: Option<capture::FrozenInput>,
        run_now_version: Option<i64>,
    ) -> Result<AgentRun, WorkbenchError> {
        crate::conversations::valid_id(run_id)?;
        // Prepare without the writer: a new capture's repository walk and template files.
        // Errors surface only if this admission needs them, so identical retries still replay.
        let admission = if queued.is_none() {
            capture::AdmissionContext::prepare(&self.core, conversation_id)
        } else {
            Err(WorkbenchError::RecoveryRequired(
                "A queued admission has no fresh capture context.".into(),
            ))
        };
        let state = self.writer()?;
        persistence::recover_published(&state)?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        crate::conversations::deletion::require_live(&transaction, conversation_id)?;
        if let Some(version) = run_now_version {
            scheduling::claim_parallel_dispatch(&state, run_id, version)?;
        }
        if let Some(run) = persistence::load(&transaction, run_id)?
            && run.status != AgentRunStatus::Queued
        {
            let identity = capture::identity(&state, &run)?;
            if (
                identity.action.intent,
                identity.action.trigger_message_id.as_str(),
            ) != action_request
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
        let editing_worker: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM editing_jobs WHERE id=?1 AND mode='SingleWorker')",
            [run_id],
            |r| r.get(0),
        )?;
        let admitted_conversation =
            crate::conversations::required_conversation(&transaction, conversation_id)?;
        // A Git checkout that is changing this specification's folder refuses new turns.
        let admitted_path: String = transaction.query_row(
            "SELECT path FROM specifications WHERE id=?1",
            [&admitted_conversation.specification_id],
            |row| row.get(0),
        )?;
        state
            .checkouts
            .require_unreserved(std::path::Path::new(&admitted_path))?;
        if action_request.0 == AgentActionIntent::RequestEdit {
            let conversation = &admitted_conversation;
            scheduling::generation(&state, &conversation.specification_id)?;
            if queued.is_none() {
                scheduling::require_editing_admission(
                    &state.store,
                    &conversation.specification_id,
                )?;
                let parallel: bool = transaction.query_row(
                    "SELECT effective_mode='ParallelSessions' FROM editing_specs WHERE specification_id=?1",
                    [&conversation.specification_id], |row| row.get(0),
                )?;
                if !parallel {
                    return Err(WorkbenchError::Conflict("The session run mode changed before this request was admitted. Retry the retained request to use the selected mode.".into()));
                }
            }
        }
        let lease=ownership::RunLease::acquire(&state.store.directory,run_id)?.ok_or_else(|| transport::unavailable("This run identity is currently being admitted by another owner. Retry the same request."))?;
        let count: i64 =
            transaction.query_row("SELECT COUNT(*) FROM agent_reservations", [], |row| {
                row.get(0)
            })?;
        if count >= AGENT_CAPACITY {
            return Err(capacity_reached());
        }
        let busy: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE conversation_id=?1 AND editing_worker=?2)",
            params![conversation_id,editing_worker],
            |row| row.get(0),
        )?;
        if busy {
            return Err(WorkbenchError::Conflict(
                "This discussion already has an active agent turn.".into(),
            ));
        }
        let mut active = recover_lock(&self.agents.active);
        active.retain(|_, run| !run.worker.is_finished());
        if active.values().any(|run| {
            run.conversation_id == conversation_id && run.editing_worker == editing_worker
        }) {
            return Err(WorkbenchError::Conflict("This discussion already has an active agent turn. Stop or finish it before another Ask.".into()));
        }
        if active.len() as i64 >= AGENT_CAPACITY {
            return Err(capacity_reached());
        }
        let configuration = match &queued {
            Some(input) => input.configuration.clone(),
            None => persistence::configuration(&state.store)?.ok_or_else(|| {
                transport::unavailable("Configure Codex and select a model before Ask.")
            })?,
        };
        let frozen = match queued {
            Some(mut input) => {
                scheduling::require_dispatch(&state, run_id)?;
                input.refresh_queued_session(&state)?;
                input
            }
            None => capture::freeze_prepared(
                &state,
                conversation_id,
                expected_message_version,
                &configuration,
                refinement_proposal_id,
                action_request,
                admission,
            )?,
        };
        let context_id =
            if let Some(context) = scheduling::worker_context(&state, run_id, &configuration)? {
                context
            } else {
                transaction
                    .query_row(
                        "SELECT context_id FROM agent_contexts WHERE conversation_id=?1",
                        [conversation_id],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?
                    .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
            };
        if !editing_worker {
            transaction.execute(
                "INSERT OR IGNORE INTO agent_contexts(conversation_id,context_id) VALUES(?1,?2)",
                params![conversation_id, context_id],
            )?;
        }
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
            "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET snapshot=excluded.snapshot",
            params![run_id, conversation_id, serde_json::to_string(&run)?],
        )?;
        let input = serde_json::to_string(&frozen)?;
        transaction.execute(
            "INSERT OR IGNORE INTO agent_admissions(run_id,input,digest) VALUES(?1,?2,?3)",
            params![run_id, input, crate::files::digest(input.as_bytes())],
        )?;
        transaction.execute("INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id,editing_worker) VALUES(?1,?2,?3,?4,?5)",params![run_id,conversation_id,conversation.specification_id,lease.token,editing_worker])?;
        transaction.commit()?;
        // The committed reservation now fences capacity and the discussion; the worker thread is
        // started without the writer or the lifecycle lock (lock order: writer, then active).
        drop(active);
        persistence::publish_run(&state, run_id)?;
        drop(state);
        let storage_directory = self.core.directory().to_path_buf();
        let cancellation = Cancellation::new();
        let (commands, receiver) = mpsc::sync_channel(4);
        let worker_state = self.core.clone();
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
                let state = self.writer()?;
                persistence::save(&state.store.connection, &run)?;
                scheduling::settle_mode_transition(&state.store, &run.specification_id)?;
                persistence::publish_run(&state, run_id)?;
                return Ok(run);
            }
        };
        recover_lock(&self.agents.active).insert(
            run_id.into(),
            ActiveRun {
                conversation_id: conversation_id.into(),
                specification_id: conversation.specification_id,
                editing_worker,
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
        let state = self.writer()?;
        // The writer fence covers separate Workbench instances as well as this instance's mutex.
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        persistence::load(&transaction, run_id)
    }

    pub fn agent_run(&self, run_id: &str) -> Result<AgentRun, WorkbenchError> {
        persistence::load(&self.writer()?.store.connection, run_id)?
            .ok_or_else(|| transport::unavailable("Agent run is unavailable."))
    }
    pub fn list_agent_runs(&self, conversation_id: &str) -> Result<Vec<AgentRun>, WorkbenchError> {
        let state = self.writer()?;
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
            let state = self.writer()?;
            persistence::recover_published(&state)?;
            state.store.connection.execute(
                "UPDATE agent_reservations SET cancel_requested=1 WHERE run_id=?1",
                [run_id],
            )?;
        }
        let active = recover_lock(&self.agents.active).remove(run_id);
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
    /// Reports durable provider reservations across personal and specification-worker sessions.
    /// This read neither requests cancellation nor recovers or changes retained run state.
    pub fn has_active_agents(&self) -> Result<bool, WorkbenchError> {
        Ok(self.writer()?.store.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_reservations)",
            [],
            |row| row.get(0),
        )?)
    }

    /// Requests cancellation across instances and joins local workers. Returns an error while
    /// a foreign owner is still stopping; success confirms that no durable reservation remains.
    pub fn stop_all_agents(&self) -> Result<(), WorkbenchError> {
        self.scheduling.stop_and_join()?;
        {
            let state = self.writer()?;
            persistence::recover_published(&state)?;
            state
                .store
                .connection
                .execute("UPDATE agent_reservations SET cancel_requested=1", [])?;
            let paused = state
                .store
                .connection
                .prepare("UPDATE editing_specs SET paused=1,reason='Queue paused during shutdown',revision=revision+1 WHERE EXISTS(SELECT 1 FROM editing_jobs j WHERE j.specification_id=editing_specs.specification_id AND j.state IN('Queued','Running','WaitingForReview','RecoveryRequired','NeedsResubmission')) RETURNING specification_id")?
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            for specification_id in paused {
                scheduling::publish_editing(&state, &specification_id)?;
            }
        }
        let active = recover_lock(&self.agents.active)
            .drain()
            .map(|(_, run)| run)
            .collect::<Vec<_>>();
        for run in &active {
            run.cancellation.cancel();
        }
        for run in active {
            run.worker
                .join()
                .map_err(|_| transport::unavailable("Provider worker stopped unexpectedly."))??;
        }
        let state = self.writer()?;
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
        let state = self.writer()?;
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
        let active = recover_lock(&self.agents.active);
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

/// The typed refusal when every provider turn is in use; queue dispatchers retry it by variant.
fn capacity_reached() -> WorkbenchError {
    WorkbenchError::AgentCapacity(
        "Four agent conversations are already active. Finish or stop a turn first.".into(),
    )
}

/// Owns the OS lease from durable admission through preparation and the provider's terminal result.
fn prepare_run(
    state: std::sync::Arc<crate::CoreState>,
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
        // A committed stop request is visible to readers; the writer is not needed to observe it.
        let reads = state
            .reads()
            .map_err(|_| transport::unavailable("Workbench storage is unavailable."))?;
        if persistence::cancellation_requested(&reads, &run.run_id)? {
            cancellation.cancel();
        }
        cancellation.check()
    };
    let prepared = (|| {
        capture::discard_pending(&directory, &run.run_id)?;
        let capture = capture::build(&directory, &run.run_id, frozen, &cancellation, &checkpoint)?;
        checkpoint()?;
        let state = state
            .writer()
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
        persistence::publish_run(&state, &ready.run_id)?;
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
                    .writer()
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
                .writer()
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
            scheduling::settle_mode_transition(&state.store, &run.specification_id)?;
            persistence::publish_run(&state, &run.run_id)?;
        }
    }
    drop(lease);
    Ok(())
}
