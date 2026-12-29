//! Durable human conversations. SQLite commits own acknowledgements and ordering;
//! neither message text nor opening a draft can start a provider or change source.
use crate::people::{PersonId, PersonRef};
use crate::{ChangeKind, Workbench, WorkbenchError, WriterSection};
use rusqlite::{Connection, OptionalExtension, params};
mod actor;
mod addressed;
pub(crate) mod agent_requests;
pub(crate) mod deletion;
mod drafts;
pub(crate) mod excerpt_replies;
mod export;
pub(crate) mod forks;
mod inbox;
mod marks;
pub(crate) mod preferences;
pub(crate) mod retraction;
pub(crate) mod shared;
pub(crate) mod side_chats;
mod snapshot;
mod summaries;
mod visibility;
pub use actor::Actor;
pub use addressed::{AddressedAction, MessageAddressed};
pub(crate) use addressed::{mark_requested_by, mark_sent_to_own_agent, upgrade_to_29};
pub use agent_requests::{
    AgentRequestCard, AgentRequestOutcome, AgentRequestState, AgentTalkOverride, AgentTalkPolicy,
    AgentTalkSettings, MessageAgentRequest,
};
pub(crate) use agent_requests::{discussion_people, upgrade_to_31, upgrade_to_32};
pub use deletion::{DiscussionDeletionPreview, DraftDeletionPreview};
pub(crate) use drafts::{
    TransientDraft, TransientInlineAnchor, append_to_reply, publish_viewer_draft,
    start_transient_discussion,
};
pub use excerpt_replies::{ExcerptReply, MAX_EXCERPT_CHARACTERS, MAX_EXCERPT_REPLIES};
pub use forks::{DiscussionFork, ForkOrigin};
pub use inbox::{
    DiscussionGroupCounts, DiscussionInboxCursor, DiscussionInboxFilter, DiscussionInboxPage,
    DiscussionInboxRow,
};
pub use marks::{SpecificationMark, SpecificationMarks};
pub use preferences::{ComposerPreferences, ComposerRecipient};
pub use side_chats::{SideChatLink, SideChatParent, SideChatParentAuthor};
pub(crate) use snapshot::has_following_person_message;
pub use snapshot::{ConversationSnapshot, MESSAGE_PAGE_SIZE, MessagePage};
pub(crate) use summaries::preview_text;
pub(crate) use summaries::publish_groups;

/// Moves a project discussion exactly once during its own specification registration.
/// The caller owns the registration transaction; immutable messages and run evidence stay put.
pub(crate) fn move_to_specification(
    connection: &Connection,
    conversation: &str,
    project: &str,
    specification: &str,
) -> Result<(), WorkbenchError> {
    deletion::require_live(connection, conversation)?;
    if connection.execute("UPDATE conversations SET specification_id=?3,project_id=NULL WHERE id=?1 AND project_id=?2 AND specification_id IS NULL", params![conversation,project,specification])? != 1 {
        return Err(WorkbenchError::RecoveryRequired("The originating discussion is no longer owned by this project; the published folder is retained.".into()));
    }
    connection.execute(
        "UPDATE drafts SET specification_id=?2,project_id=NULL WHERE conversation_id=?1",
        params![conversation, specification],
    )?;
    connection.execute("UPDATE specifications SET last_activity_at=(SELECT MAX(v.recorded_at) FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=m.version WHERE m.conversation_id=?1) WHERE id=?2", params![conversation,specification])?;
    Ok(())
}

/// Updates unsaved reply ownership and publishes both sides of a committed move.
pub(crate) fn publish_move(
    state: &mut WriterSection<'_>,
    conversation: &str,
    project: &str,
    specification: &str,
) -> Result<(), WorkbenchError> {
    for draft in state
        .transient_drafts
        .values_mut()
        .filter(|d| d.draft.conversation_id.as_deref() == Some(conversation))
    {
        draft.draft.specification_id = Some(specification.into());
        draft.draft.project_id = None;
    }
    state.publish(ChangeKind::DiscussionGroupChanged {
        project_id: Some(project.into()),
        specification_id: None,
    })?;
    publish_changed(state, conversation)
}
pub use summaries::{
    BellPage, DISCUSSION_PAGE_SIZE, DISCUSSION_PREVIEW_CHARACTERS, DiscussionAttention,
    DiscussionCursor, DiscussionFilter, DiscussionGroup, DiscussionPage, DiscussionPreview,
    DiscussionSort, DiscussionSummary,
};
pub use visibility::{AgentModeUnavailableReason, DiscussionAudience, DiscussionVisibility};
pub(crate) use visibility::{
    VISIBLE_TO_EVERYONE, agent_mode_unavailable, require_edit_allowed, upgrade_to_30,
};

pub(crate) const SCHEMA: &str = "
CREATE TABLE conversations (
    ordinal INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    specification_id TEXT NOT NULL REFERENCES specifications(id),
    title TEXT NOT NULL,
    composer_preferences TEXT NOT NULL DEFAULT '{\"mode\":\"comment\",\"model\":null}',
    title_origin TEXT NOT NULL DEFAULT 'user' CHECK(title_origin IN ('fallback','provider','user')),
    message_version INTEGER NOT NULL DEFAULT 0,
    resolution_version INTEGER NOT NULL DEFAULT 0,
    resolved INTEGER NOT NULL DEFAULT 0 CHECK(resolved IN (0,1)),
    scope TEXT NOT NULL CHECK(scope IN ('global','inline')),
    read_message_version INTEGER NOT NULL DEFAULT 0 CHECK(read_message_version>=0 AND read_message_version<=message_version),
    version INTEGER NOT NULL DEFAULT 0 CHECK(version>=0)
);
CREATE INDEX conversations_specification ON conversations(specification_id,ordinal);
-- The change version that ConversationChanged notices carry: every committed update of a
-- discussion row (messages, corrections, resolution, title, read state, composer selection,
-- deletion) advances it, and it never decreases.
CREATE TRIGGER conversation_version AFTER UPDATE ON conversations WHEN NEW.version=OLD.version BEGIN
    UPDATE conversations SET version=OLD.version+1 WHERE ordinal=NEW.ordinal;
END;
CREATE TABLE drafts (
    id TEXT PRIMARY KEY,
    specification_id TEXT NOT NULL REFERENCES specifications(id),
    conversation_id TEXT REFERENCES conversations(id),
    revision INTEGER NOT NULL CHECK(revision>0),
    composer_preferences TEXT NOT NULL DEFAULT '{\"mode\":\"comment\",\"model\":null}',
    scope TEXT NOT NULL CHECK(scope IN ('global','inline'))
);
CREATE INDEX drafts_specification ON drafts(specification_id);
CREATE INDEX drafts_conversation ON drafts(conversation_id);
CREATE TABLE draft_versions (
    draft_id TEXT NOT NULL REFERENCES drafts(id),
    revision INTEGER NOT NULL CHECK(revision>0),
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    PRIMARY KEY(draft_id,revision)
);
CREATE TABLE messages (
    ordinal INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    conversation_id TEXT NOT NULL REFERENCES conversations(id),
    version INTEGER NOT NULL CHECK(version>0),
    actor TEXT NOT NULL
);
CREATE INDEX messages_conversation ON messages(conversation_id,ordinal);
CREATE TABLE message_versions (
    message_id TEXT NOT NULL REFERENCES messages(id),
    version INTEGER NOT NULL CHECK(version>0),
    body TEXT NOT NULL,
    actor TEXT NOT NULL,
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY(message_id,version)
);
CREATE TABLE submissions (
    id TEXT PRIMARY KEY,
    draft_id TEXT NOT NULL REFERENCES drafts(id),
    draft_revision INTEGER NOT NULL,
    message_id TEXT NOT NULL UNIQUE REFERENCES messages(id),
    UNIQUE(draft_id,draft_revision),
    FOREIGN KEY(draft_id,draft_revision) REFERENCES draft_versions(draft_id,revision)
);
CREATE TABLE resolution_events (
    conversation_id TEXT NOT NULL REFERENCES conversations(id),
    version INTEGER NOT NULL,
    message_version INTEGER NOT NULL,
    resolved INTEGER NOT NULL CHECK(resolved IN (0,1)),
    actor TEXT NOT NULL,
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    PRIMARY KEY(conversation_id,version)
);
";

/// Schema 14 → 15, the discussion part (SPEC-014 DD-01): `conversations` and `drafts` are owned
/// by exactly one specification or project, and a project discussion has scope `global`. Both
/// tables are rebuilt inside the store's upgrade transaction ([`crate::storage::rebuild_table`]);
/// conversations keep their ordinals and drafts their rowids (the order of `list_drafts`). The
/// `conversation_version` trigger and every index of both tables are recreated, and the partial
/// indexes `conversations_project` and `drafts_project` added.
pub(crate) fn upgrade_to_15(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE conversations_v15 (
            ordinal INTEGER PRIMARY KEY AUTOINCREMENT,
            id TEXT NOT NULL UNIQUE,
            specification_id TEXT REFERENCES specifications(id),
            project_id TEXT REFERENCES projects(id),
            title TEXT NOT NULL,
            composer_preferences TEXT NOT NULL DEFAULT '{\"mode\":\"comment\",\"model\":null}',
            title_origin TEXT NOT NULL DEFAULT 'user' CHECK(title_origin IN ('fallback','provider','user')),
            message_version INTEGER NOT NULL DEFAULT 0,
            resolution_version INTEGER NOT NULL DEFAULT 0,
            resolved INTEGER NOT NULL DEFAULT 0 CHECK(resolved IN (0,1)),
            scope TEXT NOT NULL CHECK(scope IN ('global','inline')),
            read_message_version INTEGER NOT NULL DEFAULT 0 CHECK(read_message_version>=0 AND read_message_version<=message_version),
            version INTEGER NOT NULL DEFAULT 0 CHECK(version>=0),
            CHECK((specification_id IS NULL) <> (project_id IS NULL)),
            CHECK(project_id IS NULL OR scope='global')
        );
        INSERT INTO conversations_v15(ordinal,id,specification_id,project_id,title,
            composer_preferences,title_origin,message_version,resolution_version,resolved,scope,
            read_message_version,version)
        SELECT ordinal,id,specification_id,NULL,title,composer_preferences,title_origin,
            message_version,resolution_version,resolved,scope,read_message_version,version
        FROM conversations;",
    )?;
    crate::storage::rebuild_table(connection, "conversations", "conversations_v15")?;
    connection.execute_batch(
        "CREATE INDEX conversations_specification ON conversations(specification_id,ordinal);
        CREATE INDEX conversations_project ON conversations(project_id,ordinal) WHERE project_id IS NOT NULL;
        CREATE TRIGGER conversation_version AFTER UPDATE ON conversations WHEN NEW.version=OLD.version BEGIN
            UPDATE conversations SET version=OLD.version+1 WHERE ordinal=NEW.ordinal;
        END;
        CREATE TABLE drafts_v15 (
            id TEXT PRIMARY KEY,
            specification_id TEXT REFERENCES specifications(id),
            project_id TEXT REFERENCES projects(id),
            conversation_id TEXT REFERENCES conversations(id),
            revision INTEGER NOT NULL CHECK(revision>0),
            composer_preferences TEXT NOT NULL DEFAULT '{\"mode\":\"comment\",\"model\":null}',
            scope TEXT NOT NULL CHECK(scope IN ('global','inline')),
            CHECK((specification_id IS NULL) <> (project_id IS NULL)),
            CHECK(project_id IS NULL OR scope='global')
        );
        INSERT INTO drafts_v15(rowid,id,specification_id,project_id,conversation_id,revision,
            composer_preferences,scope)
        SELECT rowid,id,specification_id,NULL,conversation_id,revision,composer_preferences,scope
        FROM drafts;",
    )?;
    crate::storage::rebuild_table(connection, "drafts", "drafts_v15")?;
    connection.execute_batch(
        "CREATE INDEX drafts_specification ON drafts(specification_id);
        CREATE INDEX drafts_conversation ON drafts(conversation_id);
        CREATE INDEX drafts_project ON drafts(project_id) WHERE project_id IS NOT NULL;",
    )?;
    Ok(())
}

/// Who a discussion and its drafts belong to: exactly one specification or one project
/// (SPEC-014 DD-01). A project discussion has scope [`DiscussionScope::Global`] and no anchor.
/// DTOs mirror the store's two owner columns; [`Conversation::owner`] and [`Draft::owner`] give
/// this value. As a command input it refuses unknown fields.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DiscussionOwner {
    Specification { specification_id: String },
    Project { project_id: String },
}

