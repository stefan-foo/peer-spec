//! A shared specification's hash-chained event log (`share_events`) and the session view
//! derived from it (SPEC-009 revision 2026-10-10, item 5; protocol §4).
//!
//! Records are appended only through [`LogWriter`], inside the caller's writer transaction: each
//! record is encoded once, its exact bytes are stored with their chained digest, and the next
//! record's `prev_hash` is that digest. Genesis is sequence 0 with the zero previous hash.
//! [`SessionView`] is what the session has disclosed so far (discussions, message versions,
//! members, the latest manifest and every manifest object); it is rebuilt from the stored
//! records on Resume and advanced by every appended record, so host-local changes are diffed
//! against it and never emitted twice.
//!
//! Dependency direction: uses the codec (`protocol::events`), the `share` event bodies and the
//! store; used by the rest of `hosting`.
use crate::WorkbenchError;
use crate::collaboration::identity::KeyPin;
use crate::collaboration::protocol::events::{
    Actor, EventKind, EventRecord, KnownEventKind, event_record_digest,
};
use crate::collaboration::protocol::hello::ProtocolVersion;
use crate::collaboration::protocol::scalar::{Sequence, Sha256Digest, WireUuid};
use crate::collaboration::share::{
    DiscussionCreatedBody, DiscussionRef, DiscussionRenamedBody, GenesisBody, ManifestFile,
    MemberAdmittedBody, MemberRevokedBody, MessageCorrectedBody, MessagePostedBody,
    ProposalPublishedBody, ProposalRejectedBody, SideChatLinkedBody, SourceRevisionBody,
};
use rusqlite::{Connection, Transaction, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// One disclosed discussion as the session last described it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ViewedConversation {
    /// The chosen or provider name the session announced; `None` while the discussion carries
    /// the provisional name taken from its first message.
    pub title: Option<String>,
    pub resolved: bool,
    pub deleted: bool,
}

/// What the session announced about one Editor's agent edit (D12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ViewedProposal {
    /// `ProposalPublished`: waiting for the host's review.
    AwaitingReview,
    /// A `SourceRevisionPublished` named it: applied.
    Applied,
    /// `ProposalRejected`.
    Rejected,
}

impl ViewedProposal {
    /// Whether the session announced the host's decision.
    pub(super) fn decided(self) -> bool {
        self != Self::AwaitingReview
    }
}

/// What one session has disclosed, by wire identity (canonical lowercase UUIDs).
///
/// Invariant: equals the fold of the session's committed records; a [`LogWriter`]'s draft copy
/// replaces it only after the transaction that stored its records committed.
#[derive(Clone, Debug, Default)]
pub(super) struct SessionView {
    tail: Option<(Sequence, Sha256Digest)>,
    pub conversations: HashMap<WireUuid, ViewedConversation>,
    /// Message identity → latest disclosed version.
    pub messages: HashMap<WireUuid, u32>,
    /// The latest disclosed complete file set; `None` before the first.
    pub manifest: Option<Vec<ManifestFile>>,
    /// Every object digest (lowercase hex) of every disclosed manifest: what guests may fetch.
    pub objects: HashSet<String>,
    /// Members recorded by `MemberAdmitted` and not revoked.
    pub members: HashMap<WireUuid, KeyPin>,
    /// The host's display name from Genesis.
    pub host_label: Option<String>,
    /// Agent edits the session announced, by proposal identity.
    pub proposals: HashMap<WireUuid, ViewedProposal>,
    /// Side chats whose link the session announced (`SideChatLinked`).
    pub side_chats: HashSet<WireUuid>,
}

impl SessionView {
    /// The last committed record's sequence, `None` before Genesis.
    pub(super) fn last_sequence(&self) -> Option<Sequence> {
        self.tail.map(|(seq, _)| seq)
    }

    /// The member admitted with `pin`, if any.
    pub(super) fn member_of(&self, pin: &KeyPin) -> Option<WireUuid> {
        self.members
            .iter()
            .find(|(_, member_pin)| *member_pin == pin)
            .map(|(member, _)| *member)
    }

