//! Shared-specification contracts (SPEC-009 revision 2026-10-10) between the transport
//! ([`super::host`], [`super::guest`]), the host's share domain and the guest's replica.
//!
//! One shared specification is one hosted session (D10). The transport authenticates members,
//! carries frames and fans records out; it holds no domain rule. The host's share domain
//! implements [`SessionAuthority`]: it authorizes and executes commands in one writer
//! transaction with their events, and serves committed records and authorized objects. The
//! guest's replica implements [`ReplicaSink`]: it applies verified records, stores fetched
//! objects and owns the outbox of explicitly submitted commands.
//!
//! The event bodies and command inputs below are the JSON carried in
//! [`EventRecord::body`](super::protocol::events::EventRecord) and
//! [`CommandEnvelope::input`](super::protocol::command::CommandEnvelope). Both sides are the same
//! application; field names are provisional until the protocol freeze and change only together.
//! Pins are lowercase-hex key pins as text ([`KeyPin`](super::identity::KeyPin) `Display`/`parse`);
//! every integer stays below 2^53.
use super::attachment_notes::AttachmentNote;
use super::design_notes::{DesignNote, DesignPost};
use super::identity::KeyPin;
use super::protocol::command::{CommandEnvelope, CommandKind, Receipt};
use super::protocol::control::ErrorCategory;
use super::protocol::events::EventRecord;
use super::protocol::frame::FrameKind;
use super::protocol::presence::TYPING_LEASE;
use super::protocol::replication::UploadOutcome;
use super::protocol::scalar::{Sequence, Sha256Digest, WireUuid};
use super::protocol::{ControlMessage, DecodeError, wire_names};
use super::trust::MemberRole;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

/// A member as the transport authenticated it for one command or request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberIdentity {
    pub member: WireUuid,
    pub pin: KeyPin,
    pub label: String,
    pub role: MemberRole,
}

/// The host's domain side of one shared specification. Implemented by the share domain and
/// called by [`super::host::HostSession`] from its connection workers, never on an execution
/// lane. Every method is bounded and must not wait on a peer.
pub trait SessionAuthority: Send + Sync {
    /// The device's current role for this specification, or `None` without access. Used for
    /// admission (known people join directly only with access) and rechecked per command.
    fn role(&self, pin: &KeyPin) -> Option<MemberRole>;
    /// Executes one authenticated command. The domain change, its events and the receipt commit
    /// in one transaction; an identical retry returns the stored receipt and a changed input
    /// under the same operation fails with `OperationConflict`. After a commit (of a command or
    /// of a host-local change) the authority wakes delivery through
    /// [`super::host::HostSession::notify_committed`] or its
    /// [`super::host::CommitNotifier`]; each member's control writer then pulls the new records
    /// through [`Self::events_after`].
    fn command(&self, member: &MemberIdentity, command: &CommandEnvelope) -> Receipt;
    /// Committed records with `seq > after` (every record from genesis when `after` is `None`),
    /// in order, at most `limit`. Each record must re-encode ([`EventRecord::encode`]) to the
    /// exact bytes its successor's `prev_hash` covers.
    fn events_after(
        &self,
        after: Option<Sequence>,
        limit: usize,
    ) -> Result<Vec<EventRecord>, ErrorCategory>;
    /// The bytes of an object referenced by a committed source manifest of this session; `None`
    /// when unknown or not part of this session (no existence disclosure).
    fn object(&self, digest: &Sha256Digest) -> Option<Vec<u8>>;
    /// The session's presence changed; `version` is its new presence version
    /// ([`super::host::HostSession::presence_version`]). Called by the session itself, from a
    /// worker or the API, while it holds its state lock, so calls arrive in version order: it
    /// must only announce the change, never call back into the session or wait.
    fn presence_changed(&self, version: u64);
    /// The notes on the messages that `records` post (`agent-requests`, SPEC-018 §5): which
    /// agent each was sent to and its owner's outcome, read from the host's store. Sent after
    /// the batch that holds them, only to members that negotiated the capability.
    fn agent_notes(&self, records: &[EventRecord]) -> Vec<AgentNote>;
    /// Every owner's outcome the session's messages carry, sent once when a capable member
    /// resumes, so an outcome decided while it was away still reaches it.
    fn agent_outcomes(&self) -> Vec<AgentNote>;
    /// The attachments of the messages that `records` post (`attachments`): sent after the batch
    /// that holds them, only to members that negotiated the capability.
    fn attachment_notes(&self, records: &[EventRecord]) -> Vec<AttachmentNote>;
    /// Every disclosed message's attachments, sent once when a capable member resumes, so a note
    /// lost with a dropped connection still reaches it.
    fn all_attachment_notes(&self) -> Vec<AttachmentNote>;
    /// The bytes of an attachment of a message this session disclosed; `None` when unknown or
    /// not referenced by such a message (no existence disclosure). Served only to members that
    /// negotiated `attachments`, up to [`MAX_ATTACHMENT_OBJECT_BYTES`](super::protocol::replication::MAX_ATTACHMENT_OBJECT_BYTES).
    fn attachment_object(&self, digest: &Sha256Digest) -> Option<Vec<u8>>;
    /// The design requests of the messages that `records` post (`design`): sent after the
    /// batch's attachment notes, only to members that negotiated `design` and `attachments`.
    fn design_notes(&self, records: &[EventRecord]) -> Vec<DesignNote>;
    /// Every disclosed message's design request, sent once when a capable member resumes.
    fn all_design_notes(&self) -> Vec<DesignNote>;
    /// A design picture `member` uploaded (`design`), after the host checked that the member may
    /// post. Bytes that match `digest` and are a PNG or JPEG design picture are held in memory
    /// for that member's next command that references them (`Kept`), at most one request's
    /// pictures per member (`Busy` beyond); anything else is `Refused`. Nothing reaches the store
    /// until a command uses the picture.
    fn upload(&self, member: WireUuid, digest: &Sha256Digest, bytes: &[u8]) -> UploadOutcome;
    /// `member` attached a new connection group: forgets the pictures it uploaded earlier that no
    /// command used. Called by the session while it holds its state lock: it must not call back
    /// into the session or wait.
    fn group_started(&self, member: WireUuid);
}

