//! Running the second agent and the main agent's automatic answers: the lane and session of a run,
//! its admission, and the publication of what it said.
use super::attention::{Attention, Happened, attention};
use super::exchange::{
    PersonAct, Step, is_newest_reply, newest_main_message, person_acts, require_none,
};
use super::participant::{Companion, taking_part};
use super::speaking::worth_posting;
use super::{Purpose, changes_of_run};
use crate::agent::choice::PreparedChoice;
use crate::agent::{
    Admitted, AgentActionIntent, AgentCaptureState, AgentChoice, AgentRun, AgentRunStatus,
    CapturedRequest, DISCUSSION_TURN, PendingStart, RunLane, TurnPreparation, capacity_reached,
    capture, continuity, in_place, ownership, persistence, retries, run_summaries, unavailable,
};
use crate::conversations::{DiscussionOwner, required_conversation};
use crate::{CoreState, Workbench, WorkbenchError, WriterSection};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

impl Workbench {
    /// Admits and starts `step` when nothing speaks against it. The decision, the admission and its
    /// record share one writer transaction, so what the person does first wins.
    pub(super) fn start_step(&self, step: &Step) -> Result<bool, WorkbenchError> {
        let conversation_id = step.conversation_id.as_str();
        let (owner, choice) = {
            let reads = self.core.reads()?;
            let Some(companion) = taking_part(&reads, conversation_id)? else {
                return Ok(false);
            };
            let owner = required_conversation(&reads, conversation_id)?.owner()?;
            let choice = if step.purpose.is_companion() {
                companion.choice()
            } else {
                // As the turn it answers in the same session was, whatever the composer says now.
                retries::choice_of(&reads, &answered_turn(&reads, &step.message_id)?)?
            };
            (owner, choice)
        };
        let changes = match step.purpose {
            Purpose::Reading => changes_of_run(&self.core, &step.message_id)?,
            _ => None,
        };
        let preparation =
            self.prepare_for(&owner, step.purpose, &step.companion_id, choice, changes);
        let state = self.writer()?;
        if self.agents.is_closing() {
            return Ok(false);
        }
        persistence::recover_published(&state)?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let Some(mut companion) = taking_part(&transaction, conversation_id)? else {
            return Ok(false);
        };
        if let (_, Some(project_id)) = owner.columns() {
            let folder: String = transaction.query_row(
                "SELECT path FROM projects WHERE id=?1",
                [project_id],
                |row| row.get(0),
            )?;
            state.checkouts.require_unreserved(Path::new(&folder))?;
        }
        if step.purpose.is_companion() {
            require_prepared_for(&preparation, &companion)?;
        }
        if !self.is_due(&transaction, step, &mut companion)? {
            return Ok(false);
        }
        let run_id = uuid::Uuid::new_v4().to_string();
        let pending = if step.purpose.is_companion() {
            self.admit_companion(
                &state,
                &transaction,
                companion,
                &step.message_id,
                &run_id,
                step.purpose,
                preparation,
            )?
        } else {
            self.admit_exchange_turn(
                &state,
                &transaction,
                step,
                &companion.exchange,
                &run_id,
                preparation,
            )?
        };
        transaction.commit()?;
        crate::conversations::publish_changed(&state, conversation_id)?;
        persistence::publish_run(&state, &run_id)?;
        self.launch(state, *pending)?;
        Ok(true)
    }

    /// Admits the main agent's automatic answer to the second agent's message, an ordinary turn of
    /// the discussion that only reads.
    fn admit_exchange_turn(
        &self,
        state: &WriterSection<'_>,
        transaction: &Connection,
        step: &Step,
        exchange: &str,
        run_id: &str,
        preparation: TurnPreparation,
    ) -> Result<Box<PendingStart>, WorkbenchError> {
        let version = required_conversation(transaction, &step.conversation_id)?.message_version;
        let admitted = self.admit_captured(
            state,
            transaction,
            CapturedRequest {
                conversation_id: &step.conversation_id,
                run_id,
                expected_message_version: version,
                refinement_proposal_id: None,
                action: (AgentActionIntent::Answer, &step.message_id),
                queued: None,
            },
            Some(preparation),
        )?;
        let Admitted::Pending(pending) = admitted else {
            return Err(unavailable("A new run identity was already in use."));
        };
        transaction.execute(
            "INSERT INTO exchange_turns(run_id,message_id,exchange) VALUES(?1,?2,?3)",
            [run_id, &step.message_id, exchange],
        )?;
        // It changes nothing, so no change of the folder is ever credited to it.
        in_place::mark_settled(transaction, self.core.in_place_turns(), run_id)?;
        Ok(pending)
    }

