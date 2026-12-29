//! Frozen admission owns discussion/configuration values; source copying never borrows workbench state.
use super::{
    Access, AgentAction, AgentActionIntent, AgentCaptureState, AgentConfiguration,
    companion::{self, Purpose},
    extensions::{AgentExtensions, McpServer},
    fork_start,
    providers::EditingMeans,
    repository::RepositoryContext,
    review_comments,
    side_chat_start::{self, SessionFork, SideChatStart},
};
use crate::conversations::DiscussionOwner;
use crate::platform::{self, AccessMode, FileCreation};
use crate::{Cancellation, WorkbenchError, WriterSection, files};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub(in crate::agent) mod attachments;

/// Extension context for Compact now, selected from the last published run's immutable input.
pub(super) fn extensions_for_conversation(
    state: &crate::CoreState,
    conversation_id: &str,
) -> Result<AgentExtensions, WorkbenchError> {
    let manifest = latest_capture(&*state.reads()?, conversation_id)?;
    match manifest {
        Some(manifest) => manifest.read_extensions(state, false),
        None => Ok(AgentExtensions::default()),
    }
}

/// One fully copied capture becomes provider input only after its manifest transaction commits.
pub(super) struct Capture {
    pub directory: PathBuf,
    /// The workbench's data directory, where the object store keeps attached files.
    storage: PathBuf,
    /// Whether the triggering message has an image of the person's own (not a design request's
    /// picture). Decided when the context froze, because the turn's provider is opened before its
    /// context is written; a turn that does not state the message again still counts, which only
    /// makes the checks stricter. A model that cannot read images refuses such a turn.
    pub images_pending: bool,
    pub scratch: PathBuf,
    /// The digest of `manifest`, the capture record published with the run.
    pub digest: String,
    /// The capture record (`agent_captures.manifest`, `context.json`): the frozen capture whose
    /// messages name their versions only ([`Manifest::record`]).
    pub manifest: String,
    /// The captured messages' text, taken from the run's admission input when the capture was
    /// built; [`Self::frozen`] gives it back to the record.
    message_text: MessageText,
    pub prompt: String,
    pub skill_inputs: Vec<serde_json::Value>,
    pub skill_selection_source: String,
    pub configuration: AgentConfiguration,
    pub repository: RepositoryContext,
    /// The working directory of the context's workspace that this run holds (SPEC-016 DD-01):
    /// the private specification copy the provider works in and may write. `None` for a run
    /// without a workspace (a project discussion).
    pub workspace: Option<PathBuf>,
    /// A historical project creation's `new-specification` folder (SPEC-026 D2), made
    /// equal to the Pending creation before the turn and writable by the provider; `None` in a
    /// specification discussion.
    pub new_specification: Option<PathBuf>,
    /// The registered project directory this turn may change directly; absent for specification
    /// discussions and admissions recorded before direct project editing.
    pub project_directory: Option<PathBuf>,
    /// The active extensions' agent notes and tools, read once when the run's capture was
    /// prepared (SPEC-031 §5); empty when none contributes either.
    pub extensions: AgentExtensions,
    /// The access the run was admitted with (SPEC-035 D1), which the provider enforces.
    pub access: Access,
    /// What the turn is for: one that has to do with the second agent only reads.
    pub purpose: Purpose,
    /// The turn answers another person's request ([`Manifest::another_persons_request`]): its
    /// approval requests never take the discussion's allowed commands
    /// (`approvals::automatic_decision`).
    pub another_persons_request: bool,
    /// PeerSpec's own tools (`agent::tools`, SPEC-035 D7), offered to a specification
    /// discussion's turn when its worker starts it; `None` for every other turn.
    pub peer_spec_tools: Option<McpServer>,
    /// What the context holds once this turn is acknowledged, set when
    /// [`Self::write_turn_context`] decided what the turn states.
    delivered: std::sync::OnceLock<super::continuity::Delivered>,
    /// The provider compacted the context during this turn
    /// ([`super::continuity::compacted_in_turn`]), so its acknowledgement records nothing as held.
    compacted: std::sync::atomic::AtomicBool,
    /// The private workspace of a side chat's parent, or of the context a fork's first turn
    /// continues, which this turn's agent may not write (SPEC-033 REQ-255.6); `None` in any other
    /// turn or when that context is gone.
    pub parent_workspace: Option<PathBuf>,
    /// How the context of a side chat or a fork starts as admission planned it, on a turn that
    /// starts one.
    planned_side_chat_start: Option<SideChatStart>,
    /// The copied messages the session of a planned fork holds.
    held_by_fork: HashSet<String>,
    /// How the side chat's context started in this turn ([`Self::settle_side_chat_start`], or the
    /// planned transcript start when [`Self::write_turn_context`] ran without one).
    side_chat_start: std::sync::OnceLock<SideChatStart>,
}
/// Where a provider reaches a turn's scratch and `turn-context.json` when they are not the run's
/// own ([`Capture::additional_context`]).
#[derive(Clone, Copy)]
pub(super) struct TurnPaths<'a> {
    pub scratch: &'a Path,
    pub turn_context: &'a Path,
    /// The folder holding this turn's delivered attachments (`attachments::FOLDER` of the
    /// capture, copied).
    pub attachments: &'a Path,
}
/// Digest and filesystem identity describe inspected bytes, not the truth of an agent answer.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Source {
    relative_path: String,
    digest: String,
    identity: String,
    size: usize,
}
/// Every message captures its exact version and attribution at submission time.
#[derive(Clone, Serialize, Deserialize)]
struct CapturedMessage {
    id: String,
    version: i64,
    actor: String,
    /// Left out of a capture record ([`Manifest::record`]), whose run's admission input keeps it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    body: String,
    /// The version's person: its author, or for an agent message the person whose agent wrote it.
    /// Captures before SPEC-020 did not record this identity; absence never implies the owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    author: Option<CapturedPerson>,
    /// The files attached to the message, as it had them at capture: records only, the bytes
    /// stay in the object store ([`attachments`] copies the ones a turn states).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attachments: Vec<crate::attachments::Attachment>,
    /// The excerpts the message replies to (SPEC-033 REQ-252.5), in order, with whom each quotes.
    /// Left out of a capture record, like `body`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    excerpt_replies: Vec<CapturedExcerptReply>,
    /// Private viewer context frozen with this exact message; never part of authored text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    viewer_contexts: Vec<crate::plugins::ask_context::ViewerRequestContext>,
    /// The owner's agent wrote it in an ask beside the discussion's turn (`agent::asks`), in a
    /// context of its own, so the discussion's context has not received it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    ask_answer: bool,
    /// How the reading agent knows the author where `actor` and `author` do not tell the
    /// discussion's agents apart ([`companion`]): the companion as the main agent reads it, and
    /// both agents as the companion does. A named answer is never the reader's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// Whom the message was addressed to, when that was the companion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    to: Option<String>,
    /// The second agent that wrote the message or was sent it, for [`name_as_companion_reads`].
    #[serde(skip)]
    companion_id: Option<String>,
}

/// One excerpt reply of a captured message: the excerpt and note as posted, and who wrote the
/// quoted message, read at capture. The source's identity is not kept, so being quoted never makes
/// a message count as used by the run (`conversations::retraction`).
#[derive(Clone, Serialize, Deserialize)]
struct CapturedExcerptReply {
    /// The quoted message's author; `None` when it was withdrawn before the capture (D20).
    source: Option<CapturedSource>,
    excerpt: String,
    note: String,
}

/// Who wrote the message an excerpt reply quotes: its stored actor and its person.
#[derive(Clone, Serialize, Deserialize)]
struct CapturedSource {
    actor: String,
    author: CapturedPerson,
    /// See [`CapturedMessage::name`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// See [`CapturedMessage::companion_id`].
    #[serde(skip)]
    companion_id: Option<String>,
}

/// A side chat's part of a turn's input (SPEC-033 REQ-255), frozen at admission
/// ([`FrozenInput::attach_side_chat`]).
#[derive(Clone, Serialize, Deserialize)]
struct SideChatCapture {
    /// The parent's private workspace (its open context's), denied to the side chat's agent;
    /// `None` when the parent has no open context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent_workspace: Option<PathBuf>,
    /// Set on a turn that starts a context of the side chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start: Option<SideChatContextStart>,
}

/// A fork's part of the turn that starts its context ([`fork_start::admit`]).
#[derive(Clone, Serialize, Deserialize)]
struct ForkCapture {
    start: SideChatStart,
    /// The copied messages a forked session holds already, by the fork's own identities.
    #[serde(default, skip_serializing_if = "HashSet::is_empty")]
    held: HashSet<String>,
    /// How many copied messages neither the forked session holds nor this turn sends.
    #[serde(default)]
    omitted: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_workspace: Option<PathBuf>,
}

/// What a turn that starts a side chat's context gives the agent besides the side chat itself.
#[derive(Clone, Serialize, Deserialize)]
struct SideChatContextStart {
    /// The start admission decided ([`side_chat_start::decide`]).
    start: SideChatStart,
    /// The parent's title at admission; `None` when it was deleted.
    parent_title: Option<String>,
    excerpt: String,
    /// The parent message's author as the agent reads it.
    parent_message_author: String,
    /// The parent's messages the owner may read, sent only on a transcript start: the newest that
    /// fit the room the side chat's own messages leave within the turn's limits.
    parent_messages: Vec<CapturedMessage>,
    /// The parent's readable messages older than `parent_messages`, left out by those limits.
    #[serde(default, skip_serializing_if = "is_zero")]
    parent_messages_omitted: usize,
    /// On a planned fork, what the parent's context had received at admission
    /// (`agent_continuity.delivered`); `None` when nothing is on record (a compacted parent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent_delivered: Option<super::continuity::Delivered>,
}

/// The most discussion messages one turn captures (and so sends): the newest, always with the
/// triggering message.
const MAX_CAPTURED_MESSAGES: usize = 2000;
/// The most bytes of message bodies and their private viewer contexts one turn captures.
const MAX_CAPTURED_BYTES: usize = 8 * 1024 * 1024;

/// The readable messages of a discussion older than the newest that fit one turn's limits
/// ([`MAX_CAPTURED_MESSAGES`], [`MAX_CAPTURED_BYTES`]), left out of its capture. They are never
/// recorded as received, and later turns apply the same window, so they are not sent then either;
/// the turn context says how many the agent does not have.
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
struct OmittedMessages {
    /// All of them: what a turn that starts its context is told.
    total: usize,
    /// Those the discussion's open context had not received at admission: what a continuing
    /// turn is told.
    unreceived: usize,
}

impl OmittedMessages {
    fn is_empty(&self) -> bool {
        self.total == 0
    }

    /// Counts the posted version `receipt` as left out.
    fn add(&mut self, receipt: &(String, i64), received: &HashSet<(String, i64)>) {
        self.total += 1;
        if !received.contains(receipt) {
            self.unreceived += 1;
        }
    }
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// What one turn may still capture of a discussion's messages.
#[derive(Clone, Copy)]
struct CaptureRoom {
    messages: usize,
    bytes: usize,
}

impl CaptureRoom {
    /// The whole room of one turn.
    const TURN: Self = Self {
        messages: MAX_CAPTURED_MESSAGES,
        bytes: MAX_CAPTURED_BYTES,
    };

    /// The room left once `messages` are captured.
    fn after(self, messages: &[CapturedMessage]) -> Result<Self, WorkbenchError> {
        let bytes = messages.iter().try_fold(0, |total, message| {
            Ok::<_, WorkbenchError>(total + message.capture_bytes()?)
        })?;
        Ok(Self {
            messages: self.messages.saturating_sub(messages.len()),
            bytes: self.bytes.saturating_sub(bytes),
        })
    }

    /// Takes room for one message of `bytes`; false, taking nothing, when it does not fit.
    fn take(&mut self, bytes: usize) -> bool {
        if self.messages == 0 || bytes > self.bytes {
            return false;
        }
        self.messages -= 1;
        self.bytes -= bytes;
        true
    }

    /// Gives back the room of `message`.
    fn release(&mut self, message: &CapturedMessage) -> Result<(), WorkbenchError> {
        self.messages += 1;
        self.bytes += message.capture_bytes()?;
        Ok(())
    }
}

/// The messages one turn captures of a discussion ([`capture_messages`]), in order, and those
/// left out before them.
struct CapturedWindow {
    messages: Vec<CapturedMessage>,
    omitted: OmittedMessages,
}

/// The text of captured messages by posted version: bodies, excerpt replies and private contexts, which a
/// capture record leaves out ([`Manifest::record`]) because its run's admission input
/// (`agent_admissions.input`) keeps them once.
#[derive(Default)]
struct MessageText(
    HashMap<
        (String, i64),
        (
            String,
            Vec<CapturedExcerptReply>,
            Vec<crate::plugins::ask_context::ViewerRequestContext>,
        ),
    >,
);

impl MessageText {
    /// The text of every message `manifest` captures, the side chat parent's included.
    fn of(manifest: &Manifest) -> Self {
        Self(
            manifest
                .captured_messages()
                .map(|message| {
                    (
                        (message.id.clone(), message.version),
                        (
                            message.body.clone(),
                            message.excerpt_replies.clone(),
                            message.viewer_contexts.clone(),
                        ),
                    )
                })
                .collect(),
        )
    }
}

/// The latest explicitly revised human request for one immutable message version. Frozen from
/// published captures at admission (and queued dispatch), solely for extension activation; neither
/// the transcript nor the earlier run's evidence is rewritten.
#[derive(Clone, Serialize, Deserialize)]
struct InstructionRevision {
    message_id: String,
    message_version: i64,
    body: String,
}

/// Reads only visible message revisions from this conversation. SQLite selects the latest published
/// revision for each identity; returned evidence stays within the capture's 8 MiB text limit.
fn instruction_revisions(
    connection: &rusqlite::Connection,
    conversation_id: &str,
    messages: &[CapturedMessage],
) -> Result<Vec<InstructionRevision>, WorkbenchError> {
    let visible = serde_json::to_string(
        &messages
            .iter()
            .map(|message| (&message.id, message.version))
            .collect::<Vec<_>>(),
    )?;
    let mut statement = connection.prepare(
        "WITH revisions AS (
            SELECT json_extract(c.manifest,'$.action.trigger_message_id') AS message_id,
                json_extract(c.manifest,'$.action.trigger_message_version') AS message_version,
                json_extract(c.manifest,'$.submitted_instruction') AS body,
                row_number() OVER (PARTITION BY json_extract(c.manifest,'$.action.trigger_message_id'),
                    json_extract(c.manifest,'$.action.trigger_message_version') ORDER BY r.ordinal DESC) AS latest
            FROM agent_runs r JOIN agent_captures c ON c.run_id=r.id
            WHERE r.conversation_id=?1 AND json_extract(c.manifest,'$.instruction_revised_by_user')=1
                AND EXISTS(SELECT 1 FROM json_each(?2) v
                    WHERE json_extract(v.value,'$[0]')=json_extract(c.manifest,'$.action.trigger_message_id')
                    AND json_extract(v.value,'$[1]')=json_extract(c.manifest,'$.action.trigger_message_version'))
        ) SELECT message_id,message_version,body FROM revisions WHERE latest=1 ORDER BY message_id,message_version"
    )?;
    let rows = statement.query_map(params![conversation_id, visible], |row| {
        Ok(InstructionRevision {
            message_id: row.get(0)?,
            message_version: row.get(1)?,
            body: row.get(2)?,
        })
    })?;
    let mut bytes = 0usize;
    let mut revisions = Vec::new();
    for row in rows {
        let revision = row?;
        bytes += revision.body.len();
        if bytes > 8 * 1024 * 1024 {
            return Err(WorkbenchError::Limit(
                "Revised instruction history exceeds 8 MiB.".into(),
            ));
        }
        revisions.push(revision);
    }
    Ok(revisions)
}

impl Manifest {
    /// The access this capture was admitted with ([`legacy_access`]).
    pub(super) fn access(&self) -> Access {
        legacy_access(self.access.as_ref(), self.legacy_automatic_approval)
    }

    /// What a run's later steps read of this capture ([`CaptureIdentity`]).
    fn identity(&self) -> CaptureIdentity {
        CaptureIdentity {
            action: self.action.clone(),
            purpose: self.purpose,
            access: self.access,
            legacy_automatic_approval: self.legacy_automatic_approval,
            project: self.project.as_ref().map(|_| serde::de::IgnoredAny),
            design_request: self
                .design_request
                .as_ref()
                .map(|request| CapturedDesignAction {
                    action: request.action,
                }),
            selected_refinement_proposal_id: self.selected_refinement_proposal_id.clone(),
            pending_review_revision: self.pending_review_revision,
        }
    }

    /// Keeps the same selection rule for ordinary runs, queued runs and compact context.
    fn read_extensions(
        &self,
        state: &crate::CoreState,
        invoke_current: bool,
    ) -> Result<AgentExtensions, WorkbenchError> {
        let trigger = self.trigger_message();
        let revised_trigger = trigger.and_then(|message| self.revised_instruction(message));
        let human_request = if self.instruction_revised_by_user
            || revised_trigger.is_some()
            || trigger.is_some_and(CapturedMessage::is_human)
        {
            let submitted = self.submitted_instruction.as_deref();
            let effective = if self.instruction_revised_by_user {
                submitted.or(revised_trigger)
            } else {
                revised_trigger.or(submitted)
            };
            effective.or_else(|| trigger.map(|message| message.body.as_str()))
        } else {
            None
        };
        // Automatic follow-up work keeps the original activation, but does not invoke its task again.
        let current_body = if invoke_current && self.correction.is_none() {
            human_request
        } else {
            None
        };
        // An edited queued instruction replaces the request, not its immutable transcript evidence.
        let mut bodies = self
            .messages
            .iter()
            .filter_map(|message| {
                if self.submitted_instruction.is_some()
                    && message.id == self.action.trigger_message_id
                    && message.version == self.action.trigger_message_version
                {
                    return None;
                }
                self.revised_instruction(message)
                    .or_else(|| message.is_human().then_some(message.body.as_str()))
            })
            .collect::<Vec<_>>();
        if self.submitted_instruction.is_some()
            && let Some(body) = human_request
        {
            bodies.push(body);
        }
        let mut paths = Vec::new();
        if let Some(evidence) = &self.inline_evidence {
            let anchor: crate::anchors::SourceAnchor = serde_json::from_str(evidence)?;
            paths.push(anchor.relative_path().to_owned());
        }
        // Only explicit human references count, never the presence of a source in the copy.
        for body in &bodies {
            for reference in crate::spec_references::decode(body) {
                use crate::spec_references::SpecReferenceTarget;
                match reference.target {
                    SpecReferenceTarget::File(path)
                    | SpecReferenceTarget::Heading { path, .. }
                    | SpecReferenceTarget::Passage { path, .. } => {
                        paths.push(path.as_str().to_owned())
                    }
                    SpecReferenceTarget::Requirement(_) => {}
                }
            }
        }
        for message in &self.messages {
            if message.is_human() {
                paths.extend(
                    message
                        .viewer_contexts
                        .iter()
                        .map(|context| context.relative_path.clone()),
                );
            }
        }
        AgentExtensions::read(state, &bodies, current_body, &paths)
    }

    /// A prior human revision supersedes command meaning while the transcript keeps its source.
    fn revised_instruction(&self, message: &CapturedMessage) -> Option<&str> {
        self.instruction_revisions
            .iter()
            .find(|revision| {
                revision.message_id == message.id && revision.message_version == message.version
            })
            .map(|revision| revision.body.as_str())
    }

    /// The triggering message at the version the turn was admitted for.
    fn trigger_message(&self) -> Option<&CapturedMessage> {
        self.messages.iter().find(|message| {
            message.id == self.action.trigger_message_id
                && message.version == self.action.trigger_message_version
        })
    }

    /// Every captured message: the discussion's, then a side chat parent's.
    fn captured_messages(&self) -> impl Iterator<Item = &CapturedMessage> {
        let parent = self
            .side_chat
            .iter()
            .filter_map(|side_chat| side_chat.start.as_ref())
            .flat_map(|start| &start.parent_messages);
        self.messages.iter().chain(parent)
    }

    fn captured_messages_mut(&mut self) -> impl Iterator<Item = &mut CapturedMessage> {
        let parent = self
            .side_chat
            .iter_mut()
            .filter_map(|side_chat| side_chat.start.as_mut())
            .flat_map(|start| &mut start.parent_messages);
        self.messages.iter_mut().chain(parent)
    }

    /// The capture record of this frozen capture (`agent_captures.manifest` and `context.json`):
    /// the same, with each captured message naming its version only. The text stays once, in the
    /// run's admission input; [`Self::restore_text`] gives it back.
    fn record(&self) -> Self {
        let mut record = self.clone();
        for message in record.captured_messages_mut() {
            message.body = String::new();
            message.excerpt_replies = Vec::new();
            message.viewer_contexts = Vec::new();
        }
        record.message_text_in_admission = true;
        record
    }

    /// Gives a capture record's messages their text from `text`; a record written before the
    /// text moved to the admission input holds it already and stays as it is.
    ///
    /// Errors: `RecoveryRequired` when `text` lacks a captured version.
    fn restore_text(&mut self, text: &MessageText) -> Result<(), WorkbenchError> {
        if !self.message_text_in_admission {
            return Ok(());
        }
        for message in self.captured_messages_mut() {
            let (body, replies, contexts) = text
                .0
                .get(&(message.id.clone(), message.version))
                .ok_or_else(|| {
                    WorkbenchError::RecoveryRequired(
                        "The run's admission lost the text of a captured message.".into(),
                    )
                })?;
            message.body.clone_from(body);
            message.excerpt_replies.clone_from(replies);
            message.viewer_contexts.clone_from(contexts);
        }
        self.message_text_in_admission = false;
        Ok(())
    }
}

/// The frozen capture of the latest run of `conversation_id` with a published capture, its
/// messages' text read back from the run's verified admission input when its record holds none;
/// `None` before any.
fn latest_capture(
    connection: &rusqlite::Connection,
    conversation_id: &str,
) -> Result<Option<Manifest>, WorkbenchError> {
    let latest: Option<(String, String)> = connection
        .query_row(
            &format!(
                "SELECT r.id,c.manifest FROM agent_runs r JOIN agent_captures c ON c.run_id=r.id
             WHERE r.conversation_id=?1 AND NOT {} ORDER BY r.ordinal DESC LIMIT 1",
                companion::COMPANION_RUN
            ),
            [conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((run_id, record)) = latest else {
        return Ok(None);
    };
    let mut manifest: Manifest = serde_json::from_str(&record)?;
    if manifest.message_text_in_admission {
        let admission = super::persistence::admission(connection, &run_id)?;
        manifest.restore_text(&MessageText::of(&admission.manifest))?;
    }
    Ok(Some(manifest))
}

/// Reads a request image only from this run's verified, immutable admission input. Capture
/// records omit message context; current message rows cannot establish historical authority.
pub(super) fn viewer_snapshot(
    connection: &rusqlite::Connection,
    run_id: &str,
    id: &str,
) -> Result<crate::plugins::ask_context::ViewerRequestContext, WorkbenchError> {
    let admission = super::persistence::admission(connection, run_id)?;
    admission.manifest.captured_messages()
        .flat_map(|message| &message.viewer_contexts)
        .find(|context| matches!(&context.snapshot, Some(crate::plugins::snapshots::ViewerSnapshot::Captured { snapshot_id, .. }) if snapshot_id == id))
        .cloned().ok_or_else(|| WorkbenchError::InvalidInput("This snapshot is not part of the current turn's viewer evidence.".into()))
}

impl CapturedMessage {
    /// Context payloads consume the same bounded capture room as authored text.
    fn capture_bytes(&self) -> Result<usize, WorkbenchError> {
        self.viewer_contexts
            .iter()
            .try_fold(self.body.len(), |total, context| {
                Ok(total + serde_json::to_vec(context)?.len())
            })
    }

    fn is_human(&self) -> bool {
        self.actor == crate::conversations::Actor::LocalHuman.to_stored()
    }

    /// Whether PeerSpec itself wrote the message (the removed look-again pass, SPEC-024
    /// REQ-185; stored messages keep their author).
    fn is_peer_spec(&self) -> bool {
        self.actor == crate::conversations::Actor::PeerSpec.to_stored()
    }

    /// Whether an agent wrote the message.
    fn is_agents(&self) -> bool {
        !self.is_human() && !self.is_peer_spec()
    }

    /// Whether the message is an answer of the owner's own agent, which its context already
    /// holds (SPEC-026 D8). An answer whose owner was not recorded is not, nor an answer of an
    /// ask beside the turn, which another context wrote, nor a message of PeerSpec.
    fn is_own_answer(&self) -> bool {
        !self.is_human()
            && !self.is_peer_spec()
            && self.author == Some(CapturedPerson::Owner)
            && !self.ask_answer
            && self.name.is_none()
    }
}

/// A person as a run's capture names them (SPEC-020 REQ-132.2): the person whose agent runs the
/// turn (this device's person), or another person of a shared specification by the name their
/// device presented.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum CapturedPerson {
    Owner,
    Other { name: String },
}

impl CapturedPerson {
    /// Maps the `people` columns `is_self, label` starting at `first`.
    fn from_row(row: &rusqlite::Row<'_>, first: usize) -> rusqlite::Result<Self> {
        Ok(if row.get::<_, bool>(first)? {
            Self::Owner
        } else {
            Self::Other {
                name: row.get(first + 1)?,
            }
        })
    }
}

/// PeerSpec as the author of a message or a request, as the agent reads it.
const PEER_SPEC_AUTHOR: &str = "PeerSpec (the app)";

/// A person as the agent reads them: the owner as "your user", by name when they chose one
/// (`owner_name`).
fn person_name(owner_name: Option<&str>, person: &CapturedPerson) -> String {
    match (person, owner_name) {
        (CapturedPerson::Owner, Some(name)) => format!("{name} (your user)"),
        (CapturedPerson::Owner, None) => "your user".into(),
        (CapturedPerson::Other { name }, _) => name.clone(),
    }
}

/// An agent as the agent reads it: the owner's is "you".
fn agent_name(owner: &CapturedPerson) -> String {
    match owner {
        CapturedPerson::Owner => "you".into(),
        CapturedPerson::Other { name } => format!("{name}'s agent"),
    }
}

/// Who wrote the message `reply` quotes, as the agent reads it.
fn source_author_name(owner_name: Option<&str>, reply: &CapturedExcerptReply) -> String {
    let Some(source) = &reply.source else {
        return "a message that was withdrawn".into();
    };
    if let Some(name) = &source.name {
        return name.clone();
    }
    if source.actor == crate::conversations::Actor::PeerSpec.to_stored() {
        PEER_SPEC_AUTHOR.into()
    } else if source.actor == crate::conversations::Actor::LocalHuman.to_stored() {
        person_name(owner_name, &source.author)
    } else {
        agent_name(&source.author)
    }
}

/// The excerpt replies of `message` as the agent reads them in a discussion entry: who wrote the
/// quoted message, the excerpt and the note.
fn excerpt_reply_entries(
    owner_name: Option<&str>,
    message: &CapturedMessage,
) -> Vec<serde_json::Value> {
    message
        .excerpt_replies
        .iter()
        .map(|reply| {
            serde_json::json!({
                "source_author": source_author_name(owner_name, reply),
                "excerpt": reply.excerpt,
                "note": reply.note,
            })
        })
        .collect()
}

/// An excerpt of a message by `author` with its note, as an agent reads it in its request.
pub(super) fn quote_of(author: &str, excerpt: &str, note: &str) -> String {
    format!(
        "Replying to an excerpt of {author}:\n{}",
        crate::conversations::excerpt_replies::quote(excerpt, note)
    )
}

/// The trigger message's text as its turn's request: each excerpt it replies to as a Markdown
/// quote, after who wrote it and followed by the note, then the message's text (SPEC-033).
fn request_text(owner_name: Option<&str>, trigger: &CapturedMessage) -> String {
    let mut text = String::new();
    for reply in &trigger.excerpt_replies {
        text.push_str(&quote_of(
            &source_author_name(owner_name, reply),
            &reply.excerpt,
            &reply.note,
        ));
    }
    text.push_str(&trigger.body);
    text
}

/// Who wrote `message` as the agent reads it.
fn author_name(owner_name: Option<&str>, message: &CapturedMessage) -> String {
    if let Some(name) = &message.name {
        return name.clone();
    }
    if message.is_peer_spec() {
        return PEER_SPEC_AUTHOR.into();
    }
    let Some(author) = &message.author else {
        return if message.is_human() {
            "a person (identity not recorded)".into()
        } else {
            "an agent (owner not recorded)".into()
        };
    };
    if message.is_human() {
        person_name(owner_name, author)
    } else {
        agent_name(author)
    }
}

/// The turn context's people line (SPEC-020 REQ-132.2): who `trigger` is from, whose agent it
/// addressed (`addressed_to`; `None`: the discussion) and who wrote in `messages`, in the order of
/// their first message. Older captures without identities do not identify any present person.
/// An automatic fix (`automatic_fix`, SPEC-031 §4a) is a turn of `trigger` whose request is Peer
/// Spec's, so it is from PeerSpec.
fn turn_people(
    owner_name: Option<&str>,
    addressed_to: Option<&CapturedPerson>,
    trigger: &CapturedMessage,
    messages: &[CapturedMessage],
    automatic_fix: bool,
) -> super::instructions::TurnPeople {
    let mut present: Vec<&CapturedPerson> = Vec::new();
    for author in messages
        .iter()
        .filter(|message| message.is_human())
        .filter_map(|message| message.author.as_ref())
    {
        if !present.contains(&author) {
            present.push(author);
        }
    }
    super::instructions::TurnPeople {
        from: if automatic_fix {
            PEER_SPEC_AUTHOR.into()
        } else {
            author_name(owner_name, trigger)
        },
        to: addressed_to.map_or_else(|| "the discussion".into(), agent_name),
        present: present
            .into_iter()
            .map(|person| person_name(owner_name, person))
            .collect(),
    }
}

/// The file in a run's capture that holds the repository instructions its turn sent in full.
const REPOSITORY_INSTRUCTIONS_FILE: &str = "repository-instructions.md";

/// The repository instructions one turn gave its agent (SPEC-020 decision 3), recorded in that
/// turn's `turn-context.json`. The context's continuity record keeps their digest, which the next
/// turn compares to send them in full only when they changed.
#[derive(Clone, Serialize, Deserialize)]
struct SentRepositoryInstructions {
    /// The repository-relative files whose text the instructions hold.
    files: Vec<String>,
    delivery: InstructionDelivery,
}

/// How a turn gave its agent the repository instructions.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum InstructionDelivery {
    /// In full, from [`REPOSITORY_INSTRUCTIONS_FILE`]: the context's first turn, or they changed.
    Full,
    /// As a reference to the files the context already holds unchanged.
    Reference,
}
/// Retains exact specification/discussion input and the live repository locator; repository bytes are not captured.
///
/// What one turn states besides the discussion and its own paths, decided against what its
/// context already holds (SPEC-026 D4, D7) and recorded in the turn's `turn-context.json`.
#[derive(Clone, Serialize, Deserialize)]
struct TurnDelivery {
    /// Only inline attachment data was available to the provider. Replay uses the same projection.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    inline_attachments_only: bool,
    /// How the turn gives the stable instructions.
    instructions: super::instructions::AgentInstructionsDelivery,
    /// Whether the turn states the copy, specification and repository paths.
    paths: bool,
    /// The web access the turn states; `None` when the context was told the same before.
    web: Option<bool>,
    /// Whether the turn sends the inline discussion's selected passage.
    inline_passage: bool,
    /// Whether the turn gives the review-comments note in full; otherwise only the turn's
    /// snapshot path.
    review_note: bool,
    /// Whether the turn sends the triggering message's design request (SPEC-024 design §9),
    /// without the message's pictures.
    #[serde(default)]
    design_request: bool,
    /// Whether the turn sends the design message's pictures: with its request, or alone on a
    /// turn whose context holds the request.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    design_pictures: bool,
    /// Whether the turn sends the design guide's rules (REQ-187.2). Every turn of a design
    /// request sends the guide's instruction.
    #[serde(default)]
    design_guide: bool,
    /// Whether the turn sends the design guide's canvas format.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    canvas_format: bool,
    /// Whether the turn automatically gave design pictures as image input. Retained for frozen
    /// delivery records; new turns leave this false and list the pictures for optional viewing.
    #[serde(default)]
    design_pictures_as_images: bool,
    /// Whether the turn sends the extensions' agent notes (`peerspec_extensions`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    extensions: bool,
    /// Whether the turn sends the project discussion's context (`peerspec_project`): when its
    /// text differs from what the context holds.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    project: bool,
    /// Whether the turn sends the note about the discussion's other agent
    /// (`peerspec_companion`): when its text differs from what the context holds.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    companion: bool,
    /// How the side chat's context started in this turn (SPEC-033 REQ-255.7), on a turn that
    /// started one: it sends the preamble, and the parent's messages on a transcript start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    side_chat_start: Option<SideChatStart>,
    /// How many earlier readable messages the context does not get because they do not fit the
    /// turn's limits ([`OmittedMessages`]), the parent's on a side chat's transcript start
    /// included.
    #[serde(default, skip_serializing_if = "is_zero")]
    omitted_messages: usize,
}