impl DiscussionOwner {
    /// The owner of a specification or block discussion of `specification_id`.
    pub fn specification(specification_id: impl Into<String>) -> Self {
        Self::Specification {
            specification_id: specification_id.into(),
        }
    }

    /// The owner of a project discussion of `project_id`.
    pub fn project(project_id: impl Into<String>) -> Self {
        Self::Project {
            project_id: project_id.into(),
        }
    }

    /// The owner the two stored columns name. Neither or both is a damaged record, refused with
    /// `RecoveryRequired` (the store's checks make it impossible for stored rows).
    pub(crate) fn from_columns(
        specification_id: Option<&str>,
        project_id: Option<&str>,
    ) -> Result<Self, WorkbenchError> {
        match (specification_id, project_id) {
            (Some(specification_id), None) => Ok(Self::Specification {
                specification_id: specification_id.to_owned(),
            }),
            (None, Some(project_id)) => Ok(Self::Project {
                project_id: project_id.to_owned(),
            }),
            _ => Err(WorkbenchError::RecoveryRequired(
                "A discussion record names neither or both of a specification and a project."
                    .into(),
            )),
        }
    }

    /// The `(specification_id, project_id)` column values of this owner.
    pub(crate) fn columns(&self) -> (Option<&str>, Option<&str>) {
        match self {
            Self::Specification { specification_id } => (Some(specification_id), None),
            Self::Project { project_id } => (None, Some(project_id)),
        }
    }

    /// Refuses an owner that no longer exists or is hidden: a specification must be registered;
    /// a project must be registered and opened (a removed project hides its discussions until it
    /// is added again).
    pub(crate) fn require_available(&self, connection: &Connection) -> Result<(), WorkbenchError> {
        match self {
            Self::Specification { specification_id } => {
                crate::storage::spec_identity(connection, specification_id).map(|_| ())
            }
            Self::Project { project_id } => {
                let opened: Option<bool> = connection
                    .query_row(
                        "SELECT opened FROM projects WHERE id=?1",
                        [project_id],
                        |row| row.get(0),
                    )
                    .optional()?;
                match opened {
                    Some(true) => Ok(()),
                    Some(false) => Err(WorkbenchError::Unavailable(
                        "This project was removed. Add it again to continue its discussions."
                            .into(),
                    )),
                    None => Err(WorkbenchError::Unavailable(
                        "The project is no longer registered.".into(),
                    )),
                }
            }
        }
    }
}

/// The typed refusal of a specification-only action in a project discussion.
pub(crate) fn specification_required() -> WorkbenchError {
    WorkbenchError::Conflict("This action needs a specification discussion.".into())
}

/// A thread belongs either to the entire specification or to retained inline evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DiscussionScope {
    Global,
    Inline,
}
impl DiscussionScope {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Inline => "inline",
        }
    }
}
impl rusqlite::types::FromSql for DiscussionScope {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        match value.as_str()? {
            "global" => Ok(Self::Global),
            "inline" => Ok(Self::Inline),
            _ => Err(rusqlite::types::FromSqlError::Other(
                "Invalid discussion scope".into(),
            )),
        }
    }
}

/// A shared persisted composer identity. The revision is a compare-and-set token.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Draft {
    pub composer_preferences: ComposerPreferences,
    pub scope: DiscussionScope,
    /// Who can read the discussion: chosen while unposted, then the posted discussion's own.
    pub visibility: DiscussionVisibility,
    pub id: String,
    /// Exactly one of `specification_id` and `project_id` is set ([`Draft::owner`]).
    pub specification_id: Option<String>,
    pub project_id: Option<String>,
    pub conversation_id: Option<String>,
    pub revision: i64,
    pub title: String,
    pub body: String,
    /// The files this revision carries, in order; a submission posts them with its text.
    pub attachments: Vec<crate::attachments::Attachment>,
    /// The excerpts this revision replies to, in the order they were added; a submission posts
    /// them with its text, and the revision after a submission has none.
    pub excerpt_replies: Vec<ExcerptReply>,
    /// Readable selections attached by a viewer; private agent context stays in storage.
    pub viewer_contexts: Vec<crate::plugins::ViewerContextLabel>,
    /// Where the side chat this draft starts or replies in came from; `None` for any other draft.
    pub side_chat_parent: Option<SideChatParent>,
}

impl Draft {
    /// The specification or project this draft (and its discussion) belongs to.
    pub fn owner(&self) -> Result<DiscussionOwner, WorkbenchError> {
        DiscussionOwner::from_columns(self.specification_id.as_deref(), self.project_id.as_deref())
    }

    /// The owning specification; a project draft is refused with [`specification_required`].
    pub(crate) fn require_specification(&self) -> Result<&str, WorkbenchError> {
        self.specification_id
            .as_deref()
            .ok_or_else(specification_required)
    }
}

/// Stable conversation identity and independent message/resolution concurrency tokens.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Conversation {
    pub scope: DiscussionScope,
    /// Who can read the discussion; fixed when it was posted.
    pub visibility: DiscussionVisibility,
    pub read_message_version: i64,
    pub id: String,
    /// Exactly one of `specification_id` and `project_id` is set ([`Conversation::owner`]).
    pub specification_id: Option<String>,
    pub project_id: Option<String>,
    pub title: String,
    pub ordinal: i64,
    pub message_version: i64,
    pub resolution_version: i64,
    pub resolved: bool,
    /// Global committed message order; absent until the first posted message.
    pub latest_message_ordinal: Option<i64>,
    /// This person may delete the discussion: every discussion except one visible to everyone
    /// of a joined specification or its project, which is the host's.
    pub may_delete: bool,
}

impl Conversation {
    /// The specification or project this discussion belongs to.
    pub fn owner(&self) -> Result<DiscussionOwner, WorkbenchError> {
        DiscussionOwner::from_columns(self.specification_id.as_deref(), self.project_id.as_deref())
    }

    /// The owning specification of a specification or block discussion; a project discussion is
    /// refused with [`specification_required`]. Specification-only paths call this instead of
    /// assuming a specification.
    pub(crate) fn require_specification(&self) -> Result<&str, WorkbenchError> {
        self.specification_id
            .as_deref()
            .ok_or_else(specification_required)
    }
}

/// Observed message and resolution versions authorizing one target in a bulk resolution.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ResolutionTarget {
    pub conversation_id: String,
    pub message_version: i64,
    pub resolution_version: i64,
}

/// Observed message version to acknowledge in an atomic cross-discussion read operation.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ReadTarget {
    pub conversation_id: String,
    pub message_version: i64,
}

/// One attributed message version. Corrections retain earlier versions unchanged.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Message {
    pub id: String,
    pub conversation_id: String,
    pub ordinal: i64,
    pub version: i64,
    pub body: String,
    pub html: String,
    /// The stored author string (`local-human` or `<provider>:<model>`), kept for existing callers.
    pub actor: String,
    /// The same author as a typed value derived from `actor`; no stored format changes.
    pub author: Actor,
    /// The person who wrote this version, or whose agent did for a provider message.
    pub person: PersonRef,
    /// Whether the message is confirmed by a shared specification's host. Local messages, and
    /// every message outside a shared specification, are `Committed`.
    pub sync: MessageSync,
    /// The agent the message was sent to and how; `None` for a plain message, agent output and
    /// messages of builds before SPEC-018 that no run evidence marks.
    pub addressed: Option<MessageAddressed>,
    /// The message's request to another person's agent, or its steer of one, and where it
    /// stands (SPEC-018 REQ-115.3, .7); `None` otherwise.
    pub agent_request: Option<MessageAgentRequest>,
    /// The message an agent answer replies to: the message that started its turn (SPEC-020
    /// D11). `None` for a person's message.
    pub replies_to: Option<String>,
    /// The discussion's second agent (`agent::companion`) wrote the message or, for a person's
    /// message, was sent it.
    pub second_agent: bool,
    pub recorded_at: String,
    /// Up to three replies the agent suggested its owner sends next (SPEC-026 D15), in order.
    /// Filled only for an answer of the local person's own agent while it is the discussion's
    /// latest message; empty otherwise. Never shared with peers.
    pub suggested_replies: Vec<String>,
    /// The files posted with the message, in order; every version of the message has them.
    pub attachments: Vec<crate::attachments::Attachment>,
    /// The excerpts the message replies to, in order; immutable, every version has them (D16).
    pub excerpt_replies: Vec<ExcerptReply>,
    /// Original viewer selections, as readable labels without private agent instructions.
    pub viewer_contexts: Vec<crate::plugins::ViewerContextLabel>,
    /// The posted side chats of this message its reader may see, newest activity first
    /// ([`SideChatLink`]); empty for every other message.
    pub side_chats: Vec<SideChatLink>,
    /// For a design request's message, the screen of each picture and the attachment that holds
    /// it, or why it is missing (SPEC-024 REQ-183); empty for every other message.
    pub design_pictures: Vec<crate::design::requests::MessageDesignPicture>,
}

impl Message {
    /// Whether this is a message the person using this device wrote ([`is_own_human_message`]).
    pub fn is_own(&self) -> bool {
        is_own_human_message(&self.author, self.person.is_self)
    }
}

/// Whether a message is the own person's human message: the precondition of correcting it.
/// A remote person's message and any agent message, including one's own agent's, are not.
pub fn is_own_human_message(author: &Actor, by_self: bool) -> bool {
    author.is_local_human() && by_self
}

/// The replication state of a message (`messages.sync`). Transitions are owned by
/// [`shared::set_message_sync`]: a local post queued for a shared specification's host becomes
/// `Pending`; the host's receipt makes it `Committed` or `Rejected`; a retry of a rejected
/// message makes it `Pending` again. A committed message never becomes rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum MessageSync {
    Committed,
    Pending,
    Rejected,
}

impl MessageSync {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Committed => "committed",
            Self::Pending => "pending",
            Self::Rejected => "rejected",
        }
    }
}

impl rusqlite::types::FromSql for MessageSync {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        match value.as_str()? {
            "committed" => Ok(Self::Committed),
            "pending" => Ok(Self::Pending),
            "rejected" => Ok(Self::Rejected),
            _ => Err(rusqlite::types::FromSqlError::Other(
                "Invalid message sync state".into(),
            )),
        }
    }
}

/// When a new message version or resolution was recorded: now on this device, or at the shared
/// specification host's commit time (milliseconds since the Unix epoch), which replicated rows
/// keep. Stored as the store's UTC text form `YYYY-MM-DDTHH:MM:SS.sssZ`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecordedAt {
    Now,
    UnixMillis(u64),
}

impl RecordedAt {
    /// The SQL expression of the time with its milliseconds bound as `?{parameter}`
    /// ([`Self::millis`]); NULL milliseconds mean now.
    fn sql(parameter: usize) -> String {
        format!(
            "COALESCE(strftime('%Y-%m-%dT%H:%M:%S',?{parameter}/1000,'unixepoch')||printf('.%03dZ',?{parameter}%1000),strftime('%Y-%m-%dT%H:%M:%fZ','now'))"
        )
    }

    /// The milliseconds to bind for [`Self::sql`], NULL for now; refuses a time beyond the
    /// wire's 2^53 bound.
    fn millis(self) -> Result<Option<i64>, WorkbenchError> {
        match self {
            Self::Now => Ok(None),
            Self::UnixMillis(ms) if ms < (1 << 53) => Ok(Some(ms as i64)),
            Self::UnixMillis(_) => Err(WorkbenchError::InvalidInput(
                "A recorded time is out of range.".into(),
            )),
        }
    }
}

/// A committed submission receipt; retries return this same identity after restart.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Submission {
    pub id: String,
    pub draft_id: String,
    pub draft_revision: i64,
    pub message_id: String,
    pub conversation_id: String,
}

impl Workbench {
    /// Opens the specification's newest unposted global composer, or starts an empty one.
    /// Project discussions start an independent composer. An empty composer stays in memory.
    /// Callers use the returned identity for edits even when they proposed a new UUID.
    pub fn start_chat_draft(
        &self,
        owner: &DiscussionOwner,
        draft_id: &str,
    ) -> Result<Draft, WorkbenchError> {
        self.new_chat_draft(owner, draft_id, None, true)
    }

