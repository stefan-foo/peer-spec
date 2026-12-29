//! Discussion summaries: ordering, filtering, unread state and paging (REQ-047.1, 047.3; design §6).
//!
//! These rules used to live in the native app: `DiscussionNavigator.matchesFilter` (the filter),
//! `ConversationWorkspace.reorderDiscussions` (latest activity first), the unread dot
//! (`messageVersion > readMessageVersion`) and the fixed page size of 50 with its "More
//! discussions" restart. [`Workbench::discussion_summaries`] now returns one page of posted
//! discussions for a specification and a scope or both scopes (`None`, the
//! desktop's single list), already ordered and filtered:
//!
//! - **Ordering.** [`DiscussionSort::LatestActivity`] is the app's order: the newest committed
//!   message first, discussions without a message after those with one, newer creation first on
//!   ties. The creation orders ignore activity.
//! - **Filters.** Open and Resolved follow the resolved flag; Unread is a message version beyond
//!   the acknowledged one (`is_unread`); Unattached is an inline discussion whose original
//!   passage has no verified current location, including an unavailable source. Global
//!   discussions are never unattached.
//! - **Row details.** Each row carries the newest message's first commit time, a bounded one-line
//!   preview with its author, and the [`DiscussionAttention`] derived from runs, questions,
//!   proposals and the editing queue; NeedsAttention filters on it in SQL. A change of attention
//!   that is not a discussion change is announced by [`publish_groups`].
//! - **Cursors.** A [`DiscussionCursor`] is opaque and encodes the sort key and identity of the
//!   last item, not a position. Pages stay correct while discussions change: an item whose key
//!   moved past the cursor (a new message moved it to the front) is not repeated and none behind
//!   the cursor is skipped. The page size is [`DISCUSSION_PAGE_SIZE`].
//!
//! Unposted composers are not discussions yet and are not part of this list; the composer list
//! (`list_drafts`) keeps owning them. Rows come from the read pool; only the Unattached filter
//! reads current source files (through `read_conversation_anchor`), one inline discussion at a
//! time until a page is full, and never while a read connection is held.
use super::*;
use crate::anchors::AnchorResolution;
use crate::discussions::DiscussionAttachment;

/// Exclusive placement of an open discussion in the inbox, in priority order (REQ-077.2).
/// Resolved discussions have no group. Derived from committed state, never persisted or timed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DiscussionGroup {
    /// The one definition of "needs you" (REQ-091.1): the discussion waits for the person's
    /// answer or decision. A question of a turn in progress waits for an answer, the newest own
    /// run failed or stopped without a confirmed outcome (and its failure was not dismissed), or
    /// the specification's paused queue is held by one of its requests (`NEEDS_YOU`). A
    /// suggestion waiting for review is not "needs you"; it is
    /// [`DiscussionGroup::ReadyForReview`].
    NeedsInput,
    /// A suggestion waits for review and nothing in [`DiscussionGroup::NeedsInput`] applies.
    ReadyForReview,
    Working,
    Unread,
    Recent,
}

impl DiscussionGroup {
    pub(super) fn rank(self) -> i64 {
        match self {
            Self::NeedsInput => 0,
            Self::ReadyForReview => 1,
            Self::Working => 2,
            Self::Unread => 3,
            Self::Recent => 4,
        }
    }
}

impl rusqlite::types::FromSql for DiscussionGroup {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        Ok(match value.as_i64()? {
            0 => Self::NeedsInput,
            1 => Self::ReadyForReview,
            2 => Self::Working,
            3 => Self::Unread,
            4 => Self::Recent,
            _ => {
                return Err(rusqlite::types::FromSqlError::Other(
                    "Invalid discussion group".into(),
                ));
            }
        })
    }
}

/// Discussions per page; interfaces never hard-code it.
pub const DISCUSSION_PAGE_SIZE: usize = 50;

/// Characters of the newest message a [`DiscussionPreview`] keeps at most, before its ellipsis.
pub const DISCUSSION_PREVIEW_CHARACTERS: usize = 120;

/// Characters of a message body read for a preview. Whitespace collapses, so more than the
/// preview is read; a body whose first characters are mostly whitespace yields a shorter preview.
const PREVIEW_SCAN_CHARACTERS: usize = 2048;