/// A project discussion's run (SPEC-014 §4.3) has no specification: `specification_id` is `None`,
/// `project` freezes the project, and `sources` stays empty.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Manifest {
    #[serde(default)]
    specification_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project: Option<ProjectCapture>,
    conversation_id: String,
    message_version: i64,
    sources: Vec<Source>,
    /// The newest readable messages that fit the turn's limits, the triggering message always
    /// among them.
    messages: Vec<CapturedMessage>,
    /// The readable messages older than `messages`, left out by the turn's limits.
    #[serde(default, skip_serializing_if = "OmittedMessages::is_empty")]
    omitted_messages: OmittedMessages,
    /// Set only in a capture record (`agent_captures.manifest`, the capture's `context.json`):
    /// its messages name their versions without their text, which the run's admission input
    /// keeps ([`MessageText`]). Older records hold the text themselves.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    message_text_in_admission: bool,
    inline_evidence: Option<String>,
    /// The triggering message's design request (SPEC-024 design §9), frozen at admission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    design_request: Option<crate::design::request_context::DesignRequestContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repository: Option<RepositoryContext>,
    proposal_id: String,
    prior_proposals: Vec<crate::review::ProposalSummary>,
    prior_proposals_omitted: i64,
    selected_refinement_proposal_id: Option<String>,
    selected_refinement: Option<CapturedRefinement>,
    /// An implicit follow-up to a job awaiting review keeps its changes in review. It does
    /// not explicitly select the proposal, so a later rejection still takes effect.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pending_review_revision: bool,
    action: AgentAction,
    /// The discussion's access, read at admission and kept for the whole run (SPEC-035 D1).
    /// Older captures have none and read [`Self::legacy_automatic_approval`] instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    access: Option<CapturedAccess>,
    /// The automatic approval of a capture admitted before Access (SPEC-035 D4): `true` reads as
    /// asking with specification changes applied directly. A new capture never sets it; a
    /// re-encoded old one keeps it.
    #[serde(
        rename = "automatically_apply_edits",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    legacy_automatic_approval: bool,
    /// The turn answers another person's request: its triggering message is theirs, or the
    /// owner's message posting their request (`messages.requested_by`). `access` is capped
    /// already; the discussion's allowed commands do not apply to it either. Older captures have
    /// none and read as the owner's own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    another_persons_request: bool,
    #[serde(default)]
    editing_generation: i64,
    #[serde(default)]
    worker_options: Option<super::scheduling::EditingOptions>,
    /// The automatic fix this turn makes (SPEC-031 §4a); its prompt is `rendered_prompt`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    correction: Option<super::corrections::CorrectionEvidence>,
    #[serde(default)]
    compact_worker_context: bool,
    #[serde(default)]
    worker_checkpoint: Vec<serde_json::Value>,
    #[serde(default)]
    delegated_jobs: Vec<serde_json::Value>,
    #[serde(default)]
    submitted_instruction: Option<String>,
    /// Only an explicit queued-instruction edit grants human provenance to a replacement of an
    /// app-authored trigger. Older captures default to false; copying a trigger at queue admission
    /// never grants that authority. The flag does not change the immutable transcript's authorship.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    instruction_revised_by_user: bool,
    /// Explicit prior human revisions, limited to message versions this capture may read. Older
    /// captures have none and retain their original transcript meaning.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    instruction_revisions: Vec<InstructionRevision>,
    #[serde(default)]
    intervening_source_operations: Vec<serde_json::Value>,
    /// New ordered sessions may refresh their originating transcript at explicit dispatch.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    queued_session_context: bool,
    /// The discussion's title was still provisional at admission (SPEC-026 D16).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    provisional_title: bool,
    /// The turn acts on its triggering message again ([`AdmissionContext::repeating`]): the
    /// message is sent among the turn's messages even when its context already received it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    repeats_request: bool,
    /// Exact prerequisite argument distinguishes immutable retries from inherited logical links.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    requested_queue_dependency: Option<String>,
    /// The rendered prompt: set when the capture is built from [`Self::prompt_input`], or fixed
    /// text (an automatic fix) and older admissions' text frozen at admission; older captures with
    /// neither send the triggering message unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rendered_prompt: Option<String>,
    /// The person's instructions and the request they go ahead of, frozen at admission and
    /// rendered when the capture is built.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prompt_input: Option<PromptInput>,
    /// Only the index identity is model-visible here; other thread bodies stay in lookup files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    review_comments: Option<review_comments::Lookup>,
    /// Exact provider skill identities; copied packages retain the selection's evidence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    skill_inputs: Vec<serde_json::Value>,
    /// The `#` references of the triggering message with their targets' text when the capture was
    /// built (SPEC-018 REQ-121.3), within the reference capture limits; older captures have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    references: Vec<crate::spec_references::CapturedReference>,
    /// The workspace the run holds and what happened to it since the context's previous turn
    /// (SPEC-016 DD-07, A7); `turn-context.json` carries it to the agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<WorkspaceContext>,
    /// An in-place turn's start (SPEC-035 D5): the snapshot's folder identity and what it left
    /// out; `sources` are the snapshot's files. The turn works in the real specification folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    in_place: Option<super::in_place::InPlaceStart>,
    /// The owner's collaboration name, frozen at admission; absent until they choose one.
    owner_name: Option<String>,
    /// Whose agent the triggering message addressed, frozen at admission; `None` when it
    /// addressed no agent.
    addressed_to: Option<CapturedPerson>,
    /// Only in a turn's `turn-context.json`: who the triggering message is from and to and who
    /// wrote in the discussion, worded from the whole capture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    people: Option<super::instructions::TurnPeople>,
    /// Only in a turn's `turn-context.json`: the repository instructions that turn gave its
    /// agent. `None` for a turn without a workspace or without instruction files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repository_instructions: Option<SentRepositoryInstructions>,
    /// Only in a turn's `turn-context.json`: what else the turn states.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    delivery: Option<TurnDelivery>,
    /// Only in a turn's `turn-context.json`: the attached files the turn copied into the
    /// capture's `attachments/` folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    turn_files: Vec<attachments::TurnFile>,
    /// A side chat's part of the turn (SPEC-033 REQ-255); absent in any other discussion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    side_chat: Option<SideChatCapture>,
    /// Set on the turn that starts a forked discussion's context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fork: Option<ForkCapture>,
    /// What the turn is for, when a second agent has to do with it.
    #[serde(default, skip_serializing_if = "Purpose::is_ordinary")]
    purpose: Purpose,
    /// What the turn's agent is told about the other agent of the discussion, frozen at
    /// admission; `None` in a discussion with one agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    companion_note: Option<String>,
    /// The context held the message of an automatic turn when it was admitted, so the prompt only
    /// refers to it. A session that then has to start anew receives it with the other messages.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    trigger_held: bool,
}
/// The context's workspace a run holds, as its frozen context records it (SPEC-016 A7).
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct WorkspaceContext {
    /// The workspace's specification folder: the turn's working directory.
    pub path: PathBuf,
    /// The record's notes since the previous turn, then the synchronization's own.
    #[serde(default)]
    pub notes: Vec<super::workspace::WorkspaceNote>,
    /// The live files the synchronization made the copy equal to (the record's base), frozen as
    /// the manifest's `sources`; not repeated in the manifest's `workspace` entry.
    #[serde(skip)]
    pub base: Vec<crate::review::SourceEntry>,
}
/// The real specification folder an in-place turn works in (canonical, as the provider is given
/// it) and the snapshot taken before it (SPEC-035 D5).
pub(super) struct InPlaceTurnStart {
    pub path: PathBuf,
    pub snapshot: super::in_place::Snapshot,
}
/// The person's instructions and the request they go ahead of (SPEC-035 D11), frozen at
/// admission so a later change of the instructions never alters a queued or retried turn. An
/// earlier capture stored a `template` instead; it reads as no instructions.
#[derive(Clone, Serialize, Deserialize)]
struct PromptInput {
    #[serde(default)]
    instructions: String,
    request: String,
}

impl PromptInput {
    fn freeze(instructions: &str, request: &str) -> Self {
        Self {
            instructions: instructions.to_owned(),
            request: request.to_owned(),
        }
    }

    /// The message as the agent gets it.
    fn render(&self) -> String {
        super::prompts::prepend(&self.instructions, &self.request)
    }
}

/// The project a project discussion's run belongs to, frozen at admission (SPEC-014 §4.3). The
/// capture copies no source; new turns change only the selected registered project.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct ProjectCapture {
    project_id: String,
    project_identity: String,
    /// Direct project authority frozen at admission. Missing in historical creation captures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) write_directory: Option<PathBuf>,
    /// The project's label at admission, named in the run's scope context.
    label: String,
    /// Configured specification roots at admission (project-relative), in configuration order.
    roots: Vec<String>,
    /// Exact Pending version visible at admission; build copies its object bytes separately.
    #[serde(default)]
    pending_creation: Option<crate::review::creation::CreationProposal>,
}

/// Selected historical source stays separate from the fresh source used as a replacement base.
#[derive(Clone, Serialize, Deserialize)]
struct CapturedRefinement {
    summary: crate::review::ProposalSummary,
    files: Vec<RefinementFile>,
}
/// Before/after paths are relative to the capture and retain the exact historical bytes and
/// digests; an `Added` file has no before side and a `Deleted` file no after side.
#[derive(Clone, Serialize, Deserialize)]
struct RefinementFile {
    relative_path: String,
    kind: crate::review::EntryKind,
    before_path: Option<String>,
    after_path: Option<String>,
    before_revision: Option<String>,
    after_revision: Option<String>,
}

/// Owned admission authority is durable before source work. New ordered sessions authorize
/// bounded transcript refresh at dispatch; legacy input and provider/approval settings stay frozen.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct FrozenInput {
    manifest: Manifest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    submitted_at: Option<String>,
    pub configuration: AgentConfiguration,
    source_path: String,
    source_identity: String,
    refinement: Option<crate::review::RefinementEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    review_comments: Option<review_comments::Snapshot>,
}
/// What a run's later steps read of its frozen capture: the action, the refined proposal and the
/// access, with what decides whether its change is applied without review.
#[derive(Deserialize)]
pub(super) struct CaptureIdentity {
    pub selected_refinement_proposal_id: Option<String>,
    #[serde(default)]
    pending_review_revision: bool,
    pub action: AgentAction,
    #[serde(default)]
    pub purpose: Purpose,
    #[serde(default)]
    access: Option<CapturedAccess>,
    #[serde(rename = "automatically_apply_edits", default)]
    legacy_automatic_approval: bool,
    /// Present in a project discussion's capture, whose changes are never applied automatically.
    #[serde(default)]
    project: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    design_request: Option<CapturedDesignAction>,
}

/// The action of a capture's design request, the only part [`CaptureIdentity`] reads.
#[derive(Deserialize)]
struct CapturedDesignAction {
    action: crate::design::requests::DesignAction,
}

/// Authority frozen at admission. Re-encoding a queued historical request preserves its
/// original grant when dispatch refreshes the context and publishes the capture.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(untagged)]
enum CapturedAccess {
    Current {
        mode: super::AgentMode,
        #[serde(skip_serializing_if = "Option::is_none")]
        specification_changes: Option<CapturedWritePolicy>,
    },
    Level(super::LegacyAccessLevel),
}

/// Historical write authority, never offered or persisted by a new turn.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CapturedWritePolicy {
    Review,
    ApplyDirectly,
}

impl CapturedAccess {
    fn permissions(&self) -> Access {
        match self {
            Self::Current { mode, .. } => Access::new(*mode),
            Self::Level(level) => level.into_access(),
        }
    }

    fn applies_copy(&self) -> bool {
        match self {
            Self::Current {
                mode: super::AgentMode::FullAccess,
                ..
            } => true,
            Self::Current {
                specification_changes,
                ..
            } => !matches!(specification_changes, Some(CapturedWritePolicy::Review)),
            Self::Level(level) => !matches!(level, super::LegacyAccessLevel::ReviewChanges),
        }
    }
}

impl CaptureIdentity {
    /// The access the run was admitted with.
    pub fn access(&self) -> Access {
        legacy_access(self.access.as_ref(), self.legacy_automatic_approval)
    }

    /// Whether the copy's change of the run is applied when its turn ends, without review
    /// (SPEC-035 D1): a specification's Request edit turn that worked in a copy although its
    /// access edits in place, which an editing worker's turn and a joined specification's turn do
    /// (an in-place turn has no copy and publishes no proposal from one); a guest replica's
    /// change is then sent to its host (a shared copy in the person's checkout takes no edit turn:
    /// its admission refuses it). Variations hold three alternatives of which the
    /// person keeps one (SPEC-024 REQ-230.4): applied as written, all three would land in the
    /// design, so they always wait for Keep this. A project discussion's turn is never applied
    /// automatically (SPEC-014 DD-09).
    pub fn applies_edits_automatically(&self) -> bool {
        self.action.intent == AgentActionIntent::RequestEdit
            && self.project.is_none()
            && !self.requires_review_copy()
    }

    /// Refinements start from the selected proposal's checked entries, including rejected
    /// entries. Variations and turns admitted under a historical review policy also require
    /// an explicit decision.
    fn requires_review_copy(&self) -> bool {
        !self
            .access
            .as_ref()
            .map_or(self.legacy_automatic_approval, CapturedAccess::applies_copy)
            || self.selected_refinement_proposal_id.is_some()
            || self.pending_review_revision
            || self.design_request.as_ref().is_some_and(|request| {
                request.action == crate::design::requests::DesignAction::Variations
            })
    }
}

/// The access of a capture that froze `access`, or, when it was admitted before Access, its
/// automatic approval (`legacy_automatic_approval`) as asking with specification changes applied
/// directly.
fn legacy_access(access: Option<&CapturedAccess>, legacy_automatic_approval: bool) -> Access {
    if legacy_automatic_approval {
        Access::new(super::AgentMode::Ask)
    } else {
        access.map_or(
            Access::new(super::AgentMode::Ask),
            CapturedAccess::permissions,
        )
    }
}
impl FrozenInput {
    /// Reasserts the phone boundary when dispatching a retained queued input. The original
    /// capture may predate the phone policy, but its posted trigger receipt remains authoritative.
    /// Preserve the historical specification write policy while capping provider permissions at
    /// Ask so direct edits retain their existing acceptance boundary.
    pub(super) fn force_phone_approval(&mut self) {
        let specification_changes = match self.manifest.access {
            Some(CapturedAccess::Current {
                specification_changes,
                ..
            }) => specification_changes,
            Some(CapturedAccess::Level(super::LegacyAccessLevel::ReviewChanges)) => {
                Some(CapturedWritePolicy::Review)
            }
            Some(CapturedAccess::Level(_)) | None => None,
        };
        self.manifest.access = Some(CapturedAccess::Current {
            mode: super::AgentMode::Ask,
            specification_changes,
        });
        self.manifest.legacy_automatic_approval = false;
    }

    /// The chat and authorship authority for a visual tool of this frozen turn.
    /// Never derives scope from the tool arguments or a current mutable discussion.
    pub(super) fn visual_tool_context(
        &self,
        specification_id: Option<&str>,
    ) -> Result<(&str, bool), WorkbenchError> {
        if self.manifest.specification_id.as_deref() != specification_id {
            return Err(WorkbenchError::InvalidInput(
                "The visual tool belongs to another specification.".into(),
            ));
        }
        Ok((
            &self.manifest.conversation_id,
            self.manifest.another_persons_request,
        ))
    }

    /// Finds a request picture by its admitted identity, refusing generic attachments and
    /// pictures from another message or run even when their object is stored on this device.
    pub(super) fn request_picture(
        &self,
        specification_id: &str,
        attachment_id: &str,
    ) -> Result<
        (
            crate::design::request_context::PictureContext,
            crate::attachments::Attachment,
        ),
        WorkbenchError,
    > {
        self.visual_tool_context(Some(specification_id))?;
        let picture = self
            .manifest
            .design_request
            .as_ref()
            .and_then(|request| {
                request.pictures.iter().find(|picture| {
                    picture.attachment_id == attachment_id
                        && picture.role == crate::design::request_context::PictureRole::Request
                })
            })
            .ok_or_else(|| {
                WorkbenchError::InvalidInput(
                    "That picture is not part of this turn's design request.".into(),
                )
            })?;
        let attachment = self
            .manifest
            .trigger_message()
            .and_then(|message| {
                message
                    .attachments
                    .iter()
                    .find(|attachment| attachment.id == attachment_id)
            })
            .ok_or_else(|| {
                WorkbenchError::RecoveryRequired(
                    "The admitted design picture has no attachment.".into(),
                )
            })?;
        Ok((picture.clone(), attachment.clone()))
    }

    pub(super) fn requests_edit(&self) -> bool {
        self.manifest.action.intent == AgentActionIntent::RequestEdit
    }

    /// The viewport of the design request the turn acts on, as (width, height); `None` for a turn
    /// on any other message. The default size of the agent's looks (SPEC-035 D7).
    pub(super) fn design_viewport(&self) -> Option<(u32, u32)> {
        self.manifest
            .design_request
            .as_ref()
            .map(|request| (request.viewport.width, request.viewport.height))
    }

    /// Whether a specification discussion's turn edits the real specification folder (SPEC-035
    /// D5): a turn on this device's own specification edits in place unless its result requires
    /// review (a variation or a pending or explicitly selected proposal revision). A joined specification
    /// ([`crate::collaboration::replica::is_joined`]) is its host's: the turn works in a copy whose
    /// change is applied when the turn ends ([`CaptureIdentity::applies_edits_automatically`]),
    /// which sends a guest replica's change to the host; a shared copy in the person's checkout
    /// is read only and takes no edit turn at all (its admission refuses it). The caller decides for its own context too: an editing worker
    /// always has a copy.
    pub(super) fn edits_in_place(
        &self,
        connection: &rusqlite::Connection,
    ) -> Result<bool, WorkbenchError> {
        let identity = self.manifest.identity();
        let Some(specification_id) = &self.manifest.specification_id else {
            return Ok(false);
        };
        Ok(self.manifest.project.is_none()
            && !identity.requires_review_copy()
            && !crate::collaboration::replica::is_joined(connection, specification_id)?)
    }

    /// What the turn is for.
    pub(super) fn purpose(&self) -> Purpose {
        self.manifest.purpose
    }

    /// Whether the turn has to do with the second agent, so it only reads.
    pub(super) fn reads_only(&self) -> bool {
        !self.manifest.purpose.is_ordinary()
    }

    /// In a project discussion, the Pending creation proposal this admission froze (`None`
    /// inside when there is none); `None` in a specification discussion.
    pub(super) fn project_pending_creation(
        &self,
    ) -> Option<Option<&crate::review::creation::CreationProposal>> {
        self.manifest
            .project
            .as_ref()
            .filter(|project| project.write_directory.is_none())
            .map(|project| project.pending_creation.as_ref())
    }

    /// The canonical root of the repository (or project) the admission resolved, if any.
    pub(super) fn repository_root(&self) -> Option<&std::path::Path> {
        self.manifest
            .repository
            .as_ref()
            .map(|repository| repository.root.as_path())
    }

    /// The live specification `specification_id` as this admission froze it: the folder its
    /// workspace copies, refused by identity if it was replaced since (SPEC-016 DD-02).
    pub(super) fn specification_root(
        &self,
        specification_id: &str,
    ) -> super::workspace::SpecificationRoot {
        super::workspace::SpecificationRoot {
            specification_id: specification_id.into(),
            path: PathBuf::from(&self.source_path),
            identity: self.source_identity.clone(),
        }
    }

    /// The entries of the proposal this turn refines (REQ-102.9), which its preparation applies
    /// into the workspace: the admission's selected proposal.
    pub(super) fn refinement_entries(&self) -> Option<super::workspace::PendingEntries> {
        self.refinement
            .as_ref()
            .map(|refinement| super::workspace::PendingEntries {
                proposal_id: refinement.summary.proposal_id.clone(),
                entries: refinement
                    .files
                    .iter()
                    .map(|file| crate::review::Entry {
                        relative_path: file.relative_path.clone(),
                        kind: file.kind,
                        before_digest: file.before_revision.clone(),
                        after_digest: file.after_revision.clone(),
                    })
                    .collect(),
            })
    }

    /// Makes this admission an automatic fix when `correction` is set (SPEC-031 §4a): the turn
    /// is still the person's trigger message's, but the agent gets the correction's prompt
    /// instead of that message, and the capture keeps its evidence.
    pub(super) fn correct(&mut self, correction: Option<super::corrections::Correction>) {
        let Some(correction) = correction else {
            return;
        };
        self.manifest.prompt_input = None;
        self.manifest.rendered_prompt = Some(correction.prompt);
        self.manifest.correction = Some(correction.evidence);
    }

    /// The automatic fix this admission makes, for its run's snapshot. Read from the frozen
    /// input, so a queued fix still names it when it is dispatched.
    pub(super) fn correction(&self) -> Option<super::RunCorrection> {
        self.manifest
            .correction
            .as_ref()
            .map(|correction| correction.run)
    }

    /// The saved source change for an automatic correction, for revalidation at dispatch.
    pub(super) fn correction_target(&self) -> Option<&str> {
        self.manifest
            .correction
            .as_ref()
            .map(|correction| correction.proposal_id.as_str())
    }

    pub(super) fn worker_context_action(
        &mut self,
        action: Option<&str>,
    ) -> Result<(), WorkbenchError> {
        match action {
            Some("Fresh") => {
                if let Some(options) = &mut self.manifest.worker_options {
                    options.fresh_context = true;
                }
            }
            Some("Compact") => self.manifest.compact_worker_context = true,
            None => {}
            Some(_) => {
                return Err(WorkbenchError::InvalidInput(
                    "Unknown worker context action.".into(),
                ));
            }
        };
        Ok(())
    }
    /// Refreshes only explicitly authorized session context; authority/settings remain immutable.
    pub(super) fn refresh_queued_session(
        &mut self,
        state: &WriterSection<'_>,
    ) -> Result<(), WorkbenchError> {
        if !self.manifest.queued_session_context {
            return Ok(());
        }
        let conversation = crate::conversations::required_conversation(
            &state.store.connection,
            &self.manifest.conversation_id,
        )?;
        crate::conversations::deletion::require_live(&state.store.connection, &conversation.id)?;
        let trigger = self.manifest.trigger_message().cloned().ok_or_else(|| {
            WorkbenchError::RecoveryRequired(
                "Queued session lost its admitted triggering message version.".into(),
            )
        })?;
        let received = context_receipts(&state.store.connection, OPEN_CONTEXT, &conversation.id)?;
        let mut window = capture_messages(
            &state.store.connection,
            &conversation.id,
            &self.manifest.action.trigger_message_id,
            &received,
            CaptureRoom::TURN,
        )?;
        if !window
            .messages
            .iter()
            .any(|m| m.id == trigger.id && m.version == trigger.version)
        {
            // The admitted version is no longer the current one: it takes the room of the oldest
            // captured messages it needs.
            let mut room = CaptureRoom::TURN.after(&window.messages)?;
            while !room.take(trigger.capture_bytes()?) {
                if window.messages.is_empty() {
                    return Err(WorkbenchError::InvalidInput(
                        "The queued message exceeds what one turn can capture.".into(),
                    ));
                }
                let oldest = window.messages.remove(0);
                room.release(&oldest)?;
                window.omitted.add(&(oldest.id, oldest.version), &received);
            }
            window.messages.push(trigger);
        }
        self.manifest.message_version = conversation.message_version;
        self.manifest.instruction_revisions =
            instruction_revisions(&state.store.connection, &conversation.id, &window.messages)?;
        self.manifest.messages = window.messages;
        self.manifest.omitted_messages = window.omitted;
        Ok(())
    }
    pub(super) fn dispatch_generation(&mut self, generation: i64) {
        self.manifest.editing_generation = generation;
    }
    /// Freezes a Single worker job's model and effort at dispatch (REQ-054.2): the
    /// specification's worker override, when set, replaces the choice resolved at admission.
    pub(super) fn apply_worker_selection(&mut self, options: &super::scheduling::EditingOptions) {
        if let (Some(model), Some(reasoning)) = (&options.worker_model, &options.worker_reasoning) {
            self.configuration.model.clone_from(model);
            self.configuration.reasoning_effort.clone_from(reasoning);
        }
    }
    pub(super) fn include_worker_checkpoint(&mut self, checkpoint: Vec<serde_json::Value>) {
        self.manifest.worker_checkpoint = checkpoint;
    }
    /// Selects worker execution after a mode switch without replacing admitted edit authority.
    pub(super) fn use_worker_context(&mut self) {
        if let Some(options) = &mut self.manifest.worker_options {
            options.default_mode = super::scheduling::EditingMode::SingleWorker;
        }
        self.manifest.prior_proposals.clear();
        self.manifest.prior_proposals_omitted = 0;
        self.review_comments = None;
    }
    pub(super) fn revise_instruction(
        &mut self,
        instruction: &str,
        store: &crate::storage::Store,
    ) -> Result<(), WorkbenchError> {
        if instruction.trim().is_empty() || instruction.len() > 256 * 1024 {
            return Err(WorkbenchError::InvalidInput(
                "Queued instructions require text within 256 KiB.".into(),
            ));
        }
        if self.manifest.repository.is_none() {
            return Err(WorkbenchError::RecoveryRequired(
                "Queued input has no verified repository locator.".into(),
            ));
        }
        let instructions = super::prompts::load(&store.directory)?;
        self.manifest.prompt_input = Some(PromptInput::freeze(&instructions, instruction));
        self.manifest.rendered_prompt = None;
        // The person's own instruction replaces an automatic fix's request.
        self.manifest.correction = None;
        self.submitted_at = Some(store.connection.query_row(
            "SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')",
            [],
            |row| row.get(0),
        )?);
        self.manifest.submitted_instruction = Some(instruction.into());
        self.manifest.instruction_revised_by_user = true;
        self.manifest.proposal_id = uuid::Uuid::new_v4().to_string();
        Ok(())
    }
    /// The message that started this turn.
    pub(super) fn trigger_message_id(&self) -> &str {
        &self.manifest.action.trigger_message_id
    }

