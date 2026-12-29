//! One worker owns one provider turn, matches every event to it and commits attributed terminal output.
//!
//! The worker observes stops through one [`StopCheckpoint`] for the whole run: every setup phase
//! (discovery, prompt protocol, runtime proof, process start, integration settings, thread
//! start or resume, compaction) and the turn loop check it (REQ-054.3).
//!
//! Everything up to the provider's completed output is provider-specific and dispatched on the
//! run's [`ProviderKind`] (D22); committing that output and the terminal snapshot are neutral.
use super::{capture::Capture, providers, stop::StopCheckpoint, *};
use crate::{CoreState, WorkbenchError};
#[cfg(test)]
use rusqlite::params;
#[cfg(test)]
use serde_json::json;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// Control commands are delivered only to their owning worker; cancellation has a separate signal.
pub(super) enum Command {
    /// An admitted answer to a live question, identified by its durable admission.
    Answers {
        request_id: String,
        admission_id: String,
    },
    /// A steering request was committed as `Queued`; claim it now instead of at the fallback
    /// re-check. The durable row stays the source of truth (recovery, receipts).
    Steering,
}
pub(super) fn execute(
    state: Arc<CoreState>,
    mut run: AgentRun,
    configuration: AgentConfiguration,
    capture: Capture,
    cancellation: Cancellation,
    commands: mpsc::Receiver<Command>,
) -> Result<(), WorkbenchError> {
    let stop = StopCheckpoint::for_run(state.clone(), &run.run_id, &cancellation);
    let outcome = automatic_retry_countdown(&state, &mut run, &stop)
        .and_then(|()| turn(&state, &mut run, &configuration, &capture, &stop, &commands));
    // How a side chat's context started is evidence whatever the turn's outcome (SPEC-033
    // REQ-255.7); a failure to record it fails a turn that otherwise succeeded.
    let failed = outcome.is_err() && !cancellation.is_cancelled();
    let outcome = match super::side_chat_start::record_established(&state, &run, &capture, failed) {
        Ok(()) => outcome,
        Err(error) => outcome.and(Err(error)),
    };
    close_commands(&state, &run.run_id, commands)?;
    run.question_request = None;
    let outcome = outcome.and_then(|output| match capture.purpose {
        companion::Purpose::Reading => companion::commit_reading(&state, &run),
        _ => finish(&state, &run, &output),
    });
    if let Err(error) = outcome {
        record_failure(&mut run, &error, &stop, &cancellation);
        // A stopped turn keeps the edits it made as a suggestion; the terminal save is part of
        // that commit. Edits it cannot keep are reported by their code and the stop is saved.
        let kept = if run.status == AgentRunStatus::Stopped {
            output::commit_stopped(&state, &run).unwrap_or_else(|error| {
                crate::diagnostics_log::warning(
                    "agent.stop",
                    format_args!(
                        "the edits of a stopped turn were not kept ({}).",
                        error.code()
                    ),
                );
                false
            })
        } else {
            false
        };
        // A failed terminal write leaves its reservation for lease-based recovery and is returned
        // through the owned worker's join result; it must not become a false Stop acknowledgement.
        if !kept {
            persist(&state, &run)?;
        }
    }
    let state = state.writer()?;
    // A project discussion's run belongs to no editing queue.
    if let Some(specification_id) = &run.specification_id {
        scheduling::settle_mode_transition(&state.store, specification_id)?;
    }
    persistence::publish_run(&state, &run.run_id)
}

/// Ends command admission under the writer. Commands still queued were never delivered;
/// submissions racing the terminal commit fail their send and retain their input.
pub(super) fn close_commands(
    state: &CoreState,
    run_id: &str,
    commands: mpsc::Receiver<Command>,
) -> Result<(), WorkbenchError> {
    let guard = state.writer()?;
    while let Ok(command) = commands.try_recv() {
        if let Command::Answers {
            request_id,
            admission_id,
        } = command
        {
            questions::retain_unsent_answer(
                &guard.store.connection,
                run_id,
                &request_id,
                &admission_id,
            )?;
        }
    }
    drop(commands);
    Ok(())
}