    /// Rebuilds the view of `session` from its stored records, verifying the chain.
    pub(super) fn load(connection: &Connection, session: WireUuid) -> Result<Self, WorkbenchError> {
        let mut statement = connection
            .prepare("SELECT seq,hash,record FROM share_events WHERE session=?1 ORDER BY seq")?;
        let rows = statement.query_map([session.to_string()], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Vec<u8>>(2)?,
            ))
        })?;
        let mut view = Self::default();
        for row in rows {
            let (seq, hash, bytes) = row?;
            let record = decode(&bytes)?;
            let text = std::str::from_utf8(&bytes).map_err(|_| damaged())?;
            let expected_prev = view.tail.map_or(Sha256Digest::ZERO, |(_, hash)| hash);
            let expected_seq = view.tail.map_or(0, |(seq, _)| seq.0 + 1);
            let digest = event_record_digest(&record.prev_hash, text);
            if record.seq.0 != expected_seq
                || i64::try_from(record.seq.0).ok() != Some(seq)
                || record.prev_hash != expected_prev
                || digest.to_string() != hash
            {
                return Err(damaged());
            }
            view.apply(&record, digest)?;
        }
        Ok(view)
    }

    /// Advances the view by one committed record whose chained digest is `digest`.
    fn apply(&mut self, record: &EventRecord, digest: Sha256Digest) -> Result<(), WorkbenchError> {
        self.tail = Some((record.seq, digest));
        let EventKind::Known(kind) = record.kind else {
            return Ok(());
        };
        match kind {
            KnownEventKind::Genesis => {
                let body: GenesisBody = body(record)?;
                self.host_label = Some(body.host_label);
            }
            KnownEventKind::MemberAdmitted => {
                let body: MemberAdmittedBody = body(record)?;
                let pin = KeyPin::parse(&body.pin).map_err(|_| damaged())?;
                self.members.insert(body.member, pin);
            }
            KnownEventKind::MemberRevoked => {
                let body: MemberRevokedBody = body(record)?;
                self.members.remove(&body.member);
            }
            KnownEventKind::DiscussionCreated => {
                let body: DiscussionCreatedBody = body(record)?;
                self.conversations.insert(
                    body.conversation,
                    ViewedConversation {
                        title: body.title,
                        resolved: body.resolved,
                        deleted: false,
                    },
                );
            }
            KnownEventKind::DiscussionRenamed => {
                let body: DiscussionRenamedBody = body(record)?;
                if let Some(viewed) = self.conversations.get_mut(&body.conversation) {
                    viewed.title = Some(body.title);
                }
            }
            KnownEventKind::DiscussionResolved
            | KnownEventKind::DiscussionReopened
            | KnownEventKind::DiscussionDeleted => {
                let body: DiscussionRef = body(record)?;
                if let Some(viewed) = self.conversations.get_mut(&body.conversation) {
                    match kind {
                        KnownEventKind::DiscussionResolved => viewed.resolved = true,
                        KnownEventKind::DiscussionReopened => viewed.resolved = false,
                        _ => viewed.deleted = true,
                    }
                }
            }
            KnownEventKind::MessagePosted => {
                let body: MessagePostedBody = body(record)?;
                self.messages.insert(body.message, 1);
            }
            KnownEventKind::MessageCorrected => {
                let body: MessageCorrectedBody = body(record)?;
                self.messages.insert(body.message, body.version);
            }
            KnownEventKind::SourceRevisionPublished => {
                let body: SourceRevisionBody = body(record)?;
                self.objects
                    .extend(body.files.iter().map(|file| file.digest.clone()));
                self.manifest = Some(body.files);
                if let Some(proposal) = body.proposal {
                    self.proposals.insert(proposal, ViewedProposal::Applied);
                }
            }
            KnownEventKind::ProposalPublished => {
                let body: ProposalPublishedBody = body(record)?;
                self.proposals
                    .entry(body.proposal)
                    .or_insert(ViewedProposal::AwaitingReview);
            }
            KnownEventKind::ProposalRejected => {
                let body: ProposalRejectedBody = body(record)?;
                self.proposals
                    .insert(body.proposal, ViewedProposal::Rejected);
            }
            KnownEventKind::SideChatLinked => {
                let body: SideChatLinkedBody = body(record)?;
                self.side_chats.insert(body.conversation);
            }
            _ => {}
        }
        Ok(())
    }
}

/// Appends records of one session inside the caller's open transaction.
///
/// Holds a draft of the session view advanced by every appended record; the caller installs
/// [`Self::into_view`] as the session's view only after its transaction committed.
pub(super) struct LogWriter<'a> {
    transaction: &'a Transaction<'a>,
    session: WireUuid,
    epoch: WireUuid,
    recorded_at_ms: u64,
    view: SessionView,
    appended: usize,
}

impl<'a> LogWriter<'a> {
    pub(super) fn new(
        transaction: &'a Transaction<'a>,
        session: WireUuid,
        epoch: WireUuid,
        view: SessionView,
        recorded_at_ms: u64,
    ) -> Self {
        Self {
            transaction,
            session,
            epoch,
            recorded_at_ms,
            view,
            appended: 0,
        }
    }

