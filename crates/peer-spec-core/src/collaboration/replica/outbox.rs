//! Local changes in a replica become commands for its host.
//!
//! The person posts, corrects, renames and resolves through the ordinary local paths; the
//! [`Follower`] (one registered collaboration component per live replica) follows the core
//! change feed and, in one writer transaction per pass, enqueues the person's new changes in the
//! replica's discussions: a new discussion with its first message (`CreateDiscussion`), new
//! messages of the person and of their own agents (`PostMessage`), corrections, chosen titles
//! and resolutions. A queued message becomes `pending` until the host's receipt (or its record)
//! confirms or refuses it. `replica_sent` keeps every change already sent or received, so nothing
//! is sent twice and nothing the host sent goes back.
//!
//! A message for an agent carries whose agent it asks (`addressed`, by key pin) and the own
//! agent's outcomes of other people's messages are reported (`ReportAgentOutcome`), both under
//! `agent-requests` (SPEC-018 T9); the link removes them for a host without it. A design request
//! travels in the message's `design` field with the attachments of its pictures
//! (`design_notes::post_of`, SPEC-024 design §13); the link uploads the pictures before it sends
//! the command, and refuses the command for a host without `design`.
//!
//! A message carries its excerpt replies (SPEC-033), limited to sources the session holds: a
//! message this device never sent nor received (a Peer Spec message) is not quoted to the host.
//! A new side chat carries its parent and excerpt. Owner-only discussions, side chats among them,
//! and unposted drafts are never read here.
//!
//! An agent edit arrives from the source-write boundary of `review` ([`submit_edit`]) as a
//! `PublishProposal`; its local proposal stays pending until the host decides.
use super::binding::{self, Binding, key};
use crate::collaboration::design_notes;
use crate::collaboration::identity::KeyPin;
use crate::collaboration::lifecycle::{
    CollaborationComponent, CollaborationFailure, CollaborationRegistration,
};
use crate::collaboration::protocol::command::{
    CommandEnvelope, CommandKind, Receipt, ReceiptState,
};
use crate::collaboration::protocol::control::ErrorCategory;
use crate::collaboration::protocol::hello::ProtocolVersion;
use crate::collaboration::protocol::scalar::{Sequence, WireUuid};
use crate::collaboration::share::{
    AgentAuthor, CorrectMessageInput, CreateDiscussionInput, DiscussionRef, LinkTarget,
    PROPOSAL_APPLIED, PROPOSAL_OUTCOME, PostMessageInput, PublishProposalInput, RemoteEdit,
    RenameDiscussionInput, ReportAgentOutcomeInput, Scope, SharedAnchor, Space, WireAddressed,
    WireExcerptReply, WireSideChat,
};
use crate::collaboration::trust::MemberRole;
use crate::conversations::shared::{Replication, set_message_sync};
use crate::conversations::{Actor, MessageSync, VISIBLE_TO_EVERYONE};
use crate::execution::recover_lock;
use crate::{ChangeKind, CoreState, Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// Rows one follower pass reads per change kind; the next pass continues.
const PASS_LIMIT: i64 = 256;
/// Longest wait for a change notice, so a stop is seen promptly.
const FOLLOW_WAIT: Duration = Duration::from_millis(250);

/// Why the replica refused to send a local change; recorded in `replica_sent.refusal`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OutboxRefusal {
    /// A Viewer may not post, correct, rename or resolve.
    ViewerRole,
}