/// Which discussions of a scope a page contains.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DiscussionFilter {
    All,
    /// Discussions with an [`DiscussionAttention`]: something the person must act on.
    NeedsAttention,
    /// Not resolved.
    Open,
    /// Messages beyond the acknowledged read version.
    Unread,
    /// Inline discussions without a verified current location for their passage.
    Unattached,
    Resolved,
}

/// What a discussion needs from the person, derived from durable state on every read. Only one
/// is reported: the first that applies in declaration order. The rules belong to their modules
/// (questions, review, run summaries, the editing queue); this module only orders them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DiscussionAttention {
    /// A question of a turn in progress waits for the person's answer (a live, unanswered
    /// clarification request of any of the discussion's runs).
    Question,
    /// Another person asked the person's agent, and it waits for Approve or Decline (SPEC-018
    /// REQ-115.3, `agent_requests::PENDING_FOR_OWN_AGENT`).
    AgentRequest,
    /// A suggestion waits for review: pending or conflicted, and not revised by a later version.
    Review,
    /// The discussion's newest own run failed, or its owner stopped before a confirmed outcome
    /// (`AgentRunStatus::ended_without_result`). A run the person stopped is not reported, nor
    /// one whose failure the person dismissed (`Workbench::dismiss_run_failure`).
    RunFailed,
    /// The specification's ordered queue is paused and one of this discussion's requests holds
    /// it (failed, rejected, needs clarification, recovery or resubmission). A pause the person
    /// chose while none of its requests holds the queue is not reported.
    QueuePaused,
}

impl DiscussionAttention {
    fn from_stored(text: &str) -> Option<Self> {
        Some(match text {
            "Question" => Self::Question,
            "AgentRequest" => Self::AgentRequest,
            "Review" => Self::Review,
            "RunFailed" => Self::RunFailed,
            "QueuePaused" => Self::QueuePaused,
            _ => return None,
        })
    }
}

impl rusqlite::types::FromSql for DiscussionAttention {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        Self::from_stored(value.as_str()?).ok_or_else(|| {
            rusqlite::types::FromSqlError::Other("Invalid discussion attention".into())
        })
    }
}

/// SQL predicates for a discussion `c`: question, review, personal failure, paused hold, working.
/// Each condition comes from the module owning that state; attention and group only order them.
static STATE_RULES: std::sync::LazyLock<[String; 5]> = std::sync::LazyLock::new(|| {
    use crate::agent::{
        ACTIVE_RUN, AWAITING_ANSWER, WAITING_FOLLOW_UP,
        companion::COMPANION_RUN,
        latest_personal_run_failed,
        scheduling::{HOLDS_PAUSED_QUEUE, WORKING_JOB},
    };
    use crate::review::presentation::CURRENT_OUTSTANDING_PROPOSAL;
    [
        format!("EXISTS(SELECT 1 FROM agent_runs r JOIN agent_question_drafts d ON d.run_id=r.id
                 WHERE r.conversation_id=c.id AND {ACTIVE_RUN} AND {AWAITING_ANSWER})"),
        format!("(EXISTS(SELECT 1 FROM proposals p WHERE p.conversation_id=c.id AND {CURRENT_OUTSTANDING_PROPOSAL}) OR {})", crate::review::creation::PENDING_CREATION_PROPOSAL),
        latest_personal_run_failed(),
        format!("EXISTS(SELECT 1 FROM editing_jobs j JOIN editing_specs e ON e.specification_id=j.specification_id
                 WHERE j.specification_id=c.specification_id AND j.conversation_id=c.id AND {HOLDS_PAUSED_QUEUE})"),
        format!("(EXISTS(SELECT 1 FROM agent_runs r WHERE r.conversation_id=c.id AND {ACTIVE_RUN} AND NOT {COMPANION_RUN})
                 OR EXISTS(SELECT 1 FROM editing_jobs j WHERE j.specification_id=c.specification_id
                           AND j.conversation_id=c.id AND {WORKING_JOB})
                 OR EXISTS(SELECT 1 FROM discussion_follow_ups f WHERE f.conversation_id=c.id AND {WAITING_FOLLOW_UP}))"),
    ]
});

