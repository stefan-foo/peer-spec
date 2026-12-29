//! Messages steered into a live turn (Steer now, SPEC-016 DD-13a): one behaviour for every
//! provider. Persistence owns retry identity; the run worker alone claims and sends requests; a
//! provider adapter only delivers one message and reports evidence ([`settle`]), and recovery
//! never replays uncertain input.
//!
//! Every request carries a follow-up row of the run's discussion: Steer now on a row
//! (`send_follow_up_now`) and a composer steer (`queue_follow_up` with `steer`) both admit one. The
//! row stays unposted and shows as sending while its request is `Queued` or `Sending`; delivery
//! evidence posts it with the row's id at that point of the transcript and removes the row. A row
//! whose request ends `Rejected` (a confirmed cancel, or never sent) is waiting again, so the end
//! of the turn delivers it as the next turn; one whose request ends `Uncertain` is held
//! (`DeliveryRefused`) and never re-sent.
//!
//! Admission commits a `Queued` row (the durable record for receipts and recovery) and then sends
//! a `Command::Steering` wake-up on the run's channel, so the worker claims it promptly instead of
//! polling the database (C-06).
//!
//! Whether a provider session takes messages at all is recorded per run when its session starts
//! ([`record_session`]): a capable session registers its live turn; one that is not records why,
//! and the follow-up list shows that reason on Steer now.
use super::{
    AgentRun, AgentRunStatus, AgentSteering, AgentSteeringStatus, Capability, ProviderKind,
    companion, persistence,
};
use crate::{CoreState, Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension, params};
use std::time::{Duration, Instant};

pub(crate) const SCHEMA: &str = "
CREATE TABLE agent_live_turns (
 run_id TEXT PRIMARY KEY REFERENCES agent_runs(id), thread_id TEXT NOT NULL, turn_id TEXT NOT NULL);
CREATE TABLE agent_steering (
 ordinal INTEGER PRIMARY KEY AUTOINCREMENT, request_id TEXT NOT NULL UNIQUE,
 run_id TEXT NOT NULL REFERENCES agent_runs(id), message_id TEXT NOT NULL, message_version INTEGER NOT NULL,
 body TEXT NOT NULL, thread_id TEXT NOT NULL, turn_id TEXT NOT NULL,
 status TEXT NOT NULL CHECK(status IN ('Queued','Sending','Delivered','Rejected','Uncertain')), detail TEXT);
CREATE INDEX agent_steering_run ON agent_steering(run_id, status, ordinal);
-- SteeringChanged notices carry the run's steering_version: each admitted request and each
-- committed status change advances it.
CREATE TRIGGER agent_steering_admitted AFTER INSERT ON agent_steering BEGIN
 UPDATE agent_runs SET steering_version=steering_version+1 WHERE id=NEW.run_id;
END;
CREATE TRIGGER agent_steering_changed AFTER UPDATE OF status,detail ON agent_steering BEGIN
 UPDATE agent_runs SET steering_version=steering_version+1 WHERE id=NEW.run_id;
END;";

/// SQL condition, for a follow-up row aliased `f`, that a steering request is sending it.
pub(crate) const SENDING_FOLLOW_UP: &str = "EXISTS(SELECT 1 FROM agent_steering s WHERE s.message_id=f.id AND s.status IN ('Queued','Sending'))";
/// SQL condition, for a follow-up row aliased `f`, that its steering request was handed to the
/// provider and waits for the agent to confirm it: the run worker commits `Sending` right before
/// it writes the message ([`claim`]), and a write that fails settles it at once. A provider may
/// confirm only when its loop ends (OpenCode over ACP answers a prompt then).
pub(crate) const SENT_FOLLOW_UP: &str =
    "EXISTS(SELECT 1 FROM agent_steering s WHERE s.message_id=f.id AND s.status='Sending')";
/// The run snapshot key recording why the run's provider session takes no messages; every
/// snapshot save keeps it (`persistence::RECORDED_KEYS`).
pub(super) const UNAVAILABLE_KEY: &str = "$.steering_unavailable";
/// Detail of a confirmed cancel: the message never reached the turn.
pub(super) const RETURNED: &str = "Returned to the list.";
/// Detail of a request still waiting to be sent when its turn ended.
const ENDED_UNSENT: &str = "The turn ended before this message was sent.";
/// Detail of a request sent without confirmation before its turn ended; it is never re-sent.
pub(super) const ENDED_UNCONFIRMED: &str =
    "The agent did not confirm delivery before the turn ended. This message will not be resent.";

/// Exact input captured at admission. Provider IDs are never taken from native selection state.
pub(super) struct Delivery {
    pub receipt: AgentSteering,
    pub body: String,
    pub source_body: String,
    pub attachments: Vec<crate::attachments::Attachment>,
    pub thread_id: String,
    pub turn_id: String,
}

fn load(db: &Connection, id: &str) -> Result<Option<AgentSteering>, WorkbenchError> {
    db.query_row("SELECT request_id,run_id,message_id,message_version,status,detail FROM agent_steering WHERE request_id=?1", [id], |r| {
        Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,i64>(3)?,r.get::<_,String>(4)?,r.get::<_,Option<String>>(5)?))
    }).optional()?.map(|(request_id,run_id,message_id,message_version,status,detail)| Ok(AgentSteering {
        request_id,run_id,message_id,message_version,
        status: serde_json::from_value(serde_json::Value::String(status))?,detail
    })).transpose()
}