impl OutboxRefusal {
    fn reason(self) -> &'static str {
        match self {
            Self::ViewerRole => "Viewers cannot change discussions of a shared specification.",
        }
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

fn uuid(text: &str) -> Result<WireUuid, WorkbenchError> {
    WireUuid::parse(text)
        .map_err(|_| WorkbenchError::InvalidInput("A shared identity must be a UUID.".into()))
}

fn input<T: Serialize>(value: &T) -> Result<Map<String, Value>, WorkbenchError> {
    match serde_json::to_value(value)? {
        Value::Object(map) => Ok(map),
        _ => Err(WorkbenchError::InvalidInput(
            "A command input must be an object.".into(),
        )),
    }
}

/// Appends one command to the outbox and returns its operation.
fn enqueue(
    connection: &Connection,
    session: WireUuid,
    kind: CommandKind,
    value: Map<String, Value>,
) -> Result<WireUuid, WorkbenchError> {
    let op = WireUuid(uuid::Uuid::new_v4());
    connection.execute(
        "INSERT INTO replica_outbox(op,session,kind,input,created_at_ms) VALUES(?1,?2,?3,?4,?5)",
        params![
            op.to_string(),
            session.to_string(),
            kind.as_str(),
            serde_json::to_string(&value)?,
            now_ms()
        ],
    )?;
    Ok(op)
}

/// The outbox of `target`'s session, oldest first.
pub(super) fn outgoing(
    connection: &Connection,
    target: &LinkTarget,
) -> Result<Vec<CommandEnvelope>, WorkbenchError> {
    let mut query = connection
        .prepare("SELECT op,kind,input FROM replica_outbox WHERE session=?1 ORDER BY rowid")?;
    let rows = query.query_map([target.session.to_string()], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let mut commands = Vec::new();
    for row in rows {
        let (op, kind, value) = row?;
        let kind = CommandKind::from_name(&kind).ok_or_else(|| {
            WorkbenchError::RecoveryRequired("A replica command has an unknown kind.".into())
        })?;
        commands.push(CommandEnvelope {
            v: ProtocolVersion,
            session: target.session,
            epoch: target.epoch,
            op: uuid(&op)?,
            kind,
            // The host authorizes every command by the member's current role, not by this
            // version, and the replica does not track it (LinkTarget carries none).
            membership_version: Sequence(0),
            expected_version: None,
            expected_digest: None,
            input: serde_json::from_str(&value)?,
        });
    }
    Ok(commands)
}

/// The message a message-carrying command submitted.
fn submitted_message(kind: CommandKind, value: &Map<String, Value>) -> Option<String> {
    match kind {
        CommandKind::PostMessage | CommandKind::CreateDiscussion => value
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_owned),
        _ => None,
    }
}

/// The text shown for a refused command.
fn refusal_reason(category: ErrorCategory) -> String {
    match category {
        ErrorCategory::StaleReview => "Out of date — run the agent again.".into(),
        ErrorCategory::RoleDenied => "Your role does not allow this change.".into(),
        ErrorCategory::AgentNotIntroduced => {
            "That agent is not in this discussion yet. Its owner has to tag it first.".into()
        }
        ErrorCategory::IncompatibleProtocol => {
            "The host's Peer Spec version does not support this. Ask the host to update.".into()
        }
        ErrorCategory::ObjectUnavailable => {
            "A picture of this request did not reach the host. Send it again.".into()
        }
        ErrorCategory::IntegrityFailed => "The host refused a picture of this request.".into(),
        // Only after the link stopped resending (`settle_exhausted_resends`).
        transient if transient.is_transient() => {
            "The host could not take the change right now. Try again.".into()
        }
        other => format!("The host refused the change ({}).", other.as_str()),
    }
}

/// What settling a transient failure ([`ErrorCategory::is_transient`]) does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransientFailure {
    /// The command stays queued and the link sends it again.
    KeepQueued,
    /// The link stopped resending it: it settles like a definitive failure.
    Settle,
}

/// Settles the host's answer to one outgoing command. A committed or definitively failed command
/// leaves the outbox; a transient failure ([`ErrorCategory::is_transient`]) keeps it queued.
pub(super) fn settle_receipt(
    core: &CoreState,
    target: &LinkTarget,
    receipt: &Receipt,
) -> Result<(), WorkbenchError> {
    settle(core, target, receipt, TransientFailure::KeepQueued)
}

/// Settles a command whose resends the link stopped after the host kept answering it with a
/// transient failure (`receipt`, the last answer) like a definitive failure: it leaves the outbox
/// and its message shows as not sent, which the person may retry under a new operation.
pub(super) fn settle_exhausted_resends(
    core: &CoreState,
    target: &LinkTarget,
    receipt: &Receipt,
) -> Result<(), WorkbenchError> {
    settle(core, target, receipt, TransientFailure::Settle)
}