/// Where a guest replica reconnects: everything the link needs after an app restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkTarget {
    pub session: WireUuid,
    pub epoch: WireUuid,
    pub member: WireUuid,
    /// The host's key pin, lowercase hex.
    pub host_pin: String,
    pub host_name: String,
    pub data_address: SocketAddr,
    /// The role at admission (wire name); the host's current role is authoritative.
    pub role: String,
}

/// The replica link's connection state, reported to the [`ReplicaSink`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkState {
    Connecting,
    Connected,
    /// Disconnected; the link retries with backoff.
    Reconnecting {
        attempt: u32,
    },
    /// The host ended the session or removed this member; the link stopped.
    Ended {
        reason: ErrorCategory,
    },
}

/// One person's presence in a shared specification: transient, never stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresenceEntry {
    /// `None` for the host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<WireUuid>,
    /// The specification-relative path of the open file, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The person's code context (D16); `None` when they have none (a guest without a linked
    /// checkout, or a specification outside a Git repository).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<RepositoryState>,
    /// Their agent's turn in a shared discussion (`presence-activity` capability only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<PresenceActivity>,
    /// The shared discussion they are typing in (`presence-activity` capability only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typing: Option<PresenceTyping>,
}

/// A person's agent turn in progress in a shared discussion (SPEC-018 REQ-117, REQ-119.2): only
/// the fact of the run, its discussion and its age; never its text, commands or files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresenceActivity {
    pub discussion: WireUuid,
    /// How long the turn has run when the message was sent; the receiver counts on from there.
    pub elapsed_ms: u64,
    /// The agent waits for its owner's answer to a question (Q4).
    #[serde(default)]
    pub waiting_for_owner: bool,
}

/// A person typing in a shared discussion (REQ-119.3); no draft content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresenceTyping {
    pub discussion: WireUuid,
}

/// A person's agent turn as presence keeps it in memory: its start on this device's monotonic
/// clock, so its age is computed when it is sent or read. Never stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivityRecord {
    pub discussion: WireUuid,
    pub started_at: Instant,
    pub waiting_for_owner: bool,
}

