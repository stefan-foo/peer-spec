//! Versioned queue commands acknowledge immutable input before provider/source capture.
use super::*;

/// A waiting request, including a retry or revision, starts with its frozen choices and no
/// provider output or capture evidence from an earlier attempt.
fn insert_queued_run(
    tx: &rusqlite::Connection,
    run_id: &str,
    conversation_id: &str,
    specification_id: &str,
    message_version: i64,
    context_id: String,
    frozen: &capture::FrozenInput,
) -> Result<AgentRun, WorkbenchError> {
    let run = AgentRun {
        run_id: run_id.into(),
        conversation_id: conversation_id.into(),
        specification_id: Some(specification_id.into()),
        project_id: None,
        captured_message_version: message_version,
        context_id,
        excluded_files: Vec::new(),
        discarded_files: Vec::new(),
        workspace_notes: Vec::new(),
        trailer_issue: None,
        context_refused: false,
        correction: frozen.correction(),
        status: AgentRunStatus::Queued,
        requested_model: frozen.configuration.model.clone(),
        requested_reasoning_effort: frozen.configuration.reasoning_effort.clone(),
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
    tx.execute(
        "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
        params![run_id, conversation_id, serde_json::to_string(&run)?],
    )?;
    crate::agent::run_summaries::turn_changed(tx, conversation_id)?;
    Ok(run)
}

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
        state.publish_settings_changed(SettingsArea::AgentEdits)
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
                .require_specification()?
                .to_owned()
        };
        self.editing_activity(&spec)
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
        choose_next_context(&self.writer()?, id, revision, compact)?;
        self.editing_activity(id)
    }
    /// Changes mode when active work settles. One session transitions retain waiting requests
    /// under the selected mode; the currently executing request retains its captured authority.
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
    /// Acknowledges immutable input before dispatch; retrying its identity cannot create another
    /// job. The provider choice is the explicit per-turn `choice` (REQ-054.2), else the
    /// discussion's saved composer model, else the worker override (Single worker), else the
    /// Settings defaults. A Single worker job's model and effort are replaced at dispatch when the
    /// specification has a worker override then.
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
        intent: AgentActionIntent,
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
                    intent,
                    conversation_id,
                    run_id,
                    message_version,
                    trigger_id,
                    refinement,
                    requires,
                    capacity_wait: false,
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
        self.wake_editing_queue(enqueued.run.require_specification()?)?;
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
            intent,
            conversation_id,
            run_id,
            message_version,
            trigger_id,
            refinement,
            requires,
            capacity_wait,
        } = request;
        let TurnPreparation {
            context: admission,
            choice,
            correction,
            force_ask,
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
                || identity.action.intent != intent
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
        // A guest's owner-only discussion takes no edit (SPEC-018 REQ-116.5).
        if intent == AgentActionIntent::RequestEdit {
            crate::conversations::require_edit_allowed(tx, &conversation)?;
        }
        // A project discussion has no editing queue (SPEC-014 REQ-080.9).
        let id = &conversation.require_specification()?.to_owned();
        // An untrusted project accepts no editing job (D39); dispatch checks again on admission.
        crate::projects::require_trusted_specification(tx, id)?;
        settle_mode_transition(&state.store, id)?;
        let activated_generation = generation(state, id)?;
        let effective: EditingMode = decoded(tx.query_row(
            "SELECT effective_mode FROM editing_specs WHERE specification_id=?1",
            [id],
            |r| r.get(0),
        )?)?;
        if effective == EditingMode::ParallelSessions && !capacity_wait {
            return Err(WorkbenchError::InvalidInput(
                "Parallel sessions submit directly to the originating agent.".into(),
            ));
        }
        // An Ask deferred only by global capacity still uses its personal session and does
        // not wait for this specification's ordered edits to settle.
        let personal_ask = capacity_wait && intent == AgentActionIntent::Answer;
        let mode = if personal_ask {
            EditingMode::ParallelSessions
        } else {
            effective
        };
        // Capacity waits and One session deliver each submitted request.
        let waiting = if capacity_wait || mode == EditingMode::SingleWorker {
            Vec::new()
        } else {
            tx.prepare("SELECT id,ordinal,requires_job_id FROM editing_jobs WHERE conversation_id=?1 AND specification_id=?2 AND mode=?3 AND state='Queued' AND json_extract(input,'$.manifest.action.intent')='RequestEdit' ORDER BY ordinal")?
                .query_map(params![conversation_id,id,encoded(&mode)?], |row| Ok((row.get::<_, String>(0)?,row.get::<_, i64>(1)?,row.get::<_, Option<String>>(2)?)))?
                .collect::<Result<Vec<_>,_>>()?
        };
        if waiting.is_empty() && !personal_ask {
            require_editing_admission(&state.store, id)?;
        }
        // A follow-up in the discussion whose job waits for review revises that job (SPEC-016
        // REQ-102.8, DD-04): it takes the job's place at the head of the queue, and an update of
        // a waiting revision stays one.
        let revises: Option<(String, i64)> = match (capacity_wait, waiting.first()) {
            (true, _) => None,
            (false, Some((old, _, _))) => tx
                .query_row(
                    "SELECT w.id,w.ordinal FROM editing_jobs j JOIN editing_jobs w ON w.id=j.supersedes_job_id
                     WHERE j.id=?1 AND w.state='WaitingForReview'",
                    [old],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?,
            (false, None) => tx
                .query_row(
                    &format!(
                        "SELECT j.id,j.ordinal FROM editing_jobs j WHERE j.conversation_id=?1
                         AND j.specification_id=?2 AND j.mode=?3 AND j.state='WaitingForReview'
                         AND NOT {REVISION_PENDING} ORDER BY j.ordinal LIMIT 1"
                    ),
                    params![conversation_id, id, encoded(&mode)?],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?,
        };
        let ordinal = match (waiting.first(), &revises) {
            (_, Some((_, ordinal))) => *ordinal,
            (Some((_, ordinal, _)), None) => *ordinal,
            (None, None) => tx.query_row(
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
        configuration
            .model
            .provider
            .require_action(intent, mode == EditingMode::SingleWorker)?;
        let mut frozen = capture::freeze_prepared(
            state,
            conversation_id,
            message_version,
            &configuration,
            refinement,
            (intent, trigger_id),
            admission,
            true,
            force_ask,
        )?;
        if revises.is_some() {
            frozen.require_revision_review();
        }
        frozen.prepare_queued(mode, selected_options.clone())?;
        frozen.queue_dependency(requires);
        frozen.correct(correction);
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
        let (count,bytes):(i64,i64)=tx.query_row(&format!("SELECT COUNT(*),COALESCE(SUM(length(CAST(input AS BLOB))),0) FROM editing_jobs WHERE specification_id=?1 AND state IN{UNSETTLED_STATES}"),[id],|r|Ok((r.get(0)?,r.get(1)?)))?;
        if count >= 100 || bytes + input.len() as i64 > 8 * 1024 * 1024 {
            return Err(WorkbenchError::Limit("This specification's queue exceeds 100 unsettled jobs or 8 MiB. Settle or remove waiting work first.".into()));
        }
        let context_id = tx
            .query_row(
                "SELECT context_id FROM agent_contexts WHERE conversation_id=?1 AND closed_reason IS NULL",
                [conversation_id],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let run = insert_queued_run(
            tx,
            run_id,
            conversation_id,
            id,
            message_version,
            context_id,
            &frozen,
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
                params![run_id, revises.as_ref().map_or(old, |(waiting, _)| waiting)],
            )?;
            tx.execute("INSERT INTO editing_context_events(specification_id,run_id,kind) VALUES(?1,?2,'Waiting session updated without changing its queue position')",params![id,run_id])?;
        } else if let Some((waiting, _)) = &revises {
            tx.execute(
                "UPDATE editing_jobs SET supersedes_job_id=?2 WHERE id=?1",
                params![run_id, waiting],
            )?;
            tx.execute("INSERT INTO editing_context_events(specification_id,run_id,kind) VALUES(?1,?2,'Follow-up revises the request waiting for review')",params![id,run_id])?;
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
    /// Pause does not cancel or claim settlement of an already running provider/source operation.
    pub fn pause_editing_queue(
        &self,
        id: &str,
        revision: i64,
    ) -> Result<EditingActivity, WorkbenchError> {
        self.change_queue(id, revision, true)?;
        self.editing_activity(id)
    }
    /// Explicit resume skips settled failed predecessors only when requested; uncertain attempts
    /// remain held. A resumed queue no longer shows the session's "queue could not be restored"
    /// blocker or a kept dispatch diagnostic.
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
                skip_held_requests(&tx, id)?;
            }
            let n=tx.execute("UPDATE editing_specs SET paused=0,reason=NULL,revision=revision+1 WHERE specification_id=?1 AND revision=?2",params![id,revision])?;
            if n != 1 {
                return Err(stale());
            }
            tx.commit()?;
            publish_editing(&state, id)?;
        }
        self.cleared_after_resume(id)?;
        self.wake_editing_queue(id)?;
        self.editing_activity(id)
    }
    fn change_queue(&self, id: &str, revision: i64, paused: bool) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        let n=state.store.connection.execute("UPDATE editing_specs SET paused=?3,reason=?4,revision=revision+1 WHERE specification_id=?1 AND revision=?2",params![id,revision,paused,QueuePauseReason::User.stored_text()])?;
        if n != 1 {
            return Err(stale());
        }
        publish_editing(&state, id)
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
            let spec = Self::resubmit(
                &state,
                &tx,
                Resubmission {
                    id,
                    version,
                    queue_revision: Some(queue_revision),
                    new_id,
                    instruction: Some(instruction),
                    requires,
                    superseded: "Superseded by an explicitly revised request",
                },
            )?;
            tx.commit()?;
            persistence::publish_run(&state, id)?;
            persistence::publish_run(&state, new_id)?;
            spec
        };
        self.editing_activity(&spec)
    }

    /// Supersedes a revisable job with a new waiting job at the same queue position, inside the
    /// caller's open transaction: Revise (a new instruction, a fresh context and the current
    /// options) or Retry (the same frozen input in a fresh context). Dependent waiting jobs follow
    /// the new job; the old one becomes `Skipped` with `superseded` as its diagnostic and loses any
    /// stop window. Returns the specification. Commits and publishes nothing.
    fn resubmit(
        state: &WriterSection<'_>,
        tx: &rusqlite::Connection,
        request: Resubmission<'_>,
    ) -> Result<String, WorkbenchError> {
        let Resubmission {
            id,
            version,
            queue_revision,
            new_id,
            instruction,
            requires,
            superseded,
        } = request;
        let (spec, conversation, ordinal): (String, String, i64) = tx
            .query_row(
                &format!(
                    "SELECT specification_id,conversation_id,ordinal FROM editing_jobs WHERE id=?1 AND version=?2 AND {}",
                    super::presentation::REVISABLE
                ),
                params![id, version],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .ok_or_else(stale)?;
        generation(state, &spec)?;
        crate::review::require_no_reservation(&state.store.connection, &spec)?;
        if super::ownership::RunLease::acquire(&state.store.directory, id)?.is_none() {
            return Err(stale());
        }
        crate::conversations::deletion::require_live(tx, &conversation)?;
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
        let mut frozen = persistence::admission(tx, id)?;
        if let Some(instruction) = instruction {
            frozen.revise_instruction(instruction, &state.store)?;
            let mut settings = options(&state.store, Some(&spec))?.0;
            settings.fresh_context = true;
            frozen.prepare_queued(mode, settings)?;
        }
        frozen.queue_dependency(requires);
        let input = serde_json::to_string(&frozen)?;
        let bytes:i64=tx.query_row(&format!("SELECT COALESCE(SUM(length(CAST(input AS BLOB))),0) FROM editing_jobs WHERE specification_id=?1 AND state IN{UNSETTLED_STATES} AND id!=?2"),params![spec,id],|r|r.get(0))?;
        if bytes + input.len() as i64 > 8 * 1024 * 1024 {
            return Err(WorkbenchError::Limit("Queue input exceeds 8 MiB.".into()));
        }
        match queue_revision {
            Some(revision) => {
                let changed=tx.execute("UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?1 AND revision=?2",params![spec,revision])?;
                if changed != 1 {
                    return Err(stale());
                }
            }
            None => bump_revision(tx, &spec)?,
        }
        let mut old = persistence::load(tx, id)?.ok_or_else(stale)?;
        insert_queued_run(
            tx,
            new_id,
            &conversation,
            &spec,
            old.captured_message_version,
            uuid::Uuid::new_v4().to_string(),
            &frozen,
        )?;
        tx.execute(
            "INSERT INTO agent_admissions(run_id,input,digest) VALUES(?1,?2,?3)",
            params![new_id, input, crate::files::digest(input.as_bytes())],
        )?;
        // A replacement of a pending revision must still run ahead of the same review.
        tx.execute(
            "INSERT INTO editing_jobs(id,specification_id,conversation_id,mode,generation,ordinal,
                input,digest,requires_job_id,supersedes_job_id)
             VALUES(?1,?2,?3,?4,(SELECT generation FROM editing_specs WHERE specification_id=?2),
                ?5,?6,?7,?8,COALESCE((SELECT w.id FROM editing_jobs j
                    JOIN editing_jobs w ON w.id=j.supersedes_job_id
                    WHERE j.id=?9 AND w.state='WaitingForReview'),?9))",
            params![new_id, spec, conversation, encoded(&mode)?, ordinal, input,
                crate::files::digest(input.as_bytes()), requires, id],
        )?;
        tx.execute(
            "UPDATE editing_jobs SET state='Skipped',session_stop_until=NULL,version=version+1,diagnostic=?2 WHERE id=?1",
            params![id, superseded],
        )?;
        tx.execute("UPDATE editing_jobs SET requires_job_id=?2,version=version+1 WHERE requires_job_id=?1 AND state IN('Queued','NeedsResubmission')",params![id,new_id])?;
        if old.status == AgentRunStatus::Queued {
            old.status = AgentRunStatus::Stopped;
            old.error = Some(format!("{superseded}."));
        }
        persistence::save(tx, &old)?;
        Ok(spec)
    }
    /// Withdraws waiting input (Remove), or skips one settled failed/unanswered ordered
    /// request without resuming its queue. Both preserve the posted comment and immutable run
    /// evidence. Waiting input becomes `Skipped` ("Removed before it started") and wakes eligible
    /// later work. Skipping a settled blocker keeps the queue paused, including an unpaused queue;
    /// once its last blocker is removed, a failure-related pause becomes an explicit user pause.
    /// A prerequisite is never fulfilled by skipping its request.
    ///
    /// # Errors
    ///
    /// [`WorkbenchError::Conflict`] when the version changed, or the request is running, awaiting
    /// review/recovery, already skipped, or a settled request outside an ordered queue.
    pub fn cancel_queued_edit(&self, id: &str, version: i64) -> Result<(), WorkbenchError> {
        let specification_id = {
            let state = self.writer()?;
            let tx = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let (specification_id, job_state, ordered, reason): (String, String, bool, Option<String>) = tx
                .query_row(
                    "SELECT j.specification_id,j.state,j.mode!='ParallelSessions' AND e.effective_mode!='ParallelSessions',e.reason FROM editing_jobs j JOIN editing_specs e ON e.specification_id=j.specification_id WHERE j.id=?1 AND j.version=?2",
                    params![id, version],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .optional()?
                .ok_or_else(stale)?;
            let job_state: EditingJobState = decoded(job_state)?;
            if job_state.holds_queue_until_skipped() {
                let run = persistence::load(&tx, id)?.ok_or_else(stale)?;
                if !ordered
                    || !matches!(
                        run.status,
                        AgentRunStatus::Completed
                            | AgentRunStatus::Failed
                            | AgentRunStatus::Stopped
                    )
                {
                    return Err(stale());
                }
                tx.execute(
                    "UPDATE editing_jobs SET state='Skipped',diagnostic='Skipped without resuming the queue',version=version+1 WHERE id=?1",
                    [id],
                )?;
                let holding: bool = tx.query_row(
                    &format!(
                        "SELECT EXISTS(SELECT 1 FROM editing_jobs WHERE specification_id=?1 AND mode!='ParallelSessions' AND ({} OR state IN('RecoveryRequired','NeedsResubmission')))",
                        super::presentation::HOLDS_QUEUE_UNTIL_SKIPPED
                    ),
                    [&specification_id],
                    |row| row.get(0),
                )?;
                let pause_reason = reason.as_deref().map(QueuePauseReason::from_stored);
                if !holding
                    && matches!(
                        pause_reason,
                        None | Some(
                            QueuePauseReason::RequestFailed | QueuePauseReason::NeedsClarification
                        )
                    )
                {
                    pause_queue(&tx, &specification_id, QueuePauseReason::User)?;
                } else {
                    tx.execute(
                        "UPDATE editing_specs SET paused=1 WHERE specification_id=?1",
                        [&specification_id],
                    )?;
                    bump_revision(&tx, &specification_id)?;
                }
                tx.commit()?;
                // Publishing signals existing dispatchers, but the committed pause forbids admission.
                // Keep the original run unchanged and do not start a dispatcher for this cancellation.
                publish_editing(&state, &specification_id)?;
                return Ok(());
            }
            let specification_id = withdraw_waiting_job(&tx, id, "Removed before it started")?;
            tx.commit()?;
            settle_mode_transition(&state.store, &specification_id)?;
            persistence::publish_run(&state, id)?;
            specification_id
        };
        self.wake_editing_queue(&specification_id)
    }

    /// Takes a waiting request back to edit (Edit on a request that has not started), in one
    /// transaction: the job is withdrawn as by Remove (`Skipped`, "Taken back to edit", its run
    /// `Stopped`), its trigger message leaves the discussion, and the message's text,
    /// attachments and excerpt replies go into the discussion's reply draft `draft_id` (after the draft's text and a
    /// blank line, or as its text), as `edit_follow_up` does. Returns the saved draft; sending it
    /// posts the text once. Later eligible work is woken.
    ///
    /// # Errors
    ///
    /// [`WorkbenchError::Conflict`] when the job is not at `version` or no longer waiting, when its
    /// message may not be taken back (another person's message, a discussion others may hold, one
    /// the agent answered or another run, steer or answer uses: `conversations::retraction`), or
    /// when the draft revision changed; [`WorkbenchError::InvalidInput`] for a draft of another
    /// discussion. Nothing changes on a refusal.
    pub fn take_back_queued_edit(
        &self,
        id: &str,
        version: i64,
        draft_id: &str,
        expected_draft_revision: i64,
    ) -> Result<crate::conversations::Draft, WorkbenchError> {
        crate::conversations::valid_id(id)?;
        crate::conversations::valid_id(draft_id)?;
        let (specification_id, draft) = {
            let mut state = self.writer()?;
            let tx = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let (conversation_id, job_state): (String, String) = tx
                .query_row(
                    "SELECT conversation_id,state FROM editing_jobs WHERE id=?1 AND version=?2",
                    params![id, version],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?
                .ok_or_else(stale)?;
            if !matches!(job_state.as_str(), "Queued" | "NeedsResubmission") {
                return Err(WorkbenchError::Conflict(
                    "Only a request that has not started can be taken back to edit.".into(),
                ));
            }
            let admission = persistence::admission(&tx, id)?;
            let message = crate::conversations::retraction::retractable(
                &tx,
                admission.trigger_message_id(),
                id,
            )?;
            if message.conversation_id != conversation_id {
                return Err(WorkbenchError::RecoveryRequired(
                    "The waiting request's message belongs to another discussion.".into(),
                ));
            }
            let draft = crate::conversations::append_to_reply(
                &tx,
                state.transient_drafts.get(draft_id),
                draft_id,
                &conversation_id,
                expected_draft_revision,
                &message.body,
                &message.attachments,
                &message.excerpt_replies,
                &message.viewer_contexts,
            )?;
            let specification_id = withdraw_waiting_job(&tx, id, TAKEN_BACK)?;
            crate::conversations::retraction::retract(&tx, message)?;
            tx.commit()?;
            state.transient_drafts.remove(draft_id);
            settle_mode_transition(&state.store, &specification_id)?;
            persistence::publish_run(&state, id)?;
            crate::conversations::publish_changed(&state, &conversation_id)?;
            (specification_id, draft)
        };
        self.wake_editing_queue(&specification_id)?;
        Ok(draft)
    }

    /// Requeue a refused turn at its existing position while the dispatcher still
    /// owns settlement. The failed run keeps its history and the queue stays active.
    pub(super) fn retry_refused_job(
        state: &WriterSection<'_>,
        tx: &rusqlite::Connection,
        job: &EditingJob,
    ) -> Result<String, WorkbenchError> {
        let new_id = uuid::Uuid::new_v4().to_string();
        Self::resubmit(
            state,
            tx,
            Resubmission {
                id: &job.job_id,
                version: job.version,
                queue_revision: None,
                new_id: &new_id,
                instruction: None,
                requires: job.requires_job_id.as_deref(),
                superseded: "Retried in a new session",
            },
        )?;
        crate::agent::retries::record_automatic_retry(tx, &new_id, &job.job_id)?;
        Ok(new_id)
    }

    /// Runs a request that ended without a result again (Retry): a failed, stopped or
    /// unanswered request of the specification's ordered mode (`EditingJob::can_retry`). A new
    /// waiting request under the interface-chosen `new_id` takes the same frozen input and the
    /// same queue position; the ended one becomes `Skipped` and keeps its evidence. A
    /// prerequisite whose result can no longer arrive is dropped. When nothing else holds the
    /// queue and the person did not pause it, the queue resumes (its restart notice and kept
    /// dispatch diagnostic are cleared, as by Resume) and the dispatcher is woken.
    ///
    /// # Errors
    ///
    /// [`WorkbenchError::Conflict`] when the request is not at `version` or not retryable
    /// (stale); `ModeChangePending` while a mode change waits; a source operation or deletion of
    /// its discussion refuses it as for a revision.
    pub fn retry_editing_job(
        &self,
        id: &str,
        version: i64,
        new_id: &str,
    ) -> Result<EditingActivity, WorkbenchError> {
        crate::conversations::valid_id(new_id)?;
        let (spec, resumed) = {
            let state = self.writer()?;
            let spec: String = state
                .store
                .connection
                .query_row(
                    "SELECT specification_id FROM editing_jobs WHERE id=?1",
                    [id],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or_else(stale)?;
            require_editing_admission(&state.store, &spec)?;
            let tx = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            // The eligibility `annotate` lists as `can_retry` (the pending mode change was refused
            // above).
            let required: Option<String> = tx
                .query_row(
                    &format!(
                        "SELECT j.requires_job_id FROM editing_jobs j JOIN editing_specs e ON e.specification_id=j.specification_id WHERE j.id=?1 AND j.version=?2 AND j.{} AND j.mode=e.effective_mode AND e.effective_mode!='ParallelSessions'",
                        super::presentation::RETRYABLE
                    ),
                    params![id, version],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or_else(stale)?;
            let requires = match required {
                Some(required) => {
                    let prerequisite: EditingJobState = decoded(tx.query_row(
                        "SELECT state FROM editing_jobs WHERE id=?1",
                        [&required],
                        |row| row.get(0),
                    )?)?;
                    (prerequisite.fulfilled() || prerequisite.unsettled()).then_some(required)
                }
                None => None,
            };
            let spec = Self::resubmit(
                &state,
                &tx,
                Resubmission {
                    id,
                    version,
                    queue_revision: None,
                    new_id,
                    instruction: None,
                    requires: requires.as_deref(),
                    superseded: "Retried as a new request",
                },
            )?;
            let holding: bool = tx.query_row(
                &format!(
                    "SELECT EXISTS(SELECT 1 FROM editing_jobs WHERE specification_id=?1 AND mode!='ParallelSessions' AND ({} OR state IN('RecoveryRequired','NeedsResubmission')))",
                    super::presentation::HOLDS_QUEUE_UNTIL_SKIPPED
                ),
                [&spec],
                |row| row.get(0),
            )?;
            let resumed = !holding
                && tx.execute(
                    "UPDATE editing_specs SET paused=0,reason=NULL,revision=revision+1 WHERE specification_id=?1 AND paused=1 AND COALESCE(reason,'')!=?2",
                    params![
                        spec,
                        QueuePauseReason::User.stored_text().unwrap_or_default()
                    ],
                )? == 1;
            tx.commit()?;
            persistence::publish_run(&state, id)?;
            persistence::publish_run(&state, new_id)?;
            publish_editing(&state, &spec)?;
            (spec, resumed)
        };
        if resumed {
            self.cleared_after_resume(&spec)?;
        }
        self.wake_editing_queue(&spec)?;
        self.editing_activity(&spec)
    }

    /// Runs the queued request whose run `run_id` failed again, as Retry does
    /// ([`Self::retry_editing_job`]), when it is a retryable request of its specification's
    /// ordered mode whose run ended without a result: the queue resumes unless something else
    /// holds it, and the failed request no longer pauses it. Returns whether it was retried;
    /// `false` for a personal run that is no queued request, or a request Retry does not apply to.
    ///
    /// # Errors
    ///
    /// Those of [`Self::retry_editing_job`] (a pending mode change, a source operation).
    pub(crate) fn retry_failed_request(&self, run_id: &str) -> Result<bool, WorkbenchError> {
        let version: Option<i64> = {
            let reads = self.core.reads()?;
            reads
                .query_row(
                    &format!(
                        "SELECT j.version FROM editing_jobs j
                         JOIN editing_specs e ON e.specification_id=j.specification_id
                         JOIN agent_runs r ON r.id=j.id
                         WHERE j.id=?1 AND j.{} AND j.mode=e.effective_mode
                             AND e.effective_mode!='ParallelSessions'
                             AND json_extract(r.snapshot,'$.status') IN {}",
                        super::presentation::RETRYABLE,
                        crate::agent::run_summaries::ENDED_WITHOUT_RESULT
                    ),
                    [run_id],
                    |row| row.get(0),
                )
                .optional()?
        };
        let Some(version) = version else {
            return Ok(false);
        };
        self.retry_editing_job(run_id, version, &uuid::Uuid::new_v4().to_string())?;
        Ok(true)
    }

    /// Clears what a resumed queue no longer needs: the dispatcher's kept stop diagnostic and the
    /// session's "queue could not be restored" blocker, announcing the blocker's removal.
    fn cleared_after_resume(&self, specification_id: &str) -> Result<(), WorkbenchError> {
        self.clear_editing_dispatch_failure(specification_id);
        if self.core.recovery().activation_resolved(specification_id) {
            self.core.changes().publish(ChangeKind::RecoveryChanged {
                specification_id: specification_id.to_owned(),
            });
        }
        Ok(())
    }
}

/// One editing submission for the durable queue.
pub(in crate::agent) struct QueuedRequest<'a> {
    pub intent: AgentActionIntent,
    pub conversation_id: &'a str,
    pub run_id: &'a str,
    pub message_version: i64,
    pub trigger_id: &'a str,
    pub refinement: Option<&'a str>,
    pub requires: Option<&'a str>,
    /// The turn would start immediately if a provider slot were available.
    pub capacity_wait: bool,
}

/// One supersession of a job by [`Workbench::resubmit`].
struct Resubmission<'a> {
    id: &'a str,
    version: i64,
    /// The queue revision the person saw (Revise); Retry checks only the job's version.
    queue_revision: Option<i64>,
    new_id: &'a str,
    /// The revised instruction; `None` keeps the frozen input (Retry).
    instruction: Option<&'a str>,
    requires: Option<&'a str>,
    /// The superseded job's diagnostic.
    superseded: &'a str,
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

/// Sets the context One session gives its next request ([`Workbench::next_worker_context`]):
/// compacted, or fresh, at the queue's `revision`. Also Compact now's choice in One session
/// (`compaction`), which reads the revision under the same writer.
///
/// # Errors
///
/// [`WorkbenchError::Unavailable`] for Compact when the worker's provider cannot compact its
/// context ([`worker_cannot_compact`]), and the stale refusal for another revision.
pub(in crate::agent) fn choose_next_context(
    state: &WriterSection<'_>,
    id: &str,
    revision: i64,
    compact: bool,
) -> Result<(), WorkbenchError> {
    if compact
        && let Some(provider) =
            worker_cannot_compact(&state.store.connection, &state.store.directory, id)?
    {
        return Err(super::super::unavailable(&format!(
            "{} cannot compact its context. Choose Fresh context instead.",
            provider.display_name()
        )));
    }
    let changed=state.store.connection.execute("UPDATE editing_specs SET next_context_action=?3,revision=revision+1 WHERE specification_id=?1 AND revision=?2",params![id,revision,if compact{"Compact"}else{"Fresh"}])?;
    if changed != 1 {
        return Err(stale());
    }
    publish_editing(state, id)
}