fn settle(
    core: &CoreState,
    target: &LinkTarget,
    receipt: &Receipt,
    transient: TransientFailure,
) -> Result<(), WorkbenchError> {
    let state = core.writer()?;
    let mut changed = Vec::new();
    let mut decided = None;
    {
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let row: Option<(String, String)> = transaction
            .query_row(
                "SELECT kind,input FROM replica_outbox WHERE op=?1 AND session=?2",
                params![receipt.op.to_string(), target.session.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((kind, value)) = row else {
            return Ok(());
        };
        let kind = CommandKind::from_name(&kind).ok_or_else(|| {
            WorkbenchError::RecoveryRequired("A replica command has an unknown kind.".into())
        })?;
        let value: Map<String, Value> = serde_json::from_str(&value)?;
        let message = submitted_message(kind, &value);
        let pending = |connection: &Connection, message: &str| -> Result<bool, WorkbenchError> {
            let sync: Option<MessageSync> = connection
                .query_row("SELECT sync FROM messages WHERE id=?1", [message], |row| {
                    row.get(0)
                })
                .optional()?;
            Ok(sync == Some(MessageSync::Pending))
        };
        match receipt.state {
            // Admitted source work that has not settled stays queued.
            ReceiptState::PendingSource => return Ok(()),
            // The host stored no answer: the command stays queued (its message pending) and the
            // link sends it again under the same operation.
            ReceiptState::Failed
                if transient == TransientFailure::KeepQueued
                    && receipt.failure.is_some_and(ErrorCategory::is_transient) =>
            {
                return Ok(());
            }
            ReceiptState::Committed => {
                if let Some(message) = &message
                    && pending(&transaction, message)?
                {
                    changed.push(set_message_sync(
                        &transaction,
                        message,
                        MessageSync::Committed,
                    )?);
                }
                if kind == CommandKind::PublishProposal {
                    let applied = receipt
                        .result
                        .as_ref()
                        .and_then(|result| result.get(PROPOSAL_OUTCOME))
                        .and_then(Value::as_str)
                        == Some(PROPOSAL_APPLIED);
                    if applied && let Some(proposal) = value.get("proposal").and_then(Value::as_str)
                    {
                        decided =
                            crate::review::settle_host_decision(&transaction, proposal, true)?;
                    }
                }
            }
            ReceiptState::Failed => {
                let Some(category) = receipt.failure else {
                    return Err(WorkbenchError::InvalidInput(
                        "A refused command's receipt names no failure.".into(),
                    ));
                };
                let reason = refusal_reason(category);
                transaction.execute(
                    "UPDATE replica_sent SET refusal=?3 WHERE session=?1 AND op=?2",
                    params![target.session.to_string(), receipt.op.to_string(), reason],
                )?;
                if let Some(message) = &message
                    && pending(&transaction, message)?
                {
                    changed.push(set_message_sync(
                        &transaction,
                        message,
                        MessageSync::Rejected,
                    )?);
                }
                if kind == CommandKind::PublishProposal
                    && let Some(proposal) = value.get("proposal").and_then(Value::as_str)
                {
                    decided = crate::review::settle_host_decision(&transaction, proposal, false)?;
                }
            }
        }
        transaction.execute(
            "DELETE FROM replica_outbox WHERE op=?1",
            [receipt.op.to_string()],
        )?;
        transaction.commit()?;
    }
    for changed in changed {
        changed.publish(&state)?;
    }
    if let Some(specification_id) = decided {
        crate::review::publish_host_decision(&state, &specification_id)?;
    }
    Ok(())
}

/// An agent edit made in a replica, ready to send to its host.
#[derive(Debug, Clone)]
pub(crate) struct ReplicaEdit {
    pub specification_id: String,
    pub proposal_id: String,
    pub conversation_id: String,
    pub run_id: String,
    pub rationale: String,
    pub edits: Vec<RemoteEdit>,
}

/// Queues an agent edit of a replica as `PublishProposal` and wakes the link. Idempotent by
/// proposal: an edit already sent is not sent again. Refused for a replica that no longer takes
/// changes and for anyone but an Editor.
pub(crate) fn submit_edit(core: &CoreState, edit: &ReplicaEdit) -> Result<(), WorkbenchError> {
    let session = {
        let state = core.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let binding =
            binding::by_specification(&transaction, &edit.specification_id)?.ok_or_else(|| {
                WorkbenchError::Unavailable("The specification is not a shared replica.".into())
            })?;
        if !binding.state.submits() {
            return Err(WorkbenchError::Conflict(
                "This specification is no longer shared, so its documents cannot change.".into(),
            ));
        }
        if binding.role != MemberRole::Editor {
            return Err(WorkbenchError::Conflict(
                "Only an Editor's agent can change a shared specification's documents.".into(),
            ));
        }
        let session = binding.session();
        let local_key = key::proposal(&edit.proposal_id);
        let known: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM replica_sent WHERE session=?1 AND local_key=?2)",
            params![session.to_string(), local_key],
            |row| row.get(0),
        )?;
        if !known {
            let value = input(&PublishProposalInput {
                proposal: uuid(&edit.proposal_id)?,
                conversation: Some(uuid(&edit.conversation_id)?),
                rationale: edit.rationale.clone(),
                agent: run_agent(&transaction, &edit.run_id)?,
                edits: edit.edits.clone(),
            })?;
            let op = enqueue(&transaction, session, CommandKind::PublishProposal, value)?;
            binding::mark_sent(&transaction, session, &local_key, Some(op), None)?;
        }
        transaction.commit()?;
        session
    };
    core.replicas().wake(session);
    core.changes().publish(ChangeKind::ShareChanged {
        specification_id: edit.specification_id.clone(),
    });
    Ok(())
}