    /// Builds a phone's isolated draft inside the submission transaction. A denied submission
    /// rolls back both the draft and its message; no phone draft is published before admission.
    pub(crate) fn build_phone_draft(
        &self,
        state: &WriterSection<'_>,
        transaction: &rusqlite::Connection,
        specification_id: &str,
        conversation_id: Option<&str>,
        draft_id: &str,
        body: &str,
        selected: Option<&crate::preferences::InlineChatDefaults>,
    ) -> Result<(String, i64), WorkbenchError> {
        valid_id(draft_id)?;
        let owner = DiscussionOwner::specification(specification_id);
        owner.require_available(transaction)?;
        deletion::require_draft_identity(transaction, draft_id)?;
        let conversation = conversation_id
            .map(|id| required_conversation(transaction, id))
            .transpose()?;
        if conversation.as_ref().is_some_and(|conversation| {
            conversation.specification_id.as_deref() != Some(specification_id)
        }) {
            return Err(WorkbenchError::Unavailable(
                "The discussion is not in this specification.".into(),
            ));
        }
        if let (Some(conversation_id), Some(selected)) = (conversation_id, selected) {
            let mut choices = preferences::for_conversation(transaction, conversation_id)?;
            if choices.model.as_ref() != Some(selected) {
                choices.model = Some(selected.clone());
                transaction.execute(
                    "UPDATE conversations SET composer_preferences=?2 WHERE id=?1",
                    params![conversation_id, choices.encoded()?],
                )?;
            }
        }
        let durable = load_draft(transaction, draft_id)?;
        let transient = state.transient_drafts.get(draft_id);
        if transient.is_some_and(|live| {
            durable.as_ref().map(|draft| draft.revision) != live.durable_revision
        }) {
            return Err(conflict("The draft changed. Reload it before sending."));
        }
        let existing = transient.map(|live| &live.draft).or(durable.as_ref());
        if let Some(draft) = existing {
            if draft.specification_id.as_deref() != Some(specification_id)
                || draft.conversation_id.as_deref() != conversation_id
                || draft.scope != DiscussionScope::Global
            {
                return Err(conflict(
                    "This phone draft identity belongs to another discussion.",
                ));
            }
            let title = conversation
                .as_ref()
                .map(|conversation| conversation.title.as_str());
            if draft_has_unsubmitted_content(draft, title, body) {
                return Err(conflict(
                    "Finish or clear the existing draft on the computer before sending from a phone.",
                ));
            }
            if conversation_id.is_none() && let Some(selected) = selected {
                let mut choices = draft.composer_preferences.clone();
                choices.model = Some(selected.clone());
                if durable.is_some() {
                    transaction.execute(
                        "UPDATE drafts SET composer_preferences=?2 WHERE id=?1",
                        params![draft_id, choices.encoded()?],
                    )?;
                }
            }
            if transient.is_none() && draft.body == body {
                return Ok((draft_id.to_owned(), draft.revision));
            }
            let revision = next_version(draft.revision)?;
            if let Some(live) = transient {
                let mut live = live.clone();
                if conversation_id.is_none() {
                    if let Some(selected) = selected {
                        live.draft.composer_preferences.model = Some(selected.clone());
                    }
                }
                drafts::publish_transient(transaction, &live, None, revision, &draft.title, body)?;
            } else {
                transaction.execute(
                    "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,?2,?3,?4)",
                    params![draft_id, revision, draft.title, body],
                )?;
                transaction.execute(
                    "UPDATE drafts SET revision=?2 WHERE id=?1",
                    params![draft_id, revision],
                )?;
            }
            return Ok((draft_id.to_owned(), revision));
        }
        let mut draft = Draft {
            composer_preferences: ComposerPreferences::default(),
            scope: DiscussionScope::Global,
            visibility: conversation
                .as_ref()
                .map_or(DiscussionVisibility::Everyone, |conversation| {
                    conversation.visibility
                }),
            id: draft_id.to_owned(),
            specification_id: Some(specification_id.to_owned()),
            project_id: None,
            conversation_id: conversation_id.map(str::to_owned),
            revision: 1,
            title: conversation
                .as_ref()
                .map_or_else(String::new, |conversation| conversation.title.clone()),
            body: String::new(),
            attachments: Vec::new(),
            excerpt_replies: Vec::new(),
            viewer_contexts: Vec::new(),
            side_chat_parent: None,
        };
        draft.composer_preferences = match conversation_id {
            Some(id) => preferences::for_conversation(transaction, id)?,
            None => self.new_draft_preferences(transaction, &draft)?,
        };
        if let Some(selected) = selected {
            draft.composer_preferences.model = Some(selected.clone());
        }
        let live = TransientDraft {
            draft,
            inline: None,
            durable_revision: None,
        };
        drafts::publish_transient(transaction, &live, None, 2, &live.draft.title, body)?;
        Ok((draft_id.to_owned(), 2))
    }

    /// Publishes the viewer's private context with its own draft, so it is never mistaken for
    /// the person's global composer while submission is in progress.
    pub(crate) fn prepare_viewer_chat_draft(
        &self,
        owner: &DiscussionOwner,
        draft_id: &str,
        context: &crate::plugins::ask_context::ViewerRequestContext,
    ) -> Result<Draft, WorkbenchError> {
        self.new_chat_draft(owner, draft_id, Some(context), false)
    }

    fn new_chat_draft(
        &self,
        owner: &DiscussionOwner,
        draft_id: &str,
        viewer: Option<&crate::plugins::ask_context::ViewerRequestContext>,
        reuse_latest: bool,
    ) -> Result<Draft, WorkbenchError> {
        valid_id(draft_id)?;
        let mut state = self.writer()?;
        owner.require_available(&state.store.connection)?;
        deletion::require_draft_identity(&state.store.connection, draft_id)?;
        let belongs = |draft: &Draft| -> Result<bool, WorkbenchError> {
            Ok(&draft.owner()? == owner && draft.scope == DiscussionScope::Global)
        };
        if let Some(existing) = load_draft(&state.store.connection, draft_id)? {
            if !belongs(&existing)? {
                return Err(conflict(
                    "This draft identity belongs to another specification or project.",
                ));
            }
            state.transient_drafts.remove(draft_id);
            return Ok(existing);
        }
        if let Some(existing) = state.transient_drafts.get(draft_id) {
            if !belongs(&existing.draft)? {
                return Err(conflict(
                    "This draft identity belongs to another specification or project.",
                ));
            }
            return Ok(existing.draft.clone());
        }
        let (specification_id, project_id) = owner.columns();
        if reuse_latest
            && viewer.is_none()
            && let Some(specification_id) = specification_id
            && let Some(existing) = drafts::latest_global_composer(&state, specification_id)?
        {
            return Ok(existing);
        }
        let mut draft = Draft {
            composer_preferences: ComposerPreferences::default(),
            scope: DiscussionScope::Global,
            visibility: DiscussionVisibility::Everyone,
            id: draft_id.to_owned(),
            specification_id: specification_id.map(str::to_owned),
            project_id: project_id.map(str::to_owned),
            conversation_id: None,
            revision: 1,
            title: String::new(),
            body: String::new(),
            attachments: Vec::new(),
            excerpt_replies: Vec::new(),
            viewer_contexts: Vec::new(),
            side_chat_parent: None,
        };
        draft.composer_preferences = self.new_draft_preferences(&state.store.connection, &draft)?;
        let transient = TransientDraft {
            draft,
            inline: None,
            durable_revision: None,
        };
        if let Some(context) = viewer {
            return publish_viewer_draft(&mut state, &transient, None, context);
        }
        start_transient_discussion(&mut state, transient, false)
    }

    /// Starts a reply composer bound to its conversation. Empty replies remain
    /// live only until they acquire content; human replies never grant provider execution.
    pub fn start_reply_draft(
        &self,
        conversation_id: &str,
        draft_id: &str,
    ) -> Result<Draft, WorkbenchError> {
        valid_id(draft_id)?;
        let mut state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let connection = &transaction;
        deletion::require_draft_identity(connection, draft_id)?;
        let conversation = required_conversation(connection, conversation_id)?;
        if let Some(existing) = state.transient_drafts.get(draft_id).cloned() {
            if existing.draft.conversation_id.as_deref() != Some(conversation_id) {
                return Err(conflict(
                    "This draft identity belongs to another conversation.",
                ));
            }
            if load_draft(connection, draft_id)?.map(|durable| durable.revision)
                != existing.durable_revision
            {
                transaction.commit()?;
                state.transient_drafts.remove(draft_id);
                return required_draft(&state.store.connection, draft_id);
            } else {
                let mut current = existing.draft;
                current.title = conversation.title;
                current.composer_preferences =
                    preferences::for_conversation(connection, conversation_id)?;
                current.side_chat_parent =
                    side_chats::of_conversation(connection, conversation_id)?;
                return Ok(current);
            }
        }
        if let Some(existing) = load_draft(connection, draft_id)? {
            if existing.conversation_id.as_deref() != Some(conversation_id) {
                return Err(conflict(
                    "This draft identity belongs to another conversation.",
                ));
            }
            return Ok(existing);
        }
        let draft = Draft {
            composer_preferences: preferences::for_conversation(connection, conversation_id)?,
            scope: conversation.scope,
            visibility: conversation.visibility,
            id: draft_id.to_owned(),
            specification_id: conversation.specification_id,
            project_id: conversation.project_id,
            conversation_id: Some(conversation_id.to_owned()),
            revision: 1,
            title: conversation.title,
            body: String::new(),
            attachments: Vec::new(),
            excerpt_replies: Vec::new(),
            viewer_contexts: Vec::new(),
            side_chat_parent: side_chats::of_conversation(connection, conversation_id)?,
        };
        transaction.commit()?;
        state.transient_drafts.insert(
            draft_id.to_owned(),
            TransientDraft {
                draft: draft.clone(),
                inline: None,
                durable_revision: None,
            },
        );
        Ok(draft)
    }

    /// Reads the latest live or durable input without changing it or creating a thread.
    pub fn read_draft(&self, draft_id: &str) -> Result<Draft, WorkbenchError> {
        let mut state = self.writer()?;
        deletion::require_draft_identity(&state.store.connection, draft_id)?;
        if let Some(draft) = state.transient_drafts.get(draft_id).cloned() {
            let durable = load_draft(&state.store.connection, draft_id)?;
            if durable.as_ref().map(|durable| durable.revision) != draft.durable_revision {
                state.transient_drafts.remove(draft_id);
            } else {
                let mut current = draft.draft.clone();
                let connection = &state.store.connection;
                if let Some(conversation_id) = &current.conversation_id {
                    current.title = required_conversation(connection, conversation_id)?.title;
                    current.composer_preferences =
                        preferences::for_conversation(connection, conversation_id)?;
                    current.side_chat_parent =
                        side_chats::of_conversation(connection, conversation_id)?;
                } else if let Some(link) = current.side_chat_parent.take() {
                    // The parent may have been renamed or deleted since the side chat started.
                    current.side_chat_parent = Some(side_chats::refreshed(connection, link)?);
                }
                return Ok(current);
            }
        }
        required_draft(&state.store.connection, draft_id)
    }