    pub(super) fn connection(&self) -> &'a Connection {
        self.transaction
    }

    /// The open transaction, for adapters that borrow it (the trust store).
    pub(super) fn transaction(&self) -> &'a Transaction<'a> {
        self.transaction
    }

    pub(super) fn session(&self) -> WireUuid {
        self.session
    }

    /// The draft view including the records appended so far.
    pub(super) fn view(&self) -> &SessionView {
        &self.view
    }

    /// The host commit time stamped on every record of this transaction.
    pub(super) fn recorded_at_ms(&self) -> u64 {
        self.recorded_at_ms
    }

    /// Records appended by this writer.
    pub(super) fn appended(&self) -> usize {
        self.appended
    }

    /// Encodes, chains and stores one record and advances the draft view.
    pub(super) fn push(
        &mut self,
        kind: KnownEventKind,
        actor: Actor,
        body: &impl Serialize,
    ) -> Result<Sequence, WorkbenchError> {
        let Value::Object(body) = serde_json::to_value(body)? else {
            return Err(WorkbenchError::InvalidInput(
                "An event body must be an object.".into(),
            ));
        };
        self.push_object(kind, actor, body)
    }

    /// [`Self::push`] for a body that is already an object (an empty one for `SessionEnded`).
    pub(super) fn push_object(
        &mut self,
        kind: KnownEventKind,
        actor: Actor,
        body: Map<String, Value>,
    ) -> Result<Sequence, WorkbenchError> {
        let (seq, prev_hash) = match self.view.tail {
            Some((seq, hash)) => (
                seq.0
                    .checked_add(1)
                    .filter(|next| *next < 1 << 53)
                    .ok_or_else(|| {
                        WorkbenchError::Limit("The shared event sequence is exhausted.".into())
                    })?,
                hash,
            ),
            None => (0, Sha256Digest::ZERO),
        };
        let record = EventRecord {
            v: ProtocolVersion,
            session: self.session,
            epoch: self.epoch,
            seq: Sequence(seq),
            event_id: WireUuid(uuid::Uuid::new_v4()),
            prev_hash,
            kind: EventKind::Known(kind),
            actor,
            recorded_at_ms: Sequence(self.recorded_at_ms),
            body,
        };
        let bytes = record.encode().map_err(|_| {
            WorkbenchError::InvalidInput("A shared event could not be encoded.".into())
        })?;
        let text = std::str::from_utf8(&bytes).map_err(|_| damaged())?;
        let digest = event_record_digest(&prev_hash, text);
        self.transaction.execute(
            "INSERT INTO share_events(session,seq,hash,record) VALUES(?1,?2,?3,?4)",
            params![
                self.session.to_string(),
                seq as i64,
                digest.to_string(),
                bytes
            ],
        )?;
        self.view.apply(&record, digest)?;
        self.appended += 1;
        Ok(Sequence(seq))
    }

    /// The draft view, to install after the commit.
    pub(super) fn into_view(self) -> SessionView {
        self.view
    }
}

/// Committed records of `session` with `seq > after`, in order, at most `limit`, decoded from
/// their exact stored bytes.
pub(super) fn records_after(
    connection: &Connection,
    session: WireUuid,
    after: Option<Sequence>,
    limit: usize,
) -> Result<Vec<EventRecord>, WorkbenchError> {
    let first = after.map_or(0, |after| after.0.saturating_add(1));
    let mut statement = connection.prepare(
        "SELECT record FROM share_events WHERE session=?1 AND seq>=?2 ORDER BY seq LIMIT ?3",
    )?;
    let rows = statement.query_map(
        params![
            session.to_string(),
            i64::try_from(first).unwrap_or(i64::MAX),
            i64::try_from(limit).unwrap_or(i64::MAX)
        ],
        |row| row.get::<_, Vec<u8>>(0),
    )?;
    rows.map(|bytes| decode(&bytes?))
        .collect::<Result<Vec<_>, _>>()
}

fn decode(bytes: &[u8]) -> Result<EventRecord, WorkbenchError> {
    EventRecord::decode(bytes).map_err(|_| damaged())
}

fn body<T: DeserializeOwned>(record: &EventRecord) -> Result<T, WorkbenchError> {
    record.body_as().map_err(|_| damaged())
}

fn damaged() -> WorkbenchError {
    WorkbenchError::RecoveryRequired("A shared specification's event log is damaged.".into())
}