/// Retry of the person's own message that the host refused ("Not sent"): in one transaction the
/// message becomes pending again and is queued under a new operation (the host may have stored
/// the old operation's failure, which a resend would only repeat); then the link is woken.
/// Refused with `Unavailable` for a message never sent to a host and with `Conflict` for anything
/// but the person's own rejected message of a replica that still takes their changes as a
/// Commenter or Editor.
/// `own_pin` reads this device's key pin, only for a message that may be sent again.
pub(super) fn retry_message(
    core: &CoreState,
    message_id: &str,
    own_pin: impl FnOnce() -> Result<KeyPin, WorkbenchError>,
) -> Result<(), WorkbenchError> {
    let session = {
        let state = core.writer()?;
        let (pass, specification_id, session) = {
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let sent: Option<(String, MessageSync, String)> = transaction
                .query_row(
                    "SELECT m.person_id,m.sync,s.session FROM messages m
                     JOIN replica_sent s ON s.local_key='message:'||m.id
                     WHERE m.id=?1 ORDER BY s.rowid LIMIT 1",
                    [message_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            let Some((person, sync, session)) = sent else {
                return Err(WorkbenchError::Unavailable(
                    "This message was never sent to a shared specification's host.".into(),
                ));
            };
            if person != "self" || sync != MessageSync::Rejected {
                return Err(WorkbenchError::Conflict(
                    "Only your own message that was not sent can be sent again.".into(),
                ));
            }
            let binding = binding::by_session(&transaction, uuid(&session)?)?.ok_or_else(|| {
                WorkbenchError::Unavailable("The specification is not a shared replica.".into())
            })?;
            if !binding.state.submits() {
                return Err(WorkbenchError::Conflict(
                    "This specification is no longer shared, so the message cannot be sent.".into(),
                ));
            }
            if binding.role == MemberRole::Viewer {
                return Err(WorkbenchError::Conflict(
                    OutboxRefusal::ViewerRole.reason().into(),
                ));
            }
            let mut follow = Follow {
                connection: &transaction,
                binding: &binding,
                own_pin: own_pin()?,
                pass: Pass::default(),
            };
            let pending = set_message_sync(&transaction, message_id, MessageSync::Pending)?;
            follow.pass.changed.push(pending);
            follow.retries()?;
            let pass = follow.pass;
            transaction.commit()?;
            (pass, binding.specification_id.clone(), binding.session())
        };
        for changed in &pass.changed {
            changed.publish(&state)?;
        }
        state.publish(ChangeKind::ShareChanged { specification_id })?;
        session
    };
    core.replicas().wake(session);
    Ok(())
}

/// The provider and model of the run that produced an edit (the model its answer is attributed
/// to).
fn run_agent(connection: &Connection, run_id: &str) -> Result<AgentAuthor, WorkbenchError> {
    let snapshot: String = connection
        .query_row(
            "SELECT snapshot FROM agent_runs WHERE id=?1",
            [run_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| {
            WorkbenchError::Unavailable("The edit's agent run is unavailable.".into())
        })?;
    let run: crate::agent::AgentRun = serde_json::from_str(&snapshot)?;
    match Actor::from_stored(&run.requested_model.author()) {
        Ok(Actor::Provider { provider, model }) => Ok(AgentAuthor { provider, model }),
        _ => Err(WorkbenchError::RecoveryRequired(
            "The edit's agent run names no registered provider.".into(),
        )),
    }
}

/// One owned discussion as the follower reads it.
struct OwnedConversation {
    id: String,
    in_specification: bool,
    inline: bool,
    title: String,
    title_origin: String,
    resolved: bool,
    resolution_version: i64,
}

/// The replica's discussions that may reach its host: an owner-only discussion never does, nor
/// anything in it (SPEC-018 REQ-116.3).
static OWNED: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    format!(
        "(c.specification_id=?1 OR c.project_id=?2) AND {VISIBLE_TO_EVERYONE}
         AND NOT EXISTS(SELECT 1 FROM discussion_deletions d WHERE d.conversation_id=c.id)"
    )
});

fn conversations(
    connection: &Connection,
    binding: &Binding,
    condition: &str,
) -> Result<Vec<OwnedConversation>, WorkbenchError> {
    let mut query = connection.prepare(&format!(
        "SELECT c.id,c.specification_id IS NOT NULL,c.scope='inline',c.title,c.title_origin,c.resolved,c.resolution_version
         FROM conversations c WHERE {owned} AND {condition} ORDER BY c.ordinal LIMIT ?4",
        owned = *OWNED
    ))?;
    let rows = query.query_map(
        params![
            binding.specification_id,
            binding.project_id,
            binding.session().to_string(),
            PASS_LIMIT
        ],
        |row| {
            Ok(OwnedConversation {
                id: row.get(0)?,
                in_specification: row.get(1)?,
                inline: row.get(2)?,
                title: row.get(3)?,
                title_origin: row.get(4)?,
                resolved: row.get(5)?,
                resolution_version: row.get(6)?,
            })
        },
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// What one follower pass changed.
#[derive(Default)]
struct Pass {
    changed: Vec<Replication>,
    enqueued: bool,
    /// Discussions the person posted in (or created) during this pass: a post reopens a
    /// resolved discussion on both sides, so that resolution change needs no command.
    posted: HashSet<String>,
}

/// One pass over a replica's discussions; see the module documentation.
struct Follow<'a> {
    connection: &'a Connection,
    binding: &'a Binding,
    /// This device's key pin: names the own agent in `addressed`.
    own_pin: KeyPin,
    pass: Pass,
}

impl Follow<'_> {
    fn session(&self) -> WireUuid {
        self.binding.session()
    }

    fn refusal(&self) -> Option<OutboxRefusal> {
        (self.binding.role == MemberRole::Viewer).then_some(OutboxRefusal::ViewerRole)
    }

    /// Queues `value` as `kind` under the change keys, or records the refusal.
    fn submit(
        &mut self,
        kind: CommandKind,
        value: Map<String, Value>,
        keys: &[String],
    ) -> Result<bool, WorkbenchError> {
        let (op, refusal) = match self.refusal() {
            Some(refusal) => (None, Some(refusal.reason())),
            None => {
                self.pass.enqueued = true;
                (
                    Some(enqueue(self.connection, self.session(), kind, value)?),
                    None,
                )
            }
        };
        for local_key in keys {
            binding::mark_sent(self.connection, self.session(), local_key, op, refusal)?;
        }
        Ok(op.is_some())
    }

    /// A submitted message becomes pending; a refused one is rejected at once.
    fn mark_message(&mut self, message: &str, sent: bool) -> Result<(), WorkbenchError> {
        self.pass.changed.push(set_message_sync(
            self.connection,
            message,
            MessageSync::Pending,
        )?);
        if !sent {
            self.pass.changed.push(set_message_sync(
                self.connection,
                message,
                MessageSync::Rejected,
            )?);
        }
        Ok(())
    }

    fn run(mut self) -> Result<Pass, WorkbenchError> {
        self.discussions()?;
        self.messages()?;
        self.retries()?;
        self.corrections()?;
        self.titles()?;
        self.resolutions()?;
        self.outcomes()?;
        Ok(self.pass)
    }

    /// Whose agent the human message `message` asks, with the owner's key pin.
    fn addressed(&self, message: &str) -> Result<Option<WireAddressed>, WorkbenchError> {
        type Row = (
            Option<crate::conversations::AddressedAction>,
            Option<String>,
            Option<String>,
        );
        let row: Option<Row> = self
            .connection
            .query_row(
                "SELECT m.addressed_action,m.addressed_agent_owner,p.pin FROM messages m
                 LEFT JOIN people p ON p.id=m.addressed_agent_owner
                 WHERE m.id=?1 AND m.actor='local-human'",
                [message],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let Some((Some(action), Some(owner), pin)) = row else {
            return Ok(None);
        };
        let agent_owner = if owner == crate::people::SELF_PERSON_ID {
            self.own_pin.to_string()
        } else {
            match pin {
                Some(pin) => pin,
                None => return Ok(None),
            }
        };
        Ok(Some(WireAddressed {
            action: action.into(),
            agent_owner,
        }))
    }

    /// The excerpt replies of the message `message` whose source this session holds (sent or
    /// received, not refused: the host refuses a quote of a message it never recorded), in order.
    fn excerpt_replies(&self, message: &str) -> Result<Vec<WireExcerptReply>, WorkbenchError> {
        let replies = crate::conversations::excerpt_replies::list(
            self.connection,
            crate::attachments::Holder::Message(message),
        )?;
        let mut held = self.connection.prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM replica_sent WHERE session=?1 AND local_key=?2
                 AND refusal IS NULL)",
        )?;
        let mut shared = Vec::with_capacity(replies.len());
        for reply in replies {
            let known: bool = held.query_row(
                params![
                    self.session().to_string(),
                    key::message(&reply.source_message_id)
                ],
                |row| row.get(0),
            )?;
            if known {
                shared.push(WireExcerptReply {
                    source_message: uuid(&reply.source_message_id)?,
                    excerpt: reply.excerpt,
                    note: reply.note,
                });
            }
        }
        Ok(shared)
    }

    /// The parent of the side chat `conversation` when its parent message is one this session
    /// holds; `None` for any other discussion.
    fn side_chat(&self, conversation: &str) -> Result<Option<WireSideChat>, WorkbenchError> {
        let link: Option<(String, String, String)> = self
            .connection
            .query_row(
                "SELECT l.parent_conversation_id,l.parent_message_id,l.excerpt FROM side_chats l
                 WHERE l.conversation_id=?1
                 AND EXISTS(SELECT 1 FROM replica_sent s WHERE s.session=?2
                     AND s.local_key='message:'||l.parent_message_id AND s.refusal IS NULL)",
                params![conversation, self.session().to_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        link.map(|(parent_conversation, parent_message, excerpt)| {
            Ok(WireSideChat {
                parent_conversation: uuid(&parent_conversation)?,
                parent_message: uuid(&parent_message)?,
                excerpt,
            })
        })
        .transpose()
    }

    /// The own agent's outcomes of other people's messages the host does not have yet.
    fn outcomes(&mut self) -> Result<(), WorkbenchError> {
        let mut query = self.connection.prepare(&format!(
            "SELECT o.message_id,o.outcome FROM message_agent_outcomes o
             JOIN messages m ON m.id=o.message_id
             JOIN conversations c ON c.id=m.conversation_id
             WHERE {owned} AND o.agent_owner='self'
             AND EXISTS(SELECT 1 FROM replica_sent s WHERE s.session=?3 AND s.local_key='message:'||m.id)
             AND NOT EXISTS(SELECT 1 FROM replica_sent s WHERE s.session=?3
                 AND s.local_key='outcome:'||m.id||':'||o.outcome)
             ORDER BY m.ordinal LIMIT ?4",
            owned = *OWNED
        ))?;
        let rows = query
            .query_map(
                params![
                    self.binding.specification_id,
                    self.binding.project_id,
                    self.session().to_string(),
                    PASS_LIMIT
                ],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, crate::conversations::AgentRequestOutcome>(1)?,
                    ))
                },
            )?
            .collect::<Result<Vec<_>, _>>()?;
        drop(query);
        for (message, outcome) in rows {
            let value = input(&ReportAgentOutcomeInput {
                message: uuid(&message)?,
                outcome: outcome.into(),
            })?;
            self.submit(
                CommandKind::ReportAgentOutcome,
                value,
                &[key::outcome(&message, outcome.as_str())],
            )?;
        }
        Ok(())
    }

    /// The person's new discussions, each with its first message.
    fn discussions(&mut self) -> Result<(), WorkbenchError> {
        let created = conversations(
            self.connection,
            self.binding,
            "NOT EXISTS(SELECT 1 FROM replica_sent s WHERE s.session=?3 AND s.local_key='conversation:'||c.id)",
        )?;
        for conversation in created {
            let first: Option<(String, String, String, String)> = self
                .connection
                .query_row(
                    "SELECT m.id,m.actor,m.person_id,v.body FROM messages m
                     JOIN message_versions v ON v.message_id=m.id AND v.version=1
                     WHERE m.conversation_id=?1 ORDER BY m.ordinal LIMIT 1",
                    [&conversation.id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .optional()?;
            // A discussion is shared with its first message, which is the person's own.
            let Some((message, actor, person, body)) = first else {
                continue;
            };
            if actor != crate::conversations::Actor::LocalHuman.to_stored() || person != "self" {
                continue;
            }
            let anchor = if conversation.inline {
                Some(self.connection.query_row(
                    "SELECT a.source_revision,a.original_evidence FROM conversation_anchors ca
                     JOIN discussion_anchors a ON a.draft_id=ca.draft_id WHERE ca.conversation_id=?1",
                    [&conversation.id],
                    |row| {
                        Ok(SharedAnchor {
                            source_revision: row.get(0)?,
                            evidence: row.get(1)?,
                        })
                    },
                )?)
            } else {
                None
            };
            let chosen_title = conversation.title_origin == "user";
            let value = input(&CreateDiscussionInput {
                conversation: uuid(&conversation.id)?,
                space: if conversation.in_specification {
                    Space::Specification
                } else {
                    Space::Project
                },
                scope: if conversation.inline {
                    Scope::Inline
                } else {
                    Scope::Global
                },
                title: chosen_title.then(|| conversation.title.clone()),
                anchor,
                message: uuid(&message)?,
                body,
                addressed: self.addressed(&message)?,
                design: design_notes::post_of(self.connection, &message)?,
                side_chat: self.side_chat(&conversation.id)?,
            })?;
            let mut keys = vec![key::conversation(&conversation.id), key::message(&message)];
            if chosen_title {
                keys.push(key::title(&conversation.id, &conversation.title));
            }
            let sent = self.submit(CommandKind::CreateDiscussion, value, &keys)?;
            self.mark_message(&message, sent)?;
            self.pass.posted.insert(conversation.id);
        }
        Ok(())
    }

    /// The person's and their own agents' new messages in shared discussions. Peer Spec's own
    /// messages (stored by the removed look-again pass, SPEC-024) stay on this device.
    fn messages(&mut self) -> Result<(), WorkbenchError> {
        let mut query = self.connection.prepare(&format!(
            "SELECT m.id,m.conversation_id,m.actor,v.body,m.replies_to FROM messages m
             JOIN message_versions v ON v.message_id=m.id AND v.version=1
             JOIN conversations c ON c.id=m.conversation_id
             WHERE {owned} AND m.person_id='self' AND m.actor<>'peer-spec'
             AND EXISTS(SELECT 1 FROM replica_sent s WHERE s.session=?3 AND s.local_key='conversation:'||c.id)
             AND NOT EXISTS(SELECT 1 FROM replica_sent s WHERE s.session=?3 AND s.local_key='message:'||m.id)
             ORDER BY m.ordinal LIMIT ?4",
            owned = *OWNED
        ))?;
        let rows = query
            .query_map(
                params![
                    self.binding.specification_id,
                    self.binding.project_id,
                    self.session().to_string(),
                    PASS_LIMIT
                ],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Actor>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<String>>(4)?,
                    ))
                },
            )?
            .collect::<Result<Vec<_>, _>>()?;
        drop(query);
        for (message, conversation, author, body, replies_to) in rows {
            self.post(&message, &conversation, author, body, replies_to.as_deref())?;
        }
        Ok(())
    }

    fn post(
        &mut self,
        message: &str,
        conversation: &str,
        author: Actor,
        body: String,
        replies_to: Option<&str>,
    ) -> Result<(), WorkbenchError> {
        let agent = match &author {
            Actor::LocalHuman => {
                self.pass.posted.insert(conversation.to_owned());
                None
            }
            Actor::Provider { provider, model } => Some(AgentAuthor {
                provider: provider.clone(),
                model: model.clone(),
            }),
            // Peer Spec's own messages stay on this device (selected out above).
            Actor::PeerSpec => return Ok(()),
        };
        let addressed = self.addressed(message)?;
        let replies_to = replies_to.map(uuid).transpose()?;
        let value = input(&PostMessageInput {
            conversation: uuid(conversation)?,
            message: uuid(message)?,
            body,
            agent,
            addressed,
            replies_to,
            design: design_notes::post_of(self.connection, message)?,
            excerpt_replies: self.excerpt_replies(message)?,
        })?;
        let sent = self.submit(CommandKind::PostMessage, value, &[key::message(message)])?;
        self.mark_message(message, sent)
    }

    /// Pending messages whose command is no longer queued (a retry of a rejected message) are
    /// sent again under a new operation.
    fn retries(&mut self) -> Result<(), WorkbenchError> {
        let mut query = self.connection.prepare(&format!(
            "SELECT m.id,m.conversation_id,m.actor,v.body,m.replies_to FROM messages m
             JOIN message_versions v ON v.message_id=m.id AND v.version=1
             JOIN conversations c ON c.id=m.conversation_id
             JOIN replica_sent s ON s.session=?3 AND s.local_key='message:'||m.id
             WHERE {owned} AND m.person_id='self' AND m.sync='pending' AND m.actor<>'peer-spec'
             AND (s.op IS NULL OR NOT EXISTS(SELECT 1 FROM replica_outbox o WHERE o.op=s.op))
             ORDER BY m.ordinal LIMIT ?4",
            owned = *OWNED
        ))?;
        let rows = query
            .query_map(
                params![
                    self.binding.specification_id,
                    self.binding.project_id,
                    self.session().to_string(),
                    PASS_LIMIT
                ],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Actor>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<String>>(4)?,
                    ))
                },
            )?
            .collect::<Result<Vec<_>, _>>()?;
        drop(query);
        for (message, conversation, author, body, replies_to) in rows {
            // Already pending: only the command is queued again (or refused).
            let agent = match author {
                Actor::LocalHuman => None,
                Actor::Provider { provider, model } => Some(AgentAuthor { provider, model }),
                // Peer Spec's own messages stay on this device (selected out above).
                Actor::PeerSpec => continue,
            };
            let addressed = self.addressed(&message)?;
            let replies_to = replies_to.as_deref().map(uuid).transpose()?;
            let value = input(&PostMessageInput {
                conversation: uuid(&conversation)?,
                message: uuid(&message)?,
                body,
                agent,
                addressed,
                replies_to,
                design: design_notes::post_of(self.connection, &message)?,
                excerpt_replies: self.excerpt_replies(&message)?,
            })?;
            if !self.submit(CommandKind::PostMessage, value, &[key::message(&message)])? {
                self.pass.changed.push(set_message_sync(
                    self.connection,
                    &message,
                    MessageSync::Rejected,
                )?);
            }
        }
        Ok(())
    }

    /// Every new version of the person's sent messages, in order, so the host numbers them the
    /// same way.
    fn corrections(&mut self) -> Result<(), WorkbenchError> {
        let mut query = self.connection.prepare(&format!(
            "SELECT m.id,v.version,v.body FROM messages m
             JOIN message_versions v ON v.message_id=m.id AND v.version>1
             JOIN conversations c ON c.id=m.conversation_id
             WHERE {owned} AND m.person_id='self' AND m.actor='local-human'
             AND EXISTS(SELECT 1 FROM replica_sent s WHERE s.session=?3 AND s.local_key='message:'||m.id)
             AND NOT EXISTS(SELECT 1 FROM replica_sent s WHERE s.session=?3
                 AND s.local_key='version:'||m.id||':'||v.version)
             ORDER BY m.ordinal,v.version LIMIT ?4",
            owned = *OWNED
        ))?;
        let rows = query
            .query_map(
                params![
                    self.binding.specification_id,
                    self.binding.project_id,
                    self.session().to_string(),
                    PASS_LIMIT
                ],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )?
            .collect::<Result<Vec<_>, _>>()?;
        drop(query);
        for (message, version, body) in rows {
            let value = input(&CorrectMessageInput {
                message: uuid(&message)?,
                body,
            })?;
            self.submit(
                CommandKind::CorrectOwnMessage,
                value,
                &[key::version(&message, version)],
            )?;
        }
        Ok(())
    }

    /// Chosen titles the host does not have yet.
    fn titles(&mut self) -> Result<(), WorkbenchError> {
        let shared = conversations(
            self.connection,
            self.binding,
            "c.title_origin='user' AND EXISTS(SELECT 1 FROM replica_sent s WHERE s.session=?3 AND s.local_key='conversation:'||c.id)",
        )?;
        for conversation in shared {
            let local_key = key::title(&conversation.id, &conversation.title);
            if self.known(&local_key)? {
                continue;
            }
            let value = input(&RenameDiscussionInput {
                conversation: uuid(&conversation.id)?,
                title: conversation.title.clone(),
            })?;
            self.submit(CommandKind::RenameDiscussion, value, &[local_key])?;
        }
        Ok(())
    }

    /// Resolutions and reopenings the host does not have yet.
    fn resolutions(&mut self) -> Result<(), WorkbenchError> {
        let shared = conversations(
            self.connection,
            self.binding,
            "EXISTS(SELECT 1 FROM replica_sent s WHERE s.session=?3 AND s.local_key='conversation:'||c.id)",
        )?;
        for conversation in shared {
            let local_key = key::resolution(&conversation.id, conversation.resolution_version);
            if self.known(&local_key)? {
                continue;
            }
            if !conversation.resolved && self.pass.posted.contains(&conversation.id) {
                // Opened by the person's own post, which reopens it on the host too.
                binding::mark_received(self.connection, self.session(), &local_key)?;
                continue;
            }
            let value = input(&DiscussionRef {
                conversation: uuid(&conversation.id)?,
            })?;
            let kind = if conversation.resolved {
                CommandKind::ResolveDiscussion
            } else {
                CommandKind::ReopenDiscussion
            };
            self.submit(kind, value, &[local_key])?;
        }
        Ok(())
    }

    fn known(&self, local_key: &str) -> Result<bool, WorkbenchError> {
        Ok(self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM replica_sent WHERE session=?1 AND local_key=?2)",
            params![self.session().to_string(), local_key],
            |row| row.get(0),
        )?)
    }
}