    /// Pages at most 50 saved composers of `owner`: unposted drafts first, then discussions
    /// by their latest committed human or agent message. Creation order breaks ties.
    /// `after_id` locates the preceding page's last draft in the current order;
    /// callers must restart paging when activity may have moved that boundary. A removed
    /// project's drafts are hidden (refused) until the project is added again.
    pub fn list_drafts(
        &self,
        owner: &DiscussionOwner,
        after_id: &str,
    ) -> Result<Vec<Draft>, WorkbenchError> {
        let state = self.writer()?;
        owner.require_available(&state.store.connection)?;
        let (specification_id, project_id) = owner.columns();
        // Exactly one owner column is bound; `IS` matches the bound one and ignores the NULL one.
        let owned = "specification_id IS ?1 AND project_id IS ?2";
        if !after_id.is_empty()
            && !state.store.connection.query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM drafts WHERE {owned} AND id=?3)"),
                params![specification_id, project_id, after_id],
                |row| row.get::<_, bool>(0),
            )?
        {
            return Err(conflict(
                "The discussion page changed. Reload discussions before continuing.",
            ));
        }
        let mut query = state.store.connection.prepare(&format!(
            "WITH ordered AS (
                SELECT id,ROW_NUMBER() OVER (ORDER BY conversation_id IS NULL DESC,
                    (SELECT MAX(ordinal) FROM messages WHERE conversation_id=drafts.conversation_id) DESC,
                    rowid DESC) AS position
                FROM drafts WHERE {owned}
             ) SELECT id FROM ordered
               WHERE position>COALESCE((SELECT position FROM ordered WHERE id=?3),0)
               ORDER BY position LIMIT 50"
        ))?;
        let ids = query
            .query_map(params![specification_id, project_id, after_id], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<Result<Vec<_>, _>>()?;
        ids.iter()
            .map(|id| required_draft(&state.store.connection, id))
            .collect()
    }

    /// Retains nonblank saved versions. Clearing unposted input returns it to
    /// memory only; a cleared posted composer retains its immutable submissions. Each new
    /// revision keeps the attachments and excerpt replies of the one it follows, and a draft with
    /// either keeps blank text as a saved revision.
    pub fn save_draft(
        &self,
        draft_id: &str,
        expected_revision: i64,
        title: &str,
        body: &str,
    ) -> Result<Draft, WorkbenchError> {
        valid_text(title, body, false)?;
        // A first nonblank inline save retains its captured source object before the writer.
        let installed = if body.trim().is_empty() {
            None
        } else {
            self.install_pending_inline_source(draft_id)?
        };
        let mut state = self.writer()?;
        if let Some(transient) = state.transient_drafts.get(draft_id).cloned() {
            return drafts::save_transient_draft(
                &mut state,
                transient,
                installed.as_deref(),
                expected_revision,
                title,
                body,
            );
        }
        let transaction = state.store.connection.unchecked_transaction()?;
        let draft = required_draft(&transaction, draft_id)?;
        if draft.revision != expected_revision {
            return Err(stale_draft());
        }
        let revision = next_version(expected_revision)?;
        // Blank text keeps a draft that still has attachments or excerpt replies.
        if body.trim().is_empty()
            && draft.attachments.is_empty()
            && draft.excerpt_replies.is_empty()
            && draft.viewer_contexts.is_empty()
        {
            let live =
                drafts::clear_durable(&state.store, &transaction, draft, revision, title, body)?;
            transaction.commit()?;
            let cleared = live.draft.clone();
            state.transient_drafts.insert(draft_id.to_owned(), live);
            return Ok(cleared);
        }
        transaction.execute(
            "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,?2,?3,?4)",
            params![draft_id, revision, title, body],
        )?;
        crate::attachments::copy(
            &transaction,
            crate::attachments::Holder::Draft {
                draft_id,
                revision: expected_revision,
            },
            crate::attachments::Holder::Draft { draft_id, revision },
            None,
        )?;
        excerpt_replies::copy(
            &transaction,
            crate::attachments::Holder::Draft {
                draft_id,
                revision: expected_revision,
            },
            crate::attachments::Holder::Draft { draft_id, revision },
        )?;
        crate::plugins::ask_context::copy(
            &transaction,
            crate::attachments::Holder::Draft {
                draft_id,
                revision: expected_revision,
            },
            crate::attachments::Holder::Draft { draft_id, revision },
        )?;
        transaction.execute(
            "UPDATE drafts SET revision=?2 WHERE id=?1",
            params![draft_id, revision],
        )?;
        let saved = required_draft(&transaction, draft_id)?;
        transaction.commit()?;
        Ok(saved)
    }

    /// Atomically submits the named saved draft version and creates its first chat.
    /// A stable submission UUID reconciles retries. Clearing applies only when the
    /// submitted version is still current, so a late result preserves newer text.
    pub fn submit_message(
        &self,
        draft_id: &str,
        draft_revision: i64,
        submission_id: &str,
    ) -> Result<Submission, WorkbenchError> {
        valid_id(submission_id)?;
        let state = self.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let existing = transaction
            .query_row(
                "SELECT s.id,s.draft_id,s.draft_revision,s.message_id,m.conversation_id
             FROM submissions s JOIN messages m ON m.id=s.message_id WHERE s.id=?1",
                [submission_id],
                submission_row,
            )
            .optional()?;
        if let Some(existing) = existing {
            if existing.draft_id != draft_id || existing.draft_revision != draft_revision {
                return Err(conflict(
                    "This submission identity has different captured input.",
                ));
            }
            return Ok(existing);
        }
        let submission = post_submission(&transaction, draft_id, draft_revision, submission_id)?;
        transaction.commit()?;
        publish_changed(&state, &submission.conversation_id)?;
        Ok(submission)
    }
}

/// Protects desktop-authored draft content the phone request cannot represent.
pub(crate) fn draft_has_unsubmitted_content(
    draft: &Draft,
    conversation_title: Option<&str>,
    phone_text: &str,
) -> bool {
    (!draft.body.trim().is_empty() && draft.body != phone_text)
        || !draft.attachments.is_empty()
        || !draft.excerpt_replies.is_empty()
        || !draft.viewer_contexts.is_empty()
        || match conversation_title {
            Some(title) => draft.title != title,
            None => !draft.title.trim().is_empty(),
        }
}

/// Posts `draft_revision` of `draft_id` as a new human message inside the caller's open
/// transaction: creates the discussion for a first submission, records the `submissions` row
/// under `submission_id` and clears the draft when that revision is still its current one.
/// Commits nothing; the caller commits and publishes `ConversationChanged`.
pub(crate) fn post_submission(
    transaction: &Connection,
    draft_id: &str,
    draft_revision: i64,
    submission_id: &str,
) -> Result<Submission, WorkbenchError> {
    let draft = required_draft(transaction, draft_id)?;
    let already_submitted: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM submissions WHERE draft_id=?1 AND draft_revision=?2)",
        params![draft_id, draft_revision],
        |r| r.get(0),
    )?;
    if already_submitted {
        return Err(conflict(
            "This draft version was already submitted. Reconcile its original submission.",
        ));
    }
    let (title, body): (String, String) = transaction
        .query_row(
            "SELECT title,body FROM draft_versions WHERE draft_id=?1 AND revision=?2",
            params![draft_id, draft_revision],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| conflict("The submitted draft version does not exist."))?;
    let draft_attachments = crate::attachments::list(
        transaction,
        crate::attachments::Holder::Draft {
            draft_id,
            revision: draft_revision,
        },
    )?;
    let replies = excerpt_replies::list(
        transaction,
        crate::attachments::Holder::Draft {
            draft_id,
            revision: draft_revision,
        },
    )?;
    valid_text(
        &title,
        &body,
        draft_attachments.is_empty() && replies.is_empty(),
    )?;
    // Checked again on post: a source may have been withdrawn since the draft took it.
    excerpt_replies::require_sources(transaction, draft.conversation_id.as_deref(), &replies)?;
    // A blank initial title uses the first comment until Codex supplies a thread name; a
    // message that is only attachments uses the first file's name.
    let title = if title.trim().is_empty()
        || (draft.conversation_id.is_none()
            && draft.scope == DiscussionScope::Inline
            && title == "Source discussion")
    {
        match (initial_title(&body), draft_attachments.first()) {
            (named, _) if !named.is_empty() => named,
            (_, Some(first)) => first.name.clone(),
            (named, None) => named,
        }
    } else {
        title
    };
    let conversation_id = match draft.conversation_id {
        Some(id) => id,
        None => {
            let id = uuid::Uuid::new_v4().to_string();
            // The discussion takes the draft's owner; the store's checks refuse a project
            // discussion with an inline scope.
            transaction.execute(
                    "INSERT INTO conversations(id,specification_id,project_id,title,title_origin,scope,composer_preferences,visibility) VALUES(?1,?2,?3,?4,'fallback',?5,?6,?7)",
                    params![id, draft.specification_id, draft.project_id, title, draft.scope.as_str(), serde_json::to_string(&draft.composer_preferences)?, draft.visibility.as_str()],
                )?;
            transaction.execute(
                "UPDATE drafts SET conversation_id=?2 WHERE id=?1",
                params![draft_id, id],
            )?;
            if draft.scope == DiscussionScope::Inline {
                let inserted = transaction.execute(
                        "INSERT INTO conversation_anchors(conversation_id,draft_id) SELECT ?1,draft_id FROM discussion_anchors WHERE draft_id=?2",
                        params![id, draft_id],
                    )?;
                if inserted != 1 {
                    return Err(WorkbenchError::RecoveryRequired(
                        "Inline draft has no original anchor.".into(),
                    ));
                }
            }
            side_chats::record_posted(transaction, draft_id, &id)?;
            id
        }
    };
    let message_id = uuid::Uuid::new_v4().to_string();
    post_attached_message(
        transaction,
        &conversation_id,
        &message_id,
        &body,
        crate::attachments::Holder::Draft {
            draft_id,
            revision: draft_revision,
        },
        &draft_attachments,
    )?;
    transaction.execute(
        "INSERT INTO submissions(id,draft_id,draft_revision,message_id) VALUES(?1,?2,?3,?4)",
        params![submission_id, draft_id, draft_revision, message_id],
    )?;
    if draft.revision == draft_revision {
        clear_taken_draft(transaction, draft_id, draft_revision, &title)?;
    }
    Ok(Submission {
        id: submission_id.to_owned(),
        draft_id: draft_id.to_owned(),
        draft_revision,
        message_id,
        conversation_id,
    })
}

/// Empties a draft whose current revision `draft_revision` was taken (posted, or kept as a
/// discussion's follow-up), inside the caller's open transaction: its next revision has no text
/// and keeps `title`.
pub(crate) fn clear_taken_draft(
    transaction: &Connection,
    draft_id: &str,
    draft_revision: i64,
    title: &str,
) -> Result<(), WorkbenchError> {
    let revision = next_version(draft_revision)?;
    transaction.execute(
        "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,?2,?3,'')",
        params![draft_id, revision, title],
    )?;
    transaction.execute(
        "UPDATE drafts SET revision=?2 WHERE id=?1",
        params![draft_id, revision],
    )?;
    Ok(())
}

/// The saved text of revision `draft_revision` of a posted discussion's reply draft, validated
/// as a message a person may post: its discussion, title and body.
pub(crate) fn reply_text(
    connection: &Connection,
    draft_id: &str,
    draft_revision: i64,
) -> Result<(String, String, String), WorkbenchError> {
    let draft = required_draft(connection, draft_id)?;
    let conversation_id = draft.conversation_id.ok_or_else(|| {
        WorkbenchError::InvalidInput("Only a reply in a posted discussion can wait.".into())
    })?;
    let (title, body): (String, String) = connection
        .query_row(
            "SELECT title,body FROM draft_versions WHERE draft_id=?1 AND revision=?2",
            params![draft_id, draft_revision],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| conflict("The submitted draft version does not exist."))?;
    let holder = crate::attachments::Holder::Draft {
        draft_id,
        revision: draft_revision,
    };
    let attached = !crate::attachments::list(connection, holder)?.is_empty()
        || !excerpt_replies::list(connection, holder)?.is_empty();
    valid_text(&title, &body, !attached)?;
    Ok((conversation_id, title, body))
}