/// Ends `run` with `error`: `Stopped` when a stop was requested for it, through its token or its
/// committed durable request (so a provider error racing the stop is still a stop), else `Failed`
/// with the error. A stop is a regular outcome and records no error; an error other than the
/// cancellation itself goes to the diagnostics log by its code only. A context the provider cannot
/// continue is marked on the run ([`AgentRun::context_refused`]), stopped or failed: the next
/// admission then starts a new context on its own.
fn record_failure(
    run: &mut AgentRun,
    error: &WorkbenchError,
    stop: &StopCheckpoint,
    cancellation: &Cancellation,
) {
    // `check_now` reads the durable request even when the token was not cancelled yet.
    let stopped = cancellation.check().is_err()
        || matches!(stop.check_now(), Err(WorkbenchError::Cancelled(_)));
    if stopped {
        run.status = AgentRunStatus::Stopped;
        run.error = None;
        if !matches!(error, WorkbenchError::Cancelled(_)) {
            // The code only: an error's text can name paths and provider output.
            crate::diagnostics_log::warning(
                "agent.stop",
                format_args!(
                    "a stopped turn ended with an error ({}); it is recorded as stopped.",
                    error.code()
                ),
            );
        }
    } else {
        run.status = AgentRunStatus::Failed;
        run.error = Some(error.to_string());
        run.failure_kind = Some(RunFailureKind::of(error));
    }
    // Marked whether or not a stop raced the refusal: the next admission ends a refused context
    // instead of sending another turn into it.
    run.context_refused |= matches!(error, WorkbenchError::ContextRefused(_));
}

/// The countdown of a run that retries the action of a failed run on its own (`retries`): the
/// failed run's error and the seconds left show as the run's [`CapacityRetry`] before its turn
/// starts. Nothing for any other run. Errors: a stop during the countdown, storage errors.
fn automatic_retry_countdown(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    stop: &StopCheckpoint,
) -> Result<(), WorkbenchError> {
    let Some((reason, previous_attempts)) =
        super::retries::automatic_retry_reason(&*state.reads()?, &run.run_id)?
    else {
        return Ok(());
    };
    run.retry_attempt = previous_attempts;
    wait_for_retry(state, run, stop, reason)
}

/// Counts the run's next retry attempt, shows its countdown ([`super::retries::delay`]) with
/// `message` and waits until it ends or the person chooses Retry now
/// (`Workbench::retry_capacity_run`, a durable request, so it works from another window too). The
/// owned worker keeps its reservation and observes a stop throughout. Settles the run's open
/// steering and questions first. The countdown is over when this returns, also on a stop.
pub(super) fn wait_for_retry(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    stop: &StopCheckpoint,
    message: String,
) -> Result<(), WorkbenchError> {
    run.retry_attempt = run.retry_attempt.saturating_add(1);
    let waited = count_down(state, run, stop, message);
    run.capacity_retry = None;
    waited?;
    stop.check_now()
}

fn count_down(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    stop: &StopCheckpoint,
    message: String,
) -> Result<(), WorkbenchError> {
    {
        let guard = state.writer()?;
        let transaction = guard.store.connection.unchecked_transaction()?;
        steering::finish(&transaction, &run.run_id)?;
        questions::finish(&transaction, &run.run_id)?;
        run.question_request = None;
        run.status = AgentRunStatus::Running;
        transaction.execute(
            "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.capacity_retry_requested',json('false')) WHERE id=?1", [&run.run_id],
        )?;
        transaction.commit()?;
    }
    let deadline = Instant::now() + super::retries::delay(run.retry_attempt);
    loop {
        stop.check()?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        let seconds = remaining
            .as_secs()
            .saturating_add(u64::from(remaining.subsec_nanos() != 0)) as u32;
        if run
            .capacity_retry
            .as_ref()
            .map(|retry| retry.remaining_seconds)
            != Some(seconds)
        {
            run.capacity_retry = Some(CapacityRetry {
                message: message.clone(),
                remaining_seconds: seconds,
            });
            persist(state, run)?;
        }
        let requested = state.reads()?.query_row(
            "SELECT COALESCE(json_extract(snapshot,'$.capacity_retry_requested'),0) FROM agent_runs WHERE id=?1", [&run.run_id], |row| row.get::<_, bool>(0),
        )?;
        if requested || remaining.is_zero() {
            return Ok(());
        }
        std::thread::sleep(remaining.min(Duration::from_millis(100)));
    }
}