/// SQL predicate for a discussion `c` that needs the person ([`DiscussionGroup::NeedsInput`]): a
/// waiting question, a request for the person's agent, a failed run or a queue pause it holds. The inbox group, the bell's and the
/// inbox's waiting counts and the navigator's specification marks all derive from this one rule.
pub(super) static NEEDS_YOU: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let [question, _, failed, paused, _] = &*STATE_RULES;
    // A discussion only you can read never holds a request for your agent (T7).
    let request = format!(
        "({} AND {})",
        super::agent_requests::PENDING_FOR_OWN_AGENT,
        super::VISIBLE_TO_EVERYONE
    );
    format!("({question} OR {request} OR {failed} OR {paused})")
});

/// Attention keeps its existing priority, independently of the exclusive inbox group.
static ATTENTION: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let [question, review, failed, paused, _] = &*STATE_RULES;
    // A discussion only you can read never holds a request for your agent (T7).
    let request = format!(
        "({} AND {})",
        super::agent_requests::PENDING_FOR_OWN_AGENT,
        super::VISIBLE_TO_EVERYONE
    );
    format!(
        "CASE WHEN {question} THEN 'Question' WHEN {request} THEN 'AgentRequest'
             WHEN {review} THEN 'Review'
             WHEN {failed} THEN 'RunFailed' WHEN {paused} THEN 'QueuePaused' END"
    )
});

/// Rank of the exclusive group, or NULL for a resolved/deleted discussion. Needs input checks
/// its causes independently: attention retains its existing Review-before-RunFailed precedence.
pub(super) static GROUP: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let [_, review, _, _, working] = &*STATE_RULES;
    let needs_you = &*NEEDS_YOU;
    format!("CASE WHEN c.resolved=1 OR EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=c.id) THEN NULL
             WHEN {needs_you} THEN 0
             WHEN {review} THEN 1 WHEN {working} THEN 2
             WHEN c.message_version>c.read_message_version THEN 3 ELSE 4 END")
});

/// The newest message of a discussion as one bounded line: whitespace collapsed, Markdown left
/// as written, at most [`DISCUSSION_PREVIEW_CHARACTERS`] characters and then `…`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DiscussionPreview {
    /// What wrote the message's current version: a person or an agent.
    pub author: Actor,
    /// Who wrote it, or whose agent did.
    pub person: crate::people::PersonRef,
    /// The discussion's second agent wrote it, or was sent it.
    pub second_agent: bool,
    pub text: String,
}

/// `body` as one line of at most `limit` characters: whitespace runs become one space and a cut
/// line ends with `…`. The cut is on a character boundary and never ends the kept text with a
/// zero-width joiner or variation selector.
pub(crate) fn preview_text(body: &str, limit: usize) -> String {
    let collapsed = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= limit {
        return collapsed;
    }
    let mut kept: String = collapsed.chars().take(limit).collect();
    // A trailing joiner or variation selector would render as a broken cluster.
    while kept.ends_with(['\u{200d}', '\u{fe0f}', '\u{fe0e}']) {
        kept.pop();
    }
    format!("{}…", kept.trim_end())
}

/// How discussions are ordered; every order is total and stable across pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DiscussionSort {
    /// Newest committed message first; discussions without messages last.
    LatestActivity,
    NewestCreated,
    OldestCreated,
}

/// Opaque continuation of a [`DiscussionPage`]. Interfaces store and return it unchanged; it is
/// only valid with the sort that produced it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DiscussionCursor(String);