/// Starts closer than this are the same turn: a received age has transfer and rounding jitter.
const SAME_START: Duration = Duration::from_secs(1);

impl ActivityRecord {
    /// The record of a received `activity`, counted from `received`.
    pub fn received(activity: &PresenceActivity, received: Instant) -> Self {
        Self {
            discussion: activity.discussion,
            started_at: received
                .checked_sub(Duration::from_millis(activity.elapsed_ms))
                .unwrap_or(received),
            waiting_for_owner: activity.waiting_for_owner,
        }
    }

    /// The wire form at `now`.
    pub fn at(&self, now: Instant) -> PresenceActivity {
        let elapsed = now.saturating_duration_since(self.started_at).as_millis();
        PresenceActivity {
            discussion: self.discussion,
            elapsed_ms: u64::try_from(elapsed).map_or(MAX_ELAPSED_MS, |ms| ms.min(MAX_ELAPSED_MS)),
            waiting_for_owner: self.waiting_for_owner,
        }
    }

    /// Whether `other` shows the same turn: same discussion and waiting state, and a start within
    /// a second.
    pub fn same_as(&self, other: &Self) -> bool {
        let apart = if self.started_at > other.started_at {
            self.started_at - other.started_at
        } else {
            other.started_at - self.started_at
        };
        self.discussion == other.discussion
            && self.waiting_for_owner == other.waiting_for_owner
            && apart < SAME_START
    }

    /// Whether `current` and `new` show the same turn ([`Self::same_as`]), or both none.
    pub fn same_turn(current: Option<&Self>, new: Option<&Self>) -> bool {
        match (current, new) {
            (Some(current), Some(new)) => current.same_as(new),
            (None, None) => true,
            _ => false,
        }
    }
}

/// A person typing as presence keeps it in memory: the discussion and when the lease of the
/// last report ends ([`TYPING_LEASE`] after it). Never stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypingLease {
    pub discussion: WireUuid,
    pub until: Instant,
}

impl TypingLease {
    /// The lease a report of typing in `discussion` at `now` holds.
    pub fn renew(discussion: WireUuid, now: Instant) -> Self {
        Self {
            discussion,
            until: now + TYPING_LEASE,
        }
    }

    /// The wire form while the lease holds at `now`; `None` once it ran out.
    pub fn active(&self, now: Instant) -> Option<PresenceTyping> {
        (self.until > now).then_some(PresenceTyping {
            discussion: self.discussion,
        })
    }
}

/// Largest `elapsed_ms` on the wire (every integer stays below 2^53).
pub const MAX_ELAPSED_MS: u64 = (1 << 53) - 1;

/// One person's code context (D16): their checkout's branch and HEAD and whether it has
/// uncommitted changes outside the project's specification roots. Transient presence only.
/// `code_context::context_state` owns the rule that compares them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryState {
    /// The checked-out branch; `None` when HEAD is detached. Informational only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The full lowercase-hex HEAD commit; `None` before the first commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// Uncommitted changes (untracked files included) outside the specification roots.
    pub outside_spec_changes: bool,
}

/// Why a replica refused received data. The link resynchronizes on `Diverged`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplicaFailure {
    /// The record does not continue the applied chain.
    Diverged,
    /// A body or object failed validation.
    Invalid,
    Storage,
}