/// One short writer section per persisted run snapshot, published after its commit.
pub(super) fn persist(state: &Arc<CoreState>, run: &AgentRun) -> Result<(), WorkbenchError> {
    let state = state.writer()?;
    persistence::save_published(&state, run)
}
pub(super) fn finish(
    state: &Arc<CoreState>,
    run: &AgentRun,
    output: &output::FinalOutput,
) -> Result<(), WorkbenchError> {
    output.commit(state, run)
}
/// The provider turn of `run`, dispatched on its provider (D22). A requested compaction that the
/// provider cannot perform blocks the turn before the provider starts (REQ-062.3).
fn turn(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    stop: &StopCheckpoint,
    commands: &mpsc::Receiver<Command>,
) -> Result<output::FinalOutput, WorkbenchError> {
    capture.verify_project_directory()?;
    let provider = configuration.model.provider;
    provider.require_available().map_err(setup_failure)?;
    if provider.compact_context() == Capability::Unavailable && capture.compact_requested()? {
        return Err(unavailable(&format!(
            "{} cannot compact its context. The editing job was not submitted; choose Fresh context.",
            provider.display_name()
        )));
    }
    match provider {
        ProviderKind::Codex => {
            // A queued job can dispatch after Codex was turned off; nothing starts then.
            providers::codex::executable::require_enabled(
                &persistence::settings_at(state.directory())?.codex,
            )
            .map_err(setup_failure)?;
            providers::codex::thread::turn(state, run, configuration, capture, stop, commands)
        }
        ProviderKind::ClaudeCode => {
            providers::claude::turn::turn(state, run, configuration, capture, stop, commands)
        }
        ProviderKind::Antigravity => {
            providers::antigravity::turn(state, run, configuration, capture, stop, commands)
        }
        ProviderKind::OpenCode => {
            providers::opencode::turn(state, run, configuration, capture, stop, commands)
        }
        #[cfg(test)]
        ProviderKind::Fake => providers::fake::turn(state, run, capture, stop, commands),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::test_support::ProposalFixture;

    /// SPEC-026: a turn refused because its context cannot continue is marked on the run, also
    /// when a stop raced the refusal, so the next admission starts a new context instead of being
    /// refused again; any other failure carries no such mark.
    #[test]
    fn only_a_refused_context_marks_the_failed_run() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let stop = StopCheckpoint::from(&Cancellation::new());
        let outcome = |error: WorkbenchError, cancellation: &Cancellation| {
            let mut run = app.agent_run(&fixture.run_id).unwrap();
            record_failure(&mut run, &error, &stop, cancellation);
            run
        };
        let refused = outcome(crate::agent::continuity::refused(), &Cancellation::new());
        assert_eq!(refused.status, AgentRunStatus::Failed);
        assert!(refused.context_refused);
        let unavailable = outcome(
            WorkbenchError::Unavailable("The provider stopped.".into()),
            &Cancellation::new(),
        );
        assert_eq!(unavailable.status, AgentRunStatus::Failed);
        assert!(!unavailable.context_refused);
        // A full session discovered after delivery must rotate even though its failed
        // request is ineligible for replay.
        let mut exhausted = unavailable;
        exhausted.context_refused = true;
        record_failure(
            &mut exhausted,
            &WorkbenchError::Unavailable("The agent context is full.".into()),
            &stop,
            &Cancellation::new(),
        );
        assert!(exhausted.context_refused);
        assert_eq!(exhausted.failure_kind, Some(RunFailureKind::Other));

        let cancelled = Cancellation::new();
        cancelled.cancel();
        let stopped = outcome(crate::agent::continuity::refused(), &cancelled);
        assert_eq!(stopped.status, AgentRunStatus::Stopped);
        assert!(stopped.context_refused);
    }

    /// A stop is a regular outcome: the stopped run records no error. A provider error that ends
    /// the turn after the stop request was committed but before the worker's token was cancelled
    /// is still a stop, not a failure.
    #[test]
    fn a_stop_records_no_error_even_when_a_provider_error_races_it() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let database = fixture.database();
        database.execute("INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,'owner')", params![fixture.run_id,fixture.conversation_id,fixture.specification_id]).unwrap();
        let outcome = |error: WorkbenchError, cancellation: &Cancellation| {
            let stop = StopCheckpoint::for_run(app.core.clone(), &fixture.run_id, cancellation);
            let mut run = app.agent_run(&fixture.run_id).unwrap();
            record_failure(&mut run, &error, &stop, cancellation);
            run
        };
        let provider_error = || WorkbenchError::Unavailable("The provider exited.".into());

        let failed = outcome(provider_error(), &Cancellation::new());
        assert_eq!(failed.status, AgentRunStatus::Failed);
        assert_eq!(failed.error, Some(provider_error().to_string()));

        let cancelled = Cancellation::new();
        cancelled.cancel();
        let stopped = outcome(Cancellation::cancelled(), &cancelled);
        assert_eq!(stopped.status, AgentRunStatus::Stopped);
        assert_eq!(stopped.error, None);

        database
            .execute(
                "UPDATE agent_reservations SET cancel_requested=1 WHERE run_id=?1",
                [&fixture.run_id],
            )
            .unwrap();
        let raced = outcome(provider_error(), &Cancellation::new());
        assert_eq!(raced.status, AgentRunStatus::Stopped);
        assert_eq!(raced.error, None);
        assert!(!raced.context_refused);
    }

    /// SCN-252 at run time: a Single worker job that requests compaction from a provider that
    /// cannot compact is blocked before that provider starts; nothing is streamed or asked.
    #[test]
    fn a_compaction_the_provider_cannot_perform_blocks_the_turn_before_it_starts() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        let configuration = AgentConfiguration {
            executable_path: "/unused".into(),
            model: ModelRef {
                provider: ProviderKind::Fake,
                model_id: providers::fake::MODEL.into(),
            },
            reasoning_effort: "standard".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let mut capture = {
            let guard = app.writer().unwrap();
            capture::prepare(
                &guard,
                &run.conversation_id,
                run.captured_message_version,
                &run.run_id,
                &configuration,
            )
            .unwrap()
        };
        let mut manifest: serde_json::Value = serde_json::from_str(&capture.manifest).unwrap();
        manifest["compact_worker_context"] = json!(true);
        capture.manifest = manifest.to_string();
        run.status = AgentRunStatus::Running;
        let before = run.provisional_text.clone();
        let stop = StopCheckpoint::from(&Cancellation::new());
        let (_commands, receiver) = mpsc::sync_channel(1);
        let refused = turn(
            &app.core,
            &mut run,
            &configuration,
            &capture,
            &stop,
            &receiver,
        )
        .err()
        .unwrap();
        assert!(refused.to_string().contains("cannot compact"), "{refused}");
        assert_eq!(run.provisional_text, before);
        assert!(run.question_request.is_none());
    }

    /// Exercises durable cancellation and commit fencing with a synthetic retained run; no provider starts.
    #[test]
    fn remote_stop_reaches_worker_token_and_refuses_a_late_terminal_answer_atomically() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        run.status = AgentRunStatus::Running;
        persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
        let database = fixture.database();
        database.execute("INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,?4)", params![run.run_id,run.conversation_id,run.specification_id,uuid::Uuid::new_v4().to_string()]).unwrap();
        let cancellation = Cancellation::new();
        let stop = StopCheckpoint::for_run(app.core.clone(), &run.run_id, &cancellation);
        stop.check().unwrap();
        database
            .execute(
                "UPDATE agent_reservations SET cancel_requested=1 WHERE run_id=?1",
                [&run.run_id],
            )
            .unwrap();
        assert!(stop.check_now().is_err());
        assert!(cancellation.check().is_err());
        let result = output::FinalOutput::parse("Late synthetic answer").unwrap();
        assert!(finish(&app.core, &run, &result).is_err());
        assert_eq!(app.list_messages(&run.conversation_id, 0).unwrap().len(), 1);
        assert_eq!(
            database
                .query_row(
                    "SELECT COUNT(*) FROM agent_result_receipts WHERE run_id=?1",
                    [&run.run_id],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            0
        );
        assert_eq!(
            app.agent_run(&run.run_id).unwrap().status,
            AgentRunStatus::Running,
            "refused publication never invents a completed outcome"
        );
        run.status = AgentRunStatus::Stopped;
        persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
        assert_eq!(
            database
                .query_row(
                    "SELECT COUNT(*) FROM agent_reservations WHERE run_id=?1",
                    [&run.run_id],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            0
        );
    }

    /// The durable flag is read at most once per interval in the turn loop, but every stop is
    /// observed within one second.
    #[test]
    fn durable_stop_reads_are_throttled_and_observed_within_one_second() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let database = fixture.database();
        database.execute("INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,'owner')", params![fixture.run_id,fixture.conversation_id,fixture.specification_id]).unwrap();
        let stop = StopCheckpoint::for_run(app.core.clone(), &fixture.run_id, &Cancellation::new());
        stop.check().unwrap();
        database
            .execute("UPDATE agent_reservations SET cancel_requested=1", [])
            .unwrap();
        let requested = Instant::now();
        // Within the interval the committed flag is not read yet.
        assert!(stop.check().is_ok());
        while stop.check().is_ok() {
            assert!(requested.elapsed() <= Duration::from_secs(1));
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(requested.elapsed() <= Duration::from_secs(1));
    }

    /// A worker that writes after the workbench closed reports the writer's own `Closed` refusal,
    /// not a generic unavailability or a recovery requirement.
    #[test]
    fn a_closed_workbench_reports_closed_to_a_worker_write() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = app.agent_run(&fixture.run_id).unwrap();
        app.core.close();
        assert!(matches!(
            persist(&app.core, &run),
            Err(WorkbenchError::Closed(_))
        ));
    }
}