    /// Older admissions use the exact triggering message time. A deleted discussion, or a
    /// trigger the person took back to edit (`trigger_taken_back`), may have legitimately
    /// removed that version; its retained activity then has no recorded time.
    pub(super) fn submitted_at(
        &self,
        store: &crate::storage::Store,
        trigger_taken_back: bool,
    ) -> Result<Option<String>, WorkbenchError> {
        if let Some(time) = &self.submitted_at {
            return Ok(Some(time.clone()));
        }
        let recorded_at = store
            .connection
            .query_row(
                "SELECT recorded_at FROM message_versions WHERE message_id=?1 AND version=?2",
                params![
                    self.manifest.action.trigger_message_id,
                    self.manifest.action.trigger_message_version
                ],
                |row| row.get(0),
            )
            .optional()?;
        if recorded_at.is_some() || trigger_taken_back {
            return Ok(recorded_at);
        }
        let deleted: bool = store.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=?1)",
            [&self.manifest.conversation_id],
            |row| row.get(0),
        )?;
        if deleted {
            return Ok(None);
        }
        Err(WorkbenchError::RecoveryRequired(
            "The retained agent request has no recorded submission time or triggering message version.".into(),
        ))
    }

    pub(super) fn instruction(&self) -> Result<&str, WorkbenchError> {
        if let Some(instruction) = &self.manifest.submitted_instruction {
            return Ok(instruction);
        }
        self.manifest
            .messages
            .iter()
            .find(|m| m.id == self.manifest.action.trigger_message_id)
            .map(|m| m.body.as_str())
            .ok_or_else(|| {
                WorkbenchError::RecoveryRequired(
                    "Queued input lost its triggering instruction.".into(),
                )
            })
    }
    pub(super) fn fresh_worker_context(&self) -> bool {
        self.manifest
            .worker_options
            .as_ref()
            .is_some_and(|o| o.fresh_context)
    }
    pub(super) fn require_revision_review(&mut self) {
        self.manifest.pending_review_revision = true;
    }

    pub(super) fn queue_dependency(&mut self, requested: Option<&str>) {
        self.manifest.requested_queue_dependency = requested.map(str::to_owned);
    }
    pub(super) fn matches_queue_dependency(
        &self,
        requested: Option<&str>,
        legacy: Option<&str>,
    ) -> bool {
        if self.manifest.queued_session_context {
            self.manifest.requested_queue_dependency.as_deref() == requested
        } else {
            legacy == requested
        }
    }
    pub(super) fn prepare_queued(
        &mut self,
        mode: super::scheduling::EditingMode,
        mut options: super::scheduling::EditingOptions,
    ) -> Result<(), WorkbenchError> {
        self.manifest.queued_session_context = true;
        self.manifest.submitted_instruction = Some(self.instruction()?.to_owned());
        if mode == super::scheduling::EditingMode::SingleWorker {
            options.default_mode = mode;
            self.manifest.prior_proposals.clear();
            self.manifest.prior_proposals_omitted = 0;
            self.review_comments = None;
        }
        self.manifest.worker_options = Some(options);
        Ok(())
    }
    /// Adds a side chat's part to this input at admission (SPEC-033 REQ-255), replacing any a
    /// queued input carried: the parent's `parent_workspace`, and on a turn that starts the side
    /// chat's context its decided `start` with the parent's title, the excerpt, the parent
    /// message's author and the parent's messages the owner may read (with their excerpt
    /// replies), read now on `connection`: the newest that fit the room the side chat's own
    /// messages leave within the turn's limits. A planned fork also keeps what the parent's
    /// context has received, which the forked session holds already.
    pub(super) fn attach_side_chat(
        &mut self,
        connection: &rusqlite::Connection,
        link: &crate::conversations::side_chats::SideChatParent,
        parent_workspace: Option<PathBuf>,
        start: Option<SideChatStart>,
    ) -> Result<(), WorkbenchError> {
        let start = start
            .map(|start| -> Result<SideChatContextStart, WorkbenchError> {
                // No trigger of the parent's: only the owner's rules decide what it may read. The
                // side chat's new context has received none of them.
                let parent = capture_messages(
                    connection,
                    &link.conversation_id,
                    "",
                    &HashSet::new(),
                    CaptureRoom::TURN.after(&self.manifest.messages)?,
                )?;
                let parent_delivered = match &start {
                    SideChatStart::Fork(SessionFork {
                        parent_thread_id, ..
                    }) => connection
                        .query_row(
                            "SELECT c.delivered FROM agent_contexts a
                             JOIN agent_continuity c ON c.context_id=a.context_id
                             WHERE a.conversation_id=?1 AND a.closed_reason IS NULL
                               AND c.provider_thread_id=?2",
                            params![link.conversation_id, parent_thread_id],
                            |row| row.get::<_, Option<String>>(0),
                        )
                        .optional()?
                        .flatten()
                        .map(|delivered| serde_json::from_str(&delivered))
                        .transpose()?,
                    SideChatStart::Transcript { .. } => None,
                };
                let author = connection
                    .query_row(
                        "SELECT v.actor,p.is_self,p.label,m.companion_id FROM messages m
                         JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
                         JOIN people p ON p.id=v.person_id WHERE m.id=?1",
                        [&link.message_id],
                        |row| {
                            let actor: String = row.get(0)?;
                            let second: Option<String> = row.get(3)?;
                            Ok(CapturedMessage {
                                id: link.message_id.clone(),
                                version: 0,
                                name: companion::wrote(second.as_deref(), &actor)
                                    .then(|| companion::name(&actor)),
                                to: None,
                                companion_id: second,
                                actor,
                                body: String::new(),
                                author: Some(CapturedPerson::from_row(row, 1)?),
                                attachments: Vec::new(),
                                excerpt_replies: Vec::new(),
                                viewer_contexts: Vec::new(),
                                ask_answer: false,
                            })
                        },
                    )
                    .optional()?;
                Ok(SideChatContextStart {
                    start,
                    parent_title: link.parent_title.clone(),
                    excerpt: link.excerpt.clone(),
                    parent_message_author: author.map_or_else(
                        || "someone (the message was removed)".into(),
                        |message| author_name(self.manifest.owner_name.as_deref(), &message),
                    ),
                    parent_messages: parent.messages,
                    parent_messages_omitted: parent.omitted.total,
                    parent_delivered,
                })
            })
            .transpose()?;
        self.manifest.side_chat = Some(SideChatCapture {
            parent_workspace,
            start,
        });
        Ok(())
    }

    /// Adds a fork's part to the input of the turn that starts its context: the copies a forked
    /// session holds, and those it is `missing`.
    pub(super) fn attach_fork(
        &mut self,
        start: SideChatStart,
        held: HashSet<String>,
        missing: &HashSet<String>,
        source_workspace: Option<PathBuf>,
    ) {
        let messages = &self.manifest.messages;
        let sent = messages.iter().filter(|m| missing.contains(&m.id)).count();
        // Never more than what did not fit: a copy the agent may not read is not counted.
        let omitted = (missing.len() - sent).min(self.manifest.omitted_messages.total);
        self.manifest.fork = Some(ForkCapture {
            start,
            held,
            omitted,
            source_workspace,
        });
    }

    /// Removes the plan of a fork and returns whether there was one.
    pub(super) fn detach_fork(&mut self) -> bool {
        self.manifest.fork.take().is_some()
    }

    pub fn identity(&self) -> CaptureIdentity {
        self.manifest.identity()
    }
}
pub(super) fn identity(
    state: &WriterSection<'_>,
    run: &super::AgentRun,
) -> Result<CaptureIdentity, WorkbenchError> {
    stored_identity(&state.store.connection, run)
}