/// One follower pass for `session`: queues the person's new changes in one transaction and
/// publishes what changed. Returns whether anything was queued for the host.
pub(super) fn follow_once(
    core: &CoreState,
    session: WireUuid,
    own_pin: KeyPin,
) -> Result<bool, WorkbenchError> {
    let state = core.writer()?;
    let (pass, specification_id) = {
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let Some(binding) = binding::by_session(&transaction, session)? else {
            return Ok(false);
        };
        if !binding.state.submits() {
            return Ok(false);
        }
        let pass = Follow {
            connection: &transaction,
            binding: &binding,
            own_pin,
            pass: Pass::default(),
        }
        .run()?;
        transaction.commit()?;
        (pass, binding.specification_id)
    };
    let announce = pass.enqueued || !pass.changed.is_empty();
    for changed in &pass.changed {
        changed.publish(&state)?;
    }
    if announce {
        state.publish(ChangeKind::ShareChanged { specification_id })?;
    }
    Ok(pass.enqueued)
}

/// The outbox follower of one live replica: a registered collaboration component whose thread
/// follows the change feed and runs [`follow_once`] after discussion changes. Stopping (or
/// disabling Collaboration) joins its thread; it never touches the lifecycle itself.
pub(super) struct Follower {
    registration: Arc<CollaborationRegistration>,
}