impl Workbench {
    /// Fetches at most 50 conversations after a stable creation ordinal.
    pub fn list_conversations(
        &self,
        specification_id: &str,
        after: i64,
    ) -> Result<Vec<Conversation>, WorkbenchError> {
        let state = self.writer()?;
        state.store.spec_identity(specification_id)?;
        let mut query = state.store.connection.prepare(&format!(
            "SELECT {} FROM conversations c
             WHERE NOT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=c.id) AND c.specification_id=?1 AND c.ordinal>?2 ORDER BY c.ordinal LIMIT 50",
            *CONVERSATION_COLUMNS
        ))?;
        Ok(query
            .query_map(params![specification_id, after], conversation_row)?
            .collect::<Result<Vec<_>, _>>()?)
    }

    /// Fetches one scope in stable creation order, with at most 50 results.
    pub fn list_discussions(
        &self,
        specification_id: &str,
        scope: DiscussionScope,
        after: i64,
    ) -> Result<Vec<Conversation>, WorkbenchError> {
        let state = self.writer()?;
        state.store.spec_identity(specification_id)?;
        let mut query = state.store.connection.prepare(&format!(
            "SELECT {} FROM conversations c
             WHERE NOT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=c.id) AND c.specification_id=?1 AND c.scope=?2 AND c.ordinal>?3 ORDER BY c.ordinal LIMIT 50",
            *CONVERSATION_COLUMNS
        ))?;
        Ok(query
            .query_map(
                params![specification_id, scope.as_str(), after],
                conversation_row,
            )?
            .collect::<Result<Vec<_>, _>>()?)
    }

    /// Acknowledges only an observed message version; late reads cannot hide newer replies.
    pub fn mark_conversation_read(
        &self,
        conversation_id: &str,
        observed_message_version: i64,
    ) -> Result<Conversation, WorkbenchError> {
        let state = self.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let conversation = required_conversation(&transaction, conversation_id)?;
        if observed_message_version < 0 || observed_message_version > conversation.message_version {
            return Err(conflict(
                "The read acknowledgement does not identify an observed message version.",
            ));
        }
        transaction.execute("UPDATE conversations SET read_message_version=MAX(read_message_version,?2) WHERE id=?1", params![conversation_id,observed_message_version])?;
        let result = required_conversation(&transaction, conversation_id)?;
        transaction.commit()?;
        publish_changed(&state, conversation_id)?;
        Ok(result)
    }

    pub fn read_conversation(&self, conversation_id: &str) -> Result<Conversation, WorkbenchError> {
        required_conversation(&self.writer()?.store.connection, conversation_id)
    }

    /// Acknowledges only the observed versions in one writer transaction. Newer messages stay
    /// unread. Unknown/deleted targets, duplicates and invalid versions refuse the whole call;
    /// acknowledgements never move backwards. Publishes notices only for changed discussions.
    pub fn mark_discussions_read(&self, targets: Vec<ReadTarget>) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let mut identities = std::collections::HashSet::new();
        let mut changed = Vec::new();
        for target in targets {
            if !identities.insert(target.conversation_id.clone()) {
                return Err(conflict("A discussion was included more than once."));
            }
            let (message_version, read_message_version): (i64, i64) = transaction
                .query_row(
                    "SELECT message_version,read_message_version FROM conversations c WHERE id=?1
                 AND NOT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=c.id)",
                    [&target.conversation_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?
                .ok_or_else(|| WorkbenchError::NotFound("The discussion does not exist.".into()))?;
            if target.message_version < 0 || target.message_version > message_version {
                return Err(conflict(
                    "The read acknowledgement does not identify an observed message version.",
                ));
            }
            if target.message_version > read_message_version {
                transaction.execute(
                    "UPDATE conversations SET read_message_version=?2 WHERE id=?1",
                    params![target.conversation_id, target.message_version],
                )?;
                changed.push(target.conversation_id);
            }
        }
        transaction.commit()?;
        for id in changed {
            publish_changed(&state, &id)?;
        }
        Ok(())
    }

    /// Pages current message versions by original submission order, never wall-clock time.
    pub fn list_messages(
        &self,
        conversation_id: &str,
        after: i64,
    ) -> Result<Vec<Message>, WorkbenchError> {
        let state = self.writer()?;
        let conversation = required_conversation(&state.store.connection, conversation_id)?;
        let readers = self.message_readers(&state.store.connection, &conversation)?;
        let mut query = state.store.connection.prepare(&format!(
            "SELECT {columns}
             FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
             {PERSON_JOIN} WHERE m.conversation_id=?1 AND m.ordinal>?2 ORDER BY m.ordinal LIMIT 50",
            columns = *MESSAGE_COLUMNS
        ))?;
        Ok(query
            .query_map(params![conversation_id, after], message_row(&readers))?
            .collect::<Result<Vec<_>, _>>()?)
    }

    /// Reads the newest posted human comment independently of transcript pagination. A message to
    /// the second agent is none: the person's own agent never acts on it.
    /// Action admission separately checks the displayed conversation revision before capture.
    pub fn latest_human_message(
        &self,
        conversation_id: &str,
    ) -> Result<Option<Message>, WorkbenchError> {
        let state = self.writer()?;
        let conversation = required_conversation(&state.store.connection, conversation_id)?;
        let readers = self.message_readers(&state.store.connection, &conversation)?;
        Ok(state
            .store
            .connection
            .query_row(
                &format!(
                    "SELECT {columns}
             FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
             {PERSON_JOIN} WHERE m.conversation_id=?1 AND m.actor='local-human'
               AND m.companion_id IS NULL ORDER BY m.ordinal DESC LIMIT 1",
                    columns = *MESSAGE_COLUMNS
                ),
                [conversation_id],
                message_row(&readers),
            )
            .optional()?)
    }

    /// Corrects a local human's current version only before agent capture or a later agent reply.
    /// Old text remains in history; outstanding resolve tokens become stale.
    pub fn correct_message(
        &self,
        message_id: &str,
        expected_version: i64,
        body: &str,
    ) -> Result<Message, WorkbenchError> {
        valid_text("Correction", body, true)?;
        let state = self.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let target = message_authorship(&transaction, message_id)?
            .ok_or_else(|| WorkbenchError::Unavailable("The message does not exist.".into()))?;
        if !is_own_human_message(&target.author, target.person.is_self())
            || target.version != expected_version
        {
            return Err(conflict(
                "Only the observed version of your own message can be corrected.",
            ));
        }
        let conversation_id = target.conversation_id.clone();
        let captured: bool = transaction.query_row(
            "SELECT EXISTS (
                SELECT 1 FROM agent_runs r JOIN agent_captures c ON c.run_id=r.id,
                    json_each(c.manifest, '$.messages') m
                WHERE r.conversation_id=?1 AND json_extract(m.value, '$.id')=?2
            ) OR EXISTS (
                SELECT 1 FROM agent_runs r JOIN agent_admissions a ON a.run_id=r.id,
                    json_each(a.input, '$.manifest.messages') m
                WHERE r.conversation_id=?1 AND json_extract(m.value, '$.id')=?2
            ) OR EXISTS (
                SELECT 1 FROM messages WHERE conversation_id=?1 AND actor!='local-human'
                    AND ordinal>(SELECT ordinal FROM messages WHERE id=?2)
            ) OR EXISTS (SELECT 1 FROM forked_messages WHERE message_id=?2)",
            params![conversation_id, message_id],
            |row| row.get(0),
        )?;
        if captured {
            return Err(conflict(
                "This message has already been sent to an agent. Post a new message to correct it.",
            ));
        }
        let conversation = required_conversation(&transaction, &conversation_id)?;
        let readers = self.message_readers(&transaction, &conversation)?;
        record_correction(&transaction, message_id, &target, body, RecordedAt::Now)?;
        let result = transaction.query_row(
            &format!(
                "SELECT {columns} FROM messages m
                 JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
                 {PERSON_JOIN} WHERE m.id=?1",
                columns = *MESSAGE_COLUMNS
            ),
            [message_id],
            message_row(&readers),
        )?;
        transaction.commit()?;
        publish_changed(&state, &conversation_id)?;
        Ok(result)
    }

    /// Pages immutable versions of a message, including its original attributed text.
    pub fn message_history(
        &self,
        message_id: &str,
        after_version: i64,
    ) -> Result<Vec<Message>, WorkbenchError> {
        let state = self.writer()?;
        let conversation_id: Option<String> = state
            .store
            .connection
            .query_row(
                "SELECT conversation_id FROM messages WHERE id=?1",
                [message_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(conversation_id) = conversation_id else {
            return Err(WorkbenchError::Unavailable(
                "The message does not exist.".into(),
            ));
        };
        let conversation = required_conversation(&state.store.connection, &conversation_id)?;
        let readers = self.message_readers(&state.store.connection, &conversation)?;
        let mut query = state.store.connection.prepare(&format!(
            "SELECT {columns}
             FROM messages m JOIN message_versions v ON v.message_id=m.id
             {PERSON_JOIN} WHERE m.id=?1 AND v.version>?2 ORDER BY v.version LIMIT 50",
            columns = *MESSAGE_COLUMNS
        ))?;
        Ok(query
            .query_map(params![message_id, after_version], message_row(&readers))?
            .collect::<Result<Vec<_>, _>>()?)
    }

    /// Resolve/reopen checks independent observed message and resolution versions.
    /// It never edits source, starts an agent or hides a newer reply.
    pub fn set_conversation_resolved(
        &self,
        conversation_id: &str,
        message_version: i64,
        resolution_version: i64,
        resolved: bool,
    ) -> Result<Conversation, WorkbenchError> {
        let state = self.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let conversation = required_conversation(&transaction, conversation_id)?;
        if conversation.message_version != message_version
            || conversation.resolution_version != resolution_version
        {
            return Err(conflict(
                "This conversation changed. Review its latest messages and resolution before retrying.",
            ));
        }
        record_resolution(&transaction, &conversation, resolved, RecordedAt::Now)?;
        let result = required_conversation(&transaction, conversation_id)?;
        transaction.commit()?;
        publish_changed(&state, conversation_id)?;
        Ok(result)
    }

    /// Resolves an observed set in one specification and scope (or both scopes), with no partial
    /// commits. `None` selects both scopes. Changed, deleted, duplicate or out-of-scope targets
    /// refuse the whole operation. Unposted drafts, source, proposals and provider lifecycles
    /// remain independent.
    pub fn resolve_discussions(
        &self,
        specification_id: &str,
        scope: Option<DiscussionScope>,
        targets: &[ResolutionTarget],
    ) -> Result<Vec<Conversation>, WorkbenchError> {
        let state = self.writer()?;
        state.store.spec_identity(specification_id)?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let mut identities = std::collections::HashSet::new();
        let mut conversations = Vec::with_capacity(targets.len());
        for target in targets {
            if !identities.insert(&target.conversation_id) {
                return Err(conflict("A discussion was included more than once."));
            }
            let conversation = required_conversation(&transaction, &target.conversation_id)?;
            if conversation.specification_id.as_deref() != Some(specification_id)
                || scope.is_some_and(|scope| scope != conversation.scope)
            {
                return Err(conflict(
                    "A discussion does not belong to the selected specification and scope.",
                ));
            }
            if conversation.message_version != target.message_version
                || conversation.resolution_version != target.resolution_version
                || conversation.resolved
            {
                return Err(conflict(
                    "A discussion changed. No discussions were archived. Review the latest state before retrying.",
                ));
            }
            conversations.push(conversation);
        }
        let mut resolved = Vec::with_capacity(conversations.len());
        for conversation in conversations {
            record_resolution(&transaction, &conversation, true, RecordedAt::Now)?;
            resolved.push(required_conversation(&transaction, &conversation.id)?);
        }
        transaction.commit()?;
        for conversation in &resolved {
            publish_changed(&state, &conversation.id)?;
        }
        Ok(resolved)
    }

    /// Replaces a discussion's displayed name only when it still has the title the caller observed.
    /// A manual rename permanently takes precedence over a later provider-supplied thread name.
    pub fn rename_conversation(
        &self,
        conversation_id: &str,
        expected_title: &str,
        title: &str,
    ) -> Result<Conversation, WorkbenchError> {
        valid_title(title)?;
        let state = self.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let conversation = required_conversation(&transaction, conversation_id)?;
        if conversation.title != expected_title {
            return Err(conflict(
                "The discussion title changed elsewhere. Reload before renaming it.",
            ));
        }
        transaction.execute(
            "UPDATE conversations SET title=?2,title_origin='user' WHERE id=?1",
            params![conversation_id, title],
        )?;
        side_chats::touch_parent(&transaction, conversation_id)?;
        side_chats::touch_side_chats(&transaction, conversation_id)?;
        let renamed = required_conversation(&transaction, conversation_id)?;
        transaction.commit()?;
        publish_changed(&state, conversation_id)?;
        Ok(renamed)
    }
}

/// Records a resolve or reopen of `conversation` at its observed message version, inside the
/// caller's transaction. The event's actor is the person kind; resolution events name no person.
fn record_resolution(
    connection: &Connection,
    conversation: &Conversation,
    resolved: bool,
    recorded_at: RecordedAt,
) -> Result<(), WorkbenchError> {
    let version = next_version(conversation.resolution_version)?;
    connection.execute(
        &format!(
            "INSERT INTO resolution_events(conversation_id,version,message_version,resolved,actor,recorded_at)
             VALUES(?1,?2,?3,?4,'local-human',{})",
            RecordedAt::sql(5)
        ),
        params![
            conversation.id,
            version,
            conversation.message_version,
            resolved,
            recorded_at.millis()?
        ],
    )?;
    connection.execute(
        "UPDATE conversations SET resolution_version=?2,resolved=?3 WHERE id=?1",
        params![conversation.id, version, resolved],
    )?;
    side_chats::touch_parent(connection, &conversation.id)?;
    Ok(())
}

pub(crate) fn load_draft(
    connection: &Connection,
    id: &str,
) -> Result<Option<Draft>, WorkbenchError> {
    let draft = connection.query_row(
        "SELECT d.id,d.specification_id,d.conversation_id,d.revision,COALESCE(c.title,v.title),v.body,d.scope,COALESCE(c.composer_preferences,d.composer_preferences),d.project_id,COALESCE(c.visibility,d.visibility)
         FROM drafts d JOIN draft_versions v ON v.draft_id=d.id AND v.revision=d.revision LEFT JOIN conversations c ON c.id=d.conversation_id WHERE d.id=?1", [id],
        |r| Ok(Draft { id:r.get(0)?,specification_id:r.get(1)?,project_id:r.get(8)?,conversation_id:r.get(2)?,revision:r.get(3)?,title:r.get(4)?,body:r.get(5)?,scope:r.get(6)?,composer_preferences:r.get(7)?,visibility:r.get(9)?,attachments:Vec::new(),excerpt_replies:Vec::new(),viewer_contexts:Vec::new(),side_chat_parent:None }),
    ).optional()?;
    let Some(mut draft) = draft else {
        return Ok(None);
    };
    let holder = crate::attachments::Holder::Draft {
        draft_id: id,
        revision: draft.revision,
    };
    draft.attachments = crate::attachments::list(connection, holder)?;
    draft.excerpt_replies = excerpt_replies::list(connection, holder)?;
    draft.viewer_contexts = crate::plugins::ask_context::labels(connection, holder)?;
    draft.side_chat_parent =
        side_chats::of_draft(connection, id, draft.conversation_id.as_deref())?;
    Ok(Some(draft))
}
pub(crate) fn required_draft(connection: &Connection, id: &str) -> Result<Draft, WorkbenchError> {
    deletion::require_draft_identity(connection, id)?;
    load_draft(connection, id)?
        .ok_or_else(|| WorkbenchError::Unavailable("The saved draft does not exist.".into()))
}
pub(crate) fn required_conversation(
    connection: &Connection,
    id: &str,
) -> Result<Conversation, WorkbenchError> {
    deletion::require_live(connection, id)?;
    connection
        .query_row(
            &format!(
                "SELECT {} FROM conversations c WHERE c.id=?1",
                *CONVERSATION_COLUMNS
            ),
            [id],
            conversation_row,
        )
        .optional()?
        .ok_or_else(|| WorkbenchError::Unavailable("The conversation does not exist.".into()))
}

/// Publishes `ConversationChanged` with the discussion's committed change version. Call inside
/// the writer section whose transaction changed it, after the commit. Also derives group changes;
/// an unreadable committed row announces Resync, preserving the feed's recovery contract.
///
/// For a side chat it also announces its live parent at the parent's committed change version,
/// which is newer only when the committed change advanced it ([`side_chats::touch_parent`]):
/// otherwise the feed skips the repeated version. For a parent it likewise announces its posted
/// side chats, which is newer only when the change renamed or deleted the parent
/// ([`side_chats::touch_side_chats`]); their groups do not change with their parent.
pub(crate) fn publish_changed(
    state: &WriterSection<'_>,
    conversation_id: &str,
) -> Result<(), WorkbenchError> {
    publish_conversation(state, conversation_id)?;
    if let Some(parent) = side_chats::live_parent(&state.store.connection, conversation_id)? {
        publish_conversation(state, &parent)?;
    }
    for (side_chat, version) in
        side_chats::posted_of_parent(&state.store.connection, conversation_id)?
    {
        state.publish(ChangeKind::committed(Ok(version), |version| {
            ChangeKind::ConversationChanged {
                conversation_id: side_chat,
                version,
            }
        }))?;
    }
    Ok(())
}

/// Announces one discussion's `ConversationChanged` and its group ([`publish_changed`]).
fn publish_conversation(
    state: &WriterSection<'_>,
    conversation_id: &str,
) -> Result<(), WorkbenchError> {
    let row = state.store.connection.query_row(
        "SELECT version,specification_id,project_id FROM conversations WHERE id=?1",
        [conversation_id],
        |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        },
    );
    let Ok((version, specification_id, project_id)) = row else {
        state.publish(ChangeKind::Resync)?;
        return Ok(());
    };
    state.publish(ChangeKind::committed(Ok(version), |version| {
        ChangeKind::ConversationChanged {
            conversation_id: conversation_id.to_owned(),
            version,
        }
    }))?;
    let owner = DiscussionOwner::from_columns(specification_id.as_deref(), project_id.as_deref())?;
    publish_groups(state, &owner, Some(conversation_id))
}