    /// The second agent of `conversation_id` as the person addresses it now; `None` without one.
    pub(in crate::agent) fn addressee(
        &self,
        conversation_id: &str,
    ) -> Result<Option<Companion>, WorkbenchError> {
        taking_part(&*self.core.reads()?, conversation_id)
    }

    /// The answer of `companion` to a message of the person, prepared without the writer.
    pub(in crate::agent) fn prepare_reply(
        &self,
        owner: &DiscussionOwner,
        companion: &Companion,
    ) -> TurnPreparation {
        self.prepare_for(
            owner,
            Purpose::Reply,
            &companion.id,
            companion.choice(),
            None,
        )
    }

    /// Admits the second agent's answer to the posted message `message_id`, inside the posting
    /// transaction. Errors: `Conflict` without the second agent it was prepared for or while that
    /// one still answers another message, `AutomaticRuns` while it reads, and the refusals of an
    /// admission.
    pub(in crate::agent) fn admit_reply(
        &self,
        state: &WriterSection<'_>,
        transaction: &Connection,
        (conversation_id, message_id): (&str, &str),
        run_id: &str,
        preparation: Option<TurnPreparation>,
    ) -> Result<Box<PendingStart>, WorkbenchError> {
        let (Some(companion), Some(preparation)) =
            (taking_part(transaction, conversation_id)?, preparation)
        else {
            return Err(WorkbenchError::Conflict(
                "This discussion has no second agent now. Choose who the message is for.".into(),
            ));
        };
        require_prepared_for(&preparation, &companion)?;
        require_none(transaction, |run| {
            run.is_reading && run.conversation_id == conversation_id
        })?;
        let now = self.situation(transaction, &companion, message_id)?;
        if attention(Happened::Addressed, &now) != Attention::Answer {
            return Err(WorkbenchError::Conflict(
                "The second agent is still working. Send your message when it is done, or stop it."
                    .into(),
            ));
        }
        mark(transaction, message_id, &companion.id)?;
        self.admit_companion(
            state,
            transaction,
            companion,
            message_id,
            run_id,
            Purpose::Reply,
            preparation,
        )
    }

    /// The second agent answers the person's message `message_id` again as `run_id` after its
    /// answer `failed` failed, with the person's words resent. `addressee` is that agent as it was
    /// when the person asked for this.
    ///
    /// Errors: `Conflict` when that agent is gone or it answered since; those of
    /// [`Self::admit_reply`].
    pub(in crate::agent) fn retry_reply(
        &self,
        failed: &AgentRun,
        addressee: Option<&Companion>,
        message_id: &str,
        run_id: &str,
    ) -> Result<AgentRun, WorkbenchError> {
        let conversation_id = failed.conversation_id.as_str();
        let owner = required_conversation(&*self.core.reads()?, conversation_id)?.owner()?;
        let preparation = addressee.map(|companion| {
            let turn = self.prepare_reply(&owner, companion);
            TurnPreparation {
                context: turn.context.map(capture::AdmissionContext::repeating),
                ..turn
            }
        });
        let state = self.writer()?;
        persistence::recover_published(&state)?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if !is_newest_reply(&transaction, conversation_id, &failed.run_id)? {
            return Err(WorkbenchError::Conflict(
                "The second agent has answered since or left the discussion, so this is not retried."
                    .into(),
            ));
        }
        // As the message itself did when it was posted.
        person_acts(&transaction, conversation_id, PersonAct::Wrote)?;
        let pending = self.admit_reply(
            &state,
            &transaction,
            (conversation_id, message_id),
            run_id,
            preparation,
        )?;
        transaction.commit()?;
        crate::conversations::publish_changed(&state, conversation_id)?;
        persistence::publish_run(&state, run_id)?;
        self.launch(state, *pending)
    }

    fn prepare_for(
        &self,
        owner: &DiscussionOwner,
        purpose: Purpose,
        companion_id: &str,
        choice: AgentChoice,
        changes: Option<String>,
    ) -> TurnPreparation {
        TurnPreparation::prepare(
            &self.core,
            capture::AdmissionContext::prepare_for_owner(&self.core, owner).map(|context| {
                context
                    .for_purpose(purpose, companion_id)
                    .with_changes(changes)
            }),
            Some(choice),
        )
    }