struct FollowerShutdown {
    stopping: AtomicBool,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl CollaborationComponent for FollowerShutdown {
    fn stop(&self) -> Result<(), CollaborationFailure> {
        self.stopping.store(true, Ordering::SeqCst);
        let thread = recover_lock(&self.thread).take();
        match thread.map(JoinHandle::join) {
            Some(Err(_panic)) => Err(CollaborationFailure::ComponentShutdown),
            _ => Ok(()),
        }
    }
}

impl Follower {
    pub(super) fn start(
        workbench: &Workbench,
        session: WireUuid,
        own_pin: KeyPin,
    ) -> Result<Self, WorkbenchError> {
        let shutdown = Arc::new(FollowerShutdown {
            stopping: AtomicBool::new(false),
            thread: Mutex::new(None),
        });
        let handle = workbench.thread_handle();
        let thread_shutdown = Arc::clone(&shutdown);
        workbench
            .start_collaboration_component(shutdown.clone(), |registration| {
                let thread = std::thread::Builder::new()
                    .name("peerspec-replica-outbox".into())
                    .spawn(move || follow(&handle, session, own_pin, &thread_shutdown.stopping))
                    .map_err(|error| CollaborationStartError::Thread(error.to_string()))?;
                *recover_lock(&shutdown.thread) = Some(thread);
                Ok::<_, CollaborationStartError>(Self { registration })
            })
            .map_err(WorkbenchError::from)
    }