/// The provisional name a discussion gets from its first committed message, as a replica names a
/// shared discussion that arrives without a title; `None` while it has no committed message.
pub(crate) fn first_message_title(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    let body: Option<String> = connection
        .query_row(
            "SELECT v.body FROM messages m JOIN message_versions v
                ON v.message_id=m.id AND v.version=1
             WHERE m.conversation_id=?1 AND m.sync='committed' ORDER BY m.ordinal LIMIT 1",
            [conversation_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(body.as_deref().map(initial_title))
}

/// Uses the opening sentence (or its first 80 Unicode characters) as the provisional name; a
/// selected skill reads as its `$name`, not its link.
fn initial_title(body: &str) -> String {
    let normalized = crate::extension_commands::readable(&crate::skill_mentions::readable(body))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut characters = normalized.chars().peekable();
    let mut title = String::new();
    for _ in 0..80 {
        let Some(character) = characters.next() else {
            break;
        };
        title.push(character);
        if matches!(character, '.' | '!' | '?' | '。' | '！' | '？')
            && characters.peek().is_none_or(|next| next.is_whitespace())
        {
            break;
        }
    }
    title.trim_end().to_owned()
}

/// Imports a provider title once for a newly created discussion. Invalid provider metadata is ignored;
/// it must never make an otherwise valid agent turn fail.
pub(crate) fn adopt_provider_title(
    connection: &Connection,
    conversation_id: &str,
    provider_title: &str,
) -> Result<Option<Conversation>, WorkbenchError> {
    let provider_title = provider_title.trim();
    if valid_title(provider_title).is_err() {
        return Ok(None);
    }
    let changed = connection.execute(
        "UPDATE conversations SET title=?2,title_origin='provider' WHERE id=?1 AND title_origin='fallback'",
        params![conversation_id, provider_title],
    )?;
    if changed == 0 {
        return Ok(None);
    }
    side_chats::touch_parent(connection, conversation_id)?;
    side_chats::touch_side_chats(connection, conversation_id)?;
    Ok(Some(required_conversation(connection, conversation_id)?))
}
/// The columns [`conversation_row`] maps, over `conversations c`.
static CONVERSATION_COLUMNS: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    format!(
        "c.id,c.specification_id,c.project_id,c.title,c.ordinal,c.message_version,c.resolution_version,c.resolved,c.scope,c.read_message_version,
         (SELECT MAX(ordinal) FROM messages WHERE conversation_id=c.id),c.visibility AS visibility,{} AS may_delete",
        *deletion::MAY_DELETE
    )
});

/// Maps the conversation columns `id, specification_id, project_id, title, ordinal,
/// message_version, resolution_version, resolved, scope, read_message_version` and the latest
/// message ordinal, in that order, and the columns named `visibility` and `may_delete`
/// ([`CONVERSATION_COLUMNS`]).
fn conversation_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Conversation> {
    Ok(Conversation {
        visibility: r.get("visibility")?,
        may_delete: r.get("may_delete")?,
        id: r.get(0)?,
        specification_id: r.get(1)?,
        project_id: r.get(2)?,
        title: r.get(3)?,
        ordinal: r.get(4)?,
        message_version: r.get(5)?,
        resolution_version: r.get(6)?,
        resolved: r.get(7)?,
        scope: r.get(8)?,
        read_message_version: r.get(9)?,
        latest_message_ordinal: r.get(10)?,
    })
}
/// The columns [`message_row`] maps, over `messages m`, one of its versions `v`, that version's
/// person `p` and the owner `a` of the agent the message addressed ([`PERSON_JOIN`]).
/// The last three columns are the message's attachments as a JSON array
/// ([`crate::attachments::from_json`]), its design pictures as one
/// ([`crate::design::requests::message_pictures_from_json`]) and its excerpt replies as one, with
/// whether each source was withdrawn ([`excerpt_replies::from_json`]), and the links of its side
/// chats ([`side_chats::LINKS`]), each NULL for a message without any.
pub(super) static MESSAGE_COLUMNS: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    format!(
        "{MESSAGE_OWN_COLUMNS},{},{},m.companion_id IS NOT NULL AS second_agent",
        *side_chats::LINKS,
        crate::plugins::ask_context::MESSAGE_LABELS
    )
});

/// The columns of [`MESSAGE_COLUMNS`] read from the message's own rows.
const MESSAGE_OWN_COLUMNS: &str = "m.id,m.conversation_id,m.ordinal,v.version,v.body,v.actor,v.recorded_at,p.id,p.label,p.is_self,p.pin,m.sync,m.addressed_action,a.id,a.label,a.is_self,a.pin,o.outcome,op.id,op.label,op.is_self,op.pin,m.replies_to,
     EXISTS(SELECT 1 FROM messages answer WHERE answer.replies_to=m.id),
     CASE WHEN p.is_self AND v.actor<>'local-human'
         AND m.ordinal=(SELECT MAX(latest.ordinal) FROM messages latest WHERE latest.conversation_id=m.conversation_id AND latest.companion_id IS NULL)
         THEN m.suggested_replies END,
     (SELECT json_group_array(json_object('id',f.id,'name',f.name,'media_type',f.media_type,
             'bytes',f.bytes,'width',f.width,'height',f.height,'digest',f.digest))
         FROM (SELECT t.* FROM message_attachments l JOIN attachments t ON t.id=l.attachment_id
               WHERE l.message_id=m.id ORDER BY l.ordinal) f
         HAVING count(*)>0),
     (SELECT json_group_array(json_object('screen_path',d.screen_path,'variant',d.variant,'role',d.role,
             'place',d.place,'attachment_id',d.attachment_id,'no_picture_reason',d.no_picture_reason))
         FROM (SELECT g.screen_path,g.variant,g.role,g.place,g.no_picture_reason,l.attachment_id
               FROM design_pictures g LEFT JOIN message_attachments l
                 ON l.message_id=g.message_id AND l.ordinal=g.attachment_ordinal
               WHERE g.message_id=m.id ORDER BY g.ordinal) d
         HAVING count(*)>0),
     (SELECT json_group_array(json_object(
             'source_message_id',e.source_message_id,'excerpt',e.excerpt,'note',e.note,
             'source_withdrawn',json(CASE WHEN EXISTS(SELECT 1 FROM messages s WHERE s.id=e.source_message_id)
                 THEN 'false' ELSE 'true' END)))
         FROM (SELECT * FROM message_excerpt_replies WHERE message_id=m.id ORDER BY ordinal) e
         HAVING count(*)>0)";
/// Joins the person of message version `v` as `p`, the addressed agent's owner as `a` and the
/// owner's outcome `o` with its owner `op`.
pub(super) const PERSON_JOIN: &str = "JOIN people p ON p.id=v.person_id LEFT JOIN people a ON a.id=m.addressed_agent_owner
     LEFT JOIN message_agent_outcomes o ON o.message_id=m.id LEFT JOIN people op ON op.id=o.agent_owner";

/// What renders the messages of one read: the reader of agent and person tokens on this device,
/// the specification references resolve against (`spec_references`) and the options the person
/// chose from agent answers of the discussion, by answer (SPEC-034 D10), and the design context
/// the previews of those answers show in (SPEC-035 T13). Built once per read, never kept across
/// reads.
pub(super) struct MessageReaders {
    tokens: crate::peer_tokens::PeerTokenReader,
    references: crate::spec_references::MessageReferences,
    option_choices: std::collections::HashMap<String, Vec<u32>>,
    option_previews: Option<crate::design::option_previews::OptionPreviewContext>,
}