/// [`identity`] read through `connection` (the caller's transaction or a read connection).
pub(super) fn stored_identity(
    connection: &rusqlite::Connection,
    run: &super::AgentRun,
) -> Result<CaptureIdentity, WorkbenchError> {
    if run.capture == AgentCaptureState::Pending {
        return Ok(super::persistence::admission(connection, &run.run_id)?.identity());
    }
    let (manifest, digest) = connection.query_row(
        "SELECT manifest,digest FROM agent_captures WHERE run_id=?1",
        [&run.run_id],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    if files::digest(manifest.as_bytes()) != digest || digest != run.capture.digest()? {
        return Err(WorkbenchError::RecoveryRequired(
            "The retained Ask capture failed verification.".into(),
        ));
    }
    Ok(serde_json::from_str(&manifest)?)
}

/// The folder and the snapshot an in-place run's capture froze (its `in_place` start and its
/// `sources`), so its turn change can be recorded after a restart interrupted the turn; `None`
/// for a run without a capture or whose turn worked in a copy.
///
/// Errors: an unreadable capture or admission.
pub(super) fn in_place_baseline(
    connection: &rusqlite::Connection,
    run_id: &str,
) -> Result<
    Option<(
        super::workspace::SpecificationRoot,
        super::in_place::Snapshot,
    )>,
    WorkbenchError,
> {
    let manifest: Option<String> = connection
        .query_row(
            "SELECT manifest FROM agent_captures WHERE run_id=?1",
            [run_id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(manifest) = manifest else {
        return Ok(None);
    };
    let manifest: Manifest = serde_json::from_str(&manifest)?;
    let (Some(start), Some(specification_id)) = (manifest.in_place, manifest.specification_id)
    else {
        return Ok(None);
    };
    let root =
        super::persistence::admission(connection, run_id)?.specification_root(&specification_id);
    let files = manifest
        .sources
        .into_iter()
        .map(|source| crate::review::SourceEntry {
            relative_path: source.relative_path,
            digest: source.digest,
            identity: source.identity,
            size: source.size,
        })
        .collect();
    Ok(Some((root, super::in_place::Snapshot { start, files })))
}

/// The discussion's open agent context.
const OPEN_CONTEXT: &str =
    "SELECT context_id FROM agent_contexts WHERE conversation_id=?1 AND closed_reason IS NULL";
/// The context of the discussion's second agent.
const SECOND_AGENT_CONTEXT: &str =
    "SELECT context_id FROM discussion_companions WHERE conversation_id=?1";

/// The posted versions that the context `context` selects for the discussion has received; none
/// without one.
fn context_receipts(
    connection: &rusqlite::Connection,
    context: &str,
    conversation_id: &str,
) -> Result<HashSet<(String, i64)>, WorkbenchError> {
    let sent: Option<String> = connection
        .query_row(
            &format!("SELECT sent_messages FROM agent_continuity WHERE context_id=({context})"),
            [conversation_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(match sent {
        Some(sent) => serde_json::from_str::<Vec<(String, i64)>>(&sent)?
            .into_iter()
            .collect(),
        None => HashSet::new(),
    })
}

/// Reads exact posted versions with their person: the newest readable messages that fit `room`,
/// always with the current version of `trigger_message_id`, and how many older ones are left out
/// (counted against `received`, the posted versions the turn's context holds). A long discussion
/// never refuses a turn; only a triggering message larger than `room` does (`InvalidInput`).
///
/// The agent reads only what its owner allows (SPEC-020 D6, Q3, REQ-130.3): every agent answer,
/// the owner's own messages, the messages of people allowed to ask it (their "Talk to my agent
/// without asking" override, else the device's "Let others talk to my agent") and the messages of
/// the author of `trigger_message_id`, whose request the owner approved for this turn.
fn capture_messages(
    connection: &rusqlite::Connection,
    conversation_id: &str,
    trigger_message_id: &str,
    received: &HashSet<(String, i64)>,
    mut room: CaptureRoom,
) -> Result<CapturedWindow, WorkbenchError> {
    let trigger_bytes: Option<i64> = connection
        .query_row(
            "SELECT length(CAST(v.body AS BLOB)) + COALESCE((SELECT SUM(length(CAST(vc.context AS BLOB))) FROM message_viewer_contexts vc WHERE vc.message_id=m.id),0) FROM messages m
             JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
             WHERE m.id=?1 AND m.conversation_id=?2",
            [trigger_message_id, conversation_id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(bytes) = trigger_bytes
        && !room.take(bytes as usize)
    {
        return Err(WorkbenchError::InvalidInput(
            "The message exceeds what one turn can capture (8 MiB).".into(),
        ));
    }
    // Newest first: the window closes at the first message that no longer fits.
    let mut query = connection.prepare(
        "SELECT m.id,m.version,v.actor,v.body,p.is_self,p.label,
                EXISTS(SELECT 1 FROM agent_asks k WHERE k.run_id=m.id),
                length(CAST(v.body AS BLOB)) + COALESCE((SELECT SUM(length(CAST(vc.context AS BLOB))) FROM message_viewer_contexts vc WHERE vc.message_id=m.id),0),m.companion_id FROM messages m
         JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
         JOIN people p ON p.id=v.person_id
         WHERE m.conversation_id=?1
           AND (v.actor<>'local-human' OR p.is_self
                OR v.person_id=(SELECT person_id FROM messages WHERE id=?2)
                OR COALESCE(p.agent_talk,(SELECT policy FROM agent_talk_settings WHERE id=1))='without_asking')
         ORDER BY m.ordinal DESC",
    )?;
    let mut rows = query.query([conversation_id, trigger_message_id])?;
    let mut messages = Vec::new();
    let mut omitted = OmittedMessages::default();
    let mut open = true;
    while let Some(row) = rows.next()? {
        let receipt: (String, i64) = (row.get(0)?, row.get(1)?);
        let fits =
            receipt.0 == trigger_message_id || (open && room.take(row.get::<_, i64>(7)? as usize));
        if !fits {
            open = false;
            omitted.add(&receipt, received);
            continue;
        }
        let (id, version) = receipt;
        let actor: String = row.get(2)?;
        let second: Option<String> = row.get(8)?;
        messages.push(CapturedMessage {
            id,
            version,
            name: companion::wrote(second.as_deref(), &actor).then(|| companion::name(&actor)),
            to: companion::is_sent_to(second.as_deref(), &actor)
                .then(|| companion::SECOND_AGENT.into()),
            companion_id: second,
            actor,
            body: row.get(3)?,
            author: Some(CapturedPerson::from_row(row, 4)?),
            attachments: Vec::new(),
            excerpt_replies: Vec::new(),
            viewer_contexts: Vec::new(),
            ask_answer: row.get(6)?,
        });
    }
    drop(rows);
    messages.reverse();
    let ids: Vec<String> = messages.iter().map(|message| message.id.clone()).collect();
    let mut attachments =
        crate::attachments::list_many(connection, crate::attachments::HolderKind::Message, &ids)?;
    let mut replies = captured_excerpt_replies(connection, conversation_id)?;
    for message in &mut messages {
        message.attachments = attachments.remove(&message.id).unwrap_or_default();
        message.excerpt_replies = replies.remove(&message.id).unwrap_or_default();
        message.viewer_contexts = crate::plugins::ask_context::list(
            connection,
            crate::attachments::Holder::Message(&message.id),
        )?;
    }
    Ok(CapturedWindow { messages, omitted })
}

/// Names the owner's agents in `messages` as the second agent `companion_id` reads them: only its own
/// messages, and those sent to it, are "you"; those of the discussion's own agent are the main
/// agent's.
fn name_as_companion_reads(messages: &mut [CapturedMessage], companion_id: &str) {
    let rename = |name: &mut Option<String>,
                  actor: &str,
                  author: Option<&CapturedPerson>,
                  second: Option<&str>| {
        if name.is_some() {
            *name = Some(companion::own_name(actor, second == Some(companion_id)));
        } else if author == Some(&CapturedPerson::Owner)
            && matches!(
                crate::conversations::Actor::from_stored(actor),
                Ok(crate::conversations::Actor::Provider { .. })
            )
        {
            *name = Some(companion::main_name(actor));
        }
    };
    for message in messages {
        let second = message.companion_id.as_deref();
        rename(
            &mut message.name,
            &message.actor,
            message.author.as_ref(),
            second,
        );
        if let Some(to) = &mut message.to {
            *to = if second == Some(companion_id) {
                "you".into()
            } else {
                companion::EARLIER_SECOND_AGENT.into()
            };
        }
        for source in message
            .excerpt_replies
            .iter_mut()
            .filter_map(|r| r.source.as_mut())
        {
            let second = source.companion_id.as_deref();
            rename(
                &mut source.name,
                &source.actor,
                Some(&source.author),
                second,
            );
        }
    }
}

/// The excerpt replies of the messages of `conversation_id`, in order, keyed by message, each with
/// the current author of the message it quotes (none for a withdrawn one).
fn captured_excerpt_replies(
    connection: &rusqlite::Connection,
    conversation_id: &str,
) -> Result<std::collections::HashMap<String, Vec<CapturedExcerptReply>>, WorkbenchError> {
    let mut query = connection.prepare(
        "SELECT e.message_id,e.excerpt,e.note,v.actor,p.is_self,p.label,s.companion_id
         FROM messages m JOIN message_excerpt_replies e ON e.message_id=m.id
         LEFT JOIN messages s ON s.id=e.source_message_id
         LEFT JOIN message_versions v ON v.message_id=s.id AND v.version=s.version
         LEFT JOIN people p ON p.id=v.person_id
         WHERE m.conversation_id=?1 ORDER BY e.message_id,e.ordinal",
    )?;
    let rows = query.query_map([conversation_id], |row| {
        let source = match row.get::<_, Option<String>>(3)? {
            Some(actor) => {
                let second: Option<String> = row.get(6)?;
                Some(CapturedSource {
                    name: companion::wrote(second.as_deref(), &actor)
                        .then(|| companion::name(&actor)),
                    companion_id: second,
                    actor,
                    author: CapturedPerson::from_row(row, 4)?,
                })
            }
            None => None,
        };
        Ok((
            row.get::<_, String>(0)?,
            CapturedExcerptReply {
                source,
                excerpt: row.get(1)?,
                note: row.get(2)?,
            },
        ))
    })?;
    let mut found: std::collections::HashMap<String, Vec<CapturedExcerptReply>> =
        std::collections::HashMap::new();
    for row in rows {
        let (message, reply) = row?;
        found.entry(message).or_default().push(reply);
    }
    Ok(found)
}

/// File-system inputs of a new capture, prepared before the admission transaction (REQ-050.1):
/// the owner's repository walk, the person's instructions and their collaboration name. The
/// admission transaction requires the same owner, folder and locator before it uses them.
pub(super) struct AdmissionContext {
    owner: PreparedOwner,
    repository: RepositoryContext,
    instructions: String,
    /// The name this device's person chose for shared specifications, which the agent reads as
    /// its user's name (SPEC-020).
    owner_name: Option<String>,
    /// Try again on a design result (SPEC-024 D63): the turn acts on its triggering message
    /// again, its words as the request, even though its context already received it.
    repeats_request: bool,
    purpose: Purpose,
    /// The second agent the turn is of or answers; `None` for an ordinary turn.
    companion_id: Option<String>,
    /// What the turn that a reading is about changed (`companion::changes_of_run`).
    changes: Option<String>,
}

/// The owner locator an [`AdmissionContext`] was prepared from.
#[derive(PartialEq, Eq)]
enum PreparedOwner {
    Specification {
        specification_id: String,
        path: String,
        project: super::repository::ProjectLocator,
    },
    /// A project discussion's run starts in the repository root (SPEC-014 DD-04).
    Project {
        project_id: String,
        path: String,
        identity: String,
        replica: bool,
    },
}

impl AdmissionContext {
    /// Reads the conversation's owner through the read pool and the published catalog, then walks
    /// the repository and loads the instructions with no lock or connection held.
    pub(super) fn prepare(
        core: &crate::CoreState,
        conversation_id: &str,
    ) -> Result<Self, WorkbenchError> {
        let owner = {
            let reads = core.reads()?;
            crate::conversations::required_conversation(&reads, conversation_id)?.owner()?
        };
        Self::prepare_for_owner(core, &owner)
    }

    /// This context for a turn that acts on its triggering message again (Try again, SPEC-024
    /// D63): the request is the message's words even when the context already received it.
    pub(super) fn repeating(self) -> Self {
        Self {
            repeats_request: true,
            ..self
        }
    }

    /// This context for a turn of `purpose` that the second agent `companion_id` has to do with.
    pub(super) fn for_purpose(self, purpose: Purpose, companion_id: &str) -> Self {
        Self {
            purpose,
            companion_id: Some(companion_id.to_owned()),
            ..self
        }
    }

    /// Whether the context was prepared for a turn of the second agent `companion_id`.
    pub(super) fn is_for(&self, companion_id: &str) -> bool {
        self.companion_id.as_deref() == Some(companion_id)
    }

    /// This context for a reading of a turn that changed files as `changes` says.
    pub(super) fn with_changes(self, changes: Option<String>) -> Self {
        Self { changes, ..self }
    }

    /// [`Self::prepare`] for a discussion that its submission creates, by owner.
    pub(super) fn prepare_for_owner(
        core: &crate::CoreState,
        owner: &DiscussionOwner,
    ) -> Result<Self, WorkbenchError> {
        let instructions = super::prompts::load(core.directory())?;
        let owner_name =
            crate::preferences::collaboration_profile_at(core.directory())?.display_name;
        match owner {
            DiscussionOwner::Specification { specification_id } => {
                let project = {
                    let reads = core.reads()?;
                    RepositoryContext::registered_project(&reads, specification_id)?
                };
                let path = crate::specification(&core.catalog(), specification_id)?.path;
                Ok(Self {
                    repository: RepositoryContext::resolve(project.clone(), Path::new(&path))?,
                    instructions,
                    owner_name,
                    repeats_request: false,
                    purpose: Purpose::Ordinary,
                    companion_id: None,
                    changes: None,
                    owner: PreparedOwner::Specification {
                        specification_id: specification_id.clone(),
                        path,
                        project,
                    },
                })
            }
            DiscussionOwner::Project { project_id } => {
                let (path, identity, replica) =
                    super::repository::project_locator(&*core.reads()?, project_id)?;
                Ok(Self {
                    repository: RepositoryContext::resolve_project(
                        Path::new(&path),
                        &identity,
                        replica,
                    )?,
                    instructions,
                    owner_name,
                    repeats_request: false,
                    purpose: Purpose::Ordinary,
                    companion_id: None,
                    changes: None,
                    owner: PreparedOwner::Project {
                        project_id: project_id.clone(),
                        path,
                        identity,
                        replica,
                    },
                })
            }
        }
    }

    /// The provider working directory of the prepared repository context.
    pub(super) fn working_directory(&self) -> &Path {
        &self.repository.working_directory
    }

    /// Requires that the owner and its locator did not change since preparation.
    fn require_current(
        &self,
        state: &WriterSection<'_>,
        owner: &DiscussionOwner,
    ) -> Result<(), WorkbenchError> {
        let connection = &state.store.connection;
        let (current, changed) = match owner {
            DiscussionOwner::Specification { specification_id } => {
                let spec = crate::specification(&state.catalog(), specification_id)?;
                (
                    PreparedOwner::Specification {
                        project: RepositoryContext::registered_project(connection, &spec.id)?,
                        specification_id: spec.id,
                        path: spec.path,
                    },
                    "The specification location changed while the request was prepared. Submit again.",
                )
            }
            DiscussionOwner::Project { project_id } => {
                let (path, identity, replica) =
                    super::repository::project_locator(connection, project_id)?;
                (
                    PreparedOwner::Project {
                        project_id: project_id.clone(),
                        path,
                        identity,
                        replica,
                    },
                    "The project location changed while the request was prepared. Submit again.",
                )
            }
        };
        if current != self.owner {
            return Err(WorkbenchError::Conflict(changed.into()));
        }
        Ok(())
    }
}

/// Test convenience: prepares the admission context while the caller holds the writer.
#[cfg(test)]
pub(super) fn freeze(
    state: &WriterSection<'_>,
    conversation_id: &str,
    message_version: i64,
    configuration: &AgentConfiguration,
    refinement_proposal_id: Option<&str>,
    action_request: (AgentActionIntent, &str),
) -> Result<FrozenInput, WorkbenchError> {
    let admission = AdmissionContext::prepare(state.core(), conversation_id);
    freeze_prepared(
        state,
        conversation_id,
        message_version,
        configuration,
        refinement_proposal_id,
        action_request,
        admission,
        true,
        false,
    )
}

/// What `freeze_prepared` reads about the discussion's owner: the specification's editing state,
/// or a project discussion's frozen project (no editing lookup, never automatic, SPEC-014 §4.2).
struct OwnerInput {
    specification_id: Option<String>,
    project: Option<ProjectCapture>,
    source_path: String,
    source_identity: String,
    single_worker: bool,
    editing_generation: i64,
}

/// Caller holds the admission transaction. This inspects bounded rows and locators, never source
/// inventory; the repository walk and instructions come from `admission`, prepared without the
/// writer and revalidated here. A preparation error surfaces where the walk used to run.
///
/// A project discussion's run requires an opened project, takes Ask and Agent turns (an Agent turn
/// may end with a creation proposal; worker requests are refused with `InvalidInput`) and is never
/// applied automatically.
///
/// `in_discussion_context` is false for an ask beside the discussion's turn (`asks`), whose own
/// new context has received nothing: its request is always the triggering message.
/// `force_ask` is true only for the admitted phone boundary and overrides provider/discussion
/// mode resolution before it validates the provider's approval mode.
#[allow(clippy::too_many_arguments)]
pub(super) fn freeze_prepared(
    state: &WriterSection<'_>,
    conversation_id: &str,
    message_version: i64,
    configuration: &AgentConfiguration,
    refinement_proposal_id: Option<&str>,
    action_request: (AgentActionIntent, &str),
    admission: Result<AdmissionContext, WorkbenchError>,
    in_discussion_context: bool,
    force_ask: bool,
) -> Result<FrozenInput, WorkbenchError> {
    // A retry or recovery may receive a fresh run id. Bind its policy to the immutable posted
    // message receipt so a phone-origin request cannot acquire a desktop discussion's standing
    // command approval on a later admission.
    let force_ask = force_ask
        || super::approvals::is_phone_origin_for_message(
            &state.store.connection,
            action_request.1,
        )?;
    let conversation =
        crate::conversations::required_conversation(&state.store.connection, conversation_id)?;
    let owner = conversation.owner()?;
    if conversation.message_version != message_version {
        return Err(WorkbenchError::Conflict("The discussion changed before Ask captured it. Review the latest messages and submit again.".into()));
    }
    if message_version == 0 {
        return Err(WorkbenchError::InvalidInput(
            "Submit a message before asking the agent.".into(),
        ));
    }
    crate::review::creation::require_no_preparing(&state.store.connection, conversation_id)?;
    let mut owner_input = match &owner {
        DiscussionOwner::Specification { specification_id } => {
            specification_input(state, specification_id)?
        }
        DiscussionOwner::Project { project_id } => {
            project_input(state, project_id, action_request.0)?
        }
    };
    let refinement = if let Some(project) = &mut owner_input.project {
        project.pending_creation =
            crate::review::creation::pending(&state.store.connection, conversation_id)?;
        if refinement_proposal_id.is_some() {
            project.write_directory = None;
        }
        if refinement_proposal_id.is_some_and(|id| {
            project
                .pending_creation
                .as_ref()
                .map(|p| p.summary.proposal_id.as_str())
                != Some(id)
        }) {
            return Err(WorkbenchError::Conflict(
                "Choose this discussion's Pending creation proposal for revision.".into(),
            ));
        }
        None
    } else {
        refinement_proposal_id
            .map(|id| crate::review::capture_refinement(&state.store, conversation_id, id))
            .transpose()?
    };
    let (intent, trigger_id) = action_request;
    let (purpose, companion_id) = match &admission {
        Ok(admission) => (admission.purpose, admission.companion_id.clone()),
        Err(_) => (Purpose::Ordinary, None),
    };
    // An ask beside the discussion's turn starts a context of its own, which holds nothing yet.
    let received = if purpose.is_companion() {
        context_receipts(
            &state.store.connection,
            SECOND_AGENT_CONTEXT,
            conversation_id,
        )?
    } else if in_discussion_context {
        context_receipts(&state.store.connection, OPEN_CONTEXT, conversation_id)?
    } else {
        HashSet::new()
    };
    let CapturedWindow {
        mut messages,
        omitted: omitted_messages,
    } = capture_messages(
        &state.store.connection,
        conversation_id,
        trigger_id,
        &received,
        CaptureRoom::TURN,
    )?;
    if purpose.is_companion()
        && let Some(companion_id) = &companion_id
    {
        name_as_companion_reads(&mut messages, companion_id);
    }
    let instruction_revisions =
        instruction_revisions(&state.store.connection, conversation_id, &messages)?;
    let trigger = messages
        .iter()
        .find(|message| {
            message.id == trigger_id
                && match purpose {
                    // What was sent to the second agent is only history to the main one.
                    Purpose::Ordinary => {
                        message.is_human() && message.companion_id.is_none()
                            || message.is_peer_spec()
                    }
                    Purpose::Reply => message.is_human(),
                    Purpose::Exchange => message.name.is_some(),
                    Purpose::Reading => message.is_agents(),
                }
        })
        .ok_or_else(|| {
            WorkbenchError::InvalidInput(
                "The triggering message must be a posted human comment in this discussion.".into(),
            )
        })?;
    let action = AgentAction {
        intent,
        trigger_message_id: trigger.id.clone(),
        trigger_message_version: trigger.version,
    };
    let inline_evidence=state.store.connection.query_row("SELECT a.original_evidence FROM conversation_anchors c JOIN discussion_anchors a ON a.draft_id=c.draft_id WHERE c.conversation_id=?1",[conversation_id],|r|r.get::<_,String>(0)).optional()?;
    let design_request = crate::design::request_context::request_context(
        &state.store.connection,
        &state.store.directory,
        &action.trigger_message_id,
        intent,
    )?;
    let admission = admission?;
    admission.require_current(state, &owner)?;
    let repeats_request = admission.repeats_request;
    let AdmissionContext {
        repository,
        instructions,
        owner_name,
        changes,
        ..
    } = admission;
    let addressed_to = state
        .store
        .connection
        .query_row(
            "SELECT p.is_self,p.label FROM messages m JOIN people p ON p.id=m.addressed_agent_owner
             WHERE m.id=?1",
            [&action.trigger_message_id],
            |row| CapturedPerson::from_row(row, 0),
        )
        .optional()?
        .or(matches!(purpose, Purpose::Exchange | Purpose::Reply).then_some(CapturedPerson::Owner));
    let companion_note = if purpose.is_companion() {
        Some(companion::ROLE.to_owned())
    } else {
        companion::taking_part(&state.store.connection, conversation_id)?
            .map(|companion| companion::main_note(&companion.model))
    };
    let provisional_title: bool = purpose.is_ordinary()
        && state.store.connection.query_row(
            "SELECT title_origin='fallback' FROM conversations WHERE id=?1",
            [conversation_id],
            |row| row.get(0),
        )?;
    let already_sent = received.contains(&(trigger.id.clone(), trigger.version));
    let trigger_held = already_sent && purpose.is_automatic();
    let request = if already_sent
        && !trigger_held
        && !repeats_request
        && !(owner_input.single_worker && intent == AgentActionIntent::RequestEdit)
    {
        "Continue: respond to the messages since your last turn without repeating your last reply."
            .to_owned()
    } else {
        let author = || author_name(owner_name.as_deref(), trigger);
        let text = (!trigger_held).then_some(trigger.body.as_str());
        let unposted = || companion::left_unposted(&state.store.connection, conversation_id);
        match purpose {
            Purpose::Ordinary => request_text(owner_name.as_deref(), trigger),
            Purpose::Reply => {
                companion::reply_request(&request_text(owner_name.as_deref(), trigger), unposted()?)
            }
            Purpose::Exchange => companion::exchange_request(&author(), text),
            Purpose::Reading => {
                companion::reading_request(&author(), text, changes.as_deref(), unposted()?)
            }
        }
    };
    let prompt_input = PromptInput::freeze(&instructions, &request);
    // Proposals, review comments and delegated editing jobs exist only in a specification.
    let ((prior_proposals, prior_proposals_omitted), review_comments, delegated_jobs) =
        match &owner_input.specification_id {
            Some(specification_id) => (
                crate::review::capture_proposal_summaries(&state.store, conversation_id)?,
                (conversation.scope == crate::conversations::DiscussionScope::Global)
                    .then(|| {
                        review_comments::freeze(
                            &state.store.connection,
                            specification_id,
                            conversation.visibility,
                        )
                    })
                    .transpose()?,
                super::scheduling::origin_job_receipts(&state.store, conversation_id)?,
            ),
            None => ((Vec::new(), 0), None, Vec::new()),
        };
    let OwnerInput {
        specification_id,
        project,
        source_path,
        source_identity,
        editing_generation,
        ..
    } = owner_input;
    // A read-only copy of another person's shared specification takes no edit turn: its change
    // could neither be written there nor reach the host (SPEC-035 D16).
    if intent == AgentActionIntent::RequestEdit
        && let Some(specification_id) = &specification_id
    {
        crate::collaboration::replica::checkout::require_not_shared_copy(
            &state.store.connection,
            specification_id,
        )?;
    }
    // The owner's message may post another person's request kept as a follow-up.
    let posts_request: bool = state.store.connection.query_row(
        "SELECT requested_by IS NOT NULL FROM messages WHERE id=?1",
        [&trigger.id],
        |row| row.get(0),
    )?;
    let another_persons_request = trigger.author != Some(CapturedPerson::Owner) || posts_request;
    // The discussion's own mode and specification changes, else the defaults. Another person's
    // request asks: their message may not run commands on this device unasked. That cap comes
    // first, so only the owner's own turn is refused for an auto review the model's provider
    // does not offer.
    let access = if force_ask {
        Access::new(super::AgentMode::Ask)
    } else if purpose == Purpose::Exchange {
        let turn = companion::answered_turn(&state.store.connection, trigger_id)?;
        super::persistence::admission(&state.store.connection, &turn)?
            .manifest
            .access()
    } else {
        let settings = super::persistence::settings(&state.store)?;
        let preferences = crate::conversations::preferences::for_conversation(
            &state.store.connection,
            conversation_id,
        )?;
        let provider = configuration.model.provider;
        if another_persons_request {
            settings
                .resolved(&preferences, provider)
                .for_another_persons_request()
        } else {
            settings.access(&preferences, provider)?
        }
    };
    Ok(FrozenInput {
        submitted_at: Some(state.store.connection.query_row(
            "SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')",
            [],
            |row| row.get(0),
        )?),
        configuration: configuration.clone(),
        source_path,
        source_identity,
        refinement,
        review_comments,
        manifest: Manifest {
            specification_id,
            project,
            conversation_id: conversation_id.into(),
            message_version,
            sources: Vec::new(),
            messages,
            omitted_messages,
            message_text_in_admission: false,
            inline_evidence,
            design_request,
            repository: Some(repository),
            proposal_id: uuid::Uuid::new_v4().to_string(),
            prior_proposals,
            prior_proposals_omitted,
            selected_refinement_proposal_id: refinement_proposal_id.map(str::to_owned),
            selected_refinement: None,
            pending_review_revision: false,
            action,
            access: Some(CapturedAccess::Current {
                mode: access.mode(),
                specification_changes: None,
            }),
            legacy_automatic_approval: false,
            another_persons_request,
            worker_options: None,
            correction: None,
            compact_worker_context: false,
            editing_generation,
            worker_checkpoint: Vec::new(),
            delegated_jobs,
            submitted_instruction: None,
            instruction_revised_by_user: false,
            instruction_revisions,
            intervening_source_operations: Vec::new(),
            queued_session_context: false,
            provisional_title,
            repeats_request,
            requested_queue_dependency: None,
            rendered_prompt: None,
            prompt_input: Some(prompt_input),
            review_comments: None,
            skill_inputs: Vec::new(),
            references: Vec::new(),
            workspace: None,
            in_place: None,
            owner_name,
            addressed_to,
            people: None,
            repository_instructions: None,
            delivery: None,
            turn_files: Vec::new(),
            side_chat: None,
            fork: None,
            purpose,
            companion_note,
            trigger_held,
        },
    })
}

/// The specification part of an admission: its opened project, folder identity and editing
/// state.
fn specification_input(
    state: &WriterSection<'_>,
    specification_id: &str,
) -> Result<OwnerInput, WorkbenchError> {
    let project_opened: Option<bool> = state.store.connection.query_row(
        "SELECT p.opened FROM specifications s LEFT JOIN projects p ON p.id=s.project_id WHERE s.id=?1",
        [specification_id], |row| row.get(0),
    )?;
    if project_opened == Some(false) {
        return Err(reopen_project());
    }
    let spec = crate::specification(&state.catalog(), specification_id)?;
    let source_identity = state.store.spec_identity(&spec.id)?;
    let single_worker: bool = state.store.connection.query_row(
        "SELECT effective_mode='SingleWorker' FROM editing_specs WHERE specification_id=?1",
        [&spec.id],
        |r| r.get(0),
    )?;
    Ok(OwnerInput {
        editing_generation: state.store.connection.query_row(
            "SELECT generation FROM editing_specs WHERE specification_id=?1",
            [specification_id],
            |r| r.get(0),
        )?,
        specification_id: Some(spec.id),
        project: None,
        source_path: spec.path,
        source_identity,
        single_worker,
    })
}

/// The project part of an admission (SPEC-014 §4.2): an opened project; Ask turns only; never
/// applied automatically (DD-09); no editing lookup. The admission checked trust before it
/// acquired the run's lease, as it does for a specification.
fn project_input(
    state: &WriterSection<'_>,
    project_id: &str,
    intent: AgentActionIntent,
) -> Result<OwnerInput, WorkbenchError> {
    match intent {
        AgentActionIntent::Answer | AgentActionIntent::RequestEdit => {}
        AgentActionIntent::PrepareWorkerRequest => {
            return Err(WorkbenchError::InvalidInput(
                "Worker requests belong to a specification's editing queue.".into(),
            ));
        }
    }
    let connection = &state.store.connection;
    let (path, identity, label, roots, opened) = connection.query_row(
        "SELECT path,identity,label,roots,opened FROM projects WHERE id=?1",
        [project_id],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, bool>(4)?,
            ))
        },
    )?;
    if !opened {
        return Err(reopen_project());
    }
    Ok(OwnerInput {
        specification_id: None,
        project: Some(ProjectCapture {
            project_id: project_id.to_owned(),
            project_identity: identity.clone(),
            label,
            roots: serde_json::from_str(&roots)?,
            pending_creation: None,
            write_directory: project_write_directory(&path),
        }),
        source_path: path,
        source_identity: identity,
        single_worker: false,
        editing_generation: 0,
    })
}

/// The refusal of a new turn in a removed (closed) project.
fn reopen_project() -> WorkbenchError {
    WorkbenchError::Conflict("Reopen this project before starting a new ChatGPT turn.".into())
}

/// Writes the run's capture (application-owned inputs: creation, refinement and review-comment
/// files, the frozen context), outside all SQLite/state borrows. `workspace` is the context's
/// workspace the run holds, if any: its base becomes the capture's `sources`, the prompt's
/// `{{specification_path}}` names its folder (SPEC-016 REQ-105.5) and the frozen context keeps
/// its notes for the agent (DD-07). The specification itself is not copied: the agent works in
/// the workspace.
pub(super) fn build(
    storage_directory: &Path,
    run_id: &str,
    input: FrozenInput,
    workspace: Option<WorkspaceContext>,
    in_place: Option<InPlaceTurnStart>,
    cancellation: &Cancellation,
    checkpoint: &dyn Fn() -> Result<(), WorkbenchError>,
) -> Result<Capture, WorkbenchError> {
    checkpoint()?;
    let repository = input.manifest.repository.clone().ok_or_else(|| {
        WorkbenchError::Conflict(
            "This older admission has no repository context. Start a new agent action.".into(),
        )
    })?;
    repository.verify()?;
    let source_root =
        files::open_root(Path::new(&input.source_path), Some(&input.source_identity))?;
    // An in-place turn changes the real specification folder directly, as a project discussion's
    // turn changes its selected project (SPEC-035 D5).
    let project_directory = match &in_place {
        Some(turn) => Some(turn.path.clone()),
        None => input
            .manifest
            .project
            .as_ref()
            .and_then(|project| project.write_directory.clone()),
    };
    if let Some(project) = &project_directory {
        if in_place.is_none() && project != Path::new(&input.source_path) {
            return Err(WorkbenchError::Conflict(
                "The project write directory differs from its admitted source.".into(),
            ));
        }
        if storage_directory.starts_with(project) {
            return Err(WorkbenchError::Unavailable(
                "Move PeerSpec’s data directory outside this project before starting its agent."
                    .into(),
            ));
        }
    }
    let run_root = storage_directory.join("agent-runs").join(run_id);
    let (directory, scratch) = session_folders(&run_root)?;
    // The specification files are the workspace's base, read once by its synchronization
    // (SPEC-016 DD-02); the agent works in the copy, so the capture holds no copy of its own. A
    // project discussion's run has no workspace and captures no source (SPEC-014 §4.3).
    // An in-place turn's sources are its snapshot, whose objects the capture keeps while it runs.
    let sources = workspace
        .as_ref()
        .map(|workspace| &workspace.base)
        .or(in_place.as_ref().map(|turn| &turn.snapshot.files))
        .map(|base| {
            base.iter()
                .map(|entry| Source {
                    relative_path: entry.relative_path.clone(),
                    digest: entry.digest.clone(),
                    identity: entry.identity.clone(),
                    size: entry.size,
                })
                .collect()
        })
        .unwrap_or_default();
    #[cfg(test)]
    AFTER_SOURCES_FROZEN.with(|hook| {
        if let Some(hook) = hook.borrow_mut().take() {
            hook();
        }
    });
    let selected_refinement = input
        .refinement
        .map(|proposal| -> Result<CapturedRefinement, WorkbenchError> {
            let mut captured = Vec::new();
            for file in proposal.files {
                checkpoint()?;
                let write = |side: &str, digest: &Option<String>| {
                    digest
                        .as_ref()
                        .map(|digest| -> Result<String, WorkbenchError> {
                            let path = format!("refinement/{side}/{}", file.relative_path);
                            let bytes = crate::review::captured_object(storage_directory, digest)?;
                            let target = directory.join(&path);
                            fs::create_dir_all(target.parent().ok_or_else(|| {
                                WorkbenchError::InvalidInput(
                                    "Refinement path has no parent.".into(),
                                )
                            })?)?;
                            write_captured(&target, &bytes)?;
                            Ok(path)
                        })
                        .transpose()
                };
                let before_path = write("before", &file.before_revision)?;
                let after_path = write("after", &file.after_revision)?;
                captured.push(RefinementFile {
                    relative_path: file.relative_path,
                    kind: file.kind,
                    before_path,
                    after_path,
                    before_revision: file.before_revision,
                    after_revision: file.after_revision,
                });
            }
            Ok(CapturedRefinement {
                summary: proposal.summary,
                files: captured,
            })
        })
        .transpose()?;
    let mut manifest = input.manifest;
    manifest.sources = sources;
    manifest.in_place = in_place.map(|turn| turn.snapshot.start);
    // A request sent from a canvas carries the map of the saved canvas (SPEC-024 REQ-231.5).
    if manifest.specification_id.is_some()
        && let Some(request) = manifest.design_request.as_mut()
    {
        request.freeze_canvas_map(&source_root, cancellation)?;
    }
    manifest.selected_refinement = selected_refinement;
    manifest.review_comments = input
        .review_comments
        .map(|snapshot| snapshot.write(&directory, checkpoint))
        .transpose()?;
    let trigger = manifest
        .messages
        .iter()
        .find(|message| message.id == manifest.action.trigger_message_id)
        .ok_or_else(|| {
            WorkbenchError::InvalidInput("Discussion has no captured triggering message.".into())
        })?;
    let prompt = match (&manifest.prompt_input, &manifest.rendered_prompt) {
        (Some(input), _) => input.render(),
        (None, Some(prompt)) => prompt.clone(),
        (None, None) => trigger.body.clone(),
    };
    manifest.rendered_prompt = Some(prompt.clone());
    // Only what a person wrote names skills and references.
    let skill_selection_source = if trigger.is_agents() {
        String::new()
    } else {
        trigger.body.clone()
    };
    let skills = super::skills::capture_mentions(
        &skill_selection_source,
        &input.configuration,
        &repository,
        &directory,
        cancellation,
    )?;
    let prompt = provider_prompt(super::skills::rewrite_mentions(
        &skill_selection_source,
        &prompt,
    )?);
    manifest.skill_inputs = skills.inputs.clone();
    // The referenced text comes from the saved specification, read only when the message has a
    // reference; a project discussion has no specification, so its references are missing.
    manifest.references = if crate::spec_references::decode(&skill_selection_source).is_empty() {
        Vec::new()
    } else {
        let specification = manifest
            .specification_id
            .is_some()
            .then(|| crate::spec_references::SpecificationText::open(source_root, cancellation))
            .transpose()?;
        crate::spec_references::capture(
            &skill_selection_source,
            specification.as_ref(),
            cancellation,
        )?
    };
    let working_directory = workspace.as_ref().map(|workspace| workspace.path.clone());
    manifest.workspace = workspace;
    let images_pending = manifest.trigger_message().is_some_and(|trigger| {
        trigger.attachments.iter().any(|attachment| {
            attachment.is_image()
                && !manifest
                    .design_request
                    .as_ref()
                    .is_some_and(|request| request.is_picture(&attachment.id))
        })
    });
    let parent_workspace = manifest
        .side_chat
        .as_ref()
        .and_then(|side_chat| side_chat.parent_workspace.clone())
        .or_else(|| manifest.fork.as_ref()?.source_workspace.clone());
    let planned_side_chat_start = manifest
        .side_chat
        .as_ref()
        .and_then(|side_chat| side_chat.start.as_ref())
        .map(|start| &start.start)
        .or_else(|| manifest.fork.as_ref().map(|fork| &fork.start))
        .cloned();
    let held_by_fork = manifest
        .fork
        .as_ref()
        .map_or_else(HashSet::new, |fork| fork.held.clone());
    // The messages' text stays once, in the run's admission input; the record names versions.
    let message_text = MessageText::of(&manifest);
    let bytes = serde_json::to_vec_pretty(&manifest.record())?;
    write_captured(&directory.join("context.json"), &bytes)?;
    sync_directories(&run_root, checkpoint)?;
    platform::sync_directory_path(
        run_root
            .parent()
            .ok_or_else(|| WorkbenchError::InvalidInput("Run path has no parent.".into()))?,
    )?;
    checkpoint()?;
    Ok(Capture {
        directory,
        storage: storage_directory.to_owned(),
        images_pending,
        scratch,
        digest: files::digest(&bytes),
        manifest: String::from_utf8(bytes)
            .map_err(|_| WorkbenchError::InvalidInput("Capture is not UTF-8.".into()))?,
        message_text,
        prompt,
        skill_inputs: skills.inputs,
        skill_selection_source,
        configuration: input.configuration,
        repository,
        workspace: working_directory,
        new_specification: None,
        project_directory,
        extensions: AgentExtensions::default(),
        access: match manifest.purpose {
            Purpose::Ordinary => manifest.access(),
            Purpose::Exchange => manifest.access().reading_only(),
            // Not the discussion's: a change of that would replace the second agent's session.
            Purpose::Reading | Purpose::Reply => Access::new(super::AgentMode::Ask).reading_only(),
        },
        purpose: manifest.purpose,
        another_persons_request: manifest.another_persons_request,
        peer_spec_tools: None,
        delivered: std::sync::OnceLock::new(),
        compacted: std::sync::atomic::AtomicBool::new(false),
        parent_workspace,
        planned_side_chat_start,
        held_by_fork,
        side_chat_start: std::sync::OnceLock::new(),
    })
}

/// What precedes a provider prompt that would otherwise begin with `/`.
const MESSAGE_LEAD_IN: &str = "The person's message:";

/// `prompt` as a provider receives it, never beginning with `/`. Codex, Claude Code and OpenCode
/// read a leading `/word` as one of their own commands (OpenCode over ACP then ends the turn
/// without calling the model), so a prompt that starts with one (the person's `/design` or
/// `/ask`, or any other slash) gets [`MESSAGE_LEAD_IN`] first. The person's words follow
/// unchanged: PeerSpec's own command words stay, since the turn context and the design guide
/// refer to them. Used for every turn's capture and for steered messages (`steering`).
pub(super) fn provider_prompt(prompt: String) -> String {
    if prompt.trim_start().starts_with('/') {
        format!("{MESSAGE_LEAD_IN}\n\n{prompt}")
    } else {
        prompt
    }
}

/// Makes `root`, which must not exist yet, owner only, with the `capture` folder a provider
/// session reads and its `scratch`; returns both canonical. A run's capture lives in
/// `agent-runs/<run id>`, Compact now's in a folder of its own (`compaction`).
///
/// Errors: filesystem errors, and an existing `root`.
pub(super) fn session_folders(root: &Path) -> Result<(PathBuf, PathBuf), WorkbenchError> {
    fs::create_dir_all(root.parent().ok_or_else(|| {
        WorkbenchError::InvalidInput("Agent storage path has no parent.".into())
    })?)?;
    fs::create_dir(root)?;
    let capture = root.join("capture");
    let scratch = root.join("scratch");
    fs::create_dir(&capture)?;
    fs::create_dir(&scratch)?;
    platform::set_access_mode(root, AccessMode::OWNER_ONLY_DIRECTORY)?;
    Ok((
        platform::canonicalize(&capture)?,
        platform::canonicalize(&scratch)?,
    ))
}

/// Where a provider session of an agent context runs: the repository, the folders the provider
/// reads (`capture`) and writes (`scratch`, a private copy, selected project or `new-specification`
/// folder), and the extensions whose agent tools it gets. A turn takes it from its capture
/// ([`Capture::place`]); Compact now derives it for the context without a run (`compaction`), with
/// a capture and scratch of its own.
#[derive(Clone, Copy)]
pub(super) struct SessionPlace<'a> {
    pub repository: &'a RepositoryContext,
    pub capture: &'a Path,
    pub scratch: &'a Path,
    pub workspace: Option<&'a Path>,
    pub new_specification: Option<&'a Path>,
    /// The selected registered project, whose files are changed directly.
    pub project_directory: Option<&'a Path>,
    pub extensions: &'a AgentExtensions,
    /// A side chat's parent's private workspace, which the session may not write (SPEC-033
    /// REQ-255.6).
    pub parent_workspace: Option<&'a Path>,
    /// The access the session's turn runs with. Full access is part of a context's
    /// boundary: turning it on or off replaces the provider's context, replaying the discussion.
    pub access: Access,
    /// PeerSpec's own tools server of a specification discussion's context (SPEC-035 D7).
    pub peer_spec_tools: Option<&'a McpServer>,
}

impl<'a> SessionPlace<'a> {
    /// The provider's working directory: the context's workspace when there is one, else the
    /// selected project, or the repository context for a historical staging turn.
    pub(super) fn working_directory(&self) -> &'a Path {
        self.workspace
            .or(self.project_directory)
            .unwrap_or(&self.repository.working_directory)
    }

    /// The folder this context may edit: its private specification copy or selected project.
    pub(super) fn writable_directory(&self) -> Option<&'a Path> {
        self.workspace
            .or(self.project_directory)
            .or(self.new_specification)
    }

    /// The MCP servers of a session here: PeerSpec's own tools when offered (SPEC-035 D7), then
    /// the extensions' servers rooted in its working directory (SPEC-031 §5); empty in a session
    /// that has neither.
    pub(super) fn mcp_servers(&self) -> Result<Vec<McpServer>, WorkbenchError> {
        let mut servers: Vec<McpServer> = self.peer_spec_tools.into_iter().cloned().collect();
        servers.extend(self.extensions.servers(self.working_directory())?);
        let bridge_url = self
            .peer_spec_tools
            .and_then(|server| match &server.transport {
                super::extensions::McpTransport::Http { url, .. } => Some(url.clone()),
                _ => None,
            });
        for server in &mut servers {
            if self
                .extensions
                .session_ids()
                .iter()
                .any(|id| server.name == format!("peerspec-{id}"))
                && let super::extensions::McpTransport::Stdio { host_url, args, .. } =
                    &mut server.transport
            {
                *host_url = bridge_url.clone();
                args.push("--host-session".into());
            }
        }
        Ok(servers)
    }
}

impl Capture {
    /// The frozen capture with its messages' text.
    fn frozen(&self) -> Result<Manifest, WorkbenchError> {
        let mut manifest: Manifest = serde_json::from_str(&self.manifest)?;
        manifest.restore_text(&self.message_text)?;
        Ok(manifest)
    }

    /// Chooses extension context only from human requests and this discussion's source association.
    pub(super) fn read_extensions(
        &self,
        state: &crate::CoreState,
    ) -> Result<AgentExtensions, WorkbenchError> {
        self.frozen()?.read_extensions(state, true)
    }

    /// Refuses a replaced direct-project directory before any provider receives its write grant.
    pub(super) fn verify_project_directory(&self) -> Result<(), WorkbenchError> {
        if let Some(directory) = &self.project_directory {
            let manifest: Manifest = serde_json::from_str(&self.manifest)?;
            // An in-place turn's folder is the specification its snapshot was read under.
            if let Some(start) = &manifest.in_place {
                files::open_root(directory, Some(&start.root_identity))?;
                return Ok(());
            }
            let project = manifest.project.ok_or_else(|| {
                WorkbenchError::Conflict("Direct project authority has no captured project.".into())
            })?;
            files::open_root(directory, Some(&project.project_identity))?;
        }
        Ok(())
    }

    /// Where this turn's provider session runs.
    pub(super) fn place(&self) -> SessionPlace<'_> {
        SessionPlace {
            repository: &self.repository,
            capture: &self.directory,
            scratch: &self.scratch,
            workspace: self.workspace.as_deref(),
            new_specification: self.new_specification.as_deref(),
            project_directory: self.project_directory.as_deref(),
            extensions: &self.extensions,
            parent_workspace: self.parent_workspace.as_deref(),
            access: self.access,
            peer_spec_tools: self.peer_spec_tools.as_ref(),
        }
    }

    /// The provider's working directory: the context's workspace when the run holds one, else the
    /// selected project, or the repository context for a historical staging turn.
    pub(super) fn working_directory(&self) -> &Path {
        self.place().working_directory()
    }

    /// The session this turn forks, when admission planned it for the context of a side chat
    /// (SPEC-033 REQ-255.1) or a fork; the provider then settles the outcome
    /// ([`Self::settle_side_chat_start`]) before it writes the turn context.
    pub(super) fn planned_fork(&self) -> Option<&SessionFork> {
        match &self.planned_side_chat_start {
            Some(SideChatStart::Fork(fork)) => Some(fork),
            _ => None,
        }
    }

    /// The copied messages a planned fork's session holds, as the posted versions a context
    /// receives: a copy only has its first.
    pub(super) fn held_by_fork(&self) -> Vec<(String, i64)> {
        self.held_by_fork.iter().map(|id| (id.clone(), 1)).collect()
    }

    /// Settles how the planned context of a side chat or a fork starts in this turn, once, before
    /// [`Self::write_turn_context`]: forked, or a transcript start when the provider rejected the
    /// fork before any response or does not list it.
    ///
    /// Errors: `RecoveryRequired` for a turn that starts no side chat context or one already
    /// settled.
    pub(super) fn settle_side_chat_start(
        &self,
        start: SideChatStart,
    ) -> Result<(), WorkbenchError> {
        if self.planned_side_chat_start.is_none() {
            return Err(WorkbenchError::RecoveryRequired(
                "This turn starts no side chat context.".into(),
            ));
        }
        self.side_chat_start.set(start).map_err(|_| {
            WorkbenchError::RecoveryRequired(
                "The side chat's context start was already settled.".into(),
            )
        })
    }

    /// How the side chat's context started in this turn; `None` before it was settled or
    /// written, and for a turn that starts none.
    pub(super) fn side_chat_start(&self) -> Option<&SideChatStart> {
        self.side_chat_start.get()
    }

    pub(super) fn compact_requested(&self) -> Result<bool, WorkbenchError> {
        let manifest: Manifest = serde_json::from_str(&self.manifest)?;
        Ok(manifest.compact_worker_context)
    }

    /// Supplies actual posted text in the RPC, not a promise that the model will read a file.
    pub fn turn_prompt(&self) -> Result<String, WorkbenchError> {
        Ok(self.prompt.clone())
    }

    /// Builds the context for a provider that can only answer from supplied text and images.
    pub fn answer_only_context(&self) -> Result<serde_json::Value, WorkbenchError> {
        let manifest = turn_context(&self.directory)?;
        let delivery = turn_delivery(&manifest)?;
        let people = manifest.people.as_ref().ok_or_else(|| {
            WorkbenchError::RecoveryRequired("The turn context names no people.".into())
        })?;
        let mut context = serde_json::Map::new();
        if delivery.instructions != super::instructions::AgentInstructionsDelivery::Unchanged {
            context.insert(
                "peerspec_instructions".into(),
                serde_json::json!({"kind":"application","value":super::instructions::ANSWER_ONLY_INSTRUCTIONS}),
            );
        }
        let mut action = format!(
            "From {} to {}. People who wrote here: {}.",
            people.from,
            people.to,
            people.present.join(", ")
        );
        if delivery.omitted_messages > 0 {
            action.push_str(&format!(
                " Earlier messages omitted: {}.",
                delivery.omitted_messages
            ));
        }
        context.insert(
            "peerspec_action".into(),
            serde_json::json!({"kind":"application","value":action}),
        );
        for (name, value) in untrusted_entries(&manifest, &self.attachments_directory())? {
            context.insert(
                name.into(),
                serde_json::json!({"kind":"untrusted","value":value}),
            );
        }
        Ok(serde_json::Value::Object(context))
    }

    /// Separates application context from untrusted, unseen discussion and source grounding
    /// (SPEC-020 REQ-132.2): changed stable instructions (`peerspec_instructions`), the per-turn
    /// context (`peerspec_action`), a project discussion's context, the repository instructions,
    /// the design guide (`peerspec_design_guide`), the review-comment lookup and the extensions'
    /// agent notes (`peerspec_extensions`, SPEC-031 §5) as [`Self::write_turn_context`] decided,
    /// the instructions of the extension commands the person's message invokes
    /// (`peerspec_extension_commands`, on every turn that invokes them), then the untrusted
    /// entries. `means` is how the turn's agent can change its workspace; a
    /// turn without a workspace never states it. `paths` are the scratch and turn context the provider reaches
    /// when they are not the run's own (a Claude Code context's stable folder, SPEC-026 D10);
    /// `None` states the run's scratch and its capture's turn context.
    pub fn additional_context(
        &self,
        means: EditingMeans,
        paths: Option<TurnPaths<'_>>,
    ) -> Result<serde_json::Value, WorkbenchError> {
        let manifest = turn_context(&self.directory)?;
        let delivery = turn_delivery(&manifest)?;
        let intent = manifest.action.intent;
        if intent == AgentActionIntent::RequestEdit
            && manifest.project.is_none()
            && self.workspace.is_none()
            && manifest.in_place.is_none()
        {
            return Err(WorkbenchError::RecoveryRequired(
                "This Request edit turn holds no agent workspace. Ask the agent again.".into(),
            ));
        }
        let people = manifest.people.clone().ok_or_else(|| {
            WorkbenchError::RecoveryRequired("The turn context names no people.".into())
        })?;
        let mut context = serde_json::Map::new();
        if delivery.instructions == super::instructions::AgentInstructionsDelivery::Updated {
            context.insert(
                "peerspec_instructions".into(),
                serde_json::json!({"kind":"application",
                    "value":super::instructions::instructions_update()}),
            );
        }
        let (specification, repository) = self.constant_paths(&manifest);
        let own_turn_context = self.directory.join("turn-context.json");
        let own_attachments = self.attachments_directory();
        let action = super::instructions::turn_context(&super::instructions::TurnFacts {
            people,
            intent,
            full_access: self.access.is_full(),
            reads_only: self.access.reads_only(),
            auto_accept: (manifest.specification_id.is_some()
                && manifest.in_place.is_none()
                && intent == AgentActionIntent::RequestEdit)
                .then(|| manifest.identity().applies_edits_automatically()),
            copy: self.workspace.as_deref(),
            in_place: manifest
                .in_place
                .as_ref()
                .and(self.project_directory.as_deref()),
            project_directory: self
                .project_directory
                .as_deref()
                .filter(|_| manifest.in_place.is_none()),
            paths: delivery.paths,
            specification,
            repository,
            scratch: paths
                .as_ref()
                .map_or(self.scratch.as_path(), |paths| paths.scratch),
            turn_context: paths
                .as_ref()
                .map_or(own_turn_context.as_path(), |paths| paths.turn_context),
            means,
            web: delivery.web,
            // What happened since the context's previous turn (SPEC-016 REQ-102.7, DD-07).
            copy_changed: manifest
                .workspace
                .as_ref()
                .is_some_and(|workspace| !workspace.notes.is_empty()),
            queued_session: manifest.queued_session_context
                && manifest.worker_options.as_ref().is_none_or(|options| {
                    options.default_mode != super::scheduling::EditingMode::SingleWorker
                }),
            provisional_title: manifest.provisional_title,
            omitted_messages: delivery.omitted_messages,
        });
        context.insert(
            "peerspec_action".into(),
            serde_json::json!({"kind":"application","value":action}),
        );
        if delivery.project {
            let project = self.project_context(&manifest)?.ok_or_else(|| {
                WorkbenchError::RecoveryRequired(
                    "The turn context sends a project context that its capture does not hold."
                        .into(),
                )
            })?;
            context.insert(
                "peerspec_project".into(),
                serde_json::json!({"kind":"application","value":project}),
            );
        }
        if let Some(sent) = &manifest.repository_instructions {
            let value = match sent.delivery {
                InstructionDelivery::Full => {
                    fs::read_to_string(self.directory.join(REPOSITORY_INSTRUCTIONS_FILE))?
                }
                InstructionDelivery::Reference => {
                    super::instructions::repository_instructions_reference(
                        &self.repository.root,
                        &sent.files,
                    )
                }
            };
            context.insert(
                "peerspec_repository_instructions".into(),
                serde_json::json!({"kind":"application","value":value}),
            );
        }
        // The guide comes from the frozen capture: `turn-context.json` keeps the design request
        // only when the turn sends its entry. Every turn of a design request states its
        // instruction; the rules and the canvas format go only where the context lacks them.
        let frozen: Manifest = serde_json::from_str(&self.manifest)?;
        if let Some(request) = &frozen.design_request {
            context.insert(
                "peerspec_design_guide".into(),
                serde_json::json!({"kind":"application", "value":request
                    .guide()
                    .turn_text(delivery.design_guide, delivery.canvas_format)}),
            );
        }
        if let Some(lookup) = &manifest.review_comments {
            let value = if delivery.review_note {
                lookup.instructions(&self.directory)
            } else {
                lookup.reference(&self.directory)
            };
            context.insert(
                "peerspec_review_comments".into(),
                serde_json::json!({"kind":"application", "value": value}),
            );
        }
        if delivery.companion
            && let Some(note) = &manifest.companion_note
        {
            context.insert(
                "peerspec_companion".into(),
                serde_json::json!({"kind":"application","value":note}),
            );
        }
        if delivery.extensions {
            let note = self.extensions.note().ok_or_else(|| {
                WorkbenchError::RecoveryRequired(
                    "The turn context sends extension notes that its capture does not hold.".into(),
                )
            })?;
            context.insert(
                "peerspec_extensions".into(),
                serde_json::json!({"kind":"application","value":note}),
            );
        }
        if let Some(commands) = self.extensions.command_instructions() {
            context.insert(
                "peerspec_extension_commands".into(),
                serde_json::json!({"kind":"application","value":commands}),
            );
        }
        if manifest.fork.is_some() {
            if matches!(delivery.side_chat_start, Some(SideChatStart::Fork(_))) {
                context.insert(
                    "peerspec_fork".into(),
                    serde_json::json!({"kind":"application","value":fork_start::preamble(
                        self.working_directory(),
                    )}),
                );
            }
        } else if delivery.side_chat_start.is_some() {
            let start = side_chat_context_start(&manifest)?;
            context.insert(
                "peerspec_side_chat".into(),
                serde_json::json!({"kind":"application","value":side_chat_start::preamble(
                    &start.parent_message_author,
                    self.working_directory(),
                )}),
            );
        }
        let attachments = paths
            .as_ref()
            .map_or(own_attachments.as_path(), |paths| paths.attachments);
        for (name, value) in untrusted_entries(&manifest, attachments)? {
            context.insert(
                name.into(),
                serde_json::json!({"kind":"untrusted","value":value}),
            );
        }
        Ok(serde_json::Value::Object(context))
    }

    pub fn message_receipts(&self) -> Result<serde_json::Value, WorkbenchError> {
        let manifest: Manifest = serde_json::from_str(&self.manifest)?;
        Ok(serde_json::json!(
            manifest
                .messages
                .iter()
                .map(|m| (&m.id, m.version))
                .collect::<Vec<_>>()
        ))
    }

    /// Writes the turn's own `turn-context.json` once; the audit manifest stays intact.
    ///
    /// On continuation (`continuing`, against what `continuation` records) the turn carries only
    /// what the context does not hold (SPEC-026 D7, D8): every posted version the agent may read
    /// that it has not received, except its own answers; the stable instructions only when they
    /// changed; the constant paths, the web access, the selected passage, the review-comments
    /// note, the design request, its message's pictures and the design guide's rules and canvas
    /// format only when they changed or were never given (the guide's instruction goes with
    /// every turn of a design request); the extensions' agent notes and a project discussion's
    /// context when their text differs from what the context holds. Extension command
    /// instructions are not recorded: they belong to the message that invokes them.
    /// The people line is worded from the whole capture. In a workspace the repository's
    /// instruction files (read outside `denied_reads`)
    /// are recorded for the turn: in full on a context's first turn and whenever they differ from
    /// the instructions the context holds; otherwise as a reference (SPEC-020 decision 3). `web`
    /// is whether the turn's agent may use the web (D6). Generated design pictures are named by
    /// path for optional viewing, rather than sent as image input. What the context holds afterwards is
    /// kept for [`super::continuity::acknowledged`].
    ///
    /// A side chat's settled fork starts from what the parent's context had received, which the
    /// forked session holds ([`forked_delivered`]). The turn states how many earlier messages did
    /// not fit its limits: all of them on a context's first turn, otherwise those the context had
    /// not received at admission. A discussion's settled fork states everything but the copied
    /// messages again.
    pub fn write_turn_context(
        &self,
        continuation: &super::continuity::Continuation,
        continuing: bool,
        web: bool,
        denied_reads: &[PathBuf],
    ) -> Result<(), WorkbenchError> {
        let mut manifest = self.frozen()?;
        let trigger = manifest.trigger_message().ok_or_else(|| {
            WorkbenchError::RecoveryRequired(
                "The capture lost its triggering message version.".into(),
            )
        })?;
        manifest.people = Some(turn_people(
            manifest.owner_name.as_deref(),
            manifest.addressed_to.as_ref(),
            trigger,
            &manifest.messages,
            manifest.correction.is_some(),
        ));
        // A planned fork is sent only once the provider settled it; a planned transcript start is
        // what the turn sends.
        let side_chat_start = match (&self.planned_side_chat_start, self.side_chat_start.get()) {
            (None, _) => None,
            (Some(_), Some(settled)) => Some(settled.clone()),
            (Some(SideChatStart::Fork(_)), None) => {
                return Err(WorkbenchError::RecoveryRequired(
                    "The side chat's fork has no outcome yet.".into(),
                ));
            }
            (Some(planned), None) => {
                self.settle_side_chat_start(planned.clone())?;
                Some(planned.clone())
            }
        };
        // What the copied session of a settled fork holds is not sent again.
        let copied = match (&manifest.fork, &side_chat_start) {
            (Some(fork), Some(SideChatStart::Fork(_))) => Some((fork.held.clone(), fork.omitted)),
            _ => None,
        };
        let receipts: Vec<(String, i64)> =
            serde_json::from_value(continuation.sent_messages.clone())?;
        let repeated = manifest
            .repeats_request
            .then(|| manifest.action.trigger_message_id.clone());
        manifest.messages.retain(|message| {
            if let Some((copied, _)) = &copied {
                return !copied.contains(&message.id);
            }
            !continuing
                || repeated.as_ref() == Some(&message.id)
                || ((manifest.queued_session_context
                    || receipts.is_empty()
                    || !message.is_own_answer())
                    && !receipts.contains(&(message.id.clone(), message.version)))
        });
        manifest.turn_files = attachments::deliver(
            &self.storage,
            &self.directory,
            &manifest.action.trigger_message_id,
            &manifest.messages,
        )?;
        let instructions_digest =
            files::digest(super::continuity::DEVELOPER_INSTRUCTIONS.as_bytes());
        let held = match &side_chat_start {
            _ if continuing => continuation.delivered.clone(),
            Some(SideChatStart::Fork(_)) if manifest.fork.is_none() => forked_delivered(
                side_chat_context_start(&manifest)?
                    .parent_delivered
                    .as_ref(),
                &instructions_digest,
            ),
            _ => super::continuity::Delivered::default(),
        };
        let parent_omitted = match &side_chat_start {
            Some(SideChatStart::Transcript { .. }) if manifest.fork.is_none() => {
                side_chat_context_start(&manifest)?.parent_messages_omitted
            }
            _ => 0,
        };
        let omitted_messages = parent_omitted
            + if let Some((_, omitted)) = copied {
                omitted
            } else if continuing {
                manifest.omitted_messages.unreceived
            } else {
                manifest.omitted_messages.total
            };
        let (sent, repository_instructions_digest) = self
            .repository_instructions(held.repository_instructions_digest.as_deref(), denied_reads)?
            .unzip();
        manifest.repository_instructions = sent;
        let paths_digest = {
            let (specification, repository) = self.constant_paths(&manifest);
            files::digest(&serde_json::to_vec(&(
                self.workspace.as_deref(),
                specification,
                repository,
            ))?)
        };
        let inline_digest = manifest
            .inline_evidence
            .as_ref()
            .map(|passage| files::digest(passage.as_bytes()));
        let review_note = manifest.review_comments.is_some() && !held.review_note;
        // Design a screen names no place, so its turn gets the guide only (unless it comes from a
        // canvas, whose map and node it then needs).
        let entry_request = manifest
            .design_request
            .as_ref()
            .filter(|request| request.has_entry());
        let design_request_digest = entry_request
            .map(|request| request.request_digest())
            .transpose()?;
        let design_pictures_digest = entry_request
            .map(|request| request.pictures_digest())
            .transpose()?
            .flatten();
        let design_guide = manifest
            .design_request
            .as_ref()
            .map(|request| request.guide());
        let design_guide_digest = design_guide
            .as_ref()
            .map(|guide| files::digest(guide.rules.as_bytes()));
        let canvas_format_digest = design_guide
            .as_ref()
            .and_then(|guide| guide.canvas_format.as_ref())
            .map(|format| files::digest(format.as_bytes()));
        let extensions_digest = self
            .extensions
            .note()
            .map(|note| files::digest(note.as_bytes()));
        let project_digest = self
            .project_context(&manifest)?
            .map(|text| files::digest(text.as_bytes()));
        let companion_digest = manifest
            .companion_note
            .as_ref()
            .map(|note| files::digest(note.as_bytes()));
        manifest.delivery = Some(TurnDelivery {
            inline_attachments_only: self.configuration.model.provider.answers_only(),
            instructions: if !continuing {
                super::instructions::AgentInstructionsDelivery::Initial
            } else if held.instructions_digest.as_ref() == Some(&instructions_digest) {
                super::instructions::AgentInstructionsDelivery::Unchanged
            } else {
                super::instructions::AgentInstructionsDelivery::Updated
            },
            paths: held.paths_digest.as_ref() != Some(&paths_digest),
            web: (held.web != Some(web)).then_some(web),
            inline_passage: is_new(&inline_digest, &held.inline_digest),
            review_note,
            design_request: is_new(&design_request_digest, &held.design_request_digest),
            design_pictures: is_new(&design_pictures_digest, &held.design_pictures_digest),
            design_guide: is_new(&design_guide_digest, &held.design_guide_digest),
            canvas_format: is_new(&canvas_format_digest, &held.canvas_format_digest),
            design_pictures_as_images: false,
            extensions: is_new(&extensions_digest, &held.extensions_digest),
            project: is_new(&project_digest, &held.project_digest),
            companion: is_new(&companion_digest, &held.companion_digest),
            side_chat_start,
            omitted_messages,
        });
        // A design request whose entry this turn does not send (one received before with no new
        // pictures, or a new screen that names no place) is not left in the agent's turn context
        // as a blank request.
        if !manifest
            .delivery
            .as_ref()
            .is_some_and(|delivery| delivery.design_request || delivery.design_pictures)
        {
            manifest.design_request = None;
        }
        let delivered = super::continuity::Delivered {
            instructions_digest: Some(instructions_digest),
            repository_instructions_digest,
            paths_digest: Some(paths_digest),
            inline_digest,
            review_note: review_note || held.review_note,
            web: Some(web),
            design_request_digest: design_request_digest.or(held.design_request_digest),
            design_pictures_digest: design_pictures_digest.or(held.design_pictures_digest),
            design_guide_digest: design_guide_digest.or(held.design_guide_digest),
            canvas_format_digest: canvas_format_digest.or(held.canvas_format_digest),
            extensions_digest,
            project_digest,
            companion_digest,
        };
        write_captured(
            &self.directory.join("turn-context.json"),
            &serde_json::to_vec_pretty(&manifest)?,
        )?;
        self.delivered.set(delivered).map_err(|_| {
            WorkbenchError::RecoveryRequired("The turn context was already written.".into())
        })
    }

    /// What the context holds once this turn is acknowledged; an error until
    /// [`Self::write_turn_context`] ran.
    pub(super) fn delivered(&self) -> Result<&super::continuity::Delivered, WorkbenchError> {
        self.delivered.get().ok_or_else(|| {
            WorkbenchError::RecoveryRequired("The turn context is not written yet.".into())
        })
    }

    /// Notes that the provider compacted the context during this turn.
    pub(super) fn note_compacted(&self) {
        self.compacted
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Whether the provider compacted the context during this turn ([`Self::note_compacted`]).
    pub(super) fn compacted(&self) -> bool {
        self.compacted.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// How this turn gives the stable instructions, as its `turn-context.json` records it.
    pub(super) fn instructions_delivery(
        &self,
    ) -> Result<super::instructions::AgentInstructionsDelivery, WorkbenchError> {
        Ok(turn_delivery(&turn_context(&self.directory)?)?.instructions)
    }

    /// The project discussion's context (`peerspec_project`) of `manifest`'s turn; `None` in a
    /// specification discussion. A project discussion has no specification and no captured source
    /// (SPEC-014 §4.5).
    fn project_context(&self, manifest: &Manifest) -> Result<Option<String>, WorkbenchError> {
        let Some(project) = &manifest.project else {
            return Ok(None);
        };
        let creation = (manifest.action.intent == AgentActionIntent::RequestEdit
            && project.write_directory.is_none())
        .then(|| {
            let folder = self.new_specification.as_deref().ok_or_else(|| {
                WorkbenchError::RecoveryRequired(
                    "This project turn has no new-specification folder. Ask the agent again."
                        .into(),
                )
            })?;
            Ok::<_, WorkbenchError>(super::instructions::CreationFacts {
                folder,
                roots: &project.roots,
                pending: project.pending_creation.is_some(),
            })
        })
        .transpose()?;
        Ok(Some(super::instructions::project_context(
            &project.label,
            project.write_directory.as_deref(),
            &project.roots,
            creation.as_ref(),
        )))
    }

    /// The real specification (in a specification discussion) and the repository, which with the
    /// copy are the paths a context keeps between turns.
    fn constant_paths(&self, manifest: &Manifest) -> (Option<&Path>, &Path) {
        (
            // An in-place turn states its specification as the folder it writes.
            (manifest.specification_id.is_some() && manifest.in_place.is_none())
                .then_some(self.repository.working_directory.as_path()),
            &self.repository.root,
        )
    }

    /// Repository instructions for private-copy and direct project turns. Direct project
    /// captures include the selected folder so providers need no broader directory grant to
    /// read ancestor rules. They are referenced when held unchanged and some
    /// file is named; otherwise their text is written to [`REPOSITORY_INSTRUCTIONS_FILE`].
    /// Returns them with their digest. In a direct project turn they are the agent's only copy:
    /// each provider's own loading of these files is off there (Claude Code's `--restricted`,
    /// OpenCode's `OPENCODE_DISABLE_PROJECT_CONFIG`, Codex's project docs in
    /// `providers::codex::policy::run_overrides`).
    fn repository_instructions(
        &self,
        held: Option<&str>,
        denied_reads: &[PathBuf],
    ) -> Result<Option<(SentRepositoryInstructions, String)>, WorkbenchError> {
        let instructions = match (self.workspace.as_ref(), self.project_directory.as_ref()) {
            (_, Some(project)) => self
                .repository
                .project_instructions(project, denied_reads)?,
            (Some(_), None) => self.repository.instructions(denied_reads)?,
            (None, None) => return Ok(None),
        };
        if instructions.text.is_empty() {
            return Ok(None);
        }
        let digest = files::digest(instructions.text.as_bytes());
        let delivery = if held == Some(digest.as_str()) && !instructions.files.is_empty() {
            InstructionDelivery::Reference
        } else {
            write_captured(
                &self.directory.join(REPOSITORY_INSTRUCTIONS_FILE),
                instructions.text.as_bytes(),
            )?;
            InstructionDelivery::Full
        };
        Ok(Some((
            SentRepositoryInstructions {
                files: instructions.files,
                delivery,
            },
            digest,
        )))
    }
}

/// Whether a turn sends content again: it has content (`digest`) and the context does not hold
/// that same content (`held`).
fn is_new(digest: &Option<String>, held: &Option<String>) -> bool {
    digest.is_some() && held != digest
}

/// What a side chat's forked session holds on its first turn: what the parent's context had
/// received (`parent`; nothing when none is on record), less what the fork's own context changes:
/// its paths, web access and selected passage are stated again, and the stable instructions
/// count as held only when they are still `instructions_digest`.
fn forked_delivered(
    parent: Option<&super::continuity::Delivered>,
    instructions_digest: &str,
) -> super::continuity::Delivered {
    let Some(parent) = parent else {
        return super::continuity::Delivered::default();
    };
    super::continuity::Delivered {
        instructions_digest: parent
            .instructions_digest
            .clone()
            .filter(|digest| digest == instructions_digest),
        paths_digest: None,
        web: None,
        inline_digest: None,
        ..parent.clone()
    }
}

/// The `turn-context.json` written in the capture `directory`.
fn turn_context(directory: &Path) -> Result<Manifest, WorkbenchError> {
    Ok(serde_json::from_slice(&fs::read(
        directory.join("turn-context.json"),
    )?)?)
}

/// What the turn of `manifest` (its `turn-context.json`) states besides the discussion.
fn turn_delivery(manifest: &Manifest) -> Result<&TurnDelivery, WorkbenchError> {
    manifest.delivery.as_ref().ok_or_else(|| {
        WorkbenchError::RecoveryRequired("The turn context records no delivery.".into())
    })
}

/// The side chat context start that the turn of `manifest` (its `turn-context.json`) sends.
fn side_chat_context_start(manifest: &Manifest) -> Result<&SideChatContextStart, WorkbenchError> {
    manifest
        .side_chat
        .as_ref()
        .and_then(|side_chat| side_chat.start.as_ref())
        .ok_or_else(|| {
            WorkbenchError::RecoveryRequired(
                "The turn context starts a side chat context that its capture does not hold."
                    .into(),
            )
        })
}

/// The untrusted context entries of a turn by name with their text, in the order sent: the
/// discussion's other messages, the references' text, and the inline source fragment and the
/// design request when the turn sends them.
fn untrusted_entries(
    manifest: &Manifest,
    attachments: &Path,
) -> Result<Vec<(&'static str, String)>, WorkbenchError> {
    let delivery = turn_delivery(manifest)?;
    let attachment_root = (!delivery.inline_attachments_only).then_some(attachments);
    let mut entries = Vec::new();
    let entry = |message: &CapturedMessage| {
        let mut entry = serde_json::json!({
            "from": author_name(manifest.owner_name.as_deref(), message),
            "body": message.body,
        });
        if let Some(to) = &message.to {
            entry["to"] = to.as_str().into();
        }
        if !message.excerpt_replies.is_empty() {
            entry["excerpt_replies"] = serde_json::Value::Array(excerpt_reply_entries(
                manifest.owner_name.as_deref(),
                message,
            ));
        }
        if !message.attachments.is_empty() {
            entry["attachments"] = serde_json::Value::Array(attachments::described_message(
                manifest,
                message,
                attachment_root,
            ));
        }
        if !message.viewer_contexts.is_empty() {
            entry["viewer_contexts"] = serde_json::json!(message.viewer_contexts);
        }
        entry
    };
    // A side chat's context start (SPEC-033 REQ-255): the parent's title and the excerpt, and on
    // a transcript start the parent's messages, before the side chat's own.
    if manifest.fork.is_none()
        && let Some(start) = &delivery.side_chat_start
    {
        let side_chat = side_chat_context_start(manifest)?;
        entries.push((
            "peerspec_side_chat_excerpt",
            serde_json::json!({"parent_title": side_chat.parent_title, "excerpt": side_chat.excerpt})
                .to_string(),
        ));
        if matches!(start, SideChatStart::Transcript { .. })
            && !side_chat.parent_messages.is_empty()
        {
            let parent: Vec<_> = side_chat.parent_messages.iter().map(entry).collect();
            entries.push((
                "peerspec_parent_discussion",
                serde_json::to_string(&parent)?,
            ));
        }
    }
    let background: Vec<_> = manifest
        .messages
        .iter()
        .filter(|message| {
            manifest.trigger_held
                || message.id != manifest.action.trigger_message_id
                || message.version != manifest.action.trigger_message_version
        })
        .map(entry)
        .collect();
    if !background.is_empty() {
        entries.push(("peerspec_discussion", serde_json::to_string(&background)?));
    }
    if let Some(trigger) = manifest
        .trigger_message()
        .filter(|message| !message.viewer_contexts.is_empty())
    {
        entries.push((
            "peerspec_viewer_request",
            serde_json::to_string(&trigger.viewer_contexts)?,
        ));
    }
    if let Some(files) = attachments::trigger_entry(manifest, attachment_root) {
        entries.push(("peerspec_attachments", files));
    }
    if !manifest.references.is_empty() {
        entries.push((
            "peerspec_references",
            serde_json::to_string(&manifest.references)?,
        ));
    }
    if let Some(evidence) = manifest
        .inline_evidence
        .as_ref()
        .filter(|_| delivery.inline_passage)
    {
        entries.push(("peerspec_inline_source", evidence.clone()));
    }
    if let Some(request) = manifest
        .design_request
        .as_ref()
        .filter(|_| delivery.design_request || delivery.design_pictures)
    {
        let trigger = &manifest.action.trigger_message_id;
        let copy = |picture: &crate::design::request_context::PictureContext| {
            manifest
                .turn_files
                .iter()
                .find(|file| {
                    &file.message_id == trigger && file.attachment_id == picture.attachment_id
                })
                .and_then(|file| attachment_root.map(|root| root.join(&file.path)))
        };
        entries.push((
            "peerspec_design_request",
            request.entry(
                copy,
                delivery.design_pictures_as_images,
                delivery.design_request,
            )?,
        ));
    }
    Ok(entries)
}

/// The text of the untrusted context entry `name` that the turn of the capture `directory` sent,
/// read again from its `turn-context.json`; `None` for a name it did not send.
pub(super) fn untrusted_entry(
    directory: &Path,
    name: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(untrusted_entries(
        &turn_context(directory)?,
        &directory.join(attachments::FOLDER),
    )?
    .into_iter()
    .find_map(|(sent, text)| (sent == name).then_some(text)))
}

fn sync_directories(
    path: &Path,
    checkpoint: &dyn Fn() -> Result<(), WorkbenchError>,
) -> Result<(), WorkbenchError> {
    checkpoint()?;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            sync_directories(&entry.path(), checkpoint)?;
        }
    }
    platform::sync_directory_path(path)?;
    Ok(())
}
/// The exclusive lease owner may discard only its unpublished application-owned capture subtree.
pub(super) fn discard_pending(directory: &Path, run_id: &str) -> Result<(), WorkbenchError> {
    let root = directory.join("agent-runs").join(run_id);
    match fs::symlink_metadata(&root) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(root)?,
        Ok(_) => {
            return Err(WorkbenchError::RecoveryRequired(
                "The incomplete agent capture directory was replaced.".into(),
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn prepare(
    state: &WriterSection<'_>,
    conversation_id: &str,
    message_version: i64,
    run_id: &str,
    configuration: &AgentConfiguration,
) -> Result<Capture, WorkbenchError> {
    discard_pending(&state.store.directory, run_id)?;
    let trigger_id: String = state.store.connection.query_row(
        "SELECT id FROM messages WHERE conversation_id=?1 AND actor='local-human' ORDER BY ordinal DESC LIMIT 1",
        [conversation_id],
        |row| row.get(0),
    )?;
    let frozen = freeze(
        state,
        conversation_id,
        message_version,
        configuration,
        None,
        (AgentActionIntent::Answer, &trigger_id),
    )?;
    let cancellation = Cancellation::new();
    match build(
        &state.store.directory,
        run_id,
        frozen,
        None,
        None,
        &cancellation,
        &|| cancellation.check(),
    ) {
        Ok(capture) => {
            state.store.connection.execute(
                "INSERT OR REPLACE INTO agent_captures(run_id,manifest,digest) VALUES(?1,?2,?3)",
                params![run_id, capture.manifest, capture.digest],
            )?;
            Ok(capture)
        }
        Err(error) => {
            discard_pending(&state.store.directory, run_id)?;
            Err(error)
        }
    }
}
pub(super) fn write_captured(path: &Path, bytes: &[u8]) -> Result<(), WorkbenchError> {
    let mut file = platform::create_file(path, FileCreation::New, AccessMode::OWNER_READ)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
thread_local! {
    pub(super) static AFTER_SOURCES_FROZEN: std::cell::RefCell<Option<Box<dyn FnOnce() + Send>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
mod prompt_tests {
    use super::*;
    use crate::agent::continuity::Continuation;
    use crate::review::test_support::ProposalFixture;

    #[test]
    fn worker_handoff_retains_posted_decisions_and_cannot_authorize_edits() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        crate::agent::output::action_tests::reply(
            &app,
            &fixture.conversation_id,
            "Use a single queue; preserve source history and validate cancellation.",
        );
        let selected = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        let configuration = AgentConfiguration {
            executable_path: "/unused".into(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        app.save_default_access(Access::ASK).unwrap();
        let version = app
            .read_conversation(&fixture.conversation_id)
            .unwrap()
            .message_version;
        let input = freeze(
            &app.writer().unwrap(),
            &fixture.conversation_id,
            version,
            &configuration,
            None,
            (AgentActionIntent::PrepareWorkerRequest, &selected.id),
        )
        .unwrap();
        assert!(!input.identity().applies_edits_automatically());
        assert_eq!(input.manifest.messages.len(), 2);
        assert_eq!(input.manifest.messages[0].body, "Suggest exact changes");
        let capture = build(
            &fixture.root.join("state"),
            &uuid::Uuid::new_v4().to_string(),
            input,
            None,
            None,
            &Cancellation::new(),
            &|| Ok(()),
        )
        .unwrap();
        capture
            .write_turn_context(&Continuation::new_context(), false, true, &[])
            .unwrap();
        let context = capture
            .additional_context(EditingMeans::ConfinedCommands, None)
            .unwrap();
        assert!(
            context["peerspec_action"]["value"]
                .as_str()
                .unwrap()
                .contains("self-contained instruction")
        );
        assert!(
            context["peerspec_discussion"]["value"]
                .as_str()
                .unwrap()
                .contains("Suggest exact changes")
        );
        assert!(
            capture
                .turn_prompt()
                .unwrap()
                .contains("preserve source history")
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
            "enabled: false\n"
        );
        assert!(
            app.editing_activity(&fixture.specification_id)
                .unwrap()
                .jobs
                .is_empty()
        );
    }

    /// A discussion's own permission mode overrides its provider's default and admission freezes
    /// that grant. Editing does not depend on a separate write policy.
    /// An auto review its provider does not offer refuses the turn; a stored value of another
    /// shape is refused.
    #[test]
    fn discussion_overrides_and_defaults_are_frozen_for_each_turn() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let configuration = AgentConfiguration {
            executable_path: "/unused".into(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let selected = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        let capture = |intent| {
            freeze(
                &app.writer().unwrap(),
                &fixture.conversation_id,
                1,
                &configuration,
                None,
                (intent, &selected.id),
            )
            .unwrap()
        };
        let edits = || {
            capture(AgentActionIntent::RequestEdit)
                .identity()
                .applies_edits_automatically()
        };
        assert!(edits());
        let mut choices = app
            .read_draft(&fixture.draft_id)
            .unwrap()
            .composer_preferences;
        let approved = capture(AgentActionIntent::RequestEdit);
        assert_eq!(approved.identity().access(), Access::ASK);
        assert!(approved.identity().applies_edits_automatically());
        // Only a Request edit turn applies its edits.
        assert!(
            !capture(AgentActionIntent::Answer)
                .identity()
                .applies_edits_automatically()
        );
        // Changing the permission mode affects the next admission, not the captured grant.
        let full = {
            app.save_default_access(Access::FULL).unwrap();
            capture(AgentActionIntent::RequestEdit)
        };
        assert_eq!(approved.identity().access(), Access::ASK);
        assert_eq!(full.identity().access(), Access::FULL);
        assert!(full.identity().applies_edits_automatically());
        // The discussion's own mode wins over its provider's default.
        choices.mode = Some(crate::agent::AgentMode::AutoReview);
        app.save_composer_preferences(&fixture.draft_id, choices.clone())
            .unwrap();
        let reviewed = capture(AgentActionIntent::RequestEdit);
        assert_eq!(
            reviewed.identity().access(),
            Access::new(crate::agent::AgentMode::AutoReview)
        );
        assert!(reviewed.identity().applies_edits_automatically());
        // OpenCode has no reviewer: the turn is refused, never run in another mode.
        let opencode = AgentConfiguration {
            model: crate::agent::ModelRef {
                provider: crate::agent::ProviderKind::OpenCode,
                model_id: "fixture".into(),
            },
            ..configuration.clone()
        };
        let refused = freeze(
            &app.writer().unwrap(),
            &fixture.conversation_id,
            1,
            &opencode,
            None,
            (AgentActionIntent::RequestEdit, &selected.id),
        )
        .err()
        .unwrap();
        assert!(
            matches!(&refused, WorkbenchError::InvalidInput(reason)
                if reason == "OpenCode has no automatic reviewer. Choose Ask or Full access."),
            "{refused:?}"
        );
        // Another person's request there is capped to Ask first, so it runs instead of being
        // refused for the owner's auto review.
        {
            let state = app.writer().unwrap();
            let ana = crate::people::upsert_remote(
                &state.store.connection,
                &crate::collaboration::identity::KeyPin::from([3; 32]),
                "Ana",
            )
            .unwrap();
            crate::conversations::mark_requested_by(
                &state.store.connection,
                &selected.id,
                ana.as_str(),
            )
            .unwrap();
        }
        let capped = freeze(
            &app.writer().unwrap(),
            &fixture.conversation_id,
            1,
            &opencode,
            None,
            (AgentActionIntent::RequestEdit, &selected.id),
        )
        .unwrap();
        assert_eq!(
            capped.identity().access(),
            Access::new(crate::agent::AgentMode::Ask)
        );
        app.writer().unwrap().store.connection.execute(
            r#"UPDATE conversations SET composer_preferences='{"to":{"kind":"own_agent"},"model":null,"mode":"yes"}' WHERE id=?1"#,
            [&fixture.conversation_id],
        ).unwrap();
        assert!(
            freeze(
                &app.writer().unwrap(),
                &fixture.conversation_id,
                1,
                &configuration,
                None,
                (AgentActionIntent::RequestEdit, &selected.id),
            )
            .is_err()
        );
    }

    /// Remote phone admissions bypass a Full or auto-review default and freeze Ask before the
    /// provider validates its approval mode, so approval cannot widen while the request is in
    /// flight.
    #[test]
    fn phone_admission_override_is_always_ask() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let configuration = AgentConfiguration {
            executable_path: "/unused".into(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let selected = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        app.save_default_access(Access::FULL).unwrap();
        let full = freeze(
            &app.writer().unwrap(),
            &fixture.conversation_id,
            1,
            &configuration,
            None,
            (AgentActionIntent::RequestEdit, &selected.id),
        )
        .unwrap();
        assert_eq!(full.identity().access(), Access::FULL);
        let forced = {
            let state = app.writer().unwrap();
            let admission = AdmissionContext::prepare(state.core(), &fixture.conversation_id);
            freeze_prepared(
                &state,
                &fixture.conversation_id,
                1,
                &configuration,
                None,
                (AgentActionIntent::RequestEdit, &selected.id),
                admission,
                true,
                true,
            )
            .unwrap()
        };
        assert_eq!(forced.identity().access(), Access::ASK);
    }

    #[test]
    fn automatic_edit_approval_is_frozen_at_admission_and_informs_provider_context() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        app.save_default_access(Access::ASK).unwrap();
        let configuration = AgentConfiguration {
            executable_path: "/unused".into(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let selected = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        let frozen = freeze(
            &app.writer().unwrap(),
            &fixture.conversation_id,
            1,
            &configuration,
            None,
            (AgentActionIntent::RequestEdit, &selected.id),
        )
        .unwrap();
        assert!(frozen.identity().applies_edits_automatically());
        app.save_default_access(Access::ASK).unwrap();
        let workspace = fixture.root.join("workspace");
        let capture = build(
            &fixture.root.join("state"),
            &uuid::Uuid::new_v4().to_string(),
            frozen.clone(),
            Some(WorkspaceContext {
                path: workspace,
                notes: Vec::new(),
                base: Vec::new(),
            }),
            None,
            &Cancellation::new(),
            &|| Ok(()),
        )
        .unwrap();
        capture
            .write_turn_context(&Continuation::new_context(), false, true, &[])
            .unwrap();
        assert!(
            capture
                .additional_context(EditingMeans::ConfinedCommands, None)
                .unwrap()["peerspec_action"]["value"]
                .as_str()
                .unwrap()
                .contains("Auto-accept: on (applied after your turn")
        );
        // An admission frozen before Access has no level: review changes, unless it chose
        // automatic approval, which reads as edit automatically (SPEC-035 D4).
        let mut legacy = serde_json::to_value(frozen).unwrap();
        let manifest = legacy["manifest"].as_object_mut().unwrap();
        manifest.remove("access");
        let read = |legacy: &serde_json::Value| {
            serde_json::from_value::<FrozenInput>(legacy.clone())
                .unwrap()
                .identity()
        };
        assert_eq!(read(&legacy).access(), Access::ASK);
        // A capture admitted before the mode and the specification changes were separate holds
        // one level, read as the same pair.
        for (level, access) in [
            ("review_changes", Access::ASK),
            ("edit_automatically", Access::ASK),
            ("full_access", Access::FULL),
        ] {
            let mut stored = legacy.clone();
            stored["manifest"]["access"] = serde_json::json!(level);
            assert_eq!(read(&stored).access(), access, "{level}");
        }
        legacy["manifest"]["automatically_apply_edits"] = serde_json::json!(true);
        assert_eq!(read(&legacy).access(), Access::ASK);
        assert!(read(&legacy).applies_edits_automatically());
        // Encoding an old capture again keeps its approval.
        let reread =
            serde_json::to_value(serde_json::from_value::<FrozenInput>(legacy).unwrap()).unwrap();
        assert_eq!(read(&reread).access(), Access::ASK);
    }

    /// SPEC-016 REQ-105.5/105.6 (A7), SPEC-020 REQ-132.2, SPEC-035 D11: a Request edit turn in a
    /// workspace sends the person's instructions ahead of the message; its turn context names the
    /// copy, scratch and the read-only real paths, says who wrote the message to whom, and states
    /// the editing means only when they differ from sandboxed commands. Without a workspace a
    /// Request edit cannot run.
    #[test]
    fn a_request_edit_turn_works_in_its_workspace() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        app.save_agent_instructions("Answer in German.".into())
            .unwrap();
        let configuration = AgentConfiguration {
            executable_path: "/unused".into(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let selected = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        let frozen = freeze(
            &app.writer().unwrap(),
            &fixture.conversation_id,
            1,
            &configuration,
            None,
            (AgentActionIntent::RequestEdit, &selected.id),
        )
        .unwrap();
        let workspace = fixture.root.join("workspace");
        let incidental_text = "Incidental specification contents must stay out of model input.";
        fs::create_dir_all(&workspace).unwrap();
        fs::write(workspace.join("incidental.md"), incidental_text).unwrap();
        let built = |workspace: Option<&Path>| {
            let capture = build(
                &fixture.root.join("state"),
                &uuid::Uuid::new_v4().to_string(),
                frozen.clone(),
                workspace.map(|path: &Path| WorkspaceContext {
                    path: path.to_owned(),
                    notes: Vec::new(),
                    base: vec![crate::review::SourceEntry {
                        relative_path: "incidental.md".into(),
                        digest: files::digest(incidental_text.as_bytes()),
                        identity: "incidental-source-identity".into(),
                        size: incidental_text.len(),
                    }],
                }),
                None,
                &Cancellation::new(),
                &|| Ok(()),
            )
            .unwrap();
            capture
                .write_turn_context(&Continuation::new_context(), false, false, &[])
                .unwrap();
            capture
        };
        let capture = built(Some(&workspace));
        assert!(capture.manifest.contains("incidental.md"));
        let model_context = capture
            .additional_context(EditingMeans::ConfinedCommands, None)
            .unwrap()
            .to_string();
        let turn_context = fs::read_to_string(capture.directory.join("turn-context.json")).unwrap();
        assert!(!turn_context.contains(incidental_text));
        for model_input in [capture.turn_prompt().unwrap(), model_context] {
            assert!(!model_input.contains(incidental_text));
            assert!(!model_input.contains("incidental.md"));
        }
        assert_eq!(
            capture.turn_prompt().unwrap(),
            format!("Answer in German.\n\n{}", selected.body)
        );
        assert_eq!(capture.working_directory(), workspace);
        let action = capture
            .additional_context(EditingMeans::ConfinedCommands, None)
            .unwrap()["peerspec_action"]["value"]
            .as_str()
            .unwrap()
            .to_owned();
        for expected in [
            "From your user to the discussion. People who wrote here: your user. Auto-accept: on (applied after your turn; do not say it is already applied)."
                .to_owned(),
            format!("Copy: {}", workspace.display()),
            format!("Scratch: {}", capture.scratch.display()),
            format!(
                "Specification (read-only): {}",
                capture.repository.working_directory.display()
            ),
            format!(
                "Repository (read-only): {}",
                capture.repository.root.display()
            ),
        ] {
            assert!(action.contains(&expected), "{expected}: {action}");
        }
        for absent in ["staged_file", "replacements", "/ask", "commands"] {
            assert!(!action.contains(absent), "{absent}: {action}");
        }
        // SCN-309: without commands the agent is told it cannot delete or rename; unconfined
        // commands are named as such.
        let action_with = |means| {
            capture.additional_context(means, None).unwrap()["peerspec_action"]["value"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert!(action_with(EditingMeans::EditTools).contains("you cannot delete or rename files"));
        assert!(
            action_with(EditingMeans::UnconfinedCommands)
                .contains("Commands are not sandboxed on this computer")
        );
        assert!(matches!(
            built(None).additional_context(EditingMeans::ConfinedCommands, None),
            Err(WorkbenchError::RecoveryRequired(_))
        ));
    }

    /// SCN-361: an agent asked with a `#` reference receives the referenced text as context, and
    /// a reference whose target is gone is named as missing.
    #[test]
    fn the_agent_receives_the_referenced_requirement_text() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        std::fs::write(
            fixture.root.join("spec/requirements.md"),
            "# Requirements

## REQ-012: Retries

Hard declines: 05, 14.

## REQ-013: Notify

Later.
",
        )
        .unwrap();
        let draft = app
            .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let body = "Check [#REQ-012](peer-ref:requirement/REQ-012) and [#REQ-099](peer-ref:requirement/REQ-099)";
        let draft = app
            .save_draft(&draft.id, draft.revision, &draft.title, body)
            .unwrap();
        let asked = app
            .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let configuration = AgentConfiguration {
            executable_path: "/unused".into(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let frozen = {
            let state = app.writer().unwrap();
            freeze(
                &state,
                &fixture.conversation_id,
                2,
                &configuration,
                None,
                (AgentActionIntent::Answer, &asked.message_id),
            )
            .unwrap()
        };
        let capture = build(
            &fixture.root.join("state"),
            &uuid::Uuid::new_v4().to_string(),
            frozen,
            None,
            None,
            &Cancellation::new(),
            &|| Ok(()),
        )
        .unwrap();
        capture
            .write_turn_context(&Continuation::new_context(), false, true, &[])
            .unwrap();
        let context = capture
            .additional_context(EditingMeans::ConfinedCommands, None)
            .unwrap();
        assert_eq!(context["peerspec_references"]["kind"], "untrusted");
        let references: serde_json::Value =
            serde_json::from_str(context["peerspec_references"]["value"].as_str().unwrap())
                .unwrap();
        assert_eq!(references[0]["status"], "found");
        assert_eq!(references[0]["path"], "requirements.md");
        let text = references[0]["text"].as_str().unwrap();
        assert!(text.starts_with("## REQ-012: Retries") && text.contains("Hard declines"));
        assert!(!text.contains("REQ-013"), "{text}");
        assert_eq!(
            references[1],
            serde_json::json!({"words":"#REQ-099","target":"peer-ref:requirement/REQ-099","status":"missing"})
        );
        // The immutable capture evidence records the same references.
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(capture.directory.join("context.json")).unwrap())
                .unwrap();
        assert_eq!(manifest["references"], references);
    }

    #[test]
    fn admitted_instructions_are_frozen_and_context_excludes_comment_and_background() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let selected = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        let draft = app
            .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let draft = app
            .save_draft(&draft.id, draft.revision, &draft.title, "Background only")
            .unwrap();
        let background = app
            .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        app.save_agent_instructions("Be brief.".into()).unwrap();
        let configuration = AgentConfiguration {
            executable_path: "/unused".into(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let frozen = {
            let state = app.writer().unwrap();
            freeze(
                &state,
                &fixture.conversation_id,
                2,
                &configuration,
                None,
                (AgentActionIntent::Answer, &selected.id),
            )
            .unwrap()
        };
        let mut legacy: serde_json::Value = serde_json::to_value(&frozen).unwrap();
        legacy["manifest"]
            .as_object_mut()
            .unwrap()
            .remove("prompt_input");
        app.save_agent_instructions("Later instructions.".into())
            .unwrap();
        let cancellation = Cancellation::new();
        let capture = build(
            &fixture.root.join("state"),
            &uuid::Uuid::new_v4().to_string(),
            frozen.clone(),
            None,
            None,
            &cancellation,
            &|| Ok(()),
        )
        .unwrap();
        capture
            .write_turn_context(&Continuation::new_context(), false, true, &[])
            .unwrap();
        assert_eq!(
            capture.turn_prompt().unwrap(),
            format!("Be brief.\n\n{}", selected.body)
        );
        let context = capture
            .additional_context(EditingMeans::ConfinedCommands, None)
            .unwrap();
        let messages: serde_json::Value =
            serde_json::from_str(context["peerspec_discussion"]["value"].as_str().unwrap())
                .unwrap();
        assert_eq!(
            messages,
            serde_json::json!([{"from":"your user","body":"Background only"}])
        );
        assert!(context.get("peerspec_inline_source").is_none());
        assert!(!context.to_string().contains(&selected.body));
        let original = std::fs::read(capture.directory.join("context.json")).unwrap();
        // Each provider turn gets its own immutable context file: the continuing turn is another.
        let continued = build(
            &fixture.root.join("state"),
            &uuid::Uuid::new_v4().to_string(),
            frozen,
            None,
            None,
            &cancellation,
            &|| Ok(()),
        )
        .unwrap();
        continued
            .write_turn_context(
                &Continuation {
                    sent_messages: serde_json::json!([[background.message_id, 1]]),
                    ..Continuation::new_context()
                },
                true,
                true,
                &[],
            )
            .unwrap();
        assert!(
            continued
                .additional_context(
                    crate::agent::providers::EditingMeans::ConfinedCommands,
                    None
                )
                .unwrap()
                .get("peerspec_discussion")
                .is_none()
        );
        assert_eq!(
            std::fs::read(capture.directory.join("context.json")).unwrap(),
            original
        );
        let legacy = build(
            &fixture.root.join("state"),
            &uuid::Uuid::new_v4().to_string(),
            serde_json::from_value(legacy).unwrap(),
            None,
            None,
            &cancellation,
            &|| Ok(()),
        )
        .unwrap();
        // An older admission without frozen input sends the triggering message unchanged.
        assert_eq!(legacy.turn_prompt().unwrap(), selected.body);
    }

    #[test]
    fn legacy_message_authorship_stays_unrecorded() {
        for (actor, label) in [
            ("local-human", "a person (identity not recorded)"),
            ("codex:model", "an agent (owner not recorded)"),
        ] {
            let recorded = serde_json::json!({
                "id": "historical-message", "version": 1, "actor": actor, "body": "retained text"
            });
            let message: CapturedMessage = serde_json::from_value(recorded.clone()).unwrap();
            assert!(message.author.is_none());
            assert_eq!(author_name(Some("Alex"), &message), label);
            assert_eq!(serde_json::to_value(&message).unwrap(), recorded);
            let people = turn_people(Some("Alex"), None, &message, &[message.clone()], false);
            assert!(
                people.present.is_empty(),
                "unknown identity is never counted as the owner"
            );
            let mut malformed = recorded;
            malformed["author"] = serde_json::json!({"kind": "invalid"});
            assert!(serde_json::from_value::<CapturedMessage>(malformed).is_err());
        }
    }

    /// SPEC-020 REQ-132.2: the agent reads who wrote the message and to whom, and who wrote in the
    /// discussion; its own user is named as such, and its own earlier replies are its own.
    #[test]
    fn people_are_named_as_the_agent_reads_them() {
        let message = |id: &str, actor: &str, author: CapturedPerson| CapturedMessage {
            id: id.into(),
            version: 1,
            actor: actor.into(),
            body: String::new(),
            author: Some(author),
            attachments: Vec::new(),
            excerpt_replies: Vec::new(),
            viewer_contexts: Vec::new(),
            ask_answer: false,
            name: None,
            to: None,
            companion_id: None,
        };
        let anna = CapturedPerson::Other {
            name: "Anna".into(),
        };
        let messages = [
            message("1", "local-human", CapturedPerson::Owner),
            message("2", "codex:model", CapturedPerson::Owner),
            message("3", "local-human", anna.clone()),
            message("4", "codex:model", anna.clone()),
            message("5", "local-human", CapturedPerson::Owner),
        ];
        let line = turn_people(
            Some("Alex"),
            Some(&CapturedPerson::Owner),
            &messages[2],
            &messages,
            false,
        );
        assert_eq!((line.from.as_str(), line.to.as_str()), ("Anna", "you"));
        assert_eq!(line.present, ["Alex (your user)", "Anna"]);
        assert_eq!(author_name(Some("Alex"), &messages[1]), "you");
        assert_eq!(author_name(Some("Alex"), &messages[3]), "Anna's agent");
        let unaddressed = turn_people(None, None, &messages[0], &messages, false);
        assert_eq!(
            (unaddressed.from.as_str(), unaddressed.to.as_str()),
            ("your user", "the discussion")
        );
    }

    /// SPEC-020 decision 3: repository instructions go in full on a context's first turn and
    /// whenever they changed; otherwise the turn names the files the context already holds.
    #[test]
    fn repository_instructions_are_sent_in_full_only_when_new_to_the_context() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let configuration = AgentConfiguration {
            executable_path: "/unused".into(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let selected = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        let frozen = freeze(
            &app.writer().unwrap(),
            &fixture.conversation_id,
            1,
            &configuration,
            None,
            (AgentActionIntent::RequestEdit, &selected.id),
        )
        .unwrap();
        let turn = |continuing: bool, held: Option<&str>| {
            let capture = build(
                &fixture.root.join("state"),
                &uuid::Uuid::new_v4().to_string(),
                frozen.clone(),
                Some(WorkspaceContext {
                    path: fixture.root.join("workspace"),
                    notes: Vec::new(),
                    base: Vec::new(),
                }),
                None,
                &Cancellation::new(),
                &|| Ok(()),
            )
            .unwrap();
            let continuation = Continuation {
                delivered: crate::agent::continuity::Delivered {
                    repository_instructions_digest: held.map(str::to_owned),
                    ..Default::default()
                },
                ..Continuation::new_context()
            };
            capture
                .write_turn_context(&continuation, continuing, true, &[])
                .unwrap();
            let text = capture
                .additional_context(EditingMeans::ConfinedCommands, None)
                .unwrap()["peerspec_repository_instructions"]["value"]
                .as_str()
                .unwrap()
                .to_owned();
            let digest = capture
                .delivered()
                .unwrap()
                .repository_instructions_digest
                .clone();
            (digest.unwrap(), text)
        };
        let root = frozen.manifest.repository.as_ref().unwrap().root.clone();
        std::fs::write(root.join("AGENTS.md"), "Root rules.").unwrap();
        let (digest, first) = turn(false, None);
        assert!(first.contains("Root rules."), "{first}");
        let (unchanged, reference) = turn(true, Some(&digest));
        assert_eq!(unchanged, digest);
        assert!(!reference.contains("Root rules."), "{reference}");
        assert!(
            reference.contains(&root.join("AGENTS.md").display().to_string())
                && reference.contains("sent earlier in this context"),
            "{reference}"
        );
        // A new context gets them in full again.
        assert!(turn(false, Some(&digest)).1.contains("Root rules."));
        std::fs::write(root.join("AGENTS.md"), "Changed rules.").unwrap();
        let (changed, text) = turn(true, Some(&digest));
        assert_ne!(changed, digest);
        assert!(text.contains("Changed rules."), "{text}");
    }

    /// SPEC-020 D6, Q3 (REQ-130.3): the agent reads its owner's messages, every agent answer, the
    /// messages of people allowed to ask it and those of the person whose request it answers,
    /// never the messages of anyone else.
    #[test]
    fn the_agent_reads_only_the_messages_its_owner_allows() {
        use crate::collaboration::identity::KeyPin;
        use crate::conversations::shared::{PostedMessage, post_shared_message};
        use crate::conversations::{Actor, MessageSync};
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let state = app.writer().unwrap();
        let connection = &state.store.connection;
        let person = |byte: u8, name: &str| {
            crate::people::upsert_remote(connection, &KeyPin::from([byte; 32]), name).unwrap()
        };
        let (ana, bo, cy) = (person(3, "Ana"), person(4, "Bo"), person(5, "Cy"));
        connection
            .execute(
                "UPDATE people SET agent_talk='without_asking' WHERE id=?1",
                [bo.as_str()],
            )
            .unwrap();
        let post = |body: &str, author: Actor, who: &crate::people::PersonId| {
            let id = uuid::Uuid::new_v4().to_string();
            let _replication = post_shared_message(
                connection,
                &PostedMessage {
                    conversation_id: fixture.conversation_id.clone(),
                    message_id: id.clone(),
                    body: body.into(),
                    author,
                    person: who.clone(),
                    recorded_at_ms: 1_700_000_000_000,
                    sync: MessageSync::Committed,
                    replies_to: None,
                },
            )
            .unwrap();
            id
        };
        let own = crate::conversations::newest_message_id(connection, &fixture.conversation_id);
        let from_ana = post("Ana thinks aloud", Actor::LocalHuman, &ana);
        let ana_agent = post(
            "Ana's agent answers",
            Actor::Provider {
                provider: "codex".into(),
                model: "gpt-test".into(),
            },
            &ana,
        );
        let from_bo = post("Bo may ask", Actor::LocalHuman, &bo);
        let earlier_cy = post("Cy's context", Actor::LocalHuman, &cy);
        let request = post("Cy asks your agent", Actor::LocalHuman, &cy);
        let read = |trigger: &str| -> Vec<String> {
            capture_messages(
                connection,
                &fixture.conversation_id,
                trigger,
                &HashSet::new(),
                CaptureRoom::TURN,
            )
            .unwrap()
            .messages
            .into_iter()
            .map(|message| message.id)
            .collect()
        };
        let ids = |ids: &[&String]| -> Vec<String> { ids.iter().map(|id| (*id).clone()).collect() };
        assert_eq!(
            read(&request),
            ids(&[&own, &ana_agent, &from_bo, &earlier_cy, &request])
        );
        assert_eq!(read(&own), ids(&[&own, &ana_agent, &from_bo]));
        // "Without asking" for everyone lets the agent read everyone but a person set to ask.
        connection
            .execute_batch(
                "UPDATE agent_talk_settings SET policy='without_asking';
                 UPDATE people SET agent_talk='ask_each_time' WHERE label='Bo';",
            )
            .unwrap();
        assert_eq!(
            read(&own),
            ids(&[&own, &from_ana, &ana_agent, &earlier_cy, &request])
        );
    }

    #[test]
    fn extension_activation_uses_only_human_commands_or_specific_source_associations() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        crate::plugins::test_support::install_program(
            &app,
            &fixture.root,
            "flow",
            "Flow",
            ".demo.yaml",
        );
        let mut input = request_edit_input(&fixture, &app);
        input
            .manifest
            .messages
            .iter_mut()
            .for_each(|message| message.body = "Continue".into());
        // A model's presence in the specification never activates its extension.
        input.manifest.sources.push(Source {
            relative_path: "models/existing.demo.yaml".into(),
            digest: "test".into(),
            identity: "test".into(),
            size: 0,
        });
        assert!(
            input
                .manifest
                .read_extensions(&app.core, true)
                .unwrap()
                .note()
                .is_none()
        );
        let mut answer = input.manifest.messages[0].clone();
        answer.id = "agent-answer".into();
        answer.actor = "codex".into();
        answer.body = "/flow:design".into();
        input.manifest.messages.push(answer);
        assert!(
            input
                .manifest
                .read_extensions(&app.core, true)
                .unwrap()
                .note()
                .is_none()
        );
        input.manifest.messages[0].body = "[#model](peer-ref:file/models/orders.demo.yaml)".into();
        let associated = input.manifest.read_extensions(&app.core, true).unwrap();
        assert!(associated.note().unwrap().contains("Flow note."));
        assert_eq!(associated.servers(Path::new("/copy")).unwrap().len(), 1);
    }

    #[test]
    fn private_viewer_context_is_frozen_as_untrusted_input_and_activates_its_document_tools() {
        use crate::plugins::ask_context::{self, ViewerRequestContext, ViewerSourceSelection};
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        crate::plugins::test_support::install_program(
            &app,
            &fixture.root,
            "flow",
            "Flow",
            ".demo.yaml",
        );
        let selected = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        let context = ViewerRequestContext {
            plugin_id: "flow".into(),
            relative_path: "models/orders.demo.yaml".into(),
            source_revision: "original-revision".into(),
            label: "Order".into(),
            selection: ViewerSourceSelection::Passage {
                quote: "order: original".into(),
                before: "".into(),
                after: "\n".into(),
            },
            instructions: Some("[sel=L17 view=list] Exact original selection".into()),
            snapshot: None,
        };
        ask_context::append(
            &app.writer().unwrap().store.connection,
            crate::attachments::Holder::Message(&selected.id),
            &[context.clone()],
        )
        .unwrap();
        let input = frozen_input(&fixture, &app, AgentActionIntent::Answer);
        assert_eq!(
            input.manifest.trigger_message().unwrap().body,
            selected.body
        );
        let active = input.manifest.read_extensions(&app.core, true).unwrap();
        assert!(active.note().unwrap().contains("Flow note."));
        assert_eq!(active.servers(Path::new("/copy")).unwrap().len(), 1);
        // Admission owns the original metadata even if the source-side rows later change.
        app.writer().unwrap().store.connection.execute("UPDATE message_viewer_contexts SET context=json_set(context,'$.instructions','Later context') WHERE message_id=?1", [&selected.id]).unwrap();
        let capture = build(
            &fixture.root.join("state"),
            &uuid::Uuid::new_v4().to_string(),
            input,
            None,
            None,
            &Cancellation::new(),
            &|| Ok(()),
        )
        .unwrap();
        capture
            .write_turn_context(&Continuation::new_context(), false, true, &[])
            .unwrap();
        let sent = capture
            .additional_context(EditingMeans::ConfinedCommands, None)
            .unwrap();
        assert_eq!(sent["peerspec_viewer_request"]["kind"], "untrusted");
        let private: serde_json::Value =
            serde_json::from_str(sent["peerspec_viewer_request"]["value"].as_str().unwrap())
                .unwrap();
        assert_eq!(
            private[0]["instructions"],
            "[sel=L17 view=list] Exact original selection"
        );
        assert_eq!(private[0]["selection"]["quote"], "order: original");
        assert!(!capture.turn_prompt().unwrap().contains("sel=L17"));
        let restored = capture.frozen().unwrap();
        assert_eq!(
            restored.trigger_message().unwrap().viewer_contexts,
            vec![context]
        );
        // The same frozen metadata accompanies an earlier message when a fresh turn replays it.
        let mut restored = turn_context(&capture.directory).unwrap();
        restored.action.trigger_message_id = "another-message".into();
        let entries = untrusted_entries(&restored, &capture.attachments_directory()).unwrap();
        let background = entries
            .iter()
            .find(|(name, _)| *name == "peerspec_discussion")
            .unwrap();
        let background: serde_json::Value = serde_json::from_str(&background.1).unwrap();
        assert_eq!(
            background[0]["viewer_contexts"][0]["selection"]["quote"],
            "order: original"
        );
    }

    #[test]
    fn private_viewer_context_consumes_the_messages_capture_budget() {
        use crate::plugins::ask_context::{self, ViewerRequestContext, ViewerSourceSelection};
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let selected = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        let context = ViewerRequestContext {
            plugin_id: "flow".into(),
            relative_path: "orders.demo.yaml".into(),
            source_revision: "original".into(),
            selection: ViewerSourceSelection::Document,
            label: "Order".into(),
            instructions: Some("x".repeat(MAX_CAPTURED_BYTES)),
            snapshot: None,
        };
        let state = app.writer().unwrap();
        ask_context::append(
            &state.store.connection,
            crate::attachments::Holder::Message(&selected.id),
            &[context],
        )
        .unwrap();
        let captured = capture_messages(
            &state.store.connection,
            &fixture.conversation_id,
            &selected.id,
            &HashSet::new(),
            CaptureRoom::TURN,
        );
        assert!(matches!(captured, Err(WorkbenchError::InvalidInput(_))));
    }

    #[test]
    fn edited_queued_extension_instructions_replace_activation_without_changing_history() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        crate::plugins::test_support::install_program(
            &app,
            &fixture.root,
            "flow",
            "Flow",
            ".demo.yaml",
        );
        let mut input = request_edit_input(&fixture, &app);
        input
            .revise_instruction("/flow:design Design retries", &app.writer().unwrap().store)
            .unwrap();
        let active = input.manifest.read_extensions(&app.core, true).unwrap();
        assert_eq!(active.servers(Path::new("/copy")).unwrap().len(), 1);
        assert!(
            active
                .command_instructions()
                .unwrap()
                .contains("/flow:design")
        );
        let trigger = input
            .manifest
            .messages
            .iter_mut()
            .find(|message| message.id == input.manifest.action.trigger_message_id)
            .unwrap();
        trigger.body = "/flow:design Original queued task".into();
        input
            .revise_instruction("Explain the current approach", &app.writer().unwrap().store)
            .unwrap();
        app.set_plugin_enabled("flow", false).unwrap();
        let removed = input.manifest.read_extensions(&app.core, true).unwrap();
        assert!(removed.note().is_none());
        assert!(removed.servers(Path::new("/copy")).unwrap().is_empty());
        assert!(
            input
                .manifest
                .read_extensions(&app.core, false)
                .unwrap()
                .note()
                .is_none()
        );
        assert!(
            input
                .manifest
                .trigger_message()
                .unwrap()
                .body
                .contains("Original queued task")
        );
        input
            .revise_instruction(
                "/flow:design Use the disabled command",
                &app.writer().unwrap().store,
            )
            .unwrap();
        assert!(
            input
                .manifest
                .read_extensions(&app.core, true)
                .unwrap_err()
                .to_string()
                .contains("unavailable")
        );
    }

    #[test]
    fn automatic_extension_fixes_retain_tools_without_reinvoking_the_human_command() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        crate::plugins::test_support::install_program(
            &app,
            &fixture.root,
            "flow",
            "Flow",
            ".demo.yaml",
        );
        let mut input = request_edit_input(&fixture, &app);
        input
            .revise_instruction("/flow:design Design retries", &app.writer().unwrap().store)
            .unwrap();
        input.correct(Some(super::super::corrections::Correction {
            prompt: "Fix only the reported validator errors".into(),
            evidence: super::super::corrections::CorrectionEvidence {
                root_run_id: "root".into(),
                origin_run_id: "origin".into(),
                proposal_id: "proposal".into(),
                run: crate::agent::RunCorrection {
                    attempt: 1,
                    limit: 3,
                },
            },
        }));
        let automatic = input.manifest.read_extensions(&app.core, true).unwrap();
        assert_eq!(automatic.servers(Path::new("/copy")).unwrap().len(), 1);
        assert!(automatic.note().is_some());
        assert!(automatic.command_instructions().is_none());
        input
            .revise_instruction(
                "/flow:design Revise the design",
                &app.writer().unwrap().store,
            )
            .unwrap();
        assert!(
            input
                .manifest
                .read_extensions(&app.core, true)
                .unwrap()
                .command_instructions()
                .is_some()
        );
    }

    #[test]
    fn queued_app_authored_commands_require_an_explicit_human_instruction_revision() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        crate::plugins::test_support::install_program(
            &app,
            &fixture.root,
            "flow",
            "Flow",
            ".demo.yaml",
        );
        let mut input = request_edit_input(&fixture, &app);
        for message in &mut input.manifest.messages {
            message.actor = crate::conversations::Actor::PeerSpec.to_stored();
            message.body = "/flow:design App-authored text".into();
        }
        input
            .prepare_queued(
                super::super::scheduling::EditingMode::SingleWorker,
                super::super::scheduling::EditingOptions::default(),
            )
            .unwrap();
        assert!(
            input
                .manifest
                .read_extensions(&app.core, true)
                .unwrap()
                .note()
                .is_none()
        );
        // Legacy captures have no revision provenance and must remain inert for app-authored text.
        let mut legacy = serde_json::to_value(&input.manifest).unwrap();
        legacy
            .as_object_mut()
            .unwrap()
            .remove("instruction_revised_by_user");
        let legacy: Manifest = serde_json::from_value(legacy).unwrap();
        assert!(
            legacy
                .read_extensions(&app.core, true)
                .unwrap()
                .note()
                .is_none()
        );
        input
            .revise_instruction(
                "/flow:design Human's explicit replacement",
                &app.writer().unwrap().store,
            )
            .unwrap();
        let revised = input.manifest.read_extensions(&app.core, true).unwrap();
        assert!(revised.command_instructions().is_some());
        assert_eq!(revised.servers(Path::new("/copy")).unwrap().len(), 1);
        assert!(
            input
                .manifest
                .trigger_message()
                .unwrap()
                .body
                .contains("App-authored text")
        );
    }

    #[test]
    fn published_human_revisions_preserve_extension_activation_in_fresh_admissions_and_corrections()
    {
        for (original, revised, expects_tools) in [
            ("Explain retries", "/flow:design Design retries", true),
            (
                "/flow:design Original design request",
                "Explain retries without designing",
                false,
            ),
        ] {
            let fixture = ProposalFixture::new();
            let app = fixture.app();
            crate::plugins::test_support::install_program(
                &app,
                &fixture.root,
                "flow",
                "Flow",
                ".demo.yaml",
            );
            crate::agent::output::action_tests::reply(&app, &fixture.conversation_id, original);
            let mut revised_input = request_edit_input(&fixture, &app);
            revised_input
                .revise_instruction(revised, &app.writer().unwrap().store)
                .unwrap();
            let published_id = uuid::Uuid::new_v4().to_string();
            let published = build(
                &fixture.root.join("state"),
                &published_id,
                revised_input,
                None,
                None,
                &Cancellation::new(),
                &|| Ok(()),
            )
            .unwrap();
            // Publish the real built capture as prepare_run does, without invoking a provider.
            let mut run = app.agent_run(&fixture.run_id).unwrap();
            run.run_id = published_id.clone();
            {
                let state = app.writer().unwrap();
                let tx = rusqlite::Transaction::new_unchecked(
                    &state.store.connection,
                    rusqlite::TransactionBehavior::Immediate,
                )
                .unwrap();
                tx.execute(
                    "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
                    params![
                        published_id,
                        fixture.conversation_id,
                        serde_json::to_string(&run).unwrap()
                    ],
                )
                .unwrap();
                tx.execute(
                    "INSERT INTO agent_captures(run_id,manifest,digest) VALUES(?1,?2,?3)",
                    params![published_id, published.manifest, published.digest],
                )
                .unwrap();
                tx.commit().unwrap();
            }
            if !expects_tools {
                app.set_plugin_enabled("flow", false).unwrap();
            }
            // A fresh freeze reads the persisted revision; it does not reuse the edited input.
            let mut fresh = request_edit_input(&fixture, &app);
            fresh
                .prepare_queued(
                    super::super::scheduling::EditingMode::SingleWorker,
                    super::super::scheduling::EditingOptions::default(),
                )
                .unwrap();
            let active = fresh.manifest.read_extensions(&app.core, true).unwrap();
            assert_eq!(
                !active.servers(Path::new("/copy")).unwrap().is_empty(),
                expects_tools
            );
            fresh.correct(Some(super::super::corrections::Correction {
                prompt: "Fix reported validator errors".into(),
                evidence: super::super::corrections::CorrectionEvidence {
                    root_run_id: published_id.clone(),
                    origin_run_id: published_id.clone(),
                    proposal_id: "proposal".into(),
                    run: crate::agent::RunCorrection {
                        attempt: 1,
                        limit: 3,
                    },
                },
            }));
            let correction = fresh.manifest.read_extensions(&app.core, true).unwrap();
            assert_eq!(
                !correction.servers(Path::new("/copy")).unwrap().is_empty(),
                expects_tools
            );
            assert!(correction.command_instructions().is_none());
            crate::agent::output::action_tests::reply(&app, &fixture.conversation_id, "Continue");
            let follow_up = request_edit_input(&fixture, &app);
            let active = follow_up.manifest.read_extensions(&app.core, true).unwrap();
            assert_eq!(
                !active.servers(Path::new("/copy")).unwrap().is_empty(),
                expects_tools
            );
            assert!(active.command_instructions().is_none());
            assert_eq!(
                follow_up
                    .manifest
                    .messages
                    .iter()
                    .find(|message| message.body == original)
                    .unwrap()
                    .body,
                original
            );
        }
    }

    /// SPEC-031 §4a: an automatic fix is a turn of the person's message, but its request is Peer
    /// Spec's, and its turn context says so as its prompt does; who it addresses and who wrote
    /// here stay as on the person's turn.
    #[test]
    fn an_automatic_fix_is_from_peer_spec_in_the_turn_context() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let person = request_edit_input(&fixture, &app);
        let mut fix = person.clone();
        fix.correct(Some(super::super::corrections::Correction {
            prompt: "Fix reported validator errors".into(),
            evidence: super::super::corrections::CorrectionEvidence {
                root_run_id: "root".into(),
                origin_run_id: "origin".into(),
                proposal_id: "proposal".into(),
                run: crate::agent::RunCorrection {
                    attempt: 1,
                    limit: 3,
                },
            },
        }));
        let people = |frozen: &FrozenInput| {
            let capture = continued_turn(&fixture, frozen, None, true);
            let action = capture
                .additional_context(EditingMeans::ConfinedCommands, None)
                .unwrap()["peerspec_action"]["value"]
                .as_str()
                .unwrap()
                .lines()
                .next()
                .unwrap()
                .to_owned();
            let (from, rest) = action.split_once(" to ").unwrap();
            (from.to_owned(), rest.to_owned())
        };
        let (person_from, person_rest) = people(&person);
        let (fix_from, fix_rest) = people(&fix);
        assert_ne!(person_from, "From PeerSpec (the app)");
        assert_eq!(fix_from, "From PeerSpec (the app)");
        assert_eq!(fix_rest, person_rest);
    }

    /// SPEC-031 §5: the extensions' notes reach a context once per text, while an extension
    /// command's instructions come with every message that invokes it. A repeated command states
    /// its instructions again without the notes the context holds; an automatic fix and a
    /// follow-up keep the activation and state neither.
    #[test]
    fn extension_command_instructions_come_with_each_invocation_and_notes_once() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        crate::plugins::test_support::install_program(
            &app,
            &fixture.root,
            "flow",
            "Flow",
            ".demo.yaml",
        );
        // The notes and command instructions `frozen`'s turn sends against `delivered`, and
        // what its context then holds.
        let turn = |frozen: &FrozenInput,
                    delivered: Option<crate::agent::continuity::Delivered>| {
            let mut capture = build(
                &fixture.root.join("state"),
                &uuid::Uuid::new_v4().to_string(),
                frozen.clone(),
                Some(WorkspaceContext {
                    path: fixture.root.join("workspace"),
                    notes: Vec::new(),
                    base: Vec::new(),
                }),
                None,
                &Cancellation::new(),
                &|| Ok(()),
            )
            .unwrap();
            capture.extensions = frozen.manifest.read_extensions(&app.core, true).unwrap();
            assert!(!capture.place().mcp_servers().unwrap().is_empty());
            let continuing = delivered.is_some();
            capture
                .write_turn_context(
                    &Continuation {
                        delivered: delivered.unwrap_or_default(),
                        ..Continuation::new_context()
                    },
                    continuing,
                    true,
                    &[],
                )
                .unwrap();
            let context = capture
                .additional_context(EditingMeans::ConfinedCommands, None)
                .unwrap();
            (
                context["peerspec_extensions"].clone(),
                context["peerspec_extension_commands"].clone(),
                capture.delivered().unwrap().clone(),
            )
        };
        let notes = serde_json::json!({"kind": "application",
            "value": "Extensions active for this work:\nFlow: Flow note."});
        let commands = serde_json::json!({"kind": "application",
            "value": "Commands invoked in the current human message:\n/flow:design: Use the flow tools to design the model."});
        let none = serde_json::Value::Null;

        crate::agent::output::action_tests::reply(
            &app,
            &fixture.conversation_id,
            "/flow:design Design retries",
        );
        let invoked = request_edit_input(&fixture, &app);
        let (sent_notes, sent_commands, first) = turn(&invoked, None);
        assert_eq!((sent_notes, sent_commands), (notes, commands.clone()));
        assert!(first.extensions_digest.is_some());

        crate::agent::output::action_tests::reply(
            &app,
            &fixture.conversation_id,
            "/flow:design Add a timeout",
        );
        let repeated = request_edit_input(&fixture, &app);
        let (sent_notes, sent_commands, held) = turn(&repeated, Some(first.clone()));
        assert_eq!((sent_notes, sent_commands), (none.clone(), commands));
        assert_eq!(held.extensions_digest, first.extensions_digest);

        let mut fix = repeated.clone();
        fix.correct(Some(super::super::corrections::Correction {
            prompt: "Fix reported validator errors".into(),
            evidence: super::super::corrections::CorrectionEvidence {
                root_run_id: "root".into(),
                origin_run_id: "origin".into(),
                proposal_id: "proposal".into(),
                run: crate::agent::RunCorrection {
                    attempt: 1,
                    limit: 3,
                },
            },
        }));
        let (sent_notes, sent_commands, held) = turn(&fix, Some(held));
        assert_eq!((sent_notes, sent_commands), (none.clone(), none.clone()));
        assert_eq!(held.extensions_digest, first.extensions_digest);

        crate::agent::output::action_tests::reply(&app, &fixture.conversation_id, "Continue");
        let follow_up = request_edit_input(&fixture, &app);
        let (sent_notes, sent_commands, held) = turn(&follow_up, Some(held));
        assert_eq!((sent_notes, sent_commands), (none.clone(), none));
        assert_eq!(held.extensions_digest, first.extensions_digest);
    }

    /// A Request edit capture of the fixture's discussion with a workspace, built from `frozen`,
    /// whose turn context is written against `delivered` (`continuing`) with web access `web`.
    fn continued_turn(
        fixture: &ProposalFixture,
        frozen: &FrozenInput,
        delivered: Option<crate::agent::continuity::Delivered>,
        web: bool,
    ) -> Capture {
        let capture = build(
            &fixture.root.join("state"),
            &uuid::Uuid::new_v4().to_string(),
            frozen.clone(),
            Some(WorkspaceContext {
                path: fixture.root.join("workspace"),
                notes: Vec::new(),
                base: Vec::new(),
            }),
            None,
            &Cancellation::new(),
            &|| Ok(()),
        )
        .unwrap();
        let continuing = delivered.is_some();
        capture
            .write_turn_context(
                &Continuation {
                    delivered: delivered.unwrap_or_default(),
                    ..Continuation::new_context()
                },
                continuing,
                web,
                &[],
            )
            .unwrap();
        capture
    }

    fn request_edit_input(fixture: &ProposalFixture, app: &crate::Workbench) -> FrozenInput {
        frozen_input(fixture, app, AgentActionIntent::RequestEdit)
    }

    /// The capture of the latest human message for a turn of `intent`.
    fn frozen_input(
        fixture: &ProposalFixture,
        app: &crate::Workbench,
        intent: AgentActionIntent,
    ) -> FrozenInput {
        let configuration = AgentConfiguration {
            executable_path: "/unused".into(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let selected = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        freeze(
            &app.writer().unwrap(),
            &fixture.conversation_id,
            app.conversation_snapshot(&fixture.conversation_id)
                .unwrap()
                .conversation
                .message_version,
            &configuration,
            None,
            (intent, &selected.id),
        )
        .unwrap()
    }

    /// SPEC-026 D4, D7, SCN-420: a context's first turn states the constant paths, the web access
    /// and the selected passage; a later turn states none of them and no instructions, only the
    /// turn's own paths. Changed instructions or web access are stated again, and after a
    /// compaction (nothing on record) everything is.
    #[test]
    fn a_continuing_turn_carries_only_what_changed() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut frozen = request_edit_input(&fixture, &app);
        frozen.manifest.inline_evidence = Some("The selected passage".into());
        let sent = |capture: &Capture| {
            let context = capture
                .additional_context(EditingMeans::ConfinedCommands, None)
                .unwrap();
            let action = context["peerspec_action"]["value"]
                .as_str()
                .unwrap()
                .to_owned();
            (context, action)
        };
        let constant = [
            "Copy:",
            "Specification (read-only):",
            "Repository (read-only):",
        ];

        let first = continued_turn(&fixture, &frozen, None, true);
        let (context, action) = sent(&first);
        for line in constant.iter().chain(&["Web: on"]) {
            assert!(action.contains(line), "{line}: {action}");
        }
        assert_eq!(
            context["peerspec_inline_source"]["value"],
            "The selected passage"
        );
        assert!(context.get("peerspec_instructions").is_none());
        assert_eq!(
            first.instructions_delivery().unwrap(),
            crate::agent::instructions::AgentInstructionsDelivery::Initial
        );
        let held = first.delivered().unwrap().clone();

        let second = continued_turn(&fixture, &frozen, Some(held.clone()), true);
        let (context, action) = sent(&second);
        for line in constant.iter().chain(&["Web:"]) {
            assert!(!action.contains(line), "{line}: {action}");
        }
        for line in [
            format!("Scratch: {}", second.scratch.display()),
            format!(
                "Turn context: {}",
                second.directory.join("turn-context.json").display()
            ),
        ] {
            assert!(action.contains(&line), "{line}: {action}");
        }
        assert!(context.get("peerspec_inline_source").is_none(), "{context}");
        assert!(context.get("peerspec_instructions").is_none(), "{context}");
        assert_eq!(
            second.instructions_delivery().unwrap(),
            crate::agent::instructions::AgentInstructionsDelivery::Unchanged
        );
        assert_eq!(second.delivered().unwrap(), &held);
        assert!(matches!(
            untrusted_entry(&second.directory, "peerspec_inline_source"),
            Ok(None)
        ));

        // The web switch changed: only the web line is stated again.
        let switched = continued_turn(&fixture, &frozen, Some(held.clone()), false);
        let (_, action) = sent(&switched);
        assert!(action.contains("Web: off —"), "{action}");
        assert!(!action.contains("Copy:"), "{action}");

        // After a compaction nothing is on record: everything is stated once more.
        let compacted = continued_turn(
            &fixture,
            &frozen,
            Some(crate::agent::continuity::Delivered::default()),
            true,
        );
        let (context, action) = sent(&compacted);
        for line in constant.iter().chain(&["Web: on"]) {
            assert!(action.contains(line), "{line}: {action}");
        }
        assert!(context.get("peerspec_inline_source").is_some());
        assert_eq!(context["peerspec_instructions"]["kind"], "application");
        assert_eq!(
            compacted.instructions_delivery().unwrap(),
            crate::agent::instructions::AgentInstructionsDelivery::Updated
        );
    }

    /// SPEC-024 design §9: a design request's turn receives the request (untrusted) and the
    /// design guide (application text) once; the next turn of the context repeats neither and
    /// states only the request's instruction.
    #[test]
    fn a_design_request_and_the_guide_are_sent_once_per_context() {
        use crate::design::request_context::DesignRequestContext;
        use crate::design::requests::{DesignAction, DesignViewport};
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut frozen = request_edit_input(&fixture, &app);
        frozen.manifest.design_request = Some(DesignRequestContext {
            action: DesignAction::Polish,
            component: None,
            canvas: None,
            beside: None,
            canvas_map: None,
            viewport: DesignViewport {
                width: 1280,
                height: 800,
                name: None,
            },
            places: Vec::new(),
            blocked_requests: Vec::new(),
            pictures: Vec::new(),
            missing_pictures: Vec::new(),
            project: false,
        });
        let guide = |capture: &Capture| {
            capture
                .additional_context(EditingMeans::ConfinedCommands, None)
                .unwrap()
                .get("peerspec_design_guide")
                .cloned()
        };

        let first = continued_turn(&fixture, &frozen, None, true);
        let request = untrusted_entry(&first.directory, "peerspec_design_request")
            .unwrap()
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&request).unwrap()["action"],
            "Polish"
        );
        let sent = guide(&first).unwrap();
        assert_eq!(sent["kind"], "application");
        let polish = crate::design::guide::design_guide(DesignAction::Polish);
        assert_eq!(sent["value"], polish.text());
        let held = first.delivered().unwrap().clone();
        assert!(held.design_request_digest.is_some() && held.design_guide_digest.is_some());
        assert!(held.design_pictures_digest.is_none() && held.canvas_format_digest.is_none());

        let second = continued_turn(&fixture, &frozen, Some(held.clone()), true);
        assert!(matches!(
            untrusted_entry(&second.directory, "peerspec_design_request"),
            Ok(None)
        ));
        assert_eq!(guide(&second).unwrap()["value"], polish.instruction);
        assert_eq!(second.delivered().unwrap(), &held);
    }

    /// Each design text reaches a context once until it changes, and again after a compaction:
    /// the guide's rules stay through another action and another turn of the request, a turn
    /// with new pictures of a request the context holds sends the pictures without the request,
    /// and every turn states its own instruction.
    #[test]
    fn design_texts_reach_a_context_once_until_they_change() {
        use crate::design::guide::design_guide;
        use crate::design::request_context::{DesignRequestContext, PictureContext, PictureRole};
        use crate::design::requests::{DesignAction, DesignViewport};
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let request = |action: DesignAction, picture: &str| {
            let mut frozen = request_edit_input(&fixture, &app);
            frozen.manifest.design_request = Some(DesignRequestContext {
                action,
                component: None,
                canvas: None,
                beside: None,
                canvas_map: None,
                viewport: DesignViewport {
                    width: 1280,
                    height: 800,
                    name: None,
                },
                places: Vec::new(),
                blocked_requests: Vec::new(),
                pictures: vec![PictureContext {
                    attachment_id: format!("{action:?}-{picture}"),
                    screen: "screens/map.html".into(),
                    variant: None,
                    place: None,
                    role: PictureRole::Request,
                }],
                missing_pictures: Vec::new(),
                project: false,
            });
            frozen
        };
        let sent = |capture: &Capture| {
            let context = capture
                .additional_context(EditingMeans::ConfinedCommands, None)
                .unwrap();
            let entry = untrusted_entry(&capture.directory, "peerspec_design_request")
                .unwrap()
                .map(|entry| serde_json::from_str::<serde_json::Value>(&entry).unwrap());
            (
                context["peerspec_design_guide"]["value"].clone(),
                entry,
                capture.delivered().unwrap().clone(),
            )
        };

        let (guide, entry, held) = sent(&continued_turn(
            &fixture,
            &request(DesignAction::Polish, "first"),
            None,
            true,
        ));
        assert_eq!(guide, design_guide(DesignAction::Polish).text());
        let entry = entry.unwrap();
        assert_eq!(entry["action"], "Polish");
        assert_eq!(entry["images"][0]["role"], "Request");

        // Another action: its instruction and its request, not the rules again.
        let variations = request(DesignAction::Variations, "first");
        let (guide, entry, held) = sent(&continued_turn(&fixture, &variations, Some(held), true));
        assert_eq!(guide, design_guide(DesignAction::Variations).instruction);
        let entry = entry.unwrap();
        assert_eq!(entry["action"], "Variations");
        assert_eq!(entry["images"][0]["role"], "Request");

        // The same request with new pictures: its instruction and the new pictures only.
        let again = request(DesignAction::Variations, "second");
        let (guide, entry, held) = sent(&continued_turn(&fixture, &again, Some(held), true));
        assert_eq!(guide, design_guide(DesignAction::Variations).instruction);
        let entry = entry.unwrap();
        assert!(
            entry.get("action").is_none() && entry.get("places").is_none(),
            "{entry}"
        );
        assert_eq!(entry["images"][0]["role"], "Request");

        // The same turn again repeats nothing but its instruction.
        let (guide, entry, unchanged) =
            sent(&continued_turn(&fixture, &again, Some(held.clone()), true));
        assert_eq!(guide, design_guide(DesignAction::Variations).instruction);
        assert_eq!(entry, None);
        assert_eq!(unchanged, held);

        // A compaction clears what the context holds: the rules and the request are stated again.
        let compacted = continued_turn(
            &fixture,
            &again,
            Some(crate::agent::continuity::Delivered::default()),
            true,
        );
        let (guide, entry, _) = sent(&compacted);
        assert_eq!(guide, design_guide(DesignAction::Variations).text());
        let entry = entry.unwrap();
        assert_eq!(entry["action"], "Variations");
        assert_eq!(entry["images"][0]["role"], "Request");
    }

    /// REQ-187.2: a context receives the canvas format once, with the first request that may
    /// change its canvas; a request from the canvas that only changes screens never needs it, and
    /// a compaction states it again.
    #[test]
    fn the_canvas_format_reaches_a_context_once_for_requests_that_change_a_canvas() {
        use crate::design::guide::design_guide;
        use crate::design::request_context::DesignRequestContext;
        use crate::design::requests::{DesignAction, DesignViewport};
        let fixture = ProposalFixture::new();
        std::fs::write(
            fixture.root.join("spec/app.canvas"),
            r#"{"nodes":[{"id":"map","type":"file","file":"screens/map.html","x":0,"y":0,"width":393,"height":852}],"edges":[]}"#,
        )
        .unwrap();
        let app = fixture.app();
        let request = |action: DesignAction| {
            let mut frozen = request_edit_input(&fixture, &app);
            frozen.manifest.design_request = Some(DesignRequestContext {
                action,
                component: None,
                canvas: Some("app.canvas".into()),
                beside: None,
                canvas_map: None,
                viewport: DesignViewport {
                    width: 393,
                    height: 852,
                    name: None,
                },
                places: Vec::new(),
                blocked_requests: Vec::new(),
                pictures: Vec::new(),
                missing_pictures: Vec::new(),
                project: false,
            });
            frozen
        };
        let guide = |capture: &Capture| {
            capture
                .additional_context(EditingMeans::ConfinedCommands, None)
                .unwrap()["peerspec_design_guide"]["value"]
                .clone()
        };
        let format = request(DesignAction::Describe)
            .manifest
            .design_request
            .unwrap()
            .guide()
            .canvas_format
            .unwrap();

        let polish = continued_turn(&fixture, &request(DesignAction::Polish), None, true);
        assert_eq!(guide(&polish), design_guide(DesignAction::Polish).text());
        assert!(
            untrusted_entry(&polish.directory, "peerspec_design_request")
                .unwrap()
                .unwrap()
                .contains("Canvas app.canvas. Play starts at screens/map.html.")
        );
        let held = polish.delivered().unwrap().clone();
        assert_eq!(held.canvas_format_digest, None);

        let describe = continued_turn(&fixture, &request(DesignAction::Describe), Some(held), true);
        assert_eq!(
            guide(&describe),
            format!(
                "{format}\n\n{}",
                design_guide(DesignAction::Describe).instruction
            )
        );
        let held = describe.delivered().unwrap().clone();
        assert!(held.canvas_format_digest.is_some());

        let states = request(DesignAction::AddStates);
        let add_states = continued_turn(&fixture, &states, Some(held.clone()), true);
        assert_eq!(
            guide(&add_states),
            design_guide(DesignAction::AddStates).instruction
        );
        assert_eq!(
            add_states.delivered().unwrap().canvas_format_digest,
            held.canvas_format_digest
        );

        let compacted = continued_turn(
            &fixture,
            &states,
            Some(crate::agent::continuity::Delivered::default()),
            true,
        );
        assert_eq!(
            guide(&compacted),
            states.manifest.design_request.unwrap().guide().text()
        );
    }

    /// SPEC-024 T2.7, REQ-187.2: a Design a screen turn receives the guide with the new-screen
    /// instruction and no `peerspec_design_request` entry; an ordinary turn receives neither.
    #[test]
    fn a_design_a_screen_turn_receives_the_guide_and_an_ordinary_turn_does_not() {
        use crate::design::request_context::DesignRequestContext;
        use crate::design::requests::{DesignAction, DesignViewport};
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let ordinary = request_edit_input(&fixture, &app);
        let plain = continued_turn(&fixture, &ordinary, None, true);
        let context = plain
            .additional_context(EditingMeans::ConfinedCommands, None)
            .unwrap();
        assert!(context.get("peerspec_design_guide").is_none());
        assert!(matches!(
            untrusted_entry(&plain.directory, "peerspec_design_request"),
            Ok(None)
        ));

        let mut screen = request_edit_input(&fixture, &app);
        screen.manifest.design_request = Some(DesignRequestContext {
            action: DesignAction::NewScreen,
            component: None,
            canvas: None,
            beside: None,
            canvas_map: None,
            viewport: DesignViewport {
                width: 0,
                height: 0,
                name: None,
            },
            places: Vec::new(),
            blocked_requests: Vec::new(),
            pictures: Vec::new(),
            missing_pictures: Vec::new(),
            project: false,
        });
        let first = continued_turn(&fixture, &screen, None, true);
        let context = first
            .additional_context(EditingMeans::ConfinedCommands, None)
            .unwrap();
        let guide = context["peerspec_design_guide"]["value"].as_str().unwrap();
        let new_screen = crate::design::guide::design_guide(DesignAction::NewScreen);
        assert_eq!(guide, new_screen.text());
        assert!(guide.contains("screens and flows") && guide.contains("self-contained .html file"));
        assert!(matches!(
            untrusted_entry(&first.directory, "peerspec_design_request"),
            Ok(None)
        ));
        let held = first.delivered().unwrap().clone();
        assert!(held.design_request_digest.is_none() && held.design_guide_digest.is_some());
        let second = continued_turn(&fixture, &screen, Some(held), true);
        assert_eq!(
            second
                .additional_context(EditingMeans::ConfinedCommands, None)
                .unwrap()["peerspec_design_guide"]["value"],
            new_screen.instruction
        );
    }

    /// A command posted as an ordinary reply gets the built-in guide through normal capture,
    /// with its visible source intact and no hidden draft mode or design request row.
    #[test]
    fn a_design_command_reply_receives_the_canvas_guide_and_keeps_its_text() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let draft = app
            .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let body = "/design Show sign-in, failure and retry as one flow";
        let draft = app.save_draft(&draft.id, draft.revision, "", body).unwrap();
        app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let frozen = request_edit_input(&fixture, &app);
        let first = continued_turn(&fixture, &frozen, None, true);
        let context = first
            .additional_context(EditingMeans::ConfinedCommands, None)
            .unwrap();
        let guide = context["peerspec_design_guide"]["value"].as_str().unwrap();
        assert!(guide.contains("JSON Canvas 1.0") && guide.contains("For a flow"));
        assert!(guide.contains("file paths are relative to the specification folder"));
        assert!(context.get("peerspec_design_request").is_none());
        // The provider never reads the message as one of its own commands, and gets its words.
        assert!(
            !first.prompt.trim_start().starts_with('/'),
            "{}",
            first.prompt
        );
        assert!(first.prompt.contains(body));
        // A request whose entry is not sent is not left in the turn context as a blank request.
        let turn_context: serde_json::Value = serde_json::from_slice(
            &std::fs::read(first.directory.join("turn-context.json")).unwrap(),
        )
        .unwrap();
        assert!(
            turn_context.get("design_request").is_none(),
            "{turn_context}"
        );
        assert_eq!(
            app.latest_human_message(&fixture.conversation_id)
                .unwrap()
                .unwrap()
                .body,
            body
        );
        let held = first.delivered().unwrap().clone();
        let second = continued_turn(&fixture, &frozen, Some(held), true);
        assert_eq!(
            second
                .additional_context(EditingMeans::ConfinedCommands, None)
                .unwrap()["peerspec_design_guide"]["value"],
            crate::design::guide::design_guide(crate::design::requests::DesignAction::NewScreen)
                .instruction
        );
    }

    /// An answer-only turn on a `/design` message answers it as written: it gets no design guide
    /// that would ask it for design files.
    #[test]
    fn an_answer_only_design_command_receives_no_design_guide() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let draft = app
            .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let body = "/design What screens would checkout need?";
        let draft = app.save_draft(&draft.id, draft.revision, "", body).unwrap();
        app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let answer = frozen_input(&fixture, &app, AgentActionIntent::Answer);
        assert!(answer.manifest.design_request.is_none());
        let turn = continued_turn(&fixture, &answer, None, true);
        assert!(
            turn.additional_context(EditingMeans::ConfinedCommands, None)
                .unwrap()
                .get("peerspec_design_guide")
                .is_none()
        );
        assert!(turn.prompt.contains(body));
    }

    /// PeerSpec's own command words and any other leading slash get a lead-in, so no provider
    /// reads the prompt as one of its commands; the person's words follow unchanged.
    #[test]
    fn a_prompt_never_starts_with_a_slash_and_keeps_the_persons_words() {
        for body in ["/ask why x", "/design x", "  /review x"] {
            let prompt = provider_prompt(body.to_owned());
            assert!(!prompt.trim_start().starts_with('/'), "{prompt}");
            assert!(prompt.ends_with(body), "{prompt}");
        }
        assert_eq!(provider_prompt("Explain /ask".into()), "Explain /ask");
    }

    /// SPEC-024 REQ-231.5, REQ-187.2: a request sent from a canvas carries the map of the saved
    /// canvas in its entry, and its guide adds the canvas format.
    #[test]
    fn a_canvas_request_carries_the_canvas_map_and_the_canvas_guide() {
        use crate::design::request_context::DesignRequestContext;
        use crate::design::requests::{DesignAction, DesignViewport};
        let fixture = ProposalFixture::new();
        std::fs::write(
            fixture.root.join("spec/app.canvas"),
            r#"{"nodes":[{"id":"map","type":"file","file":"screens/map.html","x":0,"y":0,"width":393,"height":852}],"edges":[]}"#,
        )
        .unwrap();
        let app = fixture.app();
        let mut frozen = request_edit_input(&fixture, &app);
        frozen.manifest.design_request = Some(DesignRequestContext {
            action: DesignAction::Describe,
            component: None,
            canvas: Some("app.canvas".into()),
            beside: None,
            canvas_map: None,
            viewport: DesignViewport {
                width: 393,
                height: 852,
                name: None,
            },
            places: Vec::new(),
            blocked_requests: Vec::new(),
            pictures: Vec::new(),
            missing_pictures: Vec::new(),
            project: false,
        });
        let first = continued_turn(&fixture, &frozen, None, true);
        let request: serde_json::Value = serde_json::from_str(
            &untrusted_entry(&first.directory, "peerspec_design_request")
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(request["canvas"], "app.canvas");
        assert_eq!(
            request["canvas_map"],
            "Canvas app.canvas. Play starts at screens/map.html.\n\
             Screens outside sections:\n\
             - screens/map.html, 393 × 852 (node \"map\")"
        );
        let context = first
            .additional_context(EditingMeans::ConfinedCommands, None)
            .unwrap();
        let guide = context["peerspec_design_guide"]["value"].as_str().unwrap();
        assert_eq!(
            guide,
            crate::design::guide::with_canvas_format(crate::design::guide::design_guide(
                DesignAction::Describe
            ))
            .text()
        );
        assert!(guide.contains("JSON Canvas 1.0") && guide.contains("\"peerspec\""));
    }

    /// SPEC-026 D8, SCN-426: after the first turn the agent receives every message it may read
    /// and has not received, other people's agents' answers included and marked untrusted with
    /// their author, never its own answers.
    #[test]
    fn a_continuing_turn_delivers_other_agents_answers_but_not_its_own() {
        use crate::conversations::shared::{PostedMessage, post_shared_message};
        use crate::conversations::{Actor, MessageSync};
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let earlier: Vec<(String, i64)> = app
            .list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .into_iter()
            .map(|message| (message.id, 1))
            .collect();
        {
            let state = app.writer().unwrap();
            let connection = &state.store.connection;
            let anna = crate::people::upsert_remote(
                connection,
                &crate::collaboration::identity::KeyPin::from([7; 32]),
                "Anna",
            )
            .unwrap();
            let agent = Actor::Provider {
                provider: "codex".into(),
                model: "gpt-test".into(),
            };
            for (body, author, person) in [
                ("Anna's agent answers", agent.clone(), anna),
                (
                    "Your own agent answers",
                    agent,
                    crate::people::PersonId::own(),
                ),
            ] {
                let _replication = post_shared_message(
                    connection,
                    &PostedMessage {
                        conversation_id: fixture.conversation_id.clone(),
                        message_id: uuid::Uuid::new_v4().to_string(),
                        body: body.into(),
                        author,
                        person,
                        recorded_at_ms: 1_700_000_000_000,
                        sync: MessageSync::Committed,
                        replies_to: None,
                    },
                )
                .unwrap();
            }
        }
        crate::agent::output::action_tests::reply(&app, &fixture.conversation_id, "Next question");
        let version = app
            .read_conversation(&fixture.conversation_id)
            .unwrap()
            .message_version;
        let configuration = AgentConfiguration {
            executable_path: "/unused".into(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let capture = prepare(
            &app.writer().unwrap(),
            &fixture.conversation_id,
            version,
            &uuid::Uuid::new_v4().to_string(),
            &configuration,
        )
        .unwrap();
        capture
            .write_turn_context(
                &Continuation {
                    sent_messages: serde_json::json!(earlier),
                    ..Continuation::new_context()
                },
                true,
                true,
                &[],
            )
            .unwrap();
        let context = capture
            .additional_context(EditingMeans::ConfinedCommands, None)
            .unwrap();
        assert_eq!(context["peerspec_discussion"]["kind"], "untrusted");
        let messages: serde_json::Value =
            serde_json::from_str(context["peerspec_discussion"]["value"].as_str().unwrap())
                .unwrap();
        assert_eq!(
            messages,
            serde_json::json!([{"from": "Anna's agent", "body": "Anna's agent answers"}])
        );
    }

    /// What an ordinary turn of one agent sends, word for word: the prompt and every entry on a new
    /// context and on a continuing one. Features that only some discussions use leave it unchanged.
    #[test]
    fn an_ordinary_turn_sends_exactly_this() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let first = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        post_directly(
            &app,
            &fixture.conversation_id,
            "answer-",
            1,
            "codex:fixture",
            "The first answer",
        );
        crate::agent::output::action_tests::reply(&app, &fixture.conversation_id, "And then?");
        let frozen = frozen_input(&fixture, &app, AgentActionIntent::Answer);
        let sent = |continuing: bool| {
            let capture = build(
                &fixture.root.join("state"),
                &uuid::Uuid::new_v4().to_string(),
                frozen.clone(),
                None,
                None,
                &Cancellation::new(),
                &|| Ok(()),
            )
            .unwrap();
            let continuation = if continuing {
                Continuation {
                    sent_messages: serde_json::json!([[first.id, 1]]),
                    ..Continuation::new_context()
                }
            } else {
                Continuation::new_context()
            };
            capture
                .write_turn_context(&continuation, continuing, true, &[])
                .unwrap();
            let context = capture
                .additional_context(EditingMeans::ConfinedCommands, None)
                .unwrap();
            let run = capture.directory.parent().unwrap().display().to_string();
            let mut text = format!("{}\n", capture.turn_prompt().unwrap());
            for (name, entry) in context.as_object().unwrap() {
                let value = if name == "peerspec_instructions" {
                    "(the stable instructions)"
                } else {
                    entry["value"].as_str().unwrap()
                };
                text.push_str(&format!("[{name}] {value}\n"));
            }
            text.replace(&run, "RUN")
                .replace(&capture.repository.root.display().to_string(), "REPOSITORY")
        };
        assert_eq!(
            format!(
                "# New context\n{}\n# Continuing context\n{}",
                sent(false),
                sent(true)
            ),
            include_str!("testdata/ordinary-turn.txt")
        );
    }

    /// SPEC-033 REQ-252.5: each discussion entry lists its message's excerpt replies with the
    /// quoted message's author, and the trigger prompt states the trigger's excerpt replies as
    /// quotes with their notes before its text. A withdrawn source is named as such.
    #[test]
    fn excerpt_replies_reach_the_discussion_entries_and_the_trigger_prompt() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let first = app.list_messages(&fixture.conversation_id, 0).unwrap()[0]
            .id
            .clone();
        let post = |text: &str, excerpt: &str, note: &str| {
            let draft = app
                .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
                .unwrap();
            let draft = app
                .add_draft_excerpt_reply(&draft.id, draft.revision, &first, excerpt, note)
                .unwrap();
            let draft = app
                .save_draft(&draft.id, draft.revision, &draft.title, text)
                .unwrap();
            app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
                .unwrap();
        };
        post("Earlier reply", "exact changes", "Which ones?");
        post("Trigger text", "Suggest", "Start here");
        let version = app
            .read_conversation(&fixture.conversation_id)
            .unwrap()
            .message_version;
        let configuration = AgentConfiguration {
            executable_path: "/unused".into(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let capture = prepare(
            &app.writer().unwrap(),
            &fixture.conversation_id,
            version,
            &uuid::Uuid::new_v4().to_string(),
            &configuration,
        )
        .unwrap();
        capture
            .write_turn_context(&Continuation::new_context(), false, true, &[])
            .unwrap();
        let context = capture
            .additional_context(EditingMeans::ConfinedCommands, None)
            .unwrap();
        let messages: Vec<serde_json::Value> =
            serde_json::from_str(context["peerspec_discussion"]["value"].as_str().unwrap())
                .unwrap();
        let earlier = messages
            .iter()
            .find(|message| message["body"] == "Earlier reply")
            .unwrap();
        assert_eq!(
            earlier["excerpt_replies"],
            serde_json::json!([{"source_author": "your user", "excerpt": "exact changes",
                "note": "Which ones?"}])
        );
        assert!(
            messages
                .iter()
                .filter(|message| message["body"] != "Earlier reply")
                .all(|message| message.get("excerpt_replies").is_none())
        );
        assert!(
            capture.turn_prompt().unwrap().contains(
                "Replying to an excerpt of your user:\n> Suggest\n\nStart here\n\nTrigger text"
            ),
            "{}",
            capture.turn_prompt().unwrap()
        );
        let withdrawn = CapturedExcerptReply {
            source: None,
            excerpt: "Gone".into(),
            note: String::new(),
        };
        assert_eq!(
            source_author_name(None, &withdrawn),
            "a message that was withdrawn"
        );
    }

    /// Posts `count` messages of `actor` with `body` straight into the discussion's transcript,
    /// with the ids `{prefix}1`, `{prefix}2`, …, in that order.
    fn post_directly(
        app: &crate::Workbench,
        conversation_id: &str,
        prefix: &str,
        count: usize,
        actor: &str,
        body: &str,
    ) {
        let state = app.writer().unwrap();
        let numbers = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<?1)";
        state
            .store
            .connection
            .execute(
                &format!(
                    "{numbers} INSERT INTO messages(id,conversation_id,version,actor)
                     SELECT ?2||i,?3,1,?4 FROM n"
                ),
                params![count as i64, prefix, conversation_id, actor],
            )
            .unwrap();
        state
            .store
            .connection
            .execute(
                &format!(
                    "{numbers} INSERT INTO message_versions(message_id,version,body,actor)
                     SELECT ?2||i,1,?3,?4 FROM n"
                ),
                params![count as i64, prefix, body, actor],
            )
            .unwrap();
    }

    /// The context of `capture`'s turn and its `peerspec_action` text.
    fn sent_context(capture: &Capture) -> (serde_json::Value, String) {
        let context = capture
            .additional_context(EditingMeans::ConfinedCommands, None)
            .unwrap();
        let action = context["peerspec_action"]["value"]
            .as_str()
            .unwrap()
            .to_owned();
        (context, action)
    }

    /// A long discussion never refuses a turn: the capture keeps the newest messages that fit the
    /// turn's limits with the request, a new context (Start new session) is told how many earlier
    /// ones it does not get and receives none of them as sent, and a continuing context that
    /// holds them gets only what it has not received.
    #[test]
    fn a_long_discussion_sends_the_newest_messages_that_fit() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let conversation = fixture.conversation_id.as_str();
        post_directly(
            &app,
            conversation,
            "old-",
            MAX_CAPTURED_MESSAGES + 50,
            "local-human",
            "Older message",
        );
        post_directly(
            &app,
            conversation,
            "newest-",
            1,
            "local-human",
            "Newest request",
        );
        let request = "newest-1";
        let total: i64 = app
            .writer()
            .unwrap()
            .store
            .connection
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE conversation_id=?1",
                [conversation],
                |row| row.get(0),
            )
            .unwrap();
        let omitted = total as usize - MAX_CAPTURED_MESSAGES;

        let fresh = request_edit_input(&fixture, &app);
        assert_eq!(fresh.manifest.messages.len(), MAX_CAPTURED_MESSAGES);
        assert_eq!(fresh.manifest.messages.last().unwrap().id, request);
        assert!(!fresh.manifest.messages.iter().any(|m| m.id == "old-1"));
        assert!(
            fresh.manifest.omitted_messages
                == OmittedMessages {
                    total: omitted,
                    unreceived: omitted
                }
        );
        let first = continued_turn(&fixture, &fresh, None, true);
        let (context, action) = sent_context(&first);
        assert!(
            action.contains(&format!(
                "Discussion: {omitted} earlier messages were left out to fit the turn."
            )),
            "{action}"
        );
        let discussion: Vec<serde_json::Value> =
            serde_json::from_str(context["peerspec_discussion"]["value"].as_str().unwrap())
                .unwrap();
        assert_eq!(discussion.len(), MAX_CAPTURED_MESSAGES - 1);
        let receipts: Vec<(String, i64)> =
            serde_json::from_value(first.message_receipts().unwrap()).unwrap();
        assert_eq!(receipts.len(), MAX_CAPTURED_MESSAGES);
        assert!(!receipts.contains(&("old-1".into(), 1)));

        // The discussion's open context received everything before the request.
        let received: serde_json::Value = {
            let state = app.writer().unwrap();
            let connection = &state.store.connection;
            connection
                .execute(
                    "INSERT INTO agent_contexts(conversation_id,context_id) VALUES(?1,'open')",
                    [conversation],
                )
                .unwrap();
            connection
                .execute(
                    "INSERT INTO agent_continuity(context_id,sent_messages)
                     SELECT 'open',json_group_array(json_array(id,version)) FROM messages
                     WHERE conversation_id=?1 AND id<>?2",
                    [conversation, request],
                )
                .unwrap();
            let sent: String = connection
                .query_row(
                    "SELECT sent_messages FROM agent_continuity WHERE context_id='open'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            serde_json::from_str(&sent).unwrap()
        };
        let continuing = request_edit_input(&fixture, &app);
        assert!(
            continuing.manifest.omitted_messages
                == OmittedMessages {
                    total: omitted,
                    unreceived: 0
                }
        );
        let next = build(
            &fixture.root.join("state"),
            &uuid::Uuid::new_v4().to_string(),
            continuing,
            Some(WorkspaceContext {
                path: fixture.root.join("workspace"),
                notes: Vec::new(),
                base: Vec::new(),
            }),
            None,
            &Cancellation::new(),
            &|| Ok(()),
        )
        .unwrap();
        next.write_turn_context(
            &Continuation {
                sent_messages: received,
                delivered: first.delivered().unwrap().clone(),
                ..Continuation::new_context()
            },
            true,
            true,
            &[],
        )
        .unwrap();
        let (context, action) = sent_context(&next);
        assert!(!action.contains("earlier message"), "{action}");
        assert!(context.get("peerspec_discussion").is_none());
        assert!(next.turn_prompt().unwrap().contains("Newest request"));
    }

    /// The discussion's text is kept once per run, in its admission input: the capture record
    /// and `context.json` name the captured versions only, the turn still sends the text, Compact
    /// now reads it back from the admission, and a record written before keeps its own text.
    #[test]
    fn a_capture_record_names_messages_and_the_turn_still_sends_their_text() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let conversation = fixture.conversation_id.as_str();
        post_directly(
            &app,
            conversation,
            "answer-",
            1,
            "codex:fixture",
            "Background note",
        );
        let frozen = request_edit_input(&fixture, &app);
        let capture = continued_turn(&fixture, &frozen, None, true);
        let record = std::fs::read_to_string(capture.directory.join("context.json")).unwrap();
        assert_eq!(record, capture.manifest);
        assert_eq!(capture.digest, files::digest(record.as_bytes()));
        assert!(!record.contains("Background note"), "{record}");
        let recorded: serde_json::Value = serde_json::from_str(&record).unwrap();
        let messages = recorded["messages"].as_array().unwrap();
        assert_eq!(messages.len(), frozen.manifest.messages.len());
        assert!(messages.iter().all(|message| message.get("body").is_none()));
        let (context, _) = sent_context(&capture);
        assert!(
            context["peerspec_discussion"]["value"]
                .as_str()
                .unwrap()
                .contains("Background note")
        );
        assert!(
            capture
                .turn_prompt()
                .unwrap()
                .contains("Suggest exact changes")
        );

        let run = fixture.turn(&app, "context", "Answer");
        let state = app.writer().unwrap();
        let connection = &state.store.connection;
        let bodies = |manifest: Manifest| {
            manifest
                .messages
                .into_iter()
                .map(|message| message.body)
                .collect::<Vec<_>>()
        };
        connection
            .execute(
                "UPDATE agent_captures SET manifest=?2 WHERE run_id=?1",
                params![run.run_id, capture.manifest],
            )
            .unwrap();
        assert!(latest_capture(connection, conversation).is_err());
        let input = serde_json::to_string(&frozen).unwrap();
        connection
            .execute(
                "INSERT INTO agent_admissions(run_id,input,digest) VALUES(?1,?2,?3)",
                params![run.run_id, input, files::digest(input.as_bytes())],
            )
            .unwrap();
        let expected = bodies(frozen.manifest.clone());
        assert!(expected.contains(&"Background note".to_owned()));
        assert_eq!(
            bodies(latest_capture(connection, conversation).unwrap().unwrap()),
            expected
        );
        // A record from before the text moved holds it itself and needs no admission.
        connection
            .execute(
                "DELETE FROM agent_admissions WHERE run_id=?1",
                [&run.run_id],
            )
            .unwrap();
        connection
            .execute(
                "UPDATE agent_captures SET manifest=?2 WHERE run_id=?1",
                params![run.run_id, serde_json::to_string(&frozen.manifest).unwrap()],
            )
            .unwrap();
        assert_eq!(
            bodies(latest_capture(connection, conversation).unwrap().unwrap()),
            expected
        );
    }

    /// SPEC-033 REQ-255.1: a side chat that forks the parent's session starts from what the
    /// parent's context received, so its first turn names the repository instructions instead of
    /// sending them again, while it states its own paths and web access.
    #[test]
    fn a_forked_side_chat_does_not_resend_what_the_parent_session_holds() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut frozen = request_edit_input(&fixture, &app);
        let root = frozen.manifest.repository.as_ref().unwrap().root.clone();
        std::fs::write(root.join("AGENTS.md"), "Root rules.").unwrap();
        // The parent's context received the instructions in full on its own first turn.
        let parent = continued_turn(&fixture, &frozen, None, true);
        let (context, _) = sent_context(&parent);
        assert!(
            context["peerspec_repository_instructions"]["value"]
                .as_str()
                .unwrap()
                .contains("Root rules.")
        );
        let fork = SideChatStart::Fork(SessionFork {
            parent_thread_id: "parent-thread".into(),
            after_run: None,
        });
        {
            let state = app.writer().unwrap();
            let connection = &state.store.connection;
            connection
                .execute(
                    "INSERT INTO agent_contexts(conversation_id,context_id,provider_thread_id)
                     VALUES(?1,'parent','parent-thread')",
                    [&fixture.conversation_id],
                )
                .unwrap();
            connection
                .execute(
                    "INSERT INTO agent_continuity(context_id,provider_thread_id,delivered)
                     VALUES('parent','parent-thread',?1)",
                    [serde_json::to_string(parent.delivered().unwrap()).unwrap()],
                )
                .unwrap();
            let link = crate::conversations::side_chats::SideChatParent {
                conversation_id: fixture.conversation_id.clone(),
                message_id: frozen.trigger_message_id().to_owned(),
                excerpt: "Suggest".into(),
                parent_title: Some("Review".into()),
                parent_author: None,
            };
            frozen
                .attach_side_chat(connection, &link, None, Some(fork.clone()))
                .unwrap();
        }
        let side_chat = build(
            &fixture.root.join("state"),
            &uuid::Uuid::new_v4().to_string(),
            frozen,
            Some(WorkspaceContext {
                path: fixture.root.join("side-chat-workspace"),
                notes: Vec::new(),
                base: Vec::new(),
            }),
            None,
            &Cancellation::new(),
            &|| Ok(()),
        )
        .unwrap();
        side_chat.settle_side_chat_start(fork).unwrap();
        side_chat
            .write_turn_context(&Continuation::new_context(), false, true, &[])
            .unwrap();
        let (context, action) = sent_context(&side_chat);
        let instructions = context["peerspec_repository_instructions"]["value"]
            .as_str()
            .unwrap();
        assert!(
            !instructions.contains("Root rules.")
                && instructions.contains("sent earlier in this context"),
            "{instructions}"
        );
        for line in ["Copy:", "Repository (read-only):", "Web: on"] {
            assert!(action.contains(line), "{line}: {action}");
        }
        assert_eq!(
            side_chat.instructions_delivery().unwrap(),
            crate::agent::instructions::AgentInstructionsDelivery::Initial
        );
    }
}

/// Freezes the authority of an older project admission for historical creation regression tests.
#[cfg(test)]
pub(crate) fn with_legacy_project_creation<T>(action: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            LEGACY_PROJECT_CREATION.with(|legacy| legacy.set(self.0));
        }
    }
    let _restore = Restore(LEGACY_PROJECT_CREATION.with(|legacy| legacy.replace(true)));
    action()
}

#[cfg(test)]
thread_local! {
    static LEGACY_PROJECT_CREATION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn project_write_directory(path: &str) -> Option<PathBuf> {
    #[cfg(test)]
    if LEGACY_PROJECT_CREATION.with(std::cell::Cell::get) {
        return None;
    }
    Some(PathBuf::from(path))
}