    pub(super) fn stop(self) {
        self.registration.stop();
    }
}

/// Why a replica component could not start.
#[derive(Debug)]
pub(super) enum CollaborationStartError {
    Inactive,
    Thread(String),
}

impl From<crate::collaboration::lifecycle::CollaborationGateError> for CollaborationStartError {
    fn from(_: crate::collaboration::lifecycle::CollaborationGateError) -> Self {
        Self::Inactive
    }
}

impl From<CollaborationStartError> for WorkbenchError {
    fn from(error: CollaborationStartError) -> Self {
        match error {
            CollaborationStartError::Inactive => {
                WorkbenchError::Unavailable("Turn on Collaboration in Settings first.".into())
            }
            CollaborationStartError::Thread(error) => {
                WorkbenchError::Io(format!("The replica worker could not start: {error}"))
            }
        }
    }
}

/// The follower thread: a pass at start (changes made while disconnected), then one after every
/// batch of notices that may concern discussions. Each pass first starts the own agent for the
/// requests of people who may talk to it without asking (SPEC-018 REQ-115.3).
fn follow(workbench: &Workbench, session: WireUuid, own_pin: KeyPin, stopping: &AtomicBool) {
    let mut after = workbench.latest_change_sequence();
    let mut due = true;
    while !stopping.load(Ordering::SeqCst) {
        if due {
            due = false;
            if let Some(specification_id) = workbench
                .core
                .reads()
                .ok()
                .and_then(|reads| binding::by_session(&reads, session).ok().flatten())
                .map(|binding| binding.specification_id)
            {
                workbench.answer_agent_requests_without_asking(&specification_id);
            }
            match follow_once(&workbench.core, session, own_pin) {
                Ok(true) => workbench.core.replicas().wake(session),
                Ok(false) => {}
                Err(WorkbenchError::Closed(_)) => return,
                Err(error) => {
                    crate::diagnostics_log::warning(
                        "replica",
                        format_args!("Local changes could not be queued for the host: {error}"),
                    );
                }
            }
        }
        let notices = match block_on(workbench.wait_for_changes(after, FOLLOW_WAIT)) {
            Ok(notices) => notices,
            Err(_) => return,
        };
        let mut catalog = false;
        for notice in notices {
            after = after.max(notice.sequence);
            due |= matches!(
                notice.kind,
                ChangeKind::ConversationChanged { .. } | ChangeKind::Resync
            );
            catalog |= matches!(notice.kind, ChangeKind::CatalogChanged { .. });
        }
        // A project opened, closed or (un)trusted may be the checkout to link (D16).
        if catalog {
            workbench.core.replicas().refresh_code(session);
        }
    }
}

/// Runs a future on this thread, parking between polls.
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    struct ThreadWaker(std::thread::Thread);
    impl std::task::Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let mut future = std::pin::pin!(future);
    let waker = std::task::Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut context = std::task::Context::from_waker(&waker);
    loop {
        if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        std::thread::park();
    }
}
