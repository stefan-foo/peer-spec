//! Durable configuration, generations and source receipts; reads never start dispatch.
use super::*;
pub(crate) const SCHEMA: &str = "
CREATE TABLE editing_defaults (id INTEGER PRIMARY KEY CHECK(id=1), options TEXT NOT NULL);
INSERT INTO editing_defaults VALUES(1,'{\"default_mode\":\"ParallelSessions\",\"conflict_policy\":\"CurrentBehavior\",\"fresh_context\":false,\"worker_model\":null,\"worker_reasoning\":null}');
CREATE TABLE editing_specs (
 specification_id TEXT PRIMARY KEY REFERENCES specifications(id),
 selected_mode TEXT NOT NULL DEFAULT 'ParallelSessions', effective_mode TEXT NOT NULL DEFAULT 'ParallelSessions',
 generation INTEGER NOT NULL DEFAULT 0, saved_version INTEGER NOT NULL DEFAULT 0,
 revision INTEGER NOT NULL DEFAULT 0, paused INTEGER NOT NULL DEFAULT 0 CHECK(paused IN(0,1)),
 reason TEXT, options TEXT, last_dispatch_order INTEGER NOT NULL DEFAULT 0, worker_context_id TEXT, worker_configuration TEXT, worker_provider_thread_id TEXT, next_context_action TEXT);
CREATE TRIGGER editing_spec_created AFTER INSERT ON specifications BEGIN
 INSERT INTO editing_specs(specification_id,selected_mode,effective_mode)
 VALUES(NEW.id,json_extract((SELECT options FROM editing_defaults WHERE id=1),'$.default_mode'),json_extract((SELECT options FROM editing_defaults WHERE id=1),'$.default_mode'));
END;
CREATE TABLE editing_jobs (
 id TEXT PRIMARY KEY REFERENCES agent_runs(id), specification_id TEXT NOT NULL REFERENCES specifications(id),
 conversation_id TEXT NOT NULL REFERENCES conversations(id), mode TEXT NOT NULL,
 generation INTEGER NOT NULL, ordinal INTEGER NOT NULL, version INTEGER NOT NULL DEFAULT 0,
 state TEXT NOT NULL DEFAULT 'Queued', input TEXT NOT NULL, digest TEXT NOT NULL,
 requires_job_id TEXT REFERENCES editing_jobs(id), diagnostic TEXT,
 created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
 reconciliation_run_id TEXT, reconciliation_proposal_id TEXT, supersedes_job_id TEXT REFERENCES editing_jobs(id));
CREATE INDEX editing_jobs_order ON editing_jobs(specification_id,ordinal);
CREATE TABLE agent_reconciliation_requests (origin_run_id TEXT PRIMARY KEY REFERENCES agent_runs(id), proposal_id TEXT NOT NULL REFERENCES proposals(id), run_id TEXT NOT NULL UNIQUE REFERENCES agent_runs(id), outcome TEXT, provider_thread_id TEXT);
CREATE TABLE agent_integration_receipts (run_id TEXT PRIMARY KEY REFERENCES agent_runs(id),proposal_id TEXT NOT NULL REFERENCES proposals(id),satisfied INTEGER NOT NULL CHECK(satisfied IN(0,1)));
CREATE TABLE editing_context_events (id INTEGER PRIMARY KEY AUTOINCREMENT,specification_id TEXT NOT NULL REFERENCES specifications(id),run_id TEXT NOT NULL REFERENCES agent_runs(id),kind TEXT NOT NULL,recorded_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE editing_worker_receipts (
 job_id TEXT PRIMARY KEY REFERENCES editing_jobs(id), receipt TEXT NOT NULL);
";

/// Schema 17 → 18 (SPEC-002 session Stop/Continue): the nullable deadline until which a stopped
/// ordered session may continue. Called within the store's transactional upgrade; no existing
/// row changes. Builds before schema 18 refuse an upgraded store as newer.
pub(crate) fn upgrade_to_18(connection: &rusqlite::Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch("ALTER TABLE editing_jobs ADD COLUMN session_stop_until REAL;")?;
    Ok(())
}

/// Schema 13 → 14: indexed discussion job state and worker reconciliation lookup for inbox
/// derivation. Called within the store's transactional upgrade; no existing rows are rewritten.
pub(crate) fn upgrade_to_14(connection: &rusqlite::Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE INDEX editing_jobs_conversation_state ON editing_jobs(specification_id,conversation_id,state);
        CREATE INDEX editing_jobs_reconciliation_run ON editing_jobs(reconciliation_run_id);",
    )?;
    Ok(())
}