impl DiscussionCursor {
    /// Wraps a token previously obtained from [`DiscussionCursor::as_str`].
    pub fn new(token: String) -> Self {
        Self(token)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The persisted state a discussion list row shows.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DiscussionSummary {
    pub id: String,
    /// The discussion's owner columns: exactly one is set ([`DiscussionSummary::owner`]).
    pub specification_id: Option<String>,
    pub project_id: Option<String>,
    pub scope: DiscussionScope,
    /// Who can read the discussion: an owner-only one shows a lock (REQ-116.2).
    pub visibility: super::DiscussionVisibility,
    /// This person may delete the discussion ([`super::Conversation::may_delete`]).
    pub may_delete: bool,
    pub title: String,
    /// Creation order of the discussion.
    pub ordinal: i64,
    pub message_version: i64,
    pub resolution_version: i64,
    pub read_message_version: i64,
    pub resolved: bool,
    /// Global committed message order of the newest message; absent until the first message.
    pub latest_message_ordinal: Option<i64>,
    /// Messages exist beyond the version the person last read.
    pub is_unread: bool,
    /// Unread messages exist and the newest message's current author is an agent.
    pub has_unread_agent_reply: bool,
    /// When the newest message was first committed (its first version's `recorded_at`, UTC
    /// `YYYY-MM-DDTHH:MM:SS.sssZ`); corrections do not move it, as they do not move the order.
    /// Absent without a message: the store keeps no creation time for a discussion.
    pub last_activity_at: Option<String>,
    /// The newest message's current version as one line; absent without a message.
    pub preview: Option<DiscussionPreview>,
    /// Who started the discussion: the person of its first message's first version (or whose
    /// agent wrote it); absent without a message.
    pub starter: Option<crate::people::PersonRef>,
    /// What the discussion needs from the person now, if anything.
    pub attention: Option<DiscussionAttention>,
    /// The same exclusive group used by the cross-specification inbox; absent when resolved.
    pub group: Option<DiscussionGroup>,
    /// The design request that started the discussion (SPEC-024 REQ-181.6): listed with its
    /// number of places, or as "Whole design"; `None` for any other discussion.
    pub design_request: Option<crate::design::requests::DesignRequestListing>,
    /// Where the discussion came from when it is a side chat (SPEC-033 REQ-257); `None` for any
    /// other discussion.
    pub side_chat_parent: Option<super::SideChatParent>,
    /// The discussion is a fork of another one ([`super::forks`]).
    pub is_fork: bool,
}

impl DiscussionSummary {
    /// The specification or project this discussion belongs to.
    pub fn owner(&self) -> Result<DiscussionOwner, WorkbenchError> {
        DiscussionOwner::from_columns(self.specification_id.as_deref(), self.project_id.as_deref())
    }
}

/// One page of discussions in the requested order.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DiscussionPage {
    pub items: Vec<DiscussionSummary>,
    /// Present exactly when `has_more` is true; pass it back to continue.
    pub next_cursor: Option<DiscussionCursor>,
    pub has_more: bool,
}

/// Durable attention and unread agent replies across the open catalog. Items are bounded,
/// while `attention_count` covers every NeedsInput ("needs you") discussion (REQ-091.1).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BellPage {
    pub items: Vec<DiscussionInboxRow>,
    pub attention_count: u64,
}

/// The sort key of one row: activity (a constant 0 outside `LatestActivity`) and creation order.
#[derive(Clone, Copy)]
struct Key {
    activity: i64,
    ordinal: i64,
}

impl DiscussionSort {
    fn tag(self) -> char {
        match self {
            Self::LatestActivity => 'a',
            Self::NewestCreated => 'n',
            Self::OldestCreated => 'o',
        }
    }

    fn cursor(self, key: Key) -> DiscussionCursor {
        DiscussionCursor(format!(
            "d1.{}.{}.{}",
            self.tag(),
            key.activity,
            key.ordinal
        ))
    }

    fn key_of(self, summary: &DiscussionSummary) -> Key {
        Key {
            activity: match self {
                Self::LatestActivity => summary.latest_message_ordinal.unwrap_or(-1),
                Self::NewestCreated | Self::OldestCreated => 0,
            },
            ordinal: summary.ordinal,
        }
    }

    fn decode(self, cursor: &DiscussionCursor) -> Result<Key, WorkbenchError> {
        let invalid = || WorkbenchError::InvalidInput("The discussion cursor is not valid.".into());
        let mut parts = cursor.as_str().split('.');
        let (Some("d1"), Some(tag), Some(activity), Some(ordinal), None) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            return Err(invalid());
        };
        if tag != self.tag().to_string() {
            return Err(WorkbenchError::InvalidInput(
                "The discussion cursor belongs to a different sort order.".into(),
            ));
        }
        Ok(Key {
            activity: activity.parse().map_err(|_| invalid())?,
            ordinal: ordinal.parse().map_err(|_| invalid())?,
        })
    }

    /// The ORDER BY and the "strictly after the cursor" condition of this order over the
    /// `activity` and `ordinal` columns. `?4` is non-NULL exactly when a cursor is bound.
    fn clauses(self) -> (&'static str, &'static str) {
        match self {
            Self::LatestActivity => (
                "activity DESC, ordinal DESC",
                "(?4 IS NULL OR (activity,ordinal) < (?4,?5))",
            ),
            Self::NewestCreated => ("ordinal DESC", "(?4 IS NULL OR ordinal < ?5)"),
            Self::OldestCreated => ("ordinal ASC", "(?4 IS NULL OR ordinal > ?5)"),
        }
    }
}