/// Maps [`MESSAGE_COLUMNS`], rendering the body's tokens and references for `readers`.
fn message_row(
    readers: &MessageReaders,
) -> impl Fn(&rusqlite::Row<'_>) -> rusqlite::Result<Message> + '_ {
    move |r| {
        let body: String = r.get(4)?;
        let person = crate::people::person_ref(r, 7)?;
        let author: Actor = r.get(5)?;
        let addressed = addressed::addressed(r, 12)?;
        let agent_request = agent_requests::request(
            r,
            17,
            addressed.as_ref().map(|addressed| &addressed.agent_owner),
            &person,
            author.is_local_human(),
            r.get(23)?,
        )?;
        let id: String = r.get(0)?;
        let html = crate::reader::render_discussion_message(
            &body,
            &readers.tokens,
            &readers.references,
            readers.option_choices.get(&id).map(Vec::as_slice),
            readers.option_previews.as_ref(),
        );
        Ok(Message {
            id,
            conversation_id: r.get(1)?,
            ordinal: r.get(2)?,
            version: r.get(3)?,
            html,
            body,
            actor: r.get(5)?,
            author,
            recorded_at: r.get(6)?,
            person,
            sync: r.get(11)?,
            addressed,
            agent_request,
            replies_to: r.get(22)?,
            second_agent: r.get("second_agent")?,
            suggested_replies: r
                .get::<_, Option<String>>(24)?
                .map(|replies| serde_json::from_str(&replies))
                .transpose()
                .map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        24,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })?
                .unwrap_or_default(),
            attachments: r
                .get::<_, Option<String>>(25)?
                .map(|listed| crate::attachments::from_json(&listed))
                .transpose()
                .map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        25,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })?
                .unwrap_or_default(),
            design_pictures: r
                .get::<_, Option<String>>(26)?
                .map(|listed| crate::design::requests::message_pictures_from_json(&listed))
                .transpose()
                .map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        26,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })?
                .unwrap_or_default(),
            excerpt_replies: r
                .get::<_, Option<String>>(27)?
                .map(|listed| excerpt_replies::from_json(&listed))
                .transpose()
                .map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        27,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })?
                .unwrap_or_default(),
            side_chats: r
                .get::<_, Option<String>>(28)?
                .map(|listed| side_chats::links_from_json(&listed))
                .transpose()
                .map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        28,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })?
                .unwrap_or_default(),
            viewer_contexts: r
                .get::<_, Option<String>>(29)?
                .map(|listed| serde_json::from_str(&listed))
                .transpose()
                .map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        29,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })?
                .unwrap_or_default(),
        })
    }
}

impl Workbench {
    /// The readers of the messages of `conversation` read now on `connection`, with the options
    /// the person chose from its answers and, in a design discussion with options, the design
    /// context of their previews.
    pub(super) fn message_readers(
        &self,
        connection: &Connection,
        conversation: &Conversation,
    ) -> Result<MessageReaders, WorkbenchError> {
        Ok(MessageReaders {
            option_choices: crate::agent::submission::option_choices(connection, &conversation.id)?,
            option_previews: self.option_preview_context(connection, &conversation.id)?,
            ..self.readers_for(connection, conversation.specification_id.as_deref())?
        })
    }

    fn readers_for(
        &self,
        connection: &Connection,
        specification_id: Option<&str>,
    ) -> Result<MessageReaders, WorkbenchError> {
        Ok(MessageReaders {
            tokens: crate::peer_tokens::PeerTokenReader::load(connection, self.data_directory())?,
            references: crate::spec_references::MessageReferences::new(
                &self.core.catalog(),
                connection,
                specification_id,
            ),
            option_choices: std::collections::HashMap::new(),
            option_previews: None,
        })
    }

    /// Renders `markdown` as the posted message of a discussion of `specification_id` (or of a
    /// project when `None`) would be, read now: a running turn's answer preview (D13).
    pub(crate) fn render_message_preview(
        &self,
        specification_id: Option<&str>,
        markdown: &str,
    ) -> Result<String, WorkbenchError> {
        let reads = self.core.reads()?;
        let readers = self.readers_for(&reads, specification_id)?;
        // A running turn's answer has no choice yet, and its previews show without the design's
        // context, which is read once the answer is posted.
        Ok(crate::reader::render_discussion_message(
            markdown,
            &readers.tokens,
            &readers.references,
            None,
            None,
        ))
    }
}
fn submission_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Submission> {
    Ok(Submission {
        id: r.get(0)?,
        draft_id: r.get(1)?,
        draft_revision: r.get(2)?,
        message_id: r.get(3)?,
        conversation_id: r.get(4)?,
    })
}
pub(crate) fn valid_id(id: &str) -> Result<(), WorkbenchError> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Err(WorkbenchError::InvalidInput(
            "A stable UUID is required.".into(),
        ));
    }
    Ok(())
}
fn valid_text(title: &str, body: &str, submitting: bool) -> Result<(), WorkbenchError> {
    if title.len() > 512 || body.len() > 64 * 1024 {
        return Err(WorkbenchError::Limit(
            "Titles allow 512 bytes and human messages allow 64 KiB.".into(),
        ));
    }
    if submitting && body.trim().is_empty() {
        return Err(WorkbenchError::InvalidInput(
            "A message is required before submitting.".into(),
        ));
    }
    Ok(())
}
fn valid_title(title: &str) -> Result<(), WorkbenchError> {
    if title.trim().is_empty() {
        return Err(WorkbenchError::InvalidInput(
            "A discussion title is required.".into(),
        ));
    }
    if title.len() > 512 {
        return Err(WorkbenchError::Limit(
            "Titles allow 512 bytes and human messages allow 64 KiB.".into(),
        ));
    }
    Ok(())
}
fn next_version(version: i64) -> Result<i64, WorkbenchError> {
    version
        .checked_add(1)
        .filter(|v| *v > 0)
        .ok_or_else(|| WorkbenchError::Limit("The local version counter is exhausted.".into()))
}
fn conflict(message: &str) -> WorkbenchError {
    WorkbenchError::Conflict(message.into())
}

/// The refusal of a draft command made against a revision that is no longer the draft's head.
fn stale_draft() -> WorkbenchError {
    conflict("The draft has newer saved input. Reload before saving.")
}

/// Schema 32 → 33 (SPEC-020 D11): the message an agent answer replies to (`messages.replies_to`),
/// nullable, indexed and never set on a person's message. Existing answers are not backfilled (D13). Part
/// of the same schema step as `review::upgrade_to_33`.
pub(crate) fn upgrade_to_33(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "ALTER TABLE messages ADD COLUMN replies_to TEXT
             CHECK(replies_to IS NULL OR actor<>'local-human');
         -- Whether a request has its answer is read with every message.
         CREATE INDEX messages_replies_to ON messages(replies_to) WHERE replies_to IS NOT NULL;",
    )?;
    Ok(())
}

/// Schema 34 → 35 (SPEC-026 D15): the replies an agent answer suggests (`messages.suggested_replies`,
/// a JSON array of strings), nullable and never set on a person's message. Kept local: no
/// collaboration record carries it. Existing messages have none.
pub(crate) fn upgrade_to_35(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "ALTER TABLE messages ADD COLUMN suggested_replies TEXT
             CHECK(suggested_replies IS NULL OR (actor<>'local-human' AND json_valid(suggested_replies)));",
    )?;
    Ok(())
}

/// Schema 39 → 40 (SPEC-020 D1): every stored composer choice of discussions and drafts written
/// before the recipient replaced the composer mode names its recipient `to`, so it reads again.
/// `comment` becomes Chat, `agent` your own agent, and `ask` your own agent too (Ask is now the
/// per-message `/ask` of your agent). A `comment` row with a `request_action` (a request to
/// another person's agent, which never stored the person) becomes Chat. `mode` and
/// `request_action` are removed and every other member is kept unchanged; a rewritten discussion's
/// change version advances. Rows already holding `to` are left as they are, and so are rows with
/// an unknown mode or that are not valid JSON, which stay a typed read error. The columns' DEFAULT
/// still names the old shape; every insert writes its choices.
pub(crate) fn upgrade_to_40(connection: &Connection) -> Result<(), WorkbenchError> {
    for table in ["conversations", "drafts"] {
        connection.execute(
            &format!(
                "UPDATE {table} SET composer_preferences=json_set(
                     json_remove(composer_preferences,'$.mode','$.request_action'),
                     '$.to',json_object('kind',
                         CASE json_extract(composer_preferences,'$.mode')
                             WHEN 'comment' THEN 'chat' ELSE 'own_agent' END))
                 WHERE CASE WHEN json_valid(composer_preferences)
                     THEN json_type(composer_preferences,'$.to') IS NULL
                          AND json_type(composer_preferences,'$.mode')='text'
                          AND json_extract(composer_preferences,'$.mode') IN ('comment','agent','ask')
                     ELSE 0 END"
            ),
            [],
        )?;
    }
    Ok(())
}

/// Schema 46 → 47 (SPEC-035 D4): automatic edit approval becomes the discussion's access. A
/// stored choice's own `automatically_apply_edits` (`true` → Edit automatically, `false` →
/// Review changes) wins; without one, its specification's own approval
/// (`editing_specs.automatically_apply_edits`, dropped right after by the scheduling step) is
/// carried over; with neither the discussion follows the `[agent] access` seed. The old member is
/// removed and every other member is kept; a rewritten discussion's change version advances.
/// Rows that already hold `access` and rows that are not valid JSON are left as they are.
/// `commands_allowed` is not written: a stored choice without it reads as not allowed.
pub(crate) fn upgrade_to_47(connection: &Connection) -> Result<(), WorkbenchError> {
    for table in ["conversations", "drafts"] {
        let access = format!(
            "CASE json_type(composer_preferences,'$.automatically_apply_edits')
                 WHEN 'true' THEN 'edit_automatically'
                 WHEN 'false' THEN 'review_changes'
                 ELSE (SELECT CASE s.automatically_apply_edits
                           WHEN 1 THEN 'edit_automatically' WHEN 0 THEN 'review_changes' END
                       FROM editing_specs s WHERE s.specification_id={table}.specification_id)
             END"
        );
        connection.execute(
            &format!(
                "UPDATE {table} SET composer_preferences=CASE WHEN ({access}) IS NULL
                     THEN json_remove(composer_preferences,'$.automatically_apply_edits')
                     ELSE json_set(json_remove(composer_preferences,'$.automatically_apply_edits'),
                         '$.access',({access})) END
                 WHERE CASE WHEN json_valid(composer_preferences)
                     THEN json_type(composer_preferences,'$.access') IS NULL
                          AND (json_type(composer_preferences,'$.automatically_apply_edits') IS NOT NULL
                               OR ({access}) IS NOT NULL)
                     ELSE 0 END"
            ),
            [],
        )?;
    }
    Ok(())
}

/// Schema 49 → 50: SPEC-035's one access level of a stored choice becomes the discussion's own
/// mode and specification changes, in discussions, drafts and design drafts: review changes →
/// Ask with specification changes reviewed; edit automatically → Ask with them applied directly;
/// full access → the full access mode with them applied directly (`LegacyAccessLevel::into_pair`).
/// A chosen level keeps its mode as the discussion's own, so an upgraded `[agent] access` of full
/// access (every provider's default then) never widens a discussion that chose less. `access` is
/// removed (also when it is `null`, the discussion following the defaults); every other member is
/// kept. Rows without `access` and rows that are not valid JSON are left as they are.
pub(crate) fn upgrade_to_50(connection: &Connection) -> Result<(), WorkbenchError> {
    for (table, column) in [
        ("conversations", "composer_preferences"),
        ("drafts", "composer_preferences"),
        ("design_drafts", "preferences"),
    ] {
        connection.execute(
            &format!(
                "UPDATE {table} SET {column}=CASE json_extract({column},'$.access')
                     WHEN 'review_changes' THEN json_set(json_remove({column},'$.access'),
                         '$.mode','ask','$.specification_changes','review')
                     WHEN 'edit_automatically' THEN json_set(json_remove({column},'$.access'),
                         '$.mode','ask','$.specification_changes','apply_directly')
                     WHEN 'full_access' THEN json_set(json_remove({column},'$.access'),
                         '$.mode','full_access','$.specification_changes','apply_directly')
                     ELSE json_remove({column},'$.access') END
                 WHERE CASE WHEN json_valid({column})
                     THEN json_type({column},'$.access') IS NOT NULL ELSE 0 END"
            ),
            [],
        )?;
    }
    Ok(())
}