/// The guest's domain side of one replica. Implemented by the replica and called by the guest
/// link worker thread; every method is bounded.
pub trait ReplicaSink: Send + Sync {
    /// The last applied record's sequence and digest; `None` before any record.
    fn last_applied(&self) -> Option<(Sequence, Sha256Digest)>;
    /// Verifies the chain and applies records in one transaction.
    fn apply(&self, records: &[EventRecord]) -> Result<(), ReplicaFailure>;
    /// Object digests referenced by applied records and not yet stored.
    fn missing_objects(&self) -> Vec<Sha256Digest>;
    /// Stores one fetched object after checking its digest; materializes files when complete.
    fn store_object(&self, digest: &Sha256Digest, bytes: Vec<u8>) -> Result<(), ReplicaFailure>;
    /// Explicitly submitted commands not yet answered, oldest first.
    fn outgoing(&self) -> Vec<CommandEnvelope>;
    /// The host's answer to an outgoing command.
    fn receipt(&self, receipt: &Receipt);
    /// The link stopped sending an outgoing command the host kept answering with a transient
    /// failure; `receipt` is its last answer. The command settles as definitively refused, so
    /// the person sees it as not sent and may retry it.
    fn resends_exhausted(&self, receipt: &Receipt);
    fn link_state(&self, state: LinkState);
    fn presence(&self, entries: Vec<PresenceEntry>);
    /// The host's notes on shared messages (`agent-requests`): applied to messages the replica
    /// holds; a note on a message not applied yet is dropped, because the batch that carries the
    /// message is followed by its notes again.
    fn agent_notes(&self, notes: &[AgentNote]);
    /// The host's attachments of shared messages (`attachments`): each note makes the attachment
    /// list of a message the replica holds the note's; a note on a message not applied yet is
    /// dropped, because the batch that carries the message is followed by its notes again.
    fn attachment_notes(&self, notes: &[AttachmentNote]);
    /// The host answered a request for `digest` as unavailable (unknown, not shared with this
    /// member, or above its size bound), or the fetched bytes were refused.
    fn object_unavailable(&self, digest: &Sha256Digest);
    /// The host's design requests of shared messages (`design`): each note makes the request of
    /// a message the replica holds the note's; a note on a message (or attachments) not applied
    /// yet is dropped, because the batch that carries the message is followed by its notes again.
    fn design_notes(&self, notes: &[DesignNote]);
    /// The bytes of a design picture an outgoing command references
    /// ([`super::design_notes::uploads_of`]), for its upload; `None` when this device no longer
    /// holds them.
    fn upload_bytes(&self, digest: &Sha256Digest) -> Option<Vec<u8>>;
}

// ---- Event bodies (host → guests) ----

/// Which discussion space a conversation belongs to (REQ-085).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Space {
    Specification,
    Project,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    Global,
    Inline,
}

/// An inline discussion's anchor: the stored source revision and the exact original evidence
/// text of `discussion_anchors`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedAnchor {
    pub source_revision: String,
    pub evidence: String,
}

/// The agent that wrote a message or edit, run on the author's own device (D13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentAuthor {
    /// Stored provider id, for example `codex`.
    pub provider: String,
    pub model: String,
}

/// `Genesis`: what is shared and who hosts it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenesisBody {
    pub specification_title: String,
    /// The specification folder's name, for the replica folder.
    pub specification_folder: String,
    pub project_label: String,
    pub host_pin: String,
    pub host_label: String,
    /// The host's repository identity (D16): the lexicographically smallest root commit of its
    /// HEAD, lowercase hex; never a remote URL or path. `None` outside a Git repository or before
    /// its first commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_identity: Option<String>,
}

/// `MemberAdmitted`: maps the member ID in event actors to a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberAdmittedBody {
    pub member: WireUuid,
    pub pin: String,
    pub label: String,
    /// Wire role name.
    pub role: String,
}

/// `MemberRoleChanged`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberRoleChangedBody {
    pub member: WireUuid,
    pub role: String,
}

/// `MemberRevoked`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberRevokedBody {
    pub member: WireUuid,
}

/// `DiscussionCreated`. The record's actor is its creator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscussionCreatedBody {
    pub conversation: WireUuid,
    pub space: Space,
    pub scope: Scope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<SharedAnchor>,
    pub resolved: bool,
}

/// `MessagePosted`: a human message, or an agent's message when `agent` is present. The record's
/// actor is the person (the agent's owner for agent messages).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MessagePostedBody {
    pub conversation: WireUuid,
    pub message: WireUuid,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentAuthor>,
    /// The message an agent's answer replies to (SPEC-020 D11); only with `agent`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replies_to: Option<WireUuid>,
}

/// One excerpt reply of a shared message (SPEC-033 REQ-259): the quoted message of the same
/// discussion, the excerpt and the author's note, as [`crate::conversations::ExcerptReply`]
/// stores them. Whether the source was withdrawn later is each reader's own state, never sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireExcerptReply {
    pub source_message: WireUuid,
    pub excerpt: String,
    pub note: String,
}