pub(crate) fn options(
    store: &Store,
    specification_id: Option<&str>,
) -> Result<(EditingOptions, bool), WorkbenchError> {
    options_at(&store.connection, specification_id)
}

/// Schema 26 → 27: independent edit approval, in the store's transactional upgrade. Legacy rows
/// follow the app preference; snapshots written by the earlier SPEC-015 pass move their approval
/// field into the column without changing the remaining choices. Invalid approval is refused.
pub(crate) fn upgrade_to_27(connection: &rusqlite::Connection) -> Result<(), WorkbenchError> {
    let invalid: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM editing_specs WHERE options IS NOT NULL
             AND json_type(options,'$.automatically_apply_edits') NOT IN('null','true','false'))
         OR EXISTS(SELECT 1 FROM editing_defaults
             WHERE json_type(options,'$.automatically_apply_edits') IS NOT NULL
             AND json_type(options,'$.automatically_apply_edits') != 'null')",
        [],
        |r| r.get(0),
    )?;
    if invalid {
        return Err(WorkbenchError::InvalidInput(
            "Invalid stored automatic edit approval. Nothing was upgraded.".into(),
        ));
    }
    connection.execute_batch(
        "ALTER TABLE editing_specs ADD COLUMN automatically_apply_edits INTEGER CHECK(automatically_apply_edits IN(0,1));
         UPDATE editing_specs SET automatically_apply_edits=json_extract(options,'$.automatically_apply_edits'),
             options=json_remove(options,'$.automatically_apply_edits')
             WHERE options IS NOT NULL AND json_type(options,'$.automatically_apply_edits') IS NOT NULL;
         UPDATE editing_defaults SET options=json_remove(options,'$.automatically_apply_edits')
             WHERE json_type(options,'$.automatically_apply_edits') = 'null';",
    )?;
    Ok(())
}

/// The specification's approval for edits admitted now: its own override, else the app's agent
/// edit preference, as (override, effective). Existing captures retain their authority.
pub(crate) fn automatically_apply_edits(
    store: &Store,
    specification_id: &str,
) -> Result<(Option<bool>, bool), WorkbenchError> {
    let own: Option<bool> = store.connection.query_row(
        "SELECT automatically_apply_edits FROM editing_specs WHERE specification_id=?1",
        [specification_id],
        |r| r.get(0),
    )?;
    let effective = match own {
        Some(value) => value,
        None => crate::preferences::agent_edit_preferences(store)?.automatically_apply,
    };
    Ok((own, effective))
}
/// [`options`] through any connection, so a read can resolve a specification's effective options
/// without the writer.
pub(crate) fn options_at(
    connection: &rusqlite::Connection,
    specification_id: Option<&str>,
) -> Result<(EditingOptions, bool), WorkbenchError> {
    let saved: Option<String> = match specification_id {
        Some(id) => connection.query_row(
            "SELECT options FROM editing_specs WHERE specification_id=?1",
            [id],
            |r| r.get(0),
        )?,
        None => None,
    };
    let inherited = saved.is_none();
    let text = match saved {
        Some(s) => s,
        None => {
            connection.query_row("SELECT options FROM editing_defaults WHERE id=1", [], |r| {
                r.get(0)
            })?
        }
    };
    let value: EditingOptions = serde_json::from_str(&text)?;
    value.validate()?;
    Ok((value, inherited))
}
/// Startup preserves pending work and pauses abandoned queues without touching live owners.
///
/// Each specification is activated in its own immediate transaction (design §4.3): a queue whose
/// specification lease is free and that holds unsettled jobs is paused with "Queue paused after
/// restart"; interrupted ordered jobs become RecoveryRequired. A pending mode change settles
/// when its work has. Nothing is dispatched or replayed. A failure for one specification rolls
/// back only its activation and is returned as
/// (specification, diagnostic); the queue is then paused with that reason when possible. Only a
/// failure to list the queues is an error.
pub(crate) fn activate(store: &Store) -> Result<Vec<(String, String)>, WorkbenchError> {
    let ids = store
        .connection
        .prepare("SELECT specification_id FROM editing_specs ORDER BY specification_id")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut failures = Vec::new();
    for id in ids {
        if let Err(error) = activate_specification(store, &id) {
            let mut diagnostic = format!(
                "The editing queue could not be activated after restart: {error}. Nothing was dispatched."
            );
            let paused = pause_queue(&store.connection, &id, QueuePauseReason::RestoreFailed);
            if let Err(pause) = paused {
                diagnostic.push_str(&format!(" The queue could not be paused either: {pause}."));
            }
            failures.push((id, diagnostic));
        }
    }
    Ok(failures)
}