/// The text of suggested reply `index` of the agent answer `message_id` in `conversation_id`,
/// when that answer is still the discussion's latest message and was written by the local
/// person's own agent (SPEC-026 D15). What the second agent wrote or was asked leaves the offer as
/// it is. `None` when the reply is no longer offered.
pub(crate) fn offered_reply(
    connection: &Connection,
    conversation_id: &str,
    message_id: &str,
    index: usize,
) -> Result<Option<String>, WorkbenchError> {
    let replies: Option<String> = connection
        .query_row(
            "SELECT m.suggested_replies FROM messages m
             JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
             WHERE m.id=?1 AND m.conversation_id=?2 AND v.person_id=?3 AND v.actor<>'local-human'
               AND m.companion_id IS NULL AND m.ordinal=(SELECT MAX(ordinal) FROM messages
                   WHERE conversation_id=?2 AND companion_id IS NULL)",
            params![message_id, conversation_id, crate::people::SELF_PERSON_ID],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    let replies: Vec<String> = match replies {
        Some(replies) => serde_json::from_str(&replies)?,
        None => return Ok(None),
    };
    Ok(replies.into_iter().nth(index))
}

/// The body of agent answer `message_id` while the person can still answer it from the
/// transcript (its options block, SPEC-034 D10): the discussion's latest message, written by the
/// local person's own agent, as for [`offered_reply`]. `None` otherwise.
pub(crate) fn latest_own_answer(
    connection: &Connection,
    conversation_id: &str,
    message_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT v.body FROM messages m
             JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
             WHERE m.id=?1 AND m.conversation_id=?2 AND v.person_id=?3 AND v.actor<>'local-human'
               AND m.companion_id IS NULL AND m.ordinal=(SELECT MAX(ordinal) FROM messages
                   WHERE conversation_id=?2 AND companion_id IS NULL)",
            params![message_id, conversation_id, crate::people::SELF_PERSON_ID],
            |row| row.get(0),
        )
        .optional()?)
}

/// Refuses `replies_to` unless it names a message of `conversation_id`.
fn require_reply_target(
    connection: &Connection,
    conversation_id: &str,
    replies_to: &str,
) -> Result<(), WorkbenchError> {
    let found = connection
        .query_row(
            "SELECT 1 FROM messages WHERE id=?1 AND conversation_id=?2",
            params![replies_to, conversation_id],
            |_| Ok(()),
        )
        .optional()?;
    found.ok_or_else(|| {
        WorkbenchError::InvalidInput(
            "An agent answer must reply to a message of its discussion.".into(),
        )
    })
}

/// Appends one provider-owned message inside the caller's transaction; a retry must match all evidence.
/// This does not resolve/reopen the discussion or execute a provider. The message is the own
/// person's agent's answer to `replies_to`, the message that started its turn (SPEC-020 D11).
pub(crate) fn append_agent_message(
    connection: &Connection,
    conversation_id: &str,
    message_id: &str,
    body: &str,
    actor: &str,
    replies_to: &str,
    suggested_replies: &[String],
) -> Result<(), WorkbenchError> {
    valid_id(message_id)?;
    let author = match Actor::from_stored(actor) {
        Ok(author @ Actor::Provider { .. }) => author,
        _ => {
            return Err(WorkbenchError::InvalidInput(
                "Agent attribution requires a registered provider's model identity.".into(),
            ));
        }
    };
    valid_agent_body(body)?;
    let existing = connection.query_row("SELECT m.conversation_id,v.body,v.actor,m.replies_to FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=1 WHERE m.id=?1",[message_id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?))).optional()?;
    if let Some((thread, text, author, replied)) = existing {
        if thread != conversation_id
            || text != body
            || author != actor
            || replied.as_deref() != Some(replies_to)
        {
            return Err(conflict(
                "Agent message identity has different captured output.",
            ));
        }
        return Ok(());
    }
    let conversation = required_conversation(connection, conversation_id)?;
    require_reply_target(connection, conversation_id, replies_to)?;
    record_posted_message(
        connection,
        &conversation,
        &NewMessage {
            id: message_id,
            body,
            author: &author,
            person: &PersonId::own(),
            recorded_at: RecordedAt::Now,
            sync: MessageSync::Committed,
            replies_to: Some(replies_to),
        },
    )?;
    if !suggested_replies.is_empty() {
        connection.execute(
            "UPDATE messages SET suggested_replies=?2 WHERE id=?1",
            params![message_id, serde_json::to_string(suggested_replies)?],
        )?;
    }
    Ok(())
}

/// The newest message of `conversation_id`: what a test's agent answer replies to.
#[cfg(test)]
pub(crate) fn newest_message_id(connection: &Connection, conversation_id: &str) -> String {
    connection
        .query_row(
            "SELECT id FROM messages WHERE conversation_id=?1 ORDER BY ordinal DESC LIMIT 1",
            [conversation_id],
            |row| row.get(0),
        )
        .expect("the discussion has a message")
}

/// The longest message of an agent.
pub(crate) const MAXIMUM_AGENT_BODY_BYTES: usize = 4 * 1024 * 1024;

pub(crate) fn valid_agent_body(body: &str) -> Result<(), WorkbenchError> {
    if body.trim().is_empty() || body.len() > MAXIMUM_AGENT_BODY_BYTES {
        return Err(WorkbenchError::Limit(
            "Agent message must contain text within 4 MiB.".into(),
        ));
    }
    Ok(())
}

/// Publishes explicit human input within the caller's transaction. The caller owns
/// its idempotency receipt; publication reopens resolved discussions and never invokes an agent.
pub(crate) fn post_question_answer(
    connection: &Connection,
    conversation_id: &str,
    message_id: &str,
    body: &str,
) -> Result<(), WorkbenchError> {
    post_human_message(connection, conversation_id, message_id, body, false)
}

/// Like [`post_question_answer`], a message of the own person that keeps the `attachments` and the
/// excerpt replies that `from` (a draft revision or a follow-up) lists. The text may be blank when
/// there is at least one attachment or excerpt reply: a message needs words, a file or an excerpt
/// reply, never none. The caller checked the excerpt replies' sources
/// ([`excerpt_replies::require_sources`]) where a refusal is still possible.
pub(crate) fn post_attached_message(
    connection: &Connection,
    conversation_id: &str,
    message_id: &str,
    body: &str,
    from: crate::attachments::Holder<'_>,
    attachments: &[crate::attachments::Attachment],
) -> Result<(), WorkbenchError> {
    let replied = !excerpt_replies::list(connection, from)?.is_empty();
    post_human_message(
        connection,
        conversation_id,
        message_id,
        body,
        !attachments.is_empty() || replied,
    )?;
    let message = crate::attachments::Holder::Message(message_id);
    crate::attachments::copy(connection, from, message, None)?;
    excerpt_replies::copy(connection, from, message)?;
    crate::plugins::ask_context::copy(connection, from, message)
}

/// Posts the own person's message; `attached` says it also carries attachments, which lets its
/// text be blank.
fn post_human_message(
    connection: &Connection,
    conversation_id: &str,
    message_id: &str,
    body: &str,
    attached: bool,
) -> Result<(), WorkbenchError> {
    valid_id(message_id)?;
    let conversation = required_conversation(connection, conversation_id)?;
    valid_text(&conversation.title, body, !attached)?;
    record_posted_message(
        connection,
        &conversation,
        &NewMessage {
            id: message_id,
            body,
            author: &Actor::LocalHuman,
            person: &PersonId::own(),
            recorded_at: RecordedAt::Now,
            sync: MessageSync::Committed,
            replies_to: None,
        },
    )
}

/// A message about to be posted by [`record_posted_message`]; the caller validated its text.
struct NewMessage<'a> {
    id: &'a str,
    body: &'a str,
    author: &'a Actor,
    person: &'a PersonId,
    recorded_at: RecordedAt,
    sync: MessageSync,
    /// The message an agent answer replies to; `None` for a person's message.
    replies_to: Option<&'a str>,
}

/// Inserts a new message as version 1 and applies every posting side effect, inside the caller's
/// transaction. The one place these effects exist, for local posting (submissions, question
/// answers, agent output) and for shared posting ([`shared::post_shared_message`]):
///
/// - the discussion's message version advances; the own person's post keeps a fully read
///   discussion read (they saw their text), any other post leaves it unread;
/// - a person's post (of any device) reopens a resolved discussion; it leaves the discussion's
///   pending proposals pending (SPEC-016 D11);
/// - a discussion created without a title ([`shared::insert_shared_conversation`]) takes its provisional
///   name from its first message.
///
/// `conversation` is the discussion as read in this transaction before the post.
fn record_posted_message(
    connection: &Connection,
    conversation: &Conversation,
    message: &NewMessage<'_>,
) -> Result<(), WorkbenchError> {
    let actor = message.author.to_stored();
    connection.execute(
        "INSERT INTO messages(id,conversation_id,version,actor,person_id,sync,replies_to) VALUES(?1,?2,1,?3,?4,?5,?6)",
        params![
            message.id,
            conversation.id,
            actor,
            message.person.as_str(),
            message.sync.as_str(),
            message.replies_to
        ],
    )?;
    connection.execute(
        &format!(
            "INSERT INTO message_versions(message_id,version,body,actor,person_id,recorded_at)
             VALUES(?1,1,?2,?3,?4,{})",
            RecordedAt::sql(5)
        ),
        params![
            message.id,
            message.body,
            actor,
            message.person.as_str(),
            message.recorded_at.millis()?
        ],
    )?;
    let by_person = message.author.is_local_human();
    record_message_version(
        connection,
        &conversation.id,
        is_own_human_message(message.author, message.person.is_self()),
    )?;
    if conversation.title.is_empty() && conversation.latest_message_ordinal.is_none() {
        connection.execute(
            "UPDATE conversations SET title=?2 WHERE id=?1 AND title_origin='fallback' AND title=''",
            params![conversation.id, initial_title(message.body)],
        )?;
    }
    // A post never decides the discussion's pending proposals: the next turn revises them, and
    // Reject stays an explicit action (SPEC-016 D11, design DD-04).
    if by_person && message.person.is_self() {
        crate::agent::companion::person_acts(
            connection,
            &conversation.id,
            crate::agent::companion::PersonAct::Wrote,
        )?;
    }
    if by_person && conversation.resolved {
        record_resolution(connection, conversation, false, message.recorded_at)?;
    }
    Ok(())
}

/// Advances the message version for a new message or correction, inside the caller's
/// transaction. With `read_by_author` (the own person's post) a discussion that was fully read
/// stays read; one with unread replies keeps its acknowledgement, so the post cannot hide them.
fn record_message_version(
    connection: &Connection,
    conversation_id: &str,
    read_by_author: bool,
) -> Result<(), WorkbenchError> {
    let current: i64 = connection.query_row(
        "SELECT message_version FROM conversations WHERE id=?1",
        [conversation_id],
        |row| row.get(0),
    )?;
    let version = next_version(current)?;
    connection.execute(
        "UPDATE conversations SET message_version=?2,
            read_message_version=CASE WHEN ?3 AND read_message_version=message_version
                THEN ?2 ELSE read_message_version END
         WHERE id=?1",
        params![conversation_id, version, read_by_author],
    )?;
    Ok(())
}

/// Who wrote a message's current version and in which discussion.
struct MessageAuthorship {
    conversation_id: String,
    version: i64,
    author: Actor,
    person: PersonId,
}

fn message_authorship(
    connection: &Connection,
    message_id: &str,
) -> Result<Option<MessageAuthorship>, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT conversation_id,version,actor,person_id FROM messages WHERE id=?1",
            [message_id],
            |r| {
                Ok(MessageAuthorship {
                    conversation_id: r.get(0)?,
                    version: r.get(1)?,
                    author: r.get(2)?,
                    person: r.get(3)?,
                })
            },
        )
        .optional()?)
}

/// Records `body` as the next version of a person's message, by its author, inside the caller's
/// transaction; earlier versions stay unchanged. The caller checked who may correct it.
fn record_correction(
    connection: &Connection,
    message_id: &str,
    target: &MessageAuthorship,
    body: &str,
    recorded_at: RecordedAt,
) -> Result<(), WorkbenchError> {
    let version = next_version(target.version)?;
    connection.execute(
        &format!(
            "INSERT INTO message_versions(message_id,version,body,actor,person_id,recorded_at)
             VALUES(?1,?2,?3,?4,?5,{})",
            RecordedAt::sql(6)
        ),
        params![
            message_id,
            version,
            body,
            target.author.to_stored(),
            target.person.as_str(),
            recorded_at.millis()?
        ],
    )?;
    connection.execute(
        "UPDATE messages SET version=?2 WHERE id=?1",
        params![message_id, version],
    )?;
    record_message_version(
        connection,
        &target.conversation_id,
        is_own_human_message(&target.author, target.person.is_self()),
    )
}

#[cfg(test)]
#[path = "conversations/post_tests.rs"]
mod post;