/// `ExcerptRepliesRecorded` (SPEC-033): excerpt replies of `message` in order, the first of them
/// at position `first` of the message's list. Written in the batch of the message's
/// `MessagePosted`, right after it, so no participant (or their agent) reads the message
/// without them. A message whose excerpt replies do not fit one record within the event batch
/// bound has several consecutive records ([`excerpt_reply_records`]); `first` lets a store that
/// already holds some of them (the author's own, or one applied through another session of the
/// same host) apply each record once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExcerptRepliesRecordedBody {
    pub message: WireUuid,
    pub first: u32,
    pub replies: Vec<WireExcerptReply>,
}

/// Most serialized bytes of the excerpt replies one [`ExcerptRepliesRecordedBody`] carries: half
/// the protocol's control frame bound, so the record with its envelope always fits an event
/// batch. A single larger excerpt reply (a 4,000-character excerpt with a 64 KiB note stays
/// below it) still gets a record of its own.
pub const MAX_EXCERPT_REPLY_RECORD_BYTES: usize = 128 * 1024;

/// The `ExcerptRepliesRecorded` bodies of `message`'s `replies`, in order, each within
/// [`MAX_EXCERPT_REPLY_RECORD_BYTES`]; none for a message without excerpt replies.
pub fn excerpt_reply_records(
    message: WireUuid,
    replies: Vec<WireExcerptReply>,
) -> Vec<ExcerptRepliesRecordedBody> {
    let mut records: Vec<ExcerptRepliesRecordedBody> = Vec::new();
    let mut size: usize = 0;
    // At most `MAX_EXCERPT_REPLIES` (20) replies, so every position fits a `u32`.
    for (position, reply) in (0u32..).zip(replies) {
        let added = serde_json::to_vec(&reply).map_or(usize::MAX, |bytes| bytes.len());
        match records.last_mut() {
            Some(last) if size.saturating_add(added) <= MAX_EXCERPT_REPLY_RECORD_BYTES => {
                last.replies.push(reply);
                size += added;
            }
            _ => {
                records.push(ExcerptRepliesRecordedBody {
                    message,
                    first: position,
                    replies: vec![reply],
                });
                size = added;
            }
        }
    }
    records
}

/// `SideChatLinked` (SPEC-033): the discussion `conversation` is a side chat of
/// `parent_message` in `parent_conversation`, about `excerpt`. Written in the batch of the side
/// chat's first message, only for a side chat visible to everyone whose parent the session
/// discloses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SideChatLinkedBody {
    pub conversation: WireUuid,
    pub parent_conversation: WireUuid,
    pub parent_message: WireUuid,
    pub excerpt: String,
}

/// `MessageCorrected`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MessageCorrectedBody {
    pub message: WireUuid,
    pub version: u32,
    pub body: String,
}

/// `DiscussionRenamed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscussionRenamedBody {
    pub conversation: WireUuid,
    pub title: String,
}

/// `DiscussionResolved`, `DiscussionReopened` and `DiscussionDeleted`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscussionRef {
    pub conversation: WireUuid,
}

/// One file of a source manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestFile {
    /// Canonical specification-relative path (`SpecPath`).
    pub relative_path: String,
    /// Lowercase-hex SHA-256 of the exact bytes (`files::digest`).
    pub digest: String,
    pub size: u64,
}

/// `SourceRevisionPublished`: the complete file set after a change. The record's actor caused
/// it; `agent` and `proposal` name the agent edit that produced it, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRevisionBody {
    pub files: Vec<ManifestFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposal: Option<WireUuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentAuthor>,
}

/// `ProposalPublished`: an Editor's agent edit waiting for the host's review (automatic
/// application off).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalPublishedBody {
    pub proposal: WireUuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<WireUuid>,
    pub rationale: String,
    pub files: Vec<String>,
    pub agent: AgentAuthor,
}

/// `ProposalRejected`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalRejectedBody {
    pub proposal: WireUuid,
    pub reason: String,
}

