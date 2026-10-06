//! Versioned queue commands acknowledge immutable input before provider/source capture.
use super::*;
impl Workbench {
    pub fn editing_options(&self) -> Result<EditingOptions, WorkbenchError> {
        Ok(options(&self.writer()?.store, None)?.0)
    }
    /// Saves defaults for future jobs/specifications without changing captured or effective selections.
    pub fn save_editing_options(&self, value: EditingOptions) -> Result<(), WorkbenchError> {
        value.validate()?;
        let state = self.writer()?;
        state.store.connection.execute(
            "UPDATE editing_defaults SET options=?1 WHERE id=1",
            [serde_json::to_string(&value)?],
        )?;
        state.publish(ChangeKind::SettingsChanged {
            area: SettingsArea::AgentEdits,
        })?;
        Ok(())
    }
    /// Saves inheritable job configuration; None explicitly restores use of app defaults.
    pub fn save_specification_editing_options(
        &self,
        id: &str,
        value: Option<EditingOptions>,
        revision: i64,
    ) -> Result<EditingActivity, WorkbenchError> {
        if let Some(value) = &value {
            value.validate()?;
        }
        {
            let state = self.writer()?;
            let changed=state.store.connection.execute("UPDATE editing_specs SET options=?2,revision=revision+1 WHERE specification_id=?1 AND revision=?3",params![id,value.map(|v|serde_json::to_string(&v)).transpose()?,revision])?;
            if changed != 1 {
                return Err(stale());
            }
            publish_editing(&state, id)?;
        }
        self.editing_activity(id)
    }
    pub fn editing_activity_for_conversation(
        &self,
        id: &str,
    ) -> Result<EditingActivity, WorkbenchError> {
        let spec = {
            let state = self.writer()?;
            crate::conversations::required_conversation(&state.store.connection, id)?
                .specification_id
        };
        self.editing_activity(&spec)
    }
    /// Cheap read-only queue freshness: the revision `EditingChanged` notices carry. It never
    /// reconstructs history, writes state, or starts or wakes a dispatcher.
    pub fn editing_queue_revision(&self, id: &str) -> Result<i64, WorkbenchError> {
        Ok(self.writer()?.store.connection.query_row(
            "SELECT revision FROM editing_specs WHERE specification_id=?1",
            [id],
            |row| row.get(0),
        )?)
    }
    /// Read-only receipt refresh cannot resume a queue or launch any provider.
    pub fn editing_activity(&self, id: &str) -> Result<EditingActivity, WorkbenchError> {
        let state = self.writer()?;
        activity(&state, id, true)
    }
    /// Applies only to the next explicit worker submission; this command starts no provider.
    ///
    /// # Errors
    ///
    /// [`WorkbenchError::Unavailable`] for Compact when the worker's provider cannot compact its
    /// context ([`EditingActivity::compact_context`]); Fresh context is always accepted.
    pub fn next_worker_context(
        &self,
        id: &str,
        revision: i64,
        compact: bool,
    ) -> Result<EditingActivity, WorkbenchError> {
        {
            let state = self.writer()?;
            if compact {
                let options = options(&state.store, Some(id))?.0;
                if let Some(provider) = super::state::worker_provider(&state.store, &options)?
                    && provider.compact_context() == Capability::Unavailable
                {
                    return Err(super::super::unavailable(&format!(
                        "{} cannot compact its context. Choose Fresh context instead.",
                        provider.display_name()
                    )));
                }
            }
            let changed=state.store.connection.execute("UPDATE editing_specs SET next_context_action=?3,revision=revision+1 WHERE specification_id=?1 AND revision=?2",params![id,revision,if compact{"Compact"}else{"Fresh"}])?;
            if changed != 1 {
                return Err(stale());
            }
            publish_editing(&state, id)?;
        }
        self.editing_activity(id)
    }
    /// Changes mode immediately when idle; existing work keeps its captured mode until settlement.
    pub fn select_editing_mode(
        &self,
        id: &str,
        mode: EditingMode,
        revision: i64,
    ) -> Result<EditingActivity, WorkbenchError> {
        {
            let state = self.writer()?;
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let n=transaction.execute("UPDATE editing_specs SET selected_mode=?2,saved_version=saved_version+1,revision=revision+1 WHERE specification_id=?1 AND revision=?3",params![id,encoded(&mode)?,revision])?;
            if n != 1 {
                return Err(stale());
            }
            settle_mode_transition(&state.store, id)?;
            transaction.commit()?;
            publish_editing(&state, id)?;
        }
        self.editing_activity(id)
    }
    /// Acknowledges immutable input before dispatch; retrying its identity cannot create another job.
    /// The provider choice is the discussion's saved composer model, else the worker override
    /// (Single worker), else the Settings defaults.
    pub fn enqueue_editing_action(
        &self,
        conversation_id: &str,
        run_id: &str,
        message_version: i64,
        trigger_id: &str,
        refinement: Option<&str>,
        requires: Option<&str>,
    ) -> Result<AgentRun, WorkbenchError> {
        self.enqueue_editing_action_with_choice(
            conversation_id,
            run_id,
            message_version,
            trigger_id,
            refinement,
            requires,
            None,
        )
    }

