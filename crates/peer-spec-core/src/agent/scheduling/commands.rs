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
    /// Saves the specification's own "Auto-accept edits", or `None` to follow the app's agent edit
    /// preference again; its other options keep following the app defaults or their own snapshot.
    /// Applies to edits admitted afterwards; `revision` is the activity revision the person saw.
    pub fn save_specification_automatic_edit_approval(
        &self,
        id: &str,
        value: Option<bool>,
        revision: i64,
    ) -> Result<EditingActivity, WorkbenchError> {
        {
            let state = self.writer()?;
            let changed = state.store.connection.execute(
                "UPDATE editing_specs SET automatically_apply_edits=?2,revision=revision+1 WHERE specification_id=?1 AND revision=?3",
                params![id, value, revision],
            )?;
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
            AgentActionIntent::RequestEdit,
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
        // One session delivers every submitted request, including successive requests in one chat.
        let waiting = if mode == EditingMode::SingleWorker {
            Vec::new()
        } else {
            waiting
        };
        if waiting.is_empty() {
            require_editing_admission(&state.store, id)?;
        }
        // A follow-up in the discussion whose job waits for review revises that job (SPEC-016
        // REQ-102.8, DD-04): it takes the job's place at the head of the queue, and an update of
        // a waiting revision stays one.
        let revises: Option<(String, i64)> = match waiting.first() {
            Some((old, _, _)) => tx
                .query_row(
                    "SELECT w.id,w.ordinal FROM editing_jobs j JOIN editing_jobs w ON w.id=j.supersedes_job_id
                     WHERE j.id=?1 AND w.state='WaitingForReview'",
                    [old],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?,
            None => tx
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
        let mut frozen = capture::freeze_prepared(
            state,
            conversation_id,
            message_version,
            &configuration,
            refinement,
            (intent, trigger_id),
            admission,
            true,
        )?;
        frozen.prepare_queued(mode, selected_options.clone())?;
        frozen.queue_dependency(requires);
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
        let run = AgentRun {
            run_id: run_id.into(),
            conversation_id: conversation_id.into(),
            specification_id: Some(id.clone()),
            project_id: None,
            captured_message_version: message_version,
            context_id,
            excluded_files: Vec::new(),
            discarded_files: Vec::new(),
            workspace_notes: Vec::new(),
            trailer_issue: None,
            context_refused: false,
            status: AgentRunStatus::Queued,
            requested_model: frozen.configuration.model.clone(),
            requested_reasoning_effort: frozen.configuration.reasoning_effort.clone(),
            effective_model: None,
            effective_reasoning_effort: None,
            provisional_text: String::new(),
            provisional_html: None,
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
            let worker: bool = tx.query_row(
                "SELECT effective_mode='SingleWorker' FROM editing_specs WHERE specification_id=?1",
                [id],
                |row| row.get(0),
            )?;
            if worker && job_ids != expected {
                return Err(WorkbenchError::Conflict(
                    "One session keeps requests in submission order.".into(),
                ));
            }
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
                    supersession: Supersession::Replacement,
                },
            )?;
            tx.commit()?;
            persistence::publish_run(&state, id)?;
            persistence::publish_run(&state, new_id)?;
            spec
        };
        self.editing_activity(&spec)
    }

    /// Supersedes an unsettled or ended job with a new waiting job at the same queue position,
    /// inside the caller's open transaction: Revise (a new instruction, a fresh context and the
    /// current options), Retry (the same frozen input in a fresh context) or Continue after a
    /// session Stop ([`Supersession::SessionContinuation`]). Dependent waiting jobs follow the new
    /// job; the old one becomes `Skipped` with `superseded` as its diagnostic and loses any stop
    /// window. Returns the specification. Commits and publishes nothing.
    pub(super) fn resubmit(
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
            supersession,
        } = request;
        let continuation = supersession == Supersession::SessionContinuation;
        let eligible = if continuation {
            "state IN('Running','Cancelled') AND session_stop_until>julianday('now')"
        } else {
            super::presentation::REVISABLE
        };
        let (spec, conversation, ordinal, admitted, stored_input): (String, String, i64, i64, String) = tx
            .query_row(
                &format!(
                    "SELECT specification_id,conversation_id,ordinal,generation,input FROM editing_jobs WHERE id=?1 AND version=?2 AND {eligible}"
                ),
                params![id, version],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?
            .ok_or_else(stale)?;
        let current = generation(state, &spec)?;
        // A continuation runs only in the generation (and so the mode) that admitted it.
        if continuation && current != admitted {
            return Err(stale());
        }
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
        let input = if continuation {
            stored_input
        } else {
            let mut frozen = persistence::admission(tx, id)?;
            if let Some(instruction) = instruction {
                frozen.revise_instruction(instruction, &state.store)?;
                let mut settings = options(&state.store, Some(&spec))?.0;
                settings.fresh_context = true;
                frozen.prepare_queued(mode, settings)?;
            }
            frozen.queue_dependency(requires);
            serde_json::to_string(&frozen)?
        };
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
        let mut run = persistence::load(tx, id)?.ok_or_else(stale)?;
        run.run_id = new_id.into();
        run.status = AgentRunStatus::Queued;
        run.error = None;
        if continuation {
            run.capture = AgentCaptureState::Pending;
            run.provisional_text.clear();
            run.question_request = None;
            run.effective_model = None;
            run.effective_reasoning_effort = None;
        } else {
            run.context_id = uuid::Uuid::new_v4().to_string();
        }
        tx.execute(
            "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
            params![new_id, conversation, serde_json::to_string(&run)?],
        )?;
        tx.execute(
            "INSERT INTO agent_admissions(run_id,input,digest) VALUES(?1,?2,?3)",
            params![new_id, input, crate::files::digest(input.as_bytes())],
        )?;
        tx.execute("INSERT INTO editing_jobs(id,specification_id,conversation_id,mode,generation,ordinal,input,digest,requires_job_id,supersedes_job_id) VALUES(?1,?2,?3,?4,(SELECT generation FROM editing_specs WHERE specification_id=?2),?5,?6,?7,?8,?9)",params![new_id,spec,conversation,encoded(&mode)?,ordinal,input,crate::files::digest(input.as_bytes()),requires,id])?;
        tx.execute(
            "UPDATE editing_jobs SET state='Skipped',session_stop_until=NULL,version=version+1,diagnostic=?2 WHERE id=?1",
            params![id, superseded],
        )?;
        tx.execute("UPDATE editing_jobs SET requires_job_id=?2,version=version+1 WHERE requires_job_id=?1 AND state IN('Queued','NeedsResubmission')",params![id,new_id])?;
        let mut old = persistence::load(tx, id)?.ok_or_else(stale)?;
        if old.status == AgentRunStatus::Queued {
            old.status = AgentRunStatus::Stopped;
            old.error = Some(format!("{superseded}."));
        }
        persistence::save(tx, &old)?;
        Ok(spec)
    }
    /// Withdraws waiting input (Remove), or skips one settled failed/rejected/unanswered ordered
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
                            QueuePauseReason::RequestFailed
                                | QueuePauseReason::ResultRejected
                                | QueuePauseReason::NeedsClarification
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

    /// Runs a request that ended without a result again (Retry): a failed, rejected, stopped or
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
                    supersession: Supersession::Replacement,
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
}

/// One supersession of a job by [`Workbench::resubmit`].
pub(super) struct Resubmission<'a> {
    pub(super) id: &'a str,
    pub(super) version: i64,
    /// The queue revision the person saw (Revise); Retry checks only the job's version.
    pub(super) queue_revision: Option<i64>,
    pub(super) new_id: &'a str,
    /// The revised instruction; `None` keeps the frozen input (Retry).
    pub(super) instruction: Option<&'a str>,
    pub(super) requires: Option<&'a str>,
    /// The superseded job's diagnostic.
    pub(super) superseded: &'a str,
    pub(super) supersession: Supersession,
}

/// Which job [`Workbench::resubmit`] supersedes and what the new run keeps.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Supersession {
    /// Revise or Retry: a revisable job; the new run starts in a fresh provider context.
    Replacement,
    /// Continue after an explicit session Stop: a `Running` or `Cancelled` job inside its stop
    /// window, admitted in the specification's current generation. The new run keeps the stored
    /// input byte for byte (including its prerequisite provenance) and the provider context, and
    /// starts with a pending capture and no provisional text, question or effective model.
    SessionContinuation,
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