// ---- Command inputs (guest → host) ----
// Conversation and message IDs are chosen by the submitting guest and kept by the host, so a
// pending local row and its committed row share one identity.

/// `CreateDiscussion` (Commenter): a discussion with its first message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateDiscussionInput {
    pub conversation: WireUuid,
    pub space: Space,
    pub scope: Scope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<SharedAnchor>,
    pub message: WireUuid,
    pub body: String,
    /// The agent the first message was sent to (`agent-requests` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addressed: Option<WireAddressed>,
    /// The design request the first message carries (`design` only; [`for_host`] refuses the
    /// command for a host without it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<DesignPost>,
    /// The parent of a side chat visible to everyone (SPEC-033 REQ-259.3); `None` for any other
    /// discussion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_chat: Option<WireSideChat>,
}

/// Where a guest's new side chat came from: a disclosed message of a disclosed discussion and
/// the excerpt selected there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireSideChat {
    pub parent_conversation: WireUuid,
    pub parent_message: WireUuid,
    pub excerpt: String,
}

/// `PostMessage` (Commenter): a human message, or the author's own agent's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostMessageInput {
    pub conversation: WireUuid,
    pub message: WireUuid,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentAuthor>,
    /// The agent a human message was sent to (`agent-requests` only; [`for_host`] removes it
    /// for a host without the capability).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addressed: Option<WireAddressed>,
    /// The message the author's agent's answer replies to (SPEC-020 D11); only with `agent`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replies_to: Option<WireUuid>,
    /// The design request a human message carries (`design` only; [`for_host`] refuses the
    /// command for a host without it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<DesignPost>,
    /// The message's excerpt replies in order (SPEC-033 REQ-259.2); always present, empty when it
    /// has none.
    pub excerpt_replies: Vec<WireExcerptReply>,
}

/// `CorrectOwnMessage` (Commenter, own human messages only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorrectMessageInput {
    pub message: WireUuid,
    pub body: String,
}

/// `RenameDiscussion`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenameDiscussionInput {
    pub conversation: WireUuid,
    pub title: String,
}

// `ResolveDiscussion` and `ReopenDiscussion` take a [`DiscussionRef`].

/// What an agent edit does to one file (SPEC-016 A10). Omitted on the wire for `Modified`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemoteEditKind {
    #[default]
    Modified,
    Added,
    Deleted,
}

impl RemoteEditKind {
    fn is_modified(&self) -> bool {
        *self == Self::Modified
    }
}

/// One file of an agent edit: the base it was made from and the complete new text, as its kind
/// requires (SPEC-016 A10): `Modified` has both, `Added` only the text, `Deleted` only the base.
/// The host refuses an edit whose fields do not match its kind. Queued edits written before
/// entry kinds existed read as `Modified`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteEdit {
    pub relative_path: String,
    #[serde(default, skip_serializing_if = "RemoteEditKind::is_modified")]
    pub kind: RemoteEditKind,
    /// Lowercase-hex digest of the file the agent read; the host refuses the edit as
    /// `StaleReview` when the current file differs (D12). Present for `Modified` and `Deleted`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_digest: Option<String>,
    /// The complete new text. Present for `Modified` and `Added`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_source: Option<String>,
}

/// The key of a committed `PublishProposal` receipt's `result` that names what became of the edit.
pub const PROPOSAL_OUTCOME: &str = "outcome";
/// [`PROPOSAL_OUTCOME`]: the edit was applied to the host's files.
pub const PROPOSAL_APPLIED: &str = "applied";
/// [`PROPOSAL_OUTCOME`]: the edit waits for the host's review.
pub const PROPOSAL_AWAITING_REVIEW: &str = "awaiting_review";

/// `PublishProposal` (Editor): an agent edit. With automatic application on, the host applies it
/// at once when every base is current; otherwise it waits for the host's review. The receipt's
/// `result` carries `{"outcome": "applied" | "awaiting_review"}` ([`PROPOSAL_OUTCOME`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublishProposalInput {
    pub proposal: WireUuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<WireUuid>,
    pub rationale: String,
    pub agent: AgentAuthor,
    pub edits: Vec<RemoteEdit>,
}