    /// [`Self::enqueue_editing_action`] with an explicit per-turn choice (REQ-054.2). A Single
    /// worker job's model and effort are replaced at dispatch when the specification has a
    /// worker override then.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn enqueue_editing_action_with_choice(
        &self,
        conversation_id: &str,
        run_id: &str,
        message_version: i64,
        trigger_id: &str,
        refinement: Option<&str>,
        requires: Option<&str>,
        choice: Option<AgentChoice>,
    ) -> Result<AgentRun, WorkbenchError> {
        crate::conversations::valid_id(run_id)?;
        // Prepare the capture's repository walk, templates and choices without the writer; an
        // error surfaces only if this submission needs a new capture.
        let preparation = TurnPreparation::prepare(
            &self.core,
            capture::AdmissionContext::prepare(&self.core, conversation_id),
            choice,
        );
        let enqueued = {
            let state = self.writer()?;
            let tx = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let enqueued = Self::enqueue_queued(
                &state,
                &tx,
                QueuedRequest {
                    conversation_id,
                    run_id,
                    message_version,
                    trigger_id,
                    refinement,
                    requires,
                },
                preparation,
            )?;
            if enqueued.existing {
                return Ok(enqueued.run);
            }
            tx.commit()?;
            for old in &enqueued.replaced {
                persistence::publish_run(&state, old)?;
            }
            persistence::publish_run(&state, run_id)?;
            enqueued
        };
        self.wake_editing_queue(&enqueued.run.specification_id)?;
        Ok(enqueued.run)
    }

    /// Writes one editing admission into the durable queue inside the caller's open
    /// `BEGIN IMMEDIATE` transaction on `state`'s writer, coalescing the chat's waiting job at the
    /// same position. Commits nothing; the caller commits, publishes the new and replaced runs
    /// and wakes the queue. An identical retry returns the stored run with `existing` set.
    pub(in crate::agent) fn enqueue_queued(
        state: &WriterSection<'_>,
        tx: &rusqlite::Connection,
        request: QueuedRequest<'_>,
        preparation: TurnPreparation,
    ) -> Result<Enqueued, WorkbenchError> {
        let QueuedRequest {
            conversation_id,
            run_id,
            message_version,
            trigger_id,
            refinement,
            requires,
        } = request;
        let TurnPreparation {
            context: admission,
            choice,
        } = preparation;
        if let Some(run) = persistence::load(tx, run_id)? {
            let identity = capture::identity(state, &run)?;
            let dependency: Option<String> = tx.query_row(
                "SELECT requires_job_id FROM editing_jobs WHERE id=?1",
                [run_id],
                |r| r.get(0),
            )?;
            if run.conversation_id != conversation_id
                || run.captured_message_version != message_version
                || identity.action.trigger_message_id != trigger_id
                || identity.selected_refinement_proposal_id.as_deref() != refinement
                || !persistence::admission(tx, run_id)?
                    .matches_queue_dependency(requires, dependency.as_deref())
            {
                return Err(stale());
            }
            return Ok(Enqueued {
                run,
                replaced: Vec::new(),
                position: 0,
                existing: true,
            });
        }
        let conversation = crate::conversations::required_conversation(tx, conversation_id)?;
        crate::conversations::deletion::require_live(tx, conversation_id)?;
        let id = &conversation.specification_id;
        // An untrusted project accepts no editing job (D39); dispatch checks again on admission.
        crate::projects::require_trusted_specification(tx, id)?;
        let activated_generation = generation(state, id)?;
        let mode: EditingMode = decoded(tx.query_row(
            "SELECT effective_mode FROM editing_specs WHERE specification_id=?1",
            [id],
            |r| r.get(0),
        )?)?;
        if mode == EditingMode::ParallelSessions {
            return Err(WorkbenchError::InvalidInput(
                "Parallel sessions submit directly to the originating agent.".into(),
            ));
        }
        let waiting = tx.prepare("SELECT id,ordinal,requires_job_id FROM editing_jobs WHERE conversation_id=?1 AND specification_id=?2 AND mode=?3 AND state='Queued' ORDER BY ordinal")?
                .query_map(params![conversation_id,id,encoded(&mode)?], |row| Ok((row.get::<_, String>(0)?,row.get::<_, i64>(1)?,row.get::<_, Option<String>>(2)?)))?
                .collect::<Result<Vec<_>,_>>()?;
        if waiting.is_empty() {
            require_editing_admission(&state.store, id)?;
        }
        let ordinal = match waiting.first() {
            Some((_, ordinal, _)) => *ordinal,
            None => tx.query_row(
                "SELECT COALESCE(MAX(ordinal),0)+1 FROM editing_jobs WHERE specification_id=?1",
                [id],
                |r| r.get(0),
            )?,
        };
        let mut prerequisites = Vec::new();
        for required in waiting
            .iter()
            .filter_map(|(_, _, requires)| requires.as_deref())
            .chain(requires)
        {
            if !waiting.iter().any(|(old, _, _)| old == required)
                && !prerequisites.contains(&required)
            {
                prerequisites.push(required);
            }
        }
        if prerequisites.len() > 1 {
            return Err(WorkbenchError::Conflict("This waiting session has distinct required results. Revise its dependencies explicitly before combining requests.".into()));
        }
        let required = prerequisites.first().copied();
        if let Some(required) = required {
            let valid: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM editing_jobs WHERE id=?1 AND specification_id=?2 AND ordinal<?3)",params![required,id,ordinal],|row|row.get(0))?;
            if !valid {
                return Err(WorkbenchError::Conflict("Combining this waiting session would move it before its required result. Revise its dependencies explicitly.".into()));
            }
        }
        for (old, _, _) in &waiting {
            if super::ownership::RunLease::acquire(&state.store.directory, old)?.is_none() {
                return Err(stale());
            }
        }
        let selected_options = options(&state.store, Some(id))?.0;
        let saved = crate::conversations::preferences::for_conversation(tx, conversation_id)?.model;
        let worker = match (
            mode,
            &selected_options.worker_model,
            &selected_options.worker_reasoning,
        ) {
            (EditingMode::SingleWorker, Some(model), Some(reasoning)) => {
                Some((model, reasoning.as_str()))
            }
            _ => None,
        };
        let configuration = choice?.resolve(saved.as_ref(), worker)?;
        let mut frozen = capture::freeze_prepared(
            state,
            conversation_id,
            message_version,
            &configuration,
            refinement,
            (AgentActionIntent::RequestEdit, trigger_id),
            admission,
        )?;
        frozen.prepare_queued(mode, selected_options.clone())?;
        frozen.queue_dependency(requires);
        let next: Option<String> = tx.query_row(
            "SELECT next_context_action FROM editing_specs WHERE specification_id=?1",
            [id],
            |r| r.get(0),
        )?;
        if mode == EditingMode::SingleWorker {
            frozen.worker_context_action(next.as_deref())?;
            tx.execute(
                "UPDATE editing_specs SET next_context_action=NULL WHERE specification_id=?1",
                [id],
            )?;
        }
        let input = serde_json::to_string(&frozen)?;
        for (old, _, _) in &waiting {
            tx.execute("UPDATE editing_jobs SET state='Skipped',version=version+1,diagnostic='Superseded by an updated queued session' WHERE id=?1", [old])?;
            let mut previous = persistence::load(tx, old)?.ok_or_else(stale)?;
            if previous.status != AgentRunStatus::Queued {
                return Err(stale());
            }
            previous.status = AgentRunStatus::Stopped;
            previous.error = Some("Superseded by an updated queued session.".into());
            persistence::save(tx, &previous)?;
        }
        let (count,bytes):(i64,i64)=tx.query_row("SELECT COUNT(*),COALESCE(SUM(length(CAST(input AS BLOB))),0) FROM editing_jobs WHERE specification_id=?1 AND state IN('Queued','Running','WaitingForReview','NeedsResubmission','RecoveryRequired')",[id],|r|Ok((r.get(0)?,r.get(1)?)))?;
        if count >= 100 || bytes + input.len() as i64 > 8 * 1024 * 1024 {
            return Err(WorkbenchError::Limit("This specification's queue exceeds 100 unsettled jobs or 8 MiB. Settle or remove waiting work first.".into()));
        }
        let context_id = tx
            .query_row(
                "SELECT context_id FROM agent_contexts WHERE conversation_id=?1",
                [conversation_id],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let run = AgentRun {
            run_id: run_id.into(),
            conversation_id: conversation_id.into(),
            specification_id: id.clone(),
            captured_message_version: message_version,
            context_id,
            status: AgentRunStatus::Queued,
            requested_model: frozen.configuration.model.clone(),
            requested_reasoning_effort: frozen.configuration.reasoning_effort.clone(),
            effective_model: None,
            effective_reasoning_effort: None,
            provisional_text: String::new(),
            error: None,
            question_request: None,
            capture: AgentCaptureState::Pending,
        };
        tx.execute(
            "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
            params![run_id, conversation_id, serde_json::to_string(&run)?],
        )?;
        tx.execute(
            "INSERT INTO agent_admissions(run_id,input,digest) VALUES(?1,?2,?3)",
            params![run_id, input, crate::files::digest(input.as_bytes())],
        )?;
        tx.execute("INSERT INTO editing_jobs(id,specification_id,conversation_id,mode,generation,ordinal,input,digest,requires_job_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",params![run_id,id,conversation_id,encoded(&mode)?,activated_generation,ordinal,input,crate::files::digest(input.as_bytes()),required])?;
        for (old, _, _) in &waiting {
            tx.execute("UPDATE editing_jobs SET requires_job_id=?2,version=version+1 WHERE requires_job_id=?1 AND state IN('Queued','NeedsResubmission')", params![old,run_id])?;
        }
        if let Some((old, _, _)) = waiting.first() {
            tx.execute(
                "UPDATE editing_jobs SET supersedes_job_id=?2 WHERE id=?1",
                params![run_id, old],
            )?;
            tx.execute("INSERT INTO editing_context_events(specification_id,run_id,kind) VALUES(?1,?2,'Waiting session updated without changing its queue position')",params![id,run_id])?;
        }
        bump_revision(tx, id)?;
        let position: i64 = tx.query_row(
                "SELECT COUNT(*) FROM editing_jobs WHERE specification_id=?1 AND state IN('Queued','NeedsResubmission') AND ordinal<=?2",
                params![id, ordinal],
                |r| r.get(0),
            )?;
        Ok(Enqueued {
            run,
            replaced: waiting.into_iter().map(|(old, _, _)| old).collect(),
            position,
            existing: false,
        })
    }
    /// Runs one independent waiting Sequential request in its originating chat, retaining its
    /// frozen instruction/settings and run identity. Admission atomically claims the job; normal
    /// capacity, conversation, project and source checks can refuse it without changing the queue.
    pub fn run_queued_edit_now(&self, id: &str, version: i64) -> Result<AgentRun, WorkbenchError> {
        let (run, frozen) = {
            let state = self.writer()?;
            let run = persistence::load(&state.store.connection, id)?.ok_or_else(stale)?;
            let frozen = persistence::admission(&state.store.connection, id)?;
            (run, frozen)
        };
        let identity = frozen.identity();
        self.begin_captured_action(
            CapturedRequest {
                conversation_id: &run.conversation_id,
                run_id: id,
                expected_message_version: run.captured_message_version,
                refinement_proposal_id: identity.selected_refinement_proposal_id.as_deref(),
                action: (
                    AgentActionIntent::RequestEdit,
                    &identity.action.trigger_message_id,
                ),
                queued: Some(frozen),
                run_now_version: Some(version),
            },
            None,
        )
    }
    /// Pause does not cancel or claim settlement of an already running provider/source operation.
    pub fn pause_editing_queue(
        &self,
        id: &str,
        revision: i64,
    ) -> Result<EditingActivity, WorkbenchError> {
        self.change_queue(id, revision, true)?;
        self.editing_activity(id)
    }
    /// Explicit resume skips settled failed predecessors only when requested; uncertain attempts remain held.
    pub fn resume_editing_queue(
        &self,
        id: &str,
        revision: i64,
        continue_after_failure: bool,
    ) -> Result<EditingActivity, WorkbenchError> {
        {
            let state = self.writer()?;
            generation(&state, id)?;
            let tx = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            if continue_after_failure {
                tx.execute(
                    &format!(
                        "UPDATE editing_jobs SET state='Skipped',version=version+1 WHERE specification_id=?1 AND {}",
                        super::presentation::HOLDS_QUEUE_UNTIL_SKIPPED
                    ),
                    [id],
                )?;
            }
            let n=tx.execute("UPDATE editing_specs SET paused=0,reason=NULL,revision=revision+1 WHERE specification_id=?1 AND revision=?2",params![id,revision])?;
            if n != 1 {
                return Err(stale());
            }
            tx.commit()?;
            publish_editing(&state, id)?;
        }
        self.clear_editing_dispatch_failure(id);
        self.wake_editing_queue(id)?;
        self.editing_activity(id)
    }
    fn change_queue(&self, id: &str, revision: i64, paused: bool) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        let n=state.store.connection.execute("UPDATE editing_specs SET paused=?3,reason='Queue paused',revision=revision+1 WHERE specification_id=?1 AND revision=?2",params![id,revision,paused])?;
        if n != 1 {
            return Err(stale());
        }
        publish_editing(&state, id)
    }
    /// Moves only waiting jobs and refuses prerequisite order violations under the same writer transaction.
    pub fn reorder_editing_queue(
        &self,
        id: &str,
        revision: i64,
        job_ids: Vec<String>,
    ) -> Result<EditingActivity, WorkbenchError> {
        {
            let state = self.writer()?;
            let tx = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let expected=tx.prepare("SELECT id FROM editing_jobs WHERE specification_id=?1 AND state='Queued' ORDER BY ordinal")?.query_map([id],|r|r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
            if job_ids.len() != expected.len()
                || job_ids.iter().any(|j| !expected.contains(j))
                || job_ids
                    .iter()
                    .enumerate()
                    .any(|(i, j)| job_ids[..i].contains(j))
            {
                return Err(stale());
            }
            let dependencies = job_ids
                .iter()
                .map(|job| {
                    tx.query_row(
                        "SELECT requires_job_id FROM editing_jobs WHERE id=?1",
                        [job],
                        |r| r.get::<_, Option<String>>(0),
                    )
                })
                .collect::<Result<Vec<_>, _>>()?;
            let order: Vec<(&str, Option<&str>)> = job_ids
                .iter()
                .map(String::as_str)
                .zip(dependencies.iter().map(Option::as_deref))
                .collect();
            if !super::presentation::respects_prerequisites(&order) {
                return Err(WorkbenchError::Conflict(
                    "Reordering would place a job before its required result.".into(),
                ));
            }
            let start: i64 = tx.query_row(
                "SELECT COALESCE(MAX(ordinal),0)+1 FROM editing_jobs WHERE specification_id=?1",
                [id],
                |r| r.get(0),
            )?;
            let n=tx.execute("UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?1 AND revision=?2",params![id,revision])?;
            if n != 1 {
                return Err(stale());
            }
            for (index, job) in job_ids.iter().enumerate() {
                tx.execute(
                    "UPDATE editing_jobs SET ordinal=?2,version=version+1 WHERE id=?1",
                    params![job, start + index as i64],
                )?;
            }
            tx.commit()?;
            publish_editing(&state, id)?;
        }
        self.editing_activity(id)
    }
    /// Explicitly revises waiting input, preserving the superseded version and its original attribution.
    /// The new mode/context contract is chosen by the user; dependent waiting jobs follow the logical result.
    pub fn revise_queued_edit(
        &self,
        id: &str,
        version: i64,
        queue_revision: i64,
        new_id: &str,
        instruction: &str,
        requires: Option<&str>,
    ) -> Result<EditingActivity, WorkbenchError> {
        crate::conversations::valid_id(new_id)?;
        let spec = {
            let state = self.writer()?;
            let tx = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let (spec,conversation,ordinal):(String,String,i64)=tx.query_row("SELECT specification_id,conversation_id,ordinal FROM editing_jobs WHERE id=?1 AND version=?2 AND state IN('Queued','NeedsResubmission','Failed','Rejected','Cancelled','RecoveryRequired','NeedsClarification')",params![id,version],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(stale)?;
            generation(&state, &spec)?;
            crate::review::require_no_reservation(&state.store.connection, &spec)?;
            if super::ownership::RunLease::acquire(&state.store.directory, id)?.is_none() {
                return Err(stale());
            }
            crate::conversations::deletion::require_live(&tx, &conversation)?;
            let mode: EditingMode = decoded(tx.query_row(
                "SELECT effective_mode FROM editing_specs WHERE specification_id=?1",
                [&spec],
                |r| r.get(0),
            )?)?;
            if let Some(required) = requires {
                let valid:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM editing_jobs WHERE id=?1 AND specification_id=?2 AND ordinal<?3 AND id!=?4)",params![required,spec,ordinal,id],|r|r.get(0))?;
                if !valid {
                    return Err(WorkbenchError::InvalidInput(
                        "A prerequisite must remain earlier in this specification's queue.".into(),
                    ));
                }
            }
            let mut frozen = persistence::admission(&tx, id)?;
            frozen.revise_instruction(instruction, &state.store)?;
            let mut settings = options(&state.store, Some(&spec))?.0;
            settings.fresh_context = true;
            frozen.prepare_queued(mode, settings)?;
            frozen.queue_dependency(requires);
            let input = serde_json::to_string(&frozen)?;
            let bytes:i64=tx.query_row("SELECT COALESCE(SUM(length(CAST(input AS BLOB))),0) FROM editing_jobs WHERE specification_id=?1 AND state IN('Queued','Running','WaitingForReview','NeedsResubmission','RecoveryRequired') AND id!=?2",params![spec,id],|r|r.get(0))?;
            if bytes + input.len() as i64 > 8 * 1024 * 1024 {
                return Err(WorkbenchError::Limit("Queue input exceeds 8 MiB.".into()));
            }
            let changed=tx.execute("UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?1 AND revision=?2",params![spec,queue_revision])?;
            if changed != 1 {
                return Err(stale());
            }
            let mut run = persistence::load(&tx, id)?.ok_or_else(stale)?;
            run.run_id = new_id.into();
            run.status = AgentRunStatus::Queued;
            run.context_id = uuid::Uuid::new_v4().to_string();
            run.error = None;
            tx.execute(
                "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
                params![new_id, conversation, serde_json::to_string(&run)?],
            )?;
            tx.execute(
                "INSERT INTO agent_admissions(run_id,input,digest) VALUES(?1,?2,?3)",
                params![new_id, input, crate::files::digest(input.as_bytes())],
            )?;
            tx.execute("INSERT INTO editing_jobs(id,specification_id,conversation_id,mode,generation,ordinal,input,digest,requires_job_id,supersedes_job_id) VALUES(?1,?2,?3,?4,(SELECT generation FROM editing_specs WHERE specification_id=?2),?5,?6,?7,?8,?9)",params![new_id,spec,conversation,encoded(&mode)?,ordinal,input,crate::files::digest(input.as_bytes()),requires,id])?;
            tx.execute("UPDATE editing_jobs SET state='Skipped',version=version+1,diagnostic='Superseded by an explicitly revised request' WHERE id=?1",[id])?;
            tx.execute("UPDATE editing_jobs SET requires_job_id=?2,version=version+1 WHERE requires_job_id=?1 AND state IN('Queued','NeedsResubmission')",params![id,new_id])?;
            let mut old = persistence::load(&tx, id)?.ok_or_else(stale)?;
            if old.status == AgentRunStatus::Queued {
                old.status = AgentRunStatus::Stopped;
                old.error = Some("Superseded by an explicitly revised queued request.".into());
            }
            persistence::save(&tx, &old)?;
            tx.commit()?;
            persistence::publish_run(&state, id)?;
            persistence::publish_run(&state, new_id)?;
            spec
        };
        self.editing_activity(&spec)
    }
    /// Withdrawing waiting input preserves its posted comment and immutable execution evidence.
    pub fn cancel_queued_edit(&self, id: &str, version: i64) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        let tx = state.store.connection.unchecked_transaction()?;
        let n=tx.execute("UPDATE editing_jobs SET state='Cancelled',version=version+1 WHERE id=?1 AND version=?2 AND state IN('Queued','NeedsResubmission')",params![id,version])?;
        if n != 1 {
            return Err(stale());
        }
        let mut run = persistence::load(&tx, id)?.ok_or_else(stale)?;
        run.status = AgentRunStatus::Stopped;
        run.error = Some("Queued request withdrawn before dispatch.".into());
        persistence::save(&tx, &run)?;
        bump_revision(&tx, &run.specification_id)?;
        tx.commit()?;
        settle_mode_transition(&state.store, &run.specification_id)?;
        persistence::publish_run(&state, id)
    }
}

/// One editing submission for the durable queue.
pub(in crate::agent) struct QueuedRequest<'a> {
    pub conversation_id: &'a str,
    pub run_id: &'a str,
    pub message_version: i64,
    pub trigger_id: &'a str,
    pub refinement: Option<&'a str>,
    pub requires: Option<&'a str>,
}

/// The queue admission written by [`Workbench::enqueue_queued`].
pub(in crate::agent) struct Enqueued {
    pub run: AgentRun,
    /// The chat's waiting jobs this admission replaced at the same position.
    pub replaced: Vec<String>,
    /// One-based position among the specification's waiting jobs (`Queued` or
    /// `NeedsResubmission`) in queue order; 0 for a replayed admission.
    pub position: i64,
    /// The identity was already admitted with the same request; nothing was written.
    pub existing: bool,
}