impl DiscussionFilter {
    /// The SQL part of the filter over the listed columns. Unattached is decided afterwards from
    /// current source.
    fn predicate(self) -> &'static str {
        match self {
            Self::All | Self::Unattached => "1=1",
            Self::NeedsAttention => "attention IS NOT NULL",
            Self::Open => "resolved=0",
            Self::Unread => "message_version>read_message_version",
            Self::Resolved => "resolved=1",
        }
    }
}

impl Workbench {
    /// Reads attention groups first (NeedsInput, ReadyForReview), then unread agent replies,
    /// newest activity first within each section, over the inbox's catalog membership
    /// (specification, block and project discussions). Resolved/deleted discussions never appear.
    /// Count and items share one read transaction; no files or providers are read. A zero limit
    /// returns just the count. Reading the bell never acknowledges replies.
    pub fn bell(&self, limit: u32) -> Result<BellPage, WorkbenchError> {
        let membership = super::inbox::catalog_membership(self)?;
        let reads = self.core.reads()?;
        let transaction = reads.unchecked_transaction()?;
        let scoped = format!(
            "SELECT * FROM ({}) WHERE resolved=0 AND {}",
            *SUMMARY_ROWS,
            super::inbox::IN_CATALOG
        );
        let attention_count = transaction.query_row(
            &format!("SELECT COUNT(*) AS attention_count FROM ({scoped}) WHERE inbox_group=0"),
            [&membership],
            |row| super::inbox::count(row, "attention_count"),
        )?;
        let items = {
            let mut query = transaction.prepare(&format!(
                "SELECT * FROM ({scoped}) WHERE inbox_group IN (0,1) OR has_unread_agent_reply=1
                 ORDER BY CASE WHEN inbox_group IN (0,1) THEN inbox_group ELSE 2 END,
                          activity DESC,ordinal DESC LIMIT ?2"
            ))?;
            query
                .query_map(params![membership, limit], super::inbox::inbox_row)?
                .collect::<Result<Vec<_>, _>>()?
        };
        transaction.commit()?;
        Ok(BellPage {
            items,
            attention_count,
        })
    }

    /// One page of the posted discussions of `specification_id` in `scope`, filtered and ordered.
    /// With `None` global and inline discussions share one order. Pass the
    /// previous page's `next_cursor` to continue; a cursor from another sort is invalid.
    pub fn discussion_summaries(
        &self,
        specification_id: &str,
        scope: Option<DiscussionScope>,
        filter: DiscussionFilter,
        sort: DiscussionSort,
        cursor: Option<&DiscussionCursor>,
    ) -> Result<DiscussionPage, WorkbenchError> {
        crate::storage::spec_identity(&*self.core.reads()?, specification_id)?;
        let mut after = cursor.map(|cursor| sort.decode(cursor)).transpose()?;
        let mut items = Vec::new();
        // Global discussions have no passage, so none can be unattached.
        let mut exhausted =
            filter == DiscussionFilter::Unattached && scope == Some(DiscussionScope::Global);
        let stored_scope = if filter == DiscussionFilter::Unattached {
            Some(DiscussionScope::Inline.as_str())
        } else {
            scope.map(DiscussionScope::as_str)
        };
        while !exhausted && items.len() <= DISCUSSION_PAGE_SIZE {
            let batch = {
                let reads = self.core.reads()?;
                batch(&reads, specification_id, stored_scope, filter, sort, after)?
            };
            exhausted = batch.len() <= DISCUSSION_PAGE_SIZE;
            after = batch.last().map(|summary| sort.key_of(summary)).or(after);
            for summary in batch {
                if items.len() > DISCUSSION_PAGE_SIZE {
                    break;
                }
                if filter != DiscussionFilter::Unattached || self.is_unattached(&summary.id)? {
                    items.push(summary);
                }
            }
        }
        let has_more = items.len() > DISCUSSION_PAGE_SIZE;
        items.truncate(DISCUSSION_PAGE_SIZE);
        let next_cursor = match (has_more, items.last()) {
            (true, Some(last)) => Some(sort.cursor(sort.key_of(last))),
            _ => None,
        };
        Ok(DiscussionPage {
            items,
            next_cursor,
            has_more,
        })
    }