// ---- Agent requests (`agent-requests` capability, SPEC-018 REQ-115, design §5) ----

wire_names! {
    /// What a message asked an agent to do.
    pub enum WireAgentAction {
        Ask,
        Edit,
    }
}

wire_names! {
    /// An agent owner's outcome of a message: a request approved (also without asking) or
    /// declined, another person's message steered into the owner's running turn, or an approved
    /// request whose run failed or was stopped.
    pub enum AgentOutcome {
        Approved,
        Declined,
        Steered,
        Unfinished,
    }
}

/// The agent a message was sent to: its owner by key pin (lowercase hex) and the action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireAddressed {
    pub action: WireAgentAction,
    pub agent_owner: String,
}

/// An owner's outcome and whose agent it concerns (key pin, lowercase hex).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireOutcome {
    pub outcome: AgentOutcome,
    pub agent_owner: String,
}

/// The host's note on one shared message: which agent it was sent to, and the owner's outcome.
/// At least one of them is present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentNote {
    pub message: WireUuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addressed: Option<WireAddressed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<WireOutcome>,
}

/// Most notes in one [`AgentNotes`] message; a longer list is sent as several messages. A
/// maximal note is about 260 bytes, so a full message stays below the minimum control bound.
pub const MAX_AGENT_NOTES: usize = 128;

/// A host-to-guest control message (`agent-requests` only) with notes on shared messages. It is
/// not durable and not part of the hash-chained log: `MessagePosted` records keep their exact
/// bytes, and an older replica never receives it (REQ-122.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentNotes {
    pub notes: Vec<AgentNote>,
}

impl ControlMessage for AgentNotes {
    const KIND: FrameKind = FrameKind::AgentNotes;

    fn check(&self) -> Result<(), DecodeError> {
        if self.notes.len() > MAX_AGENT_NOTES {
            return Err(DecodeError::TooManyItems {
                limit: MAX_AGENT_NOTES,
            });
        }
        let valid_pin =
            |pin: &str| KeyPin::parse(pin).is_ok_and(|parsed| parsed.to_string() == pin);
        let valid = self.notes.iter().all(|note| {
            (note.addressed.is_some() || note.outcome.is_some())
                && note
                    .addressed
                    .as_ref()
                    .is_none_or(|addressed| valid_pin(&addressed.agent_owner))
                && note
                    .outcome
                    .as_ref()
                    .is_none_or(|outcome| valid_pin(&outcome.agent_owner))
        });
        if valid {
            Ok(())
        } else {
            Err(DecodeError::Inconsistent)
        }
    }
}

/// `ReportAgentOutcome` (Commenter, `agent-requests` only): the submitting member, an agent's
/// owner, decided a request for its agent or steered its running turn with another person's
/// message. Produces no record; the host keeps the outcome and sends it in [`AgentNotes`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportAgentOutcomeInput {
    pub message: WireUuid,
    pub outcome: AgentOutcome,
}

/// The optional capabilities a host negotiated that decide what a guest's command may carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostCapabilities {
    /// `agent-requests`.
    pub agent_requests: bool,
    /// `design`.
    pub design: bool,
}

/// `command` as sent to a host with `capabilities`; `None` when it cannot be sent at all.
/// Without `agent-requests` a message's `addressed` field is removed (its strict decoder would
/// refuse it) and a `ReportAgentOutcome` is not sent. Without `design` a message that carries a
/// design request is not sent: its pictures and places would be lost, so it is refused instead.
pub fn for_host(
    command: &CommandEnvelope,
    capabilities: HostCapabilities,
) -> Option<CommandEnvelope> {
    let message = matches!(
        command.kind,
        CommandKind::PostMessage | CommandKind::CreateDiscussion
    );
    if message && !capabilities.design && command.input.contains_key("design") {
        return None;
    }
    if capabilities.agent_requests {
        return Some(command.clone());
    }
    match command.kind {
        CommandKind::ReportAgentOutcome => None,
        _ if message => {
            let mut stripped = command.clone();
            stripped.input.remove("addressed");
            Some(stripped)
        }
        _ => Some(command.clone()),
    }
}