    /// Admits a run of `companion` on `message_id` inside the caller's transaction, in its own lane
    /// and session, without a workspace: it reads the person's files, as an ask beside the turn
    /// does. The caller made sure that it does nothing else, commits and launches.
    #[allow(clippy::too_many_arguments)]
    fn admit_companion(
        &self,
        state: &WriterSection<'_>,
        transaction: &Connection,
        mut companion: Companion,
        message_id: &str,
        run_id: &str,
        purpose: Purpose,
        preparation: TurnPreparation,
    ) -> Result<Box<PendingStart>, WorkbenchError> {
        let conversation_id = companion.conversation_id.clone();
        let conversation_id = conversation_id.as_str();
        let conversation = required_conversation(transaction, conversation_id)?;
        let owner = conversation.owner()?;
        crate::agent::require_startable(state, transaction, &owner)?;
        let lease = ownership::RunLease::acquire(&state.store.directory, run_id)?
            .ok_or_else(|| unavailable("A new run identity was already in use."))?;
        if !self.has_agent_capacity(transaction)? {
            return Err(capacity_reached());
        }
        // Before the capture, which reads what the context was already sent.
        let ended_context = companion.ready_context(transaction, run_id)?;
        let context = preparation.context?;
        let configuration = preparation.choice?.resolve(None, None)?;
        let frozen = capture::freeze_prepared(
            state,
            conversation_id,
            conversation.message_version,
            &configuration,
            None,
            (AgentActionIntent::Answer, message_id),
            Ok(context),
            false,
            true,
        )?;
        let (specification_id, project_id) = owner.columns();
        let run = AgentRun {
            run_id: run_id.into(),
            conversation_id: conversation_id.into(),
            specification_id: specification_id.map(str::to_owned),
            project_id: project_id.map(str::to_owned),
            captured_message_version: conversation.message_version,
            context_id: companion.context_id,
            excluded_files: Vec::new(),
            discarded_files: Vec::new(),
            workspace_notes: Vec::new(),
            trailer_issue: None,
            context_refused: false,
            correction: None,
            status: AgentRunStatus::Preparing,
            requested_model: configuration.model.clone(),
            requested_reasoning_effort: configuration.reasoning_effort.clone(),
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
        transaction.execute(
            "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
            params![run_id, conversation_id, serde_json::to_string(&run)?],
        )?;
        transaction.execute(
            "INSERT INTO companion_runs(run_id,companion_id,kind,message_id,message_version,exchange)
             SELECT ?1,?2,?3,id,version,?5 FROM messages WHERE id=?4",
            params![
                run_id,
                companion.id,
                if purpose == Purpose::Reading { "reading" } else { "reply" },
                message_id,
                companion.exchange,
            ],
        )?;
        run_summaries::turn_changed(transaction, conversation_id)?;
        let input = serde_json::to_string(&frozen)?;
        transaction.execute(
            "INSERT INTO agent_admissions(run_id,input,digest) VALUES(?1,?2,?3)",
            params![run_id, input, crate::files::digest(input.as_bytes())],
        )?;
        transaction.execute(
            "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,project_id,owner_id,companion_id)
             VALUES(?1,?2,?3,?4,?5,?6)",
            params![run_id, conversation_id, specification_id, project_id, lease.token, companion.id],
        )?;
        Ok(Box::new(PendingStart {
            run,
            frozen,
            lease,
            lane: RunLane::Companion,
            answer: true,
            workspace_owner: None,
            in_place: false,
            ended_context,
        }))
    }
}

/// Refuses a turn prepared for another second agent than `companion`, or for another model of it.
fn require_prepared_for(
    preparation: &TurnPreparation,
    companion: &Companion,
) -> Result<(), WorkbenchError> {
    let is_for = |context: &capture::AdmissionContext| context.is_for(&companion.id);
    let runs = |choice: &PreparedChoice| choice.is(&companion.choice());
    if preparation.context.as_ref().is_ok_and(|c| !is_for(c))
        || preparation.choice.as_ref().is_ok_and(|c| !runs(c))
    {
        return Err(WorkbenchError::Conflict(
            "The second agent changed while this was prepared. Try again.".into(),
        ));
    }
    Ok(())
}

/// The main agent's turn whose answer the second agent's message `message_id` is about.
pub(in crate::agent) fn answered_turn(
    connection: &Connection,
    message_id: &str,
) -> Result<String, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT message_id FROM companion_runs WHERE run_id=?1",
        [message_id],
        |row| row.get(0),
    )?)
}