    /// Whether an inline discussion has no verified current location for its passage. The writer is
    /// taken briefly by the anchor read, so no read connection may be held here.
    fn is_unattached(&self, conversation_id: &str) -> Result<bool, WorkbenchError> {
        Ok(
            match self.read_conversation_anchor(conversation_id, None)? {
                Some(anchor) => !matches!(
                    anchor.current,
                    DiscussionAttachment::Located(AnchorResolution::Attached(_))
                ),
                None => false,
            },
        )
    }
}

/// Shared row projection for specification lists and the inbox. Conversation columns stay first
/// for `conversation_row`; all derived fields come from the same owning-module predicates.
/// The discussion's own `project_id` (set only for a project discussion) is `owner_project_id`;
/// `project_id` is where the row lives: the owning project of a project discussion, else the
/// project of its specification (none for a standalone specification). A project discussion has
/// no specification, so its `specification_title` is NULL (SPEC-014 design §5.1).
pub(super) static SUMMARY_ROWS: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    format!(
        "SELECT c.id,c.specification_id,c.project_id AS owner_project_id,c.title,c.ordinal,c.message_version,
                c.resolution_version,c.resolved,c.scope,c.read_message_version,
                m.ordinal AS latest,
                -- A fork whose newest message is a copy was last active when it was made.
                COALESCE((SELECT f.created_at FROM forked_messages k JOIN discussion_forks f
                    ON f.conversation_id=c.id WHERE k.message_id=m.id),origin.recorded_at) AS activity_at,
                substr(head.body,1,{PREVIEW_SCAN_CHARACTERS}) AS preview_body,
                head.actor AS preview_author,{attention} AS attention,{group} AS inbox_group,
                COALESCE(m.ordinal,-1) AS activity,s.title AS specification_title,
                COALESCE(c.project_id,s.project_id) AS project_id,p.label AS project_title,
                CASE WHEN c.message_version>c.read_message_version AND head.actor!='{local_human}'
                     THEN 1 ELSE 0 END AS has_unread_agent_reply,
                hp.id AS preview_person_id,hp.label AS preview_person_label,
                hp.is_self AS preview_person_is_self,hp.pin AS preview_person_pin,
                sp.id AS starter_person_id,sp.label AS starter_person_label,
                sp.is_self AS starter_person_is_self,sp.pin AS starter_person_pin,
                c.visibility AS visibility,{may_delete} AS may_delete,{design},
                sc.parent_conversation_id AS side_chat_parent_id,
                sc.parent_message_id AS side_chat_parent_message_id,sc.excerpt AS side_chat_excerpt,
                pc.id IS NOT NULL AS side_chat_parent_known,
                CASE WHEN EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=pc.id)
                     THEN NULL ELSE pc.title END AS side_chat_parent_title,
                pv.actor AS side_chat_parent_author,pp.id AS side_chat_parent_person_id,
                pp.label AS side_chat_parent_person_label,pp.is_self AS side_chat_parent_person_is_self,
                pp.pin AS side_chat_parent_person_pin,
                m.companion_id IS NOT NULL AS preview_second_agent,
                pm.companion_id IS NOT NULL AS side_chat_parent_second_agent,
                EXISTS(SELECT 1 FROM discussion_forks WHERE conversation_id=c.id) AS is_fork
         FROM conversations c LEFT JOIN specifications s ON s.id=c.specification_id
         LEFT JOIN side_chats sc ON sc.conversation_id=c.id
         LEFT JOIN conversations pc ON pc.id=sc.parent_conversation_id
         LEFT JOIN messages pm ON pm.id=sc.parent_message_id AND pm.conversation_id=sc.parent_conversation_id
         LEFT JOIN message_versions pv ON pv.message_id=pm.id AND pv.version=pm.version
         LEFT JOIN people pp ON pp.id=pv.person_id
         LEFT JOIN projects p ON p.id=COALESCE(c.project_id,s.project_id)
         LEFT JOIN messages m ON m.ordinal=(SELECT MAX(ordinal) FROM messages WHERE conversation_id=c.id)
         LEFT JOIN message_versions head ON head.message_id=m.id AND head.version=m.version
         LEFT JOIN message_versions origin ON origin.message_id=m.id AND origin.version=1
         LEFT JOIN people hp ON hp.id=head.person_id
         LEFT JOIN messages fm ON fm.ordinal=(SELECT MIN(ordinal) FROM messages WHERE conversation_id=c.id)
         LEFT JOIN message_versions fv ON fv.message_id=fm.id AND fv.version=1
         LEFT JOIN people sp ON sp.id=fv.person_id
         WHERE NOT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=c.id)",
        attention = *ATTENTION, group = *GROUP, local_human = super::actor::LOCAL_HUMAN,
        may_delete = *super::deletion::MAY_DELETE,
        design = *crate::design::requests::LISTING_COLUMNS,
    )
});