pub(super) fn register(
    db: &Connection,
    run: &AgentRun,
    thread: &str,
    turn: &str,
) -> Result<(), WorkbenchError> {
    if thread.is_empty() || turn.is_empty() {
        return Err(WorkbenchError::Unavailable(
            "Provider turn identity is empty.".into(),
        ));
    }
    db.execute(
        "INSERT INTO agent_live_turns(run_id,thread_id,turn_id) VALUES(?1,?2,?3)",
        params![run.run_id, thread, turn],
    )?;
    // Messages admitted while the turn was starting belong to this turn now.
    db.execute(
        "UPDATE agent_steering SET thread_id=?2,turn_id=?3 WHERE run_id=?1 AND status='Queued' AND thread_id=''",
        params![run.run_id, thread, turn],
    )?;
    Ok(())
}

/// Detail of a message held while the turn started, returned because its session takes none.
const SESSION_TAKES_NONE: &str =
    "This turn takes no messages while it runs; the message is sent after the turn.";

/// Returns the messages held for `run_id` while its turn started (admitted before its live turn
/// was registered) to the follow-up list, when its session takes no messages during the turn:
/// they are sent after the turn as follow-ups. Nothing was sent to the provider.
fn return_held(db: &Connection, run_id: &str) -> Result<(), WorkbenchError> {
    let held: Vec<(String, String)> = db
        .prepare("SELECT request_id,message_id FROM agent_steering WHERE run_id=?1 AND status='Queued' AND thread_id=''")?
        .query_map([run_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (request_id, message_id) in held {
        db.execute(
            "UPDATE agent_steering SET status='Rejected',detail=?2 WHERE request_id=?1",
            params![request_id, SESSION_TAKES_NONE],
        )?;
        follow_up_outcome(
            db,
            &message_id,
            AgentSteeringStatus::Rejected,
            Some(SESSION_TAKES_NONE),
        )?;
    }
    Ok(())
}

/// Records, inside the caller's transaction, whether the session `run` started takes messages
/// during its turn ([`ProviderKind::steer_turn`] of the `capabilities` it reported): a capable
/// session registers `thread`/`turn` as the run's live turn; any other records the reason Steer
/// now is disabled. Either way its discussion's follow-up list advances (the list shows the
/// turn's reason), so the caller publishes it ([`crate::agent::publish_follow_ups`]) after the
/// commit. Returns whether the list changed.
pub(super) fn record_session(
    db: &Connection,
    run: &AgentRun,
    capabilities: &[String],
    thread: &str,
    turn: &str,
) -> Result<bool, WorkbenchError> {
    let provider = run.requested_model.provider;
    if provider.steer_turn(capabilities) == Capability::Available {
        register(db, run, thread, turn)?;
    } else {
        return_held(db, &run.run_id)?;
        db.execute(
            &format!(
                "UPDATE agent_runs SET snapshot=json_set(snapshot,'{UNAVAILABLE_KEY}',?2) WHERE id=?1"
            ),
            params![run.run_id, provider.steering_unavailable_reason()],
        )?;
    }
    Ok(db.execute(
        "UPDATE discussion_follow_up_versions SET version=version+1 WHERE conversation_id=?1",
        [&run.conversation_id],
    )? > 0)
}

/// Why `run_id`'s provider session takes no messages during its turn, when its start said so.
pub(crate) fn unavailable_reason(
    db: &Connection,
    run_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(db
        .query_row(
            &format!(
                "SELECT json_extract(snapshot,'{UNAVAILABLE_KEY}') FROM agent_runs WHERE id=?1"
            ),
            [run_id],
            |row| row.get(0),
        )
        .optional()?
        .flatten())
}

/// The person's instructions, which go ahead of a steering message (SPEC-035 D11), read without
/// the writer.
pub(super) struct PreparedSteering {
    instructions: String,
}

impl PreparedSteering {
    /// Loads the instructions file.
    pub(super) fn prepare(core: &CoreState) -> Result<Self, WorkbenchError> {
        Ok(Self {
            instructions: super::prompts::load(core.directory())?,
        })
    }
}

/// The result of admitting a steering request inside the caller's transaction.
pub(super) enum SteeringAdmission {
    /// The request is retained (new `Queued`, or the stored receipt of an equal retry).
    Admitted,
    /// The target run reached a terminal status; nothing was written.
    Ended,
}

impl Workbench {
    /// Reads a retained receipt without sending, retrying or starting provider activity.
    pub fn agent_steering(
        &self,
        request_id: &str,
    ) -> Result<Option<AgentSteering>, WorkbenchError> {
        load(&self.writer()?.store.connection, request_id)
    }
}

/// Whether `run` waits for the person's answer to an approval card and its provider takes a
/// steered message meanwhile ([`super::ProviderKind::steers_during_approval`]). A turn waiting
/// for answers to the agent's own questions takes none.
pub(super) fn awaits_approval_taking_messages(run: &AgentRun) -> bool {
    run.status == AgentRunStatus::WaitingForAnswers
        && run
            .question_request
            .as_ref()
            .is_some_and(|request| request.approval.is_some())
        && run.requested_model.provider.steers_during_approval()
}

/// Why another person's message does not steer a turn running in `mode`, any mode but Ask.
pub(super) fn unasked_mode_refusal(mode: super::AgentMode) -> String {
    format!(
        "Your agent's turn runs with {}, so another person's message waits for a turn of its own.",
        mode.display_name()
    )
}

/// The refusal for a turn that is not taking messages now; nothing was sent.
fn not_accepting() -> WorkbenchError {
    WorkbenchError::Conflict(
        "The agent's turn is not taking messages now. Nothing was sent to it.".into(),
    )
}

/// Admits one steering request for `run_id` inside the caller's open transaction: an equal retry
/// returns its receipt, a terminal run returns [`SteeringAdmission::Ended`], and an active run that
/// cannot take the message (a session without message delivery, stopping, waiting for answers other
/// than an approval its provider takes messages during) is refused with the reason, as is another person's request into a turn whose mode is
/// not Ask ([`unasked_mode_refusal`]). The steering text states the follow-up's excerpt
/// replies as Markdown quotes with their notes before its text; the caller checked their sources.
/// The request carries the follow-up row
/// `follow_up_id` of the run's discussion, which delivery posts as version 1 of a message with the
/// row's id. A row being sent is refused; admitting one advances its version, so the list shows it
/// as sending. A run whose turn is still starting (preparing, or running before its live turn is
/// registered) holds the request with an empty turn identity: registering the turn
/// ([`register`]) gives it the turn's, a session that takes no messages returns it to the list,
/// and a turn that ends first returns it there too ([`finish`]), so it is sent after the turn and
/// never dropped.
pub(super) fn admit(
    db: &Connection,
    prepared: &PreparedSteering,
    run_id: &str,
    request_id: &str,
    follow_up_id: &str,
) -> Result<SteeringAdmission, WorkbenchError> {
    if let Some(receipt) = load(db, request_id)? {
        if receipt.run_id != run_id || receipt.message_id != follow_up_id {
            return Err(WorkbenchError::Conflict(
                "This steering identity belongs to another message or turn.".into(),
            ));
        }
        return Ok(SteeringAdmission::Admitted);
    }
    let run = persistence::load(db, run_id)?
        .ok_or_else(|| WorkbenchError::Unavailable("Agent run is unavailable.".into()))?;
    crate::conversations::deletion::require_live(db, &run.conversation_id)?;
    if !run.status.is_active() && run.status != AgentRunStatus::Queued {
        return Ok(SteeringAdmission::Ended);
    }
    if let Some(reason) = unavailable_reason(db, run_id)? {
        return Err(WorkbenchError::Conflict(reason));
    }
    if !(matches!(
        run.status,
        AgentRunStatus::Preparing | AgentRunStatus::Running
    ) || awaits_approval_taking_messages(&run))
        || persistence::cancellation_requested(db, run_id)?
    {
        return Err(not_accepting());
    }
    // Empty while the turn is starting: the request is held until it registers.
    let (thread, turn): (String, String) = db
        .query_row(
            "SELECT thread_id,turn_id FROM agent_live_turns WHERE run_id=?1",
            [run_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .unwrap_or_default();
    let (body, sending): (String, bool) = db
        .query_row(
            &format!("SELECT f.body,{SENDING_FOLLOW_UP} FROM discussion_follow_ups f WHERE f.id=?1 AND f.conversation_id=?2"),
            params![follow_up_id, run.conversation_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| WorkbenchError::NotFound("This follow-up was already sent or removed.".into()))?;
    if sending {
        return Err(sending_refusal());
    }
    // A turn's access is frozen for the whole run: another person's message only reaches a turn
    // that asks the owner, never one whose requests nobody or a reviewer answers, so it waits for
    // a turn of its own, which their request caps (`Access::for_another_persons_request`).
    if super::follow_ups::requested_by(db, follow_up_id)?.is_some() {
        let mode = super::capture::stored_identity(db, &run)?.access().mode();
        if mode != super::AgentMode::Ask {
            return Err(WorkbenchError::Conflict(unasked_mode_refusal(mode)));
        }
    }
    if !crate::extension_commands::decode(&body)?.is_empty() {
        return Err(WorkbenchError::Conflict(
            "Extension commands need a new turn to load their instructions and tools. Queue this message to send after the current turn instead of choosing Steer now.".into(),
        ));
    }
    // A turn's capture loads the `/design` guide; steering bypasses capture.
    if crate::design::guide::is_design_command(&body) {
        return Err(WorkbenchError::Conflict(
            "/design needs a new turn to load its guide. Queue this message to send after the current turn instead of choosing Steer now.".into(),
        ));
    }
    let count: i64 = db.query_row(
        "SELECT COUNT(*) FROM agent_steering WHERE run_id=?1",
        [run_id],
        |r| r.get(0),
    )?;
    if count >= 100 {
        return Err(WorkbenchError::Limit(
            "A turn supports at most 100 steering requests.".into(),
        ));
    }
    // Steering bypasses turn capture, so the excerpts the message replies to precede its text.
    // The follow-up's stored source stays untouched for the transcript.
    let mut quoted = String::new();
    for reply in crate::conversations::excerpt_replies::list(
        db,
        crate::attachments::Holder::FollowUp(follow_up_id),
    )? {
        // Only what the second agent wrote needs its author: the session knows the rest.
        let (excerpt, note) = (&reply.excerpt, &reply.note);
        quoted.push_str(&match companion::author_of(db, &reply.source_message_id)? {
            Some(author) => super::capture::quote_of(&author, excerpt, note),
            None => crate::conversations::excerpt_replies::quote(excerpt, note),
        });
    }
    let context = crate::plugins::ask_context::steering_text(
        db,
        crate::attachments::Holder::FollowUp(follow_up_id),
    )?;
    let body = format!("{quoted}{body}{context}");
    let body = super::prompts::prepend(&prepared.instructions, &body);
    // A steered `/word` would otherwise reach the provider as one of its own commands.
    let body = super::capture::provider_prompt(body);
    check_text_limit(&body)?;
    db.execute("INSERT INTO agent_steering(request_id,run_id,message_id,message_version,body,thread_id,turn_id,status) VALUES(?1,?2,?3,1,?4,?5,?6,'Queued')",params![request_id,run_id,follow_up_id,body,thread,turn])?;
    db.execute(
        "UPDATE discussion_follow_ups SET version=version+1 WHERE id=?1",
        [follow_up_id],
    )?;
    load(db, request_id)?
        .ok_or_else(|| WorkbenchError::Storage("Steering receipt was not retained.".into()))?;
    Ok(SteeringAdmission::Admitted)
}

/// Bounds the complete steering text, including context appended during provider preparation.
pub(super) fn check_text_limit(text: &str) -> Result<(), WorkbenchError> {
    if text.len() > 256 * 1024 {
        return Err(WorkbenchError::Limit(
            "A steering message, including its context, is limited to 256 KiB.".into(),
        ));
    }
    Ok(())
}

/// The refusal to change or send again a follow-up that is being sent.
pub(super) fn sending_refusal() -> WorkbenchError {
    WorkbenchError::Conflict(
        "This follow-up is being sent to the agent. Wait until it is delivered or returned to the list."
            .into(),
    )
}

/// Whether `run_id` has steering waiting to be claimed. A read for the worker's fallback re-check.
fn has_queued(db: &Connection, run_id: &str) -> Result<bool, WorkbenchError> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_steering WHERE run_id=?1 AND status='Queued' AND thread_id!='')",
        [run_id],
        |row| row.get(0),
    )?)
}

/// A Sending marker commits before writing to the transport. Only the run's lease owner calls this.
pub(super) fn claim(db: &Connection, run_id: &str) -> Result<Option<Delivery>, WorkbenchError> {
    let tx = db.unchecked_transaction()?;
    let row: Option<(String,String,String,String)> = tx.query_row("SELECT request_id,body,thread_id,turn_id FROM agent_steering WHERE run_id=?1 AND status='Queued' AND thread_id!='' ORDER BY ordinal LIMIT 1",[run_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
    let Some((id, body, thread_id, turn_id)) = row else {
        return Ok(None);
    };
    tx.execute(
        "UPDATE agent_steering SET status='Sending' WHERE request_id=?1",
        [&id],
    )?;
    let receipt = load(&tx, &id)?
        .ok_or_else(|| WorkbenchError::Storage("Steering receipt is missing.".into()))?;
    // The follow-up is not posted yet: its row holds the text.
    let source_body = tx
        .query_row(
            "SELECT body FROM discussion_follow_ups WHERE id=?1",
            [&receipt.message_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
        .ok_or_else(|| WorkbenchError::Storage("The steered message is missing.".into()))?;
    let attachments = crate::attachments::list(
        &tx,
        crate::attachments::Holder::FollowUp(&receipt.message_id),
    )?;
    tx.commit()?;
    Ok(Some(Delivery {
        receipt,
        body,
        source_body,
        attachments,
        thread_id,
        turn_id,
    }))
}

/// How often a run worker re-checks the read pool for queued steering when no wake-up arrived
/// (a wake-up lost to a full command channel).
const RECHECK: Duration = Duration::from_secs(1);

/// A run worker's claim side of steering: whether queued requests wait for its turn. A
/// `Command::Steering` wake-up sets it ([`Self::wake`]); without one the worker re-checks the read
/// pool at most once per [`RECHECK`]. Requests are claimed one at a time: after a claim the next
/// one is wanted at once. The durable `agent_steering` rows stay the source of truth.
#[derive(Default)]
pub(super) struct Pull {
    wanted: bool,
    last_check: Option<Instant>,
}

/// The next claimed request of a turn.
pub(super) enum Pulled {
    /// Send this request's body into the turn.
    Send(Delivery),
    /// The turn cannot take this request: record it `Rejected` with `reason`; nothing was sent.
    Refused { request_id: String, reason: String },
}

impl Pull {
    /// A pull whose first re-check is one interval from now.
    pub(super) fn checked_now() -> Self {
        Self {
            wanted: false,
            last_check: Some(Instant::now()),
        }
    }

    /// Queued requests wait: claim now instead of at the re-check.
    pub(super) fn wake(&mut self) {
        self.wanted = true;
    }

    pub(super) fn is_wanted(&self) -> bool {
        self.wanted
    }

    /// The fallback for lost wake-ups: once per [`RECHECK`], while nothing is wanted, a read-pool
    /// query for queued steering of `run_id`.
    pub(super) fn recheck(&mut self, core: &CoreState, run_id: &str) -> Result<(), WorkbenchError> {
        if self.wanted
            || self
                .last_check
                .is_some_and(|checked| checked.elapsed() < RECHECK)
        {
            return Ok(());
        }
        self.last_check = Some(Instant::now());
        self.wanted = has_queued(&*core.reads()?, run_id)?;
        Ok(())
    }

    /// Claims the oldest queued request of `run_id` ([`claim`]) and publishes the run. The request
    /// must belong to the live turn `thread`/`turn`; one admitted for another turn ends this one.
    pub(super) fn claim(
        &mut self,
        core: &CoreState,
        run_id: &str,
        thread: &str,
        turn: &str,
    ) -> Result<Option<Delivery>, WorkbenchError> {
        let delivery = {
            let guard = core.writer()?;
            let delivery = claim(&guard.store.connection, run_id)?;
            if delivery.is_some() {
                persistence::publish_run(&guard, run_id)?;
            }
            delivery
        };
        self.wanted = delivery.is_some();
        match delivery {
            Some(delivery) if delivery.thread_id != thread || delivery.turn_id != turn => {
                Err(WorkbenchError::Unavailable(
                    "Steering belongs to a different provider turn.".into(),
                ))
            }
            delivery => Ok(delivery),
        }
    }

    /// The next request for the live turn `thread`/`turn` of `run_id` when one is wanted (after a
    /// wake-up or the re-check), claimed. A message selecting a skill is refused for `provider`:
    /// a skill's instructions come with a turn's own message, so it waits for the next turn.
    pub(super) fn next(
        &mut self,
        core: &CoreState,
        run_id: &str,
        provider: ProviderKind,
        thread: &str,
        turn: &str,
    ) -> Result<Option<Pulled>, WorkbenchError> {
        self.recheck(core, run_id)?;
        if !std::mem::take(&mut self.wanted) {
            return Ok(None);
        }
        let Some(delivery) = self.claim(core, run_id, thread, turn)? else {
            return Ok(None);
        };
        let refusal = match crate::skill_mentions::decode(&delivery.source_body) {
            Ok(mentions) if mentions.is_empty() => None,
            Ok(_) => Some(format!(
                "{} can't take skill selections during a turn. The message will be sent after the turn.",
                provider.display_name()
            )),
            Err(error) => Some(error.to_string()),
        };
        Ok(Some(match refusal {
            Some(reason) => Pulled::Refused {
                request_id: delivery.receipt.request_id,
                reason,
            },
            None => Pulled::Send(delivery),
        }))
    }
}

/// Posted messages whose delivery to this run was confirmed; unconfirmed requests stay out.
pub(super) fn delivered_messages(
    db: &Connection,
    run_id: &str,
) -> Result<Vec<String>, WorkbenchError> {
    Ok(db.prepare("SELECT message_id FROM agent_steering WHERE run_id=?1 AND status='Delivered' ORDER BY ordinal")?
        .query_map([run_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?)
}

/// Records a `Sending` request's outcome in one transaction, with what it means for its message:
/// `Delivered` posts the follow-up row with its id, removes the row and adds the message to the
/// context's sent messages; `Rejected` makes a follow-up row
/// waiting again; `Uncertain` holds it as a refused delivery with `detail`, never re-sent. The
/// caller publishes ([`settle`] does both).
pub(super) fn complete(
    db: &Connection,
    id: &str,
    status: AgentSteeringStatus,
    detail: Option<&str>,
) -> Result<(), WorkbenchError> {
    let transaction = db.unchecked_transaction()?;
    let receipt = load(&transaction, id)?
        .ok_or_else(|| WorkbenchError::Storage("Steering receipt is missing.".into()))?;
    if status == AgentSteeringStatus::Delivered {
        let run = persistence::load(&transaction, &receipt.run_id)?
            .ok_or_else(|| WorkbenchError::Storage("Steering run is missing.".into()))?;
        let follow_up: Option<(String, String)> = transaction
            .query_row(
                "SELECT body,mode FROM discussion_follow_ups WHERE id=?1 AND conversation_id=?2",
                params![receipt.message_id, run.conversation_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((body, mode)) = follow_up {
            // Delivered already, so posted with its attachments and excerpt replies as they are.
            let holder = crate::attachments::Holder::FollowUp(&receipt.message_id);
            crate::conversations::post_attached_message(
                &transaction,
                &run.conversation_id,
                &receipt.message_id,
                &body,
                holder,
                &crate::attachments::list(&transaction, holder)?,
            )?;
            if let Some(person_id) =
                super::follow_ups::requested_by(&transaction, &receipt.message_id)?
            {
                crate::conversations::mark_requested_by(
                    &transaction,
                    &receipt.message_id,
                    &person_id,
                )?;
            }
            // The steering message went to the own agent with its follow-up's action.
            crate::conversations::mark_sent_to_own_agent(
                &transaction,
                &receipt.message_id,
                super::follow_ups::FollowUpMode::from_stored(&mode)?.intent(),
            )?;
            transaction.execute(
                "DELETE FROM discussion_follow_ups WHERE id=?1",
                [&receipt.message_id],
            )?;
        }
        super::continuity::record_sent(
            &transaction,
            &run.context_id,
            [(receipt.message_id.clone(), receipt.message_version)],
        )?;
    }
    let stored = serde_json::to_value(status)?;
    let changed = transaction.execute(
        "UPDATE agent_steering SET status=?2,detail=?3 WHERE request_id=?1 AND status='Sending'",
        params![id, stored.as_str(), detail],
    )?;
    if changed != 1 {
        return Err(WorkbenchError::Conflict(
            "Steering delivery was already reconciled.".into(),
        ));
    }
    follow_up_outcome(&transaction, &receipt.message_id, status, detail)?;
    transaction.commit()?;
    Ok(())
}

/// [`complete`] in its own writer section, then publishes the run, its discussion and its
/// follow-ups.
pub(super) fn settle(
    core: &CoreState,
    run_id: &str,
    id: &str,
    status: AgentSteeringStatus,
    detail: Option<&str>,
) -> Result<(), WorkbenchError> {
    let state = core.writer()?;
    complete(&state.store.connection, id, status, detail)?;
    persistence::publish_run(&state, run_id)?;
    let conversation_id: String = state.store.connection.query_row(
        "SELECT conversation_id FROM agent_runs WHERE id=?1",
        [run_id],
        |r| r.get(0),
    )?;
    super::follow_ups::publish_follow_ups(&state, &conversation_id)
}

/// What a request that is no longer sending means for its follow-up row, if `message_id` is one:
/// waiting again after `Rejected`, held as a refused delivery after `Uncertain`.
fn follow_up_outcome(
    db: &Connection,
    message_id: &str,
    status: AgentSteeringStatus,
    detail: Option<&str>,
) -> Result<(), WorkbenchError> {
    match status {
        AgentSteeringStatus::Rejected => {
            db.execute(
                "UPDATE discussion_follow_ups SET version=version+1 WHERE id=?1",
                [message_id],
            )?;
        }
        AgentSteeringStatus::Uncertain => {
            db.execute(
                "UPDATE discussion_follow_ups SET hold_reason='DeliveryRefused',hold_detail=?2,version=version+1 WHERE id=?1",
                params![message_id, detail],
            )?;
        }
        AgentSteeringStatus::Queued
        | AgentSteeringStatus::Sending
        | AgentSteeringStatus::Delivered => {}
    }
    Ok(())
}

/// Terminal run persistence and owner-loss recovery retire open requests without replaying them:
/// a request still `Queued` is `Rejected` (its follow-up row waits for the next turn) and one
/// `Sending` without confirmation is `Uncertain` (its row is held). Runs in the terminal save,
/// before the discussion's follow-ups are settled.
pub(super) fn finish(db: &Connection, run_id: &str) -> Result<(), WorkbenchError> {
    let open: Vec<(String, String, String)> = db
        .prepare("SELECT request_id,message_id,status FROM agent_steering WHERE run_id=?1 AND status IN ('Queued','Sending')")?
        .query_map([run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (request_id, message_id, status) in open {
        let (status, detail) = if status == "Queued" {
            (AgentSteeringStatus::Rejected, ENDED_UNSENT)
        } else {
            (AgentSteeringStatus::Uncertain, ENDED_UNCONFIRMED)
        };
        let stored = serde_json::to_value(status)?;
        db.execute(
            "UPDATE agent_steering SET status=?2,detail=?3 WHERE request_id=?1",
            params![request_id, stored.as_str(), detail],
        )?;
        follow_up_outcome(db, &message_id, status, Some(detail))?;
    }
    db.execute("DELETE FROM agent_live_turns WHERE run_id=?1", [run_id])?;
    Ok(())
}

#[cfg(test)]
impl Workbench {
    /// Exercises composer admission and attachment retention for provider steering fixtures.
    pub(crate) fn steer_attached_text(
        &self,
        run_id: &str,
        request_id: &str,
        body: &str,
        files: &[(&str, &[u8])],
    ) -> Result<AgentSteering, WorkbenchError> {
        let run = self.agent_run(run_id)?;
        let mut draft =
            self.start_reply_draft(&run.conversation_id, &uuid::Uuid::new_v4().to_string())?;
        draft = self.save_draft(&draft.id, draft.revision, &draft.title, body)?;
        for (name, bytes) in files {
            draft = self.add_draft_attachment(&draft.id, draft.revision, name, bytes)?;
        }
        self.queue_follow_up(super::FollowUpRequest {
            draft_id: draft.id,
            draft_revision: draft.revision,
            submission_id: request_id.to_owned(),
            content_digest: crate::files::digest(body.as_bytes()),
            answer_only: true,
            choice: None,
            steer: true,
        })?;
        self.agent_steering(request_id)?
            .ok_or_else(|| WorkbenchError::Storage("Steering receipt is missing.".into()))
    }

    /// Test Steer now of `body`: a new follow-up row of the run's discussion handed to the run as
    /// steering request `request_id`, as `queue_follow_up` with `steer` does. An equal retry
    /// returns the stored receipt; an ended run is refused.
    pub(crate) fn steer_text(
        &self,
        run_id: &str,
        request_id: &str,
        body: &str,
    ) -> Result<AgentSteering, WorkbenchError> {
        let prepared = PreparedSteering::prepare(&self.core)?;
        let state = self.writer()?;
        let db = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if let Some(receipt) = load(&db, request_id)? {
            return Ok(receipt);
        }
        let follow_up_id = uuid::Uuid::new_v4().to_string();
        db.execute(
            "INSERT INTO discussion_follow_ups(id,conversation_id,body,mode)
             SELECT ?1,conversation_id,?2,'Ask' FROM agent_runs WHERE id=?3",
            params![follow_up_id, body, run_id],
        )?;
        if let SteeringAdmission::Ended = admit(&db, &prepared, run_id, request_id, &follow_up_id)?
        {
            return Err(not_accepting());
        }
        let receipt = load(&db, request_id)?
            .ok_or_else(|| WorkbenchError::Storage("Steering receipt was not retained.".into()))?;
        db.commit()?;
        persistence::publish_run(&state, run_id)?;
        drop(state);
        self.wake_steering(run_id);
        Ok(receipt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::ProviderKind;
    use crate::review::test_support::ProposalFixture;

    fn running(app: &Workbench, run_id: &str) -> AgentRun {
        let mut run = app.agent_run(run_id).unwrap();
        run.status = AgentRunStatus::Running;
        let state = app.writer().unwrap();
        persistence::save(&state.store.connection, &run).unwrap();
        register(&state.store.connection, &run, "thread", "turn").unwrap();
        run
    }

    fn hold_reason(app: &Workbench, id: &str) -> Option<String> {
        app.writer()
            .unwrap()
            .store
            .connection
            .query_row(
                "SELECT hold_reason FROM discussion_follow_ups WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
    }

    /// A turn that ends retires its open requests without replay: the one sent without
    /// confirmation is `Uncertain` and its row held; the one never sent is `Rejected` and its row
    /// waits for the next turn. A retry returns the stored receipt; nothing is claimed again.
    #[test]
    fn rejected_and_uncertain_steering_are_retained_without_replay() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = running(&app, &fixture.run_id);
        let queued = uuid::Uuid::new_v4().to_string();
        let sending = uuid::Uuid::new_v4().to_string();
        let sent = app.steer_text(&run.run_id, &sending, "First").unwrap();
        let claimed = claim(&app.writer().unwrap().store.connection, &run.run_id)
            .unwrap()
            .unwrap();
        assert_eq!(claimed.receipt.request_id, sending);
        let unsent = app.steer_text(&run.run_id, &queued, "Second").unwrap();
        run.status = AgentRunStatus::Interrupted;
        persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
        assert!(
            app.conversation_work_steps(&run.conversation_id).unwrap()[0]
                .steered_messages
                .is_empty()
        );
        let retired = app.agent_steering(&sending).unwrap().unwrap();
        assert_eq!(retired.status, AgentSteeringStatus::Uncertain);
        assert_eq!(retired.detail.as_deref(), Some(ENDED_UNCONFIRMED));
        assert_eq!(
            hold_reason(&app, &sent.message_id).as_deref(),
            Some("DeliveryRefused")
        );
        let returned = app.agent_steering(&queued).unwrap().unwrap();
        assert_eq!(returned.status, AgentSteeringStatus::Rejected);
        assert_eq!(returned.detail.as_deref(), Some(ENDED_UNSENT));
        assert_eq!(hold_reason(&app, &unsent.message_id), None, "waiting again");
        assert_eq!(
            app.steer_text(&run.run_id, &sending, "First")
                .unwrap()
                .status,
            AgentSteeringStatus::Uncertain
        );
        assert!(
            claim(&app.writer().unwrap().store.connection, &run.run_id)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn extension_commands_refuse_live_steering_without_losing_or_posting_the_request() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = running(&app, &fixture.run_id);
        let request = uuid::Uuid::new_v4().to_string();
        let before = app.list_messages(&run.conversation_id, 0).unwrap().len();
        let error = app
            .steer_text(
                &run.run_id,
                &request,
                "[/flow:design](peer-command:flow/design) Check retries",
            )
            .unwrap_err();
        assert!(error.to_string().contains("Queue this message"), "{error}");
        assert!(app.agent_steering(&request).unwrap().is_none());
        assert_eq!(
            app.list_messages(&run.conversation_id, 0).unwrap().len(),
            before
        );
    }

    #[test]
    fn oversized_viewer_context_refuses_steering_without_changing_the_waiting_follow_up() {
        use crate::plugins::ask_context::{self, ViewerRequestContext, ViewerSourceSelection};
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = running(&app, &fixture.run_id);
        let id = uuid::Uuid::new_v4().to_string();
        {
            let state = app.writer().unwrap();
            let transaction = state.store.connection.unchecked_transaction().unwrap();
            transaction.execute("INSERT INTO discussion_follow_ups(id,conversation_id,body,mode) VALUES(?1,?2,'Move this selection','Agent')", params![id, run.conversation_id]).unwrap();
            ask_context::append(
                &transaction,
                crate::attachments::Holder::FollowUp(&id),
                &[ViewerRequestContext {
                    plugin_id: "viewer".into(),
                    relative_path: "model.json".into(),
                    source_revision: "original".into(),
                    label: "Selected model".into(),
                    selection: ViewerSourceSelection::Passage {
                        quote: "x".repeat(crate::anchors::SOURCE_ANCHOR_SELECTION_BYTES),
                        before: String::new(),
                        after: String::new(),
                    },
                    instructions: Some("Keep the selected position.".into()),
                    snapshot: None,
                }],
            )
            .unwrap();
            transaction.commit().unwrap();
        }
        let before = app.list_follow_ups(&run.conversation_id).unwrap();
        let messages = app.list_messages(&run.conversation_id, 0).unwrap().len();
        let refused = {
            let prepared = PreparedSteering::prepare(&app.core).unwrap();
            let state = app.writer().unwrap();
            let transaction = state.store.connection.unchecked_transaction().unwrap();
            admit(
                &transaction,
                &prepared,
                &run.run_id,
                &uuid::Uuid::new_v4().to_string(),
                &id,
            )
            .err()
            .expect("oversized private context must refuse steering")
        };
        assert!(matches!(refused, WorkbenchError::Limit(_)), "{refused}");
        assert_eq!(app.list_follow_ups(&run.conversation_id).unwrap(), before);
        assert_eq!(
            app.list_messages(&run.conversation_id, 0).unwrap().len(),
            messages
        );
        assert!(
            claim(&app.writer().unwrap().store.connection, &run.run_id)
                .unwrap()
                .is_none()
        );
    }

    /// `/design` loads its guide with a new turn's capture, so steering it into a live turn is
    /// refused like an extension command, with nothing admitted or posted.
    #[test]
    fn a_design_command_refuses_live_steering_without_losing_or_posting_the_request() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = running(&app, &fixture.run_id);
        let request = uuid::Uuid::new_v4().to_string();
        let before = app.list_messages(&run.conversation_id, 0).unwrap().len();
        let error = app
            .steer_text(
                &run.run_id,
                &request,
                "/design Connect checkout and confirmation",
            )
            .unwrap_err();
        assert!(
            error.to_string().contains("/design needs a new turn"),
            "{error}"
        );
        assert!(app.agent_steering(&request).unwrap().is_none());
        assert_eq!(
            app.list_messages(&run.conversation_id, 0).unwrap().len(),
            before
        );
    }

    /// A message steered while the turn is still starting is held, not refused: once the turn
    /// registers it is claimed for that turn; when the session takes no messages, it returns to
    /// the follow-up list (sent after the turn) instead of being dropped.
    #[test]
    fn a_message_steered_while_the_turn_starts_is_held_for_it() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        run.status = AgentRunStatus::Preparing;
        persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
        let held = app
            .steer_text(
                &run.run_id,
                &uuid::Uuid::new_v4().to_string(),
                "Also check the README",
            )
            .unwrap();
        assert_eq!(held.status, AgentSteeringStatus::Queued);
        assert!(
            claim(&app.writer().unwrap().store.connection, &run.run_id)
                .unwrap()
                .is_none(),
            "nothing is claimed before the turn registers"
        );
        run.status = AgentRunStatus::Running;
        {
            let state = app.writer().unwrap();
            persistence::save(&state.store.connection, &run).unwrap();
            register(&state.store.connection, &run, "thread", "turn").unwrap();
        }
        let claimed = claim(&app.writer().unwrap().store.connection, &run.run_id)
            .unwrap()
            .unwrap();
        assert_eq!(claimed.receipt.request_id, held.request_id);
        assert_eq!(
            (claimed.thread_id.as_str(), claimed.turn_id.as_str()),
            ("thread", "turn")
        );

        // A session that takes no messages returns a held message to the list.
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        run.status = AgentRunStatus::Preparing;
        run.requested_model.provider = ProviderKind::Fake;
        persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
        let held = app
            .steer_text(&run.run_id, &uuid::Uuid::new_v4().to_string(), "Later")
            .unwrap();
        record_session(&app.writer().unwrap().store.connection, &run, &[], "t", "u").unwrap();
        let returned = app.agent_steering(&held.request_id).unwrap().unwrap();
        assert_eq!(returned.status, AgentSteeringStatus::Rejected);
        assert_eq!(hold_reason(&app, &held.message_id), None, "waiting again");
    }

    /// A steered message that begins with `/` never reaches the provider as one of its own
    /// commands: it gets a lead-in first and keeps the person's words.
    #[test]
    fn a_steered_slash_message_never_starts_the_provider_prompt() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = running(&app, &fixture.run_id);
        let body = "/ask why is the retry missing?";
        app.steer_text(&run.run_id, &uuid::Uuid::new_v4().to_string(), body)
            .unwrap();
        let claimed = claim(&app.writer().unwrap().store.connection, &run.run_id)
            .unwrap()
            .unwrap();
        assert_eq!(claimed.source_body, body);
        assert!(
            !claimed.body.trim_start().starts_with('/'),
            "{}",
            claimed.body
        );
        assert!(claimed.body.ends_with(body), "{}", claimed.body);
    }

    #[test]
    fn steering_sends_the_instructions_and_a_retry_keeps_the_admitted_ones() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let run = running(&app, &fixture.run_id);
        app.save_agent_instructions("Be brief.".into()).unwrap();
        let request = uuid::Uuid::new_v4().to_string();
        let admitted = app.steer_text(&run.run_id, &request, "Check").unwrap();
        app.save_agent_instructions("Later.".into()).unwrap();
        app.steer_text(&run.run_id, &request, "Check").unwrap();
        let delivery = claim(&app.writer().unwrap().store.connection, &run.run_id)
            .unwrap()
            .unwrap();
        assert_eq!(delivery.body, "Be brief.\n\nCheck");
        assert_eq!(delivery.source_body, "Check");
        assert_eq!(delivery.receipt.message_id, admitted.message_id);
        assert!(
            claim(&app.writer().unwrap().store.connection, &run.run_id)
                .unwrap()
                .is_none()
        );
    }

    /// A turn waiting for an approval takes a steered message when its provider takes prompts
    /// then (OpenCode); another provider's turn, or a turn waiting for answers to the agent's own
    /// questions, refuses it until the person answers.
    #[test]
    fn a_turn_waiting_for_an_approval_takes_messages_only_where_its_provider_does() {
        let approval = crate::agent::approvals::question_request(
            "approval-1".into(),
            crate::agent::AgentApprovalRequest {
                kind: crate::agent::AgentApprovalKind::Command,
                command: Some("git status".into()),
                tool: None,
                input: None,
                cwd: None,
                paths: Vec::new(),
                network_host: None,
                reason: None,
            },
            false,
            false,
            true,
        );
        let mut question = approval.clone();
        question.approval = None;
        for (provider, request, takes) in [
            (ProviderKind::OpenCode, approval.clone(), true),
            (ProviderKind::Codex, approval.clone(), false),
            (ProviderKind::ClaudeCode, approval, false),
            (ProviderKind::OpenCode, question, false),
        ] {
            let fixture = ProposalFixture::new();
            let app = fixture.app();
            let mut run = running(&app, &fixture.run_id);
            run.status = AgentRunStatus::WaitingForAnswers;
            run.requested_model.provider = provider;
            run.question_request = Some(request);
            persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
            let steered = app.steer_text(&run.run_id, &uuid::Uuid::new_v4().to_string(), "Also");
            if takes {
                assert_eq!(steered.unwrap().status, AgentSteeringStatus::Queued);
            } else {
                assert_eq!(
                    steered.unwrap_err().to_string(),
                    not_accepting().to_string(),
                    "{provider:?}"
                );
            }
        }
    }

    /// SPEC-016 DD-13a: a session that reported no message delivery refuses steering with the
    /// recorded reason; a capable one registers its live turn.
    #[test]
    fn a_session_without_message_delivery_refuses_with_its_reason() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        run.status = AgentRunStatus::Running;
        run.requested_model.provider = ProviderKind::ClaudeCode;
        {
            let state = app.writer().unwrap();
            persistence::save(&state.store.connection, &run).unwrap();
            record_session(
                &state.store.connection,
                &run,
                &["interrupt_receipt_v1".into()],
                "session",
                &run.run_id,
            )
            .unwrap();
            // A later snapshot save keeps the recorded reason.
            persistence::save(&state.store.connection, &run).unwrap();
        }
        let error = app
            .steer_text(&run.run_id, &uuid::Uuid::new_v4().to_string(), "Also")
            .err()
            .unwrap();
        assert_eq!(
            error.to_string(),
            WorkbenchError::Conflict(ProviderKind::ClaudeCode.steering_unavailable_reason())
                .to_string()
        );
        {
            let state = app.writer().unwrap();
            state
                .store
                .connection
                .execute(
                    &format!(
                        "UPDATE agent_runs SET snapshot=json_remove(snapshot,'{UNAVAILABLE_KEY}')"
                    ),
                    [],
                )
                .unwrap();
            record_session(
                &state.store.connection,
                &run,
                &["msg_lifecycle_v1".into()],
                "session",
                &run.run_id,
            )
            .unwrap();
        }
        assert_eq!(
            app.steer_text(&run.run_id, &uuid::Uuid::new_v4().to_string(), "Also")
                .unwrap()
                .status,
            AgentSteeringStatus::Queued
        );
    }
}