/// Whether the latest run in the session of the second agent of `conversation_id` left a message
/// that was not posted, though the tool had taken it.
pub(in crate::agent) fn left_unposted(
    connection: &Connection,
    conversation_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT q.contribution IS NOT NULL
                 AND NOT EXISTS(SELECT 1 FROM messages m WHERE m.id=q.run_id)
             FROM discussion_companions d JOIN companion_runs q ON q.companion_id=d.id
             JOIN agent_runs r ON r.id=q.run_id
             WHERE d.conversation_id=?1 AND json_extract(r.snapshot,'$.context_id')=d.context_id
             ORDER BY r.ordinal DESC LIMIT 1",
            [conversation_id],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(false))
}

/// Records that the message `message_id`, just posted, is from the second agent `companion_id` or
/// addressed to it, in the posting transaction.
fn mark(
    connection: &Connection,
    message_id: &str,
    companion_id: &str,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "UPDATE messages SET companion_id=?2 WHERE id=?1",
        [message_id, companion_id],
    )?;
    Ok(())
}

/// Records that the message the second agent's `run` just posted is its own, in the posting
/// transaction; its session holds it.
pub(in crate::agent) fn posted(
    connection: &Connection,
    run: &AgentRun,
) -> Result<(), WorkbenchError> {
    let companion_id: String = connection.query_row(
        "SELECT companion_id FROM companion_runs WHERE run_id=?1",
        [&run.run_id],
        |row| row.get(0),
    )?;
    mark(connection, &run.run_id, &companion_id)?;
    continuity::record_sent(connection, &run.context_id, [(run.run_id.clone(), 1)])
}

/// Ends the completed reading `run` and posts what it contributed, if that is still about the
/// discussion as it is, in one transaction. Silence ends the exchange.
pub(in crate::agent) fn commit_reading(
    core: &CoreState,
    run: &AgentRun,
) -> Result<(), WorkbenchError> {
    let state = core.writer()?;
    let transaction = rusqlite::Transaction::new_unchecked(
        &state.store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    let active = persistence::load(&transaction, &run.run_id)?
        .is_some_and(|saved| saved.status.is_active() && saved.capture == run.capture);
    if !active || persistence::cancellation_requested(&transaction, &run.run_id)? {
        return Err(WorkbenchError::Conflict(
            "The reading ended before its result was kept.".into(),
        ));
    }
    let mut completed = run.clone();
    completed.status = AgentRunStatus::Completed;
    completed.provisional_text = String::new();
    completed.error = None;
    persistence::save(&transaction, &completed)?;
    let conversation_id = run.conversation_id.as_str();
    let (companion_id, message_id, contribution, current): (String, String, Option<String>, bool) =
        transaction.query_row(
            &format!(
                "SELECT q.companion_id,q.message_id,q.contribution,EXISTS(
                     SELECT 1 FROM discussion_companions d JOIN messages m ON m.id=q.message_id
                     WHERE d.id=q.companion_id AND d.exchange=q.exchange
                       AND m.version=q.message_version
                       AND NOT EXISTS(SELECT 1 FROM agent_runs r
                           WHERE r.conversation_id=?2 AND {DISCUSSION_TURN}
                             AND r.ordinal>(SELECT ordinal FROM agent_runs WHERE id=q.run_id)))
                 FROM companion_runs q WHERE q.run_id=?1"
            ),
            [&run.run_id, conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
    if current
        && taking_part(&transaction, conversation_id)?.is_some()
        && newest_main_message(&transaction, conversation_id)?.as_deref() == Some(&message_id)
    {
        let text = match contribution {
            Some(text) => {
                worth_posting(&text, &own_messages(&transaction, &companion_id)?).then_some(text)
            }
            None => None,
        };
        if let Some(text) = &text {
            crate::conversations::append_agent_message(
                &transaction,
                conversation_id,
                &run.run_id,
                text,
                &run.requested_model.author(),
                &message_id,
                &[],
            )?;
            posted(&transaction, run)?;
        } else {
            transaction.execute(
                "UPDATE companion_runs SET contribution=NULL WHERE run_id=?1",
                [&run.run_id],
            )?;
        }
        Companion::spoke(&transaction, &companion_id, text.is_some())?;
    }
    transaction.commit()?;
    crate::conversations::publish_changed(&state, conversation_id)?;
    persistence::publish_run(&state, &run.run_id)
}

/// What the second agent `companion_id` wrote so far.
fn own_messages(
    connection: &Connection,
    companion_id: &str,
) -> Result<Vec<String>, WorkbenchError> {
    Ok(connection
        .prepare(
            "SELECT v.body FROM messages m
             JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
             WHERE m.companion_id=?1 AND m.actor<>'local-human'",
        )?
        .query_map([companion_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?)
}