/// Maps a persisted summary without reading source, anchors or provider state.
pub(super) fn summary_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DiscussionSummary> {
    let preview = match (
        row.get::<_, Option<String>>(12)?,
        row.get::<_, Option<Actor>>(13)?,
    ) {
        (Some(body), Some(author)) => Some(DiscussionPreview {
            author,
            person: crate::people::PersonRef {
                id: row.get("preview_person_id")?,
                label: row.get("preview_person_label")?,
                is_self: row.get("preview_person_is_self")?,
                pin: row.get("preview_person_pin")?,
            },
            second_agent: row.get("preview_second_agent")?,
            text: preview_text(&body, DISCUSSION_PREVIEW_CHARACTERS),
        }),
        _ => None,
    };
    let starter = match row.get::<_, Option<String>>("starter_person_id")? {
        Some(id) => Some(crate::people::PersonRef {
            id,
            label: row.get("starter_person_label")?,
            is_self: row.get("starter_person_is_self")?,
            pin: row.get("starter_person_pin")?,
        }),
        None => None,
    };
    Ok(summary(
        conversation_row(row)?,
        row.get(11)?,
        preview,
        starter,
        row.get(14)?,
        row.get(15)?,
        row.get("has_unread_agent_reply")?,
        crate::design::requests::listing(row)?,
        side_chat_parent(row)?,
        row.get("is_fork")?,
    ))
}