fn activate_specification(store: &Store, id: &str) -> Result<(), WorkbenchError> {
    let tx = rusqlite::Transaction::new_unchecked(
        &store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    let (selected, effective): (String, String) = tx.query_row(
        "SELECT selected_mode,effective_mode FROM editing_specs WHERE specification_id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let _: EditingMode = decoded(selected)?;
    let _: EditingMode = decoded(effective)?;
    if let Some(_lease) = super::ownership::RunLease::acquire(&store.directory, id)? {
        // A queue that is already paused keeps its reason (a failure, the person's Pause, the
        // shutdown pause), so Resume answers the pause the person sees.
        let unsettled: bool = tx.query_row(
            &format!("SELECT paused=0 AND EXISTS(SELECT 1 FROM editing_jobs WHERE specification_id=?1 AND state IN{UNSETTLED_STATES}) FROM editing_specs WHERE specification_id=?1"),
            [id],
            |row| row.get(0),
        )?;
        if unsettled {
            pause_queue(&tx, id, QueuePauseReason::Restart)?;
        }
        // Run recovery has already interrupted abandoned owners. Ordered queues are paused
        // before any dispatcher can settle their jobs, so activation must expose their recovery
        // state now rather than leave an apparently Running head until Resume (SCN-251).
        let recovered = tx.execute(
            "UPDATE editing_jobs SET state='RecoveryRequired',version=version+1
             WHERE specification_id=?1 AND mode!='ParallelSessions'
               AND state IN('Running','WaitingForReview','NeedsClarification')
               AND EXISTS(SELECT 1 FROM agent_runs r
                   WHERE r.id=COALESCE(editing_jobs.reconciliation_run_id,editing_jobs.id)
                     AND json_extract(r.snapshot,'$.status')='Interrupted')",
            [id],
        )?;
        if recovered != 0 {
            bump_revision(&tx, id)?;
        }
    }
    settle_mode_transition(store, id)?;
    tx.commit()?;
    Ok(())
}
/// Activates a selected mode after active editing, review and recovery work settles.
/// One session transitions retain waiting jobs under the new execution mode and clear worker continuity.
/// Frozen submission authority is unchanged; no providers start and paused queues stay paused.
pub(crate) fn settle_mode_transition(store: &Store, id: &str) -> Result<(), WorkbenchError> {
    settle_parallel_jobs(store, id)?;
    let pending: bool = store.connection.query_row(
        "SELECT selected_mode!=effective_mode FROM editing_specs WHERE specification_id=?1",
        [id],
        |row| row.get(0),
    )?;
    if !pending {
        return Ok(());
    }
    let transaction = if store.connection.is_autocommit() {
        Some(rusqlite::Transaction::new_unchecked(
            &store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?)
    } else {
        None
    };
    // Unlike `UNSETTLED_STATES`, Running and WaitingForReview jobs count here by their live
    // evidence (an active run, a pending proposal), which also covers Parallel sessions that
    // have no job row, so a job the paused claim has not settled yet does not hold the switch.
    let work_remains: bool = store.connection.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM editing_jobs j JOIN agent_runs r ON r.id=j.id WHERE j.specification_id=?1 AND (j.session_stop_until IS NOT NULL OR j.state IN('RecoveryRequired','NeedsClarification') OR (j.state IN('Queued','NeedsResubmission') AND NOT EXISTS(SELECT 1 FROM editing_specs e WHERE e.specification_id=?1 AND (e.selected_mode='SingleWorker' OR e.effective_mode='SingleWorker'))) OR (j.state='Running' AND json_extract(r.snapshot,'$.status')='Queued')))
         OR EXISTS(SELECT 1 FROM conversations origin JOIN agent_runs r ON r.conversation_id=origin.id LEFT JOIN agent_admissions a ON a.run_id=r.id LEFT JOIN agent_captures c ON c.run_id=r.id WHERE origin.specification_id=?1 AND json_extract(r.snapshot,'$.status') IN('Preparing','Running','WaitingForAnswers','Applying') AND (COALESCE(json_extract(a.input,'$.manifest.action.intent'),json_extract(c.manifest,'$.action.intent'))='RequestEdit' OR EXISTS(SELECT 1 FROM editing_specs e WHERE e.specification_id=?1 AND (e.selected_mode='SingleWorker' OR e.effective_mode='SingleWorker'))))
         OR EXISTS(SELECT 1 FROM conversations origin JOIN proposals p ON p.conversation_id=origin.id WHERE origin.specification_id=?1 AND {} AND NOT EXISTS(SELECT 1 FROM discussion_deletions d WHERE d.conversation_id=p.conversation_id))
         OR EXISTS(SELECT 1 FROM source_reservations WHERE specification_id=?1)",
            crate::review::presentation::CURRENT_OUTSTANDING_PROPOSAL),
        [id], |row| row.get(0),
    )?;
    if !work_remains {
        // Mode changes involving One session retain waiting identities and frozen authority.
        // Only their execution policy changes; dispatch selects the current context and generation.
        store.connection.execute(
            "UPDATE editing_jobs SET mode=(SELECT selected_mode FROM editing_specs WHERE specification_id=?1),version=version+1 WHERE specification_id=?1 AND state IN('Queued','NeedsResubmission') AND EXISTS(SELECT 1 FROM editing_specs WHERE specification_id=?1 AND (selected_mode='SingleWorker' OR effective_mode='SingleWorker'))",
            [id],
        )?;
        store.connection.execute(
            "UPDATE editing_specs SET effective_mode=selected_mode,generation=generation+1,revision=revision+1,worker_context_id=NULL,worker_configuration=NULL,worker_provider_thread_id=NULL WHERE specification_id=?1 AND effective_mode!=selected_mode",
            [id],
        )?;
    }
    if let Some(transaction) = transaction {
        transaction.commit()?;
    }
    Ok(())
}
/// New editing input cannot extend the previous mode's queue while a mode transition is pending.
pub(crate) fn require_editing_admission(store: &Store, id: &str) -> Result<(), WorkbenchError> {
    settle_mode_transition(store, id)?;
    let pending: bool = store.connection.query_row(
        "SELECT selected_mode!=effective_mode FROM editing_specs WHERE specification_id=?1",
        [id],
        |row| row.get(0),
    )?;
    if pending {
        let one_session: bool = store.connection.query_row(
            "SELECT effective_mode='SingleWorker' FROM editing_specs WHERE specification_id=?1",
            [id],
            |row| row.get(0),
        )?;
        if one_session {
            return Ok(());
        }
        return Err(WorkbenchError::ModeChangePending("Finish or withdraw the existing editing requests and resolve their changes before submitting work in the selected mode. Personal Ask remains available.".into()));
    }
    Ok(())
}
pub(crate) fn generation(state: &WriterSection<'_>, id: &str) -> Result<i64, WorkbenchError> {
    let current: i64 = state.store.connection.query_row(
        "SELECT generation FROM editing_specs WHERE specification_id=?1",
        [id],
        |r| r.get(0),
    )?;
    Ok(current)
}
/// Publishes `EditingChanged` with the specification's committed `editing_specs.revision` after
/// a commit that may have changed its mode, options, queue, job state or pause reason. When the
/// revision advanced, the specification's queue dispatcher is woken, since the change can make
/// its head eligible. Never starts a dispatcher. Call inside the committing writer section.
pub(crate) fn publish_editing(state: &WriterSection<'_>, id: &str) -> Result<(), WorkbenchError> {
    let revision = state.store.connection.query_row(
        "SELECT revision FROM editing_specs WHERE specification_id=?1",
        [id],
        |r| r.get(0),
    );
    let published = state.publish(ChangeKind::committed(revision, |revision| {
        ChangeKind::EditingChanged {
            specification_id: id.to_owned(),
            revision,
        }
    }))?;
    if published {
        state.queue_wakeups().raise(id);
        // A job's state or the pause can change which discussions hold the queue.
        crate::conversations::publish_groups(
            state,
            &crate::conversations::DiscussionOwner::specification(id),
            None,
        )?;
    }
    Ok(())
}
/// Claims an explicit one-job bypass inside the caller's provider-admission transaction.
/// The immutable admission is unchanged; the durable execution mode and event record the choice.
pub(crate) fn claim_parallel_dispatch(
    state: &WriterSection<'_>,
    run_id: &str,
    version: i64,
) -> Result<(), WorkbenchError> {
    let db = &state.store.connection;
    let event = format!("Queued request explicitly started in parallel (version {version})");
    let replay: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM editing_jobs j JOIN agent_runs r ON r.id=j.id WHERE j.id=?1 AND j.mode='ParallelSessions' AND json_extract(r.snapshot,'$.status')!='Queued' AND EXISTS(SELECT 1 FROM editing_context_events e WHERE e.run_id=j.id AND e.kind=?2))",
        params![run_id,event], |row| row.get(0),
    )?;
    if replay {
        return Ok(());
    }
    // The eligibility is the one the activity presentation lists as `can_run_now`.
    let id: String = db
        .query_row(
            &format!(
                "SELECT j.specification_id {} AND j.id=?1 AND j.version=?2",
                super::presentation::RUN_NOW_ELIGIBLE
            ),
            params![run_id, version],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(stale)?;
    require_available(state, &id)?;
    crate::review::require_no_reservation(&state.store.connection, &id)?;
    db.execute("UPDATE editing_jobs SET mode='ParallelSessions',state='Running',version=version+1 WHERE id=?1", [run_id])?;
    bump_revision(db, &id)?;
    db.execute(
        "INSERT INTO editing_context_events(specification_id,run_id,kind) VALUES(?1,?2,?3)",
        params![id, run_id, event],
    )?;
    Ok(())
}
pub(crate) fn require_dispatch(
    state: &WriterSection<'_>,
    run_id: &str,
) -> Result<(), WorkbenchError> {
    let (id, status, mode): (String, String, String) = state.store.connection.query_row(
        "SELECT specification_id,state,mode FROM editing_jobs WHERE id=?1",
        [run_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    generation(state, &id)?;
    let (effective, selected, paused): (String, String, bool) = state.store.connection.query_row(
        "SELECT effective_mode,selected_mode,paused FROM editing_specs WHERE specification_id=?1",
        [&id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let explicit_parallel =
        mode == "ParallelSessions" && effective == "SequentialSessions" && selected == effective;
    if status != "Running" || (!explicit_parallel && (paused || mode != effective)) {
        return Err(WorkbenchError::Conflict(
            "This editing job no longer owns an eligible dispatch.".into(),
        ));
    }
    crate::conversations::deletion::require_live(
        &state.store.connection,
        &state.store.connection.query_row(
            "SELECT conversation_id FROM editing_jobs WHERE id=?1",
            [run_id],
            |r| r.get::<_, String>(0),
        )?,
    )?;
    require_available(state, &id)?;
    crate::review::require_no_reservation(&state.store.connection, &id)?;
    Ok(())
}
/// Frozen input cannot authorize dispatch into a closed or unavailable project/specification.
pub(crate) fn require_available(state: &WriterSection<'_>, id: &str) -> Result<(), WorkbenchError> {
    let spec = crate::specification(&state.catalog(), id)?;
    if !spec.available {
        return Err(WorkbenchError::Unavailable(
            "The specification is unavailable. Restore it before dispatch.".into(),
        ));
    }
    state
        .store
        .require_open_specification_project(&state.store.spec_identity(id)?)
}
pub(super) fn activity(
    state: &WriterSection<'_>,
    id: &str,
    include_history: bool,
) -> Result<EditingActivity, WorkbenchError> {
    let (effective,selected,generation,revision,paused,reason):(String,String,i64,i64,bool,Option<String>)=state.store.connection.query_row("SELECT effective_mode,selected_mode,generation,revision,paused,reason FROM editing_specs WHERE specification_id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?)))?;
    let mut jobs = Vec::new();
    let mut stop_windows = std::collections::HashSet::new();
    let mut query=state.store.connection.prepare("SELECT id,conversation_id,mode,version,state,requires_job_id,diagnostic,session_stop_until IS NOT NULL AND session_stop_until>julianday('now') FROM editing_jobs WHERE specification_id=?1 AND (?2 OR state NOT IN('Applied','AlreadySatisfied','NoChanges','Skipped','Superseded')) ORDER BY ordinal")?;
    for row in query.query_map(params![id, include_history], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, bool>(7)?,
        ))
    })? {
        let (
            job_id,
            conversation_id,
            mode,
            version,
            status,
            requires_job_id,
            diagnostic,
            stop_window,
        ) = row?;
        if stop_window {
            stop_windows.insert(job_id.clone());
        }
        let effective_run_id: String = state.store.connection.query_row(
            "SELECT COALESCE(reconciliation_run_id,id) FROM editing_jobs WHERE id=?1",
            [&job_id],
            |r| r.get(0),
        )?;
        let run =
            persistence::load(&state.store.connection, &effective_run_id)?.ok_or_else(stale)?;
        let frozen = persistence::admission(&state.store.connection, &job_id)?;
        let proposal_id = state
            .store
            .connection
            .query_row(
                "SELECT proposal_id FROM agent_result_receipts WHERE run_id=?1",
                [&run.run_id],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        let mut job = EditingJob {
            instruction: frozen.instruction()?.to_owned(),
            submitted_at: frozen.submitted_at(&state.store)?,
            submission_order: state.store.connection.query_row(
                "SELECT ordinal FROM agent_runs WHERE id=?1",
                [&job_id],
                |row| row.get(0),
            )?,
            job_id,
            conversation_id,
            mode: decoded(mode)?,
            version,
            state: decoded(status)?,
            requires_job_id,
            diagnostic,
            run,
            proposal_id,
            queue_position: None,
            session_position: None,
            needs_attention: false,
            can_run_now: false,
            can_move_earlier: false,
            can_move_later: false,
            can_revise: false,
            can_retry: false,
            can_resume: false,
            prerequisite_choices: Vec::new(),
        };
        if job.mode == EditingMode::ParallelSessions
            && !job.run.status.is_active()
            && job.run.status != AgentRunStatus::Queued
        {
            job.state = settlement(state, &job)?;
        }
        jobs.push(job);
    }
    // Parallel editing sessions have no queue order. Child reconciliation remains linked to its origin.
    let records = if include_history {
        state.store.connection.prepare("SELECT a.run_id FROM agent_admissions a JOIN agent_runs r ON r.id=a.run_id WHERE json_extract(r.snapshot,'$.specification_id')=?1 AND json_extract(a.input,'$.manifest.action.intent')='RequestEdit' AND NOT EXISTS(SELECT 1 FROM editing_jobs j WHERE j.id=a.run_id) AND NOT EXISTS(SELECT 1 FROM agent_reconciliation_requests c WHERE c.run_id=a.run_id) ORDER BY r.ordinal DESC LIMIT 100")?.query_map([id],|r|r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?
    } else {
        Vec::new()
    };
    for origin in records {
        let child: Option<String> = state
            .store
            .connection
            .query_row(
                "SELECT run_id FROM agent_reconciliation_requests WHERE origin_run_id=?1",
                [&origin],
                |r| r.get(0),
            )
            .optional()?;
        let run = persistence::load(&state.store.connection, child.as_deref().unwrap_or(&origin))?
            .ok_or_else(stale)?;
        let input = persistence::admission(&state.store.connection, &origin)?;
        let proposal_id = state
            .store
            .connection
            .query_row(
                "SELECT proposal_id FROM agent_result_receipts WHERE run_id=?1",
                [&run.run_id],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        let mut job = EditingJob {
            submitted_at: input.submitted_at(&state.store)?,
            submission_order: state.store.connection.query_row(
                "SELECT ordinal FROM agent_runs WHERE id=?1",
                [&origin],
                |row| row.get(0),
            )?,
            job_id: origin,
            conversation_id: run.conversation_id.clone(),
            instruction: input.instruction()?.into(),
            mode: EditingMode::ParallelSessions,
            version: 0,
            state: EditingJobState::Running,
            requires_job_id: None,
            diagnostic: None,
            run,
            proposal_id,
            queue_position: None,
            session_position: None,
            needs_attention: false,
            can_run_now: false,
            can_move_earlier: false,
            can_move_later: false,
            can_revise: false,
            can_retry: false,
            can_resume: false,
            prerequisite_choices: Vec::new(),
        };
        if !job.run.status.is_active() {
            job.state = settlement(state, &job)?;
        }
        jobs.push(job);
    }
    let context_events=state.store.connection.prepare("SELECT kind || ' · ' || recorded_at FROM editing_context_events WHERE specification_id=?1 ORDER BY id DESC LIMIT 20")?.query_map([id],|r|r.get(0))?.collect::<Result<Vec<_>,_>>()?;
    let next_context_action = state.store.connection.query_row(
        "SELECT next_context_action FROM editing_specs WHERE specification_id=?1",
        [id],
        |r| r.get(0),
    )?;
    let (options, uses_app_default) = options(&state.store, Some(id))?;
    let (automatically_apply_edits_override, automatically_apply_edits) =
        automatically_apply_edits(&state.store, id)?;
    let compact_context =
        worker_provider(&state.store.directory, &options)?.map(|p| p.compact_context());
    let effective_mode: EditingMode = decoded(effective.clone())?;
    let blocker = super::presentation::annotate(
        &state.store.connection,
        id,
        effective_mode,
        effective != selected,
        paused,
        &stop_windows,
        &mut jobs,
    )?;
    let pause_reason = if paused {
        reason.as_deref().map(QueuePauseReason::from_stored)
    } else {
        None
    };
    let needs_attention = jobs.iter().any(|job| job.needs_attention)
        || (paused && pause_reason != Some(QueuePauseReason::User));
    Ok(EditingActivity {
        specification_id: id.into(),
        effective_mode,
        selected_mode: decoded(selected.clone())?,
        generation,
        revision,
        paused,
        reason,
        pause_reason,
        needs_attention,
        mode_change_pending: effective != selected,
        options,
        uses_app_default,
        automatically_apply_edits,
        automatically_apply_edits_override,
        jobs,
        blocker,
        context_events,
        next_context_action,
        compact_context,
    })
}

/// The provider a Single worker of these options runs: the worker override's, else the default
/// model's of the Settings saved in `directory`. `None` while no provider is configured.
fn worker_provider(
    directory: &std::path::Path,
    options: &EditingOptions,
) -> Result<Option<super::super::ProviderKind>, WorkbenchError> {
    Ok(match &options.worker_model {
        Some(model) => Some(model.provider),
        None => persistence::settings_at(directory)?
            .default_model
            .map(|defaults| defaults.model.provider),
    })
}

/// The provider of the specification's Single worker when it cannot compact its context
/// ("Compact before next request", [`EditingActivity::compact_context`]); `None` when it can or
/// no provider is configured.
pub(crate) fn worker_cannot_compact(
    connection: &rusqlite::Connection,
    directory: &std::path::Path,
    specification_id: &str,
) -> Result<Option<super::super::ProviderKind>, WorkbenchError> {
    let options = options_at(connection, Some(specification_id))?.0;
    Ok(worker_provider(directory, &options)?
        .filter(|provider| provider.compact_context() == Capability::Unavailable))
}
pub(super) fn source_receipt(
    state: &WriterSection<'_>,
    job: &EditingJob,
    outcome: EditingJobState,
) -> Result<serde_json::Value, WorkbenchError> {
    let mut operations = Vec::new();
    if let Some(proposal) = &job.proposal_id {
        let rows = state
            .store
            .connection
            .prepare(
                "SELECT id,journal FROM source_operations WHERE proposal_id=?1 ORDER BY rowid",
            )?
            .query_map([proposal], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (id, journal) in rows {
            let journal: serde_json::Value = serde_json::from_str(&journal)?;
            operations.push(serde_json::json!({"operation_id":id,"status":journal["status"],"application":journal["application"],"accepted_block_count":journal["accepted_block_count"]}));
        }
    }
    Ok(
        serde_json::json!({"job_id":job.job_id,"run_id":job.run.run_id,"proposal_id":job.proposal_id,"source_outcome":outcome,"source_operations":operations}),
    )
}
pub(super) fn settlement(
    state: &WriterSection<'_>,
    job: &EditingJob,
) -> Result<EditingJobState, WorkbenchError> {
    source_outcome(&state.store, &job.run, job.proposal_id.as_deref())
}
/// Persists bypass outcomes at core terminal/review/recovery boundaries, including paused queues.
/// The same logical row remains usable by dependent jobs and explicit recovery/revision commands.
fn settle_parallel_jobs(store: &Store, specification_id: &str) -> Result<(), WorkbenchError> {
    let query = "SELECT id,COALESCE(reconciliation_run_id,id) FROM editing_jobs WHERE specification_id=?1 AND mode='ParallelSessions' AND (state IN('Running','WaitingForReview','RecoveryRequired','NeedsClarification') OR (state='Failed' AND EXISTS(SELECT 1 FROM agent_result_receipts r WHERE r.run_id=COALESCE(editing_jobs.reconciliation_run_id,editing_jobs.id) AND r.proposal_id IS NOT NULL)))";
    if !store
        .connection
        .prepare(query)?
        .exists([specification_id])?
    {
        return Ok(());
    }
    let transaction = if store.connection.is_autocommit() {
        Some(rusqlite::Transaction::new_unchecked(
            &store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?)
    } else {
        None
    };
    let jobs = store
        .connection
        .prepare(query)?
        .query_map([specification_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (id, run_id) in jobs {
        let run = persistence::load(&store.connection, &run_id)?.ok_or_else(stale)?;
        if run.status.is_active() || run.status == AgentRunStatus::Queued {
            continue;
        }
        let proposal: Option<String> = store
            .connection
            .query_row(
                "SELECT proposal_id FROM agent_result_receipts WHERE run_id=?1",
                [&run_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        let outcome = source_outcome(store, &run, proposal.as_deref())?;
        let changed = store.connection.execute(
            "UPDATE editing_jobs SET state=?2,version=version+1 WHERE id=?1 AND state!=?2",
            params![id, encoded(&outcome)?],
        )?;
        if changed != 0 {
            bump_revision(&store.connection, specification_id)?;
        }
    }
    if let Some(transaction) = transaction {
        transaction.commit()?;
    }
    Ok(())
}
/// Resolves a provider result separately from its queue policy and saved source outcome.
fn source_outcome(
    store: &Store,
    run: &AgentRun,
    proposal_id: Option<&str>,
) -> Result<EditingJobState, WorkbenchError> {
    let recovery: bool = store.connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM source_reservations WHERE specification_id=?1)",
        [&run.specification_id],
        |r| r.get(0),
    )?;
    if recovery {
        return Ok(EditingJobState::RecoveryRequired);
    }
    if run.status == AgentRunStatus::Interrupted {
        return Ok(EditingJobState::RecoveryRequired);
    }
    if run.status == AgentRunStatus::Stopped {
        return Ok(EditingJobState::Cancelled);
    }
    if run.status == AgentRunStatus::Failed {
        return Ok(EditingJobState::Failed);
    }
    if run.status != AgentRunStatus::Completed {
        return Ok(EditingJobState::RecoveryRequired);
    }
    let decision: Option<String> = store
        .connection
        .query_row(
            "SELECT outcome FROM agent_reconciliation_requests WHERE run_id=?1",
            [&run.run_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten();

    let Some(id) = proposal_id else {
        return Ok(
            if decision.as_deref().is_some_and(|d| d != "\"Compatible\"") {
                EditingJobState::NeedsClarification
            } else {
                EditingJobState::NoChanges
            },
        );
    };
    let summary = crate::review::scheduling_summary(store, id)?;
    if summary.operation_status == Some(crate::review::SourceOperationStatus::RecoveryRequired) {
        return Ok(EditingJobState::RecoveryRequired);
    }
    Ok(match summary.status {
        crate::review::ProposalStatus::Accepted => {
            let satisfied: bool = store
                .connection
                .query_row(
                    "SELECT satisfied FROM agent_integration_receipts WHERE run_id=?1",
                    [&run.run_id],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(false);
            if satisfied {
                EditingJobState::AlreadySatisfied
            } else {
                EditingJobState::Applied
            }
        }
        crate::review::ProposalStatus::Rejected => EditingJobState::Rejected,
        _ => {
            if decision.as_deref().is_some_and(|d| d != "\"Compatible\"") {
                EditingJobState::NeedsClarification
            } else {
                EditingJobState::WaitingForReview
            }
        }
    })
}
/// Fresh delegated outcomes for this originating chat; proposed content remains distinct from saved source.
pub(crate) fn origin_job_receipts(
    store: &Store,
    conversation_id: &str,
) -> Result<Vec<serde_json::Value>, WorkbenchError> {
    let mut query=store.connection.prepare("SELECT j.id,j.state,j.reconciliation_run_id,r.receipt FROM editing_jobs j LEFT JOIN editing_worker_receipts r ON r.job_id=j.id WHERE j.conversation_id=?1 ORDER BY j.ordinal DESC LIMIT 20")?;
    let mut receipts = Vec::new();
    for row in query.query_map([conversation_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<String>>(3)?,
        ))
    })? {
        let (id, status, attempt, receipt) = row?;
        receipts.push(serde_json::json!({"job_id":id,"state":status,"replacement_run_id":attempt,"verified_source_receipt":receipt.map(|r|serde_json::from_str::<serde_json::Value>(&r)).transpose()?}));
    }
    Ok(receipts)
}

/// Final source admission fences mode changes and later project closure against the captured generation.
pub(crate) fn require_source_authority(
    connection: &rusqlite::Connection,
    run_id: &str,
) -> Result<(), WorkbenchError> {
    let valid: bool=connection.query_row("SELECT COALESCE(json_extract(c.manifest,'$.editing_generation'),0)=e.generation AND NOT EXISTS(SELECT 1 FROM specifications s JOIN projects p ON p.id=s.project_id WHERE s.id=e.specification_id AND p.opened=0) FROM agent_runs r JOIN agent_captures c ON c.run_id=r.id JOIN editing_specs e ON e.specification_id=json_extract(r.snapshot,'$.specification_id') WHERE r.id=?1",[run_id],|r|r.get(0))?;
    if !valid {
        return Err(WorkbenchError::Conflict(
            "Editing authority changed after capture. Review the retained proposal explicitly."
                .into(),
        ));
    }
    Ok(())
}