/// The side-chat columns of [`SUMMARY_ROWS`] as the discussion's parent; a parent without any
/// row (a deleted one keeps its tombstone) is an unreadable row, never a missing parent.
fn side_chat_parent(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<super::SideChatParent>> {
    let Some(conversation_id) = row.get::<_, Option<String>>("side_chat_parent_id")? else {
        return Ok(None);
    };
    if !row.get::<_, bool>("side_chat_parent_known")? {
        return Err(rusqlite::Error::FromSqlConversionFailure(
            row.as_ref().column_index("side_chat_parent_known")?,
            rusqlite::types::Type::Null,
            "A side chat's parent discussion is missing.".into(),
        ));
    }
    Ok(Some(super::SideChatParent {
        conversation_id,
        message_id: row.get("side_chat_parent_message_id")?,
        excerpt: row.get("side_chat_excerpt")?,
        parent_title: row.get("side_chat_parent_title")?,
        parent_author: match row.get::<_, Option<super::Actor>>("side_chat_parent_author")? {
            Some(author) => Some(super::SideChatParentAuthor {
                author,
                person: crate::people::PersonRef {
                    id: row.get("side_chat_parent_person_id")?,
                    label: row.get("side_chat_parent_person_label")?,
                    is_self: row.get("side_chat_parent_person_is_self")?,
                    pin: row.get("side_chat_parent_person_pin")?,
                },
                second_agent: row.get("side_chat_parent_second_agent")?,
            }),
            None => None,
        },
    }))
}

/// Up to one page plus one more row after `after` that satisfy the SQL part of the filter.
fn batch(
    connection: &Connection,
    specification_id: &str,
    stored_scope: Option<&str>,
    filter: DiscussionFilter,
    sort: DiscussionSort,
    after: Option<Key>,
) -> Result<Vec<DiscussionSummary>, WorkbenchError> {
    let (order, keyset) = sort.clauses();
    let mut query = connection.prepare(&format!(
        "SELECT * FROM ({rows}) WHERE specification_id=?1 AND (?2 IS NULL OR scope=?2)
         AND {} AND {keyset} ORDER BY {order} LIMIT ?3",
        filter.predicate(),
        rows = *SUMMARY_ROWS,
    ))?;
    let rows = query.query_map(
        params![
            specification_id,
            stored_scope,
            DISCUSSION_PAGE_SIZE as i64 + 1,
            after.map(|key| key.activity),
            after.map(|key| key.ordinal)
        ],
        summary_row,
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Announces a change of the derived group or attention of `conversation_id`, or with `None` of
/// every discussion of `owner`. Call after a commit that can change a discussion, run, question,
/// proposal, follow-up or queued request, inside the committing writer section; it reads
/// committed rows and publishes only what differs from the last notice.
///
/// The notice names where the discussions live: a specification and its project (none for a
/// standalone specification), or for a project discussion the owning project and no
/// specification.
pub(crate) fn publish_groups(
    state: &crate::WriterSection<'_>,
    owner: &DiscussionOwner,
    conversation_id: Option<&str>,
) -> Result<(), WorkbenchError> {
    // One owner column per statement, so each owner is read through its own index.
    let (owner_column, owner_id) = match owner {
        DiscussionOwner::Specification { specification_id } => {
            ("specification_id", specification_id)
        }
        DiscussionOwner::Project { project_id } => ("project_id", project_id),
    };
    let mut query = state.store.connection.prepare(&format!(
        "SELECT c.id,{attention},{group} FROM conversations c
         WHERE c.{owner_column}=?1 AND (?2 IS NULL OR c.id=?2)",
        attention = *ATTENTION,
        group = *GROUP,
    ))?;
    let observed = query
        .query_map(params![owner_id, conversation_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(query);
    let project_id = match owner {
        DiscussionOwner::Specification { specification_id } => state.store.connection.query_row(
            "SELECT project_id FROM specifications WHERE id=?1",
            [specification_id],
            |row| row.get(0),
        )?,
        DiscussionOwner::Project { project_id } => Some(project_id.clone()),
    };
    let needs_you_changed = state.publish_groups(project_id, owner.columns().0, observed)?;
    // A side chat's link on its parent's message shows whether it needs you (REQ-256.4).
    for conversation_id in needs_you_changed {
        if let Some(parent) =
            super::side_chats::live_parent(&state.store.connection, &conversation_id)?
        {
            super::side_chats::touch_parent(&state.store.connection, &conversation_id)?;
            super::publish_changed(state, &parent)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "summaries_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "bell_tests.rs"]
mod bell_tests;

#[allow(clippy::too_many_arguments)]
fn summary(
    conversation: Conversation,
    last_activity_at: Option<String>,
    preview: Option<DiscussionPreview>,
    starter: Option<crate::people::PersonRef>,
    attention: Option<DiscussionAttention>,
    group: Option<DiscussionGroup>,
    has_unread_agent_reply: bool,
    design_request: Option<crate::design::requests::DesignRequestListing>,
    side_chat_parent: Option<super::SideChatParent>,
    is_fork: bool,
) -> DiscussionSummary {
    DiscussionSummary {
        design_request,
        side_chat_parent,
        is_fork,
        last_activity_at,
        preview,
        starter,
        attention,
        group,
        has_unread_agent_reply,
        is_unread: conversation.message_version > conversation.read_message_version,
        id: conversation.id,
        specification_id: conversation.specification_id,
        project_id: conversation.project_id,
        scope: conversation.scope,
        visibility: conversation.visibility,
        may_delete: conversation.may_delete,
        title: conversation.title,
        ordinal: conversation.ordinal,
        message_version: conversation.message_version,
        resolution_version: conversation.resolution_version,
        read_message_version: conversation.read_message_version,
        resolved: conversation.resolved,
        latest_message_ordinal: conversation.latest_message_ordinal,
    }
}
