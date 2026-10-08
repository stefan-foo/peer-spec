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
//!   that is not a discussion change is announced by [`publish_attention`].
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
    /// A suggestion waits for review: pending or conflicted, and not revised by a later version.
    Review,
    /// The discussion's newest own run failed, or its owner stopped before a confirmed outcome
    /// (`AgentRunStatus::ended_without_result`). A run the person stopped is not reported.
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

/// The SQL expression, for a `conversations` row aliased `c`, of its [`DiscussionAttention`]
/// name, or NULL. Each condition is the owning module's rule; the CASE order is the priority.
static ATTENTION: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    use crate::agent::{
        ACTIVE_RUN, AWAITING_ANSWER, ENDED_WITHOUT_RESULT, latest_personal_run_status,
        scheduling::HOLDS_PAUSED_QUEUE,
    };
    use crate::review::presentation::CURRENT_OUTSTANDING_PROPOSAL;
    format!(
        "CASE
           WHEN EXISTS(SELECT 1 FROM agent_question_drafts d JOIN agent_runs r ON r.id=d.run_id
                       WHERE r.conversation_id=c.id AND {ACTIVE_RUN} AND {AWAITING_ANSWER})
             THEN 'Question'
           WHEN EXISTS(SELECT 1 FROM proposals p
                       WHERE p.conversation_id=c.id AND {CURRENT_OUTSTANDING_PROPOSAL})
             THEN 'Review'
           WHEN {} IN {ENDED_WITHOUT_RESULT} THEN 'RunFailed'
           WHEN EXISTS(SELECT 1 FROM editing_jobs j
                       JOIN editing_specs e ON e.specification_id=j.specification_id
                       WHERE j.conversation_id=c.id AND {HOLDS_PAUSED_QUEUE})
             THEN 'QueuePaused'
         END",
        latest_personal_run_status()
    )
});

/// The newest message of a discussion as one bounded line: whitespace collapsed, Markdown left
/// as written, at most [`DISCUSSION_PREVIEW_CHARACTERS`] characters and then `…`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DiscussionPreview {
    /// Who wrote the message's current version.
    pub author: Actor,
    pub text: String,
}

/// `body` as one line of at most `limit` characters: whitespace runs become one space and a cut
/// line ends with `…`. The cut is on a character boundary and never ends the kept text with a
/// zero-width joiner or variation selector.
fn preview_text(body: &str, limit: usize) -> String {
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
    pub specification_id: String,
    pub scope: DiscussionScope,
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
    /// When the newest message was first committed (its first version's `recorded_at`, UTC
    /// `YYYY-MM-DDTHH:MM:SS.sssZ`); corrections do not move it, as they do not move the order.
    /// Absent without a message: the store keeps no creation time for a discussion.
    pub last_activity_at: Option<String>,
    /// The newest message's current version as one line; absent without a message.
    pub preview: Option<DiscussionPreview>,
    /// What the discussion needs from the person now, if anything.
    pub attention: Option<DiscussionAttention>,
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
        "SELECT id,specification_id,title,ordinal,message_version,resolution_version,resolved,
                scope,read_message_version,latest,activity_at,preview_body,preview_author,attention
         FROM (
             SELECT c.id,c.specification_id,c.title,c.ordinal,c.message_version,
                    c.resolution_version,c.resolved,c.scope,c.read_message_version,
                    m.ordinal AS latest,COALESCE(m.ordinal,-1) AS activity,
                    origin.recorded_at AS activity_at,
                    substr(head.body,1,{PREVIEW_SCAN_CHARACTERS}) AS preview_body,
                    head.actor AS preview_author,
                    {attention} AS attention
             FROM conversations c
             LEFT JOIN messages m
               ON m.ordinal=(SELECT MAX(ordinal) FROM messages WHERE conversation_id=c.id)
             LEFT JOIN message_versions head
               ON head.message_id=m.id AND head.version=m.version
             LEFT JOIN message_versions origin ON origin.message_id=m.id AND origin.version=1
             WHERE NOT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=c.id)
               AND c.specification_id=?1 AND (?2 IS NULL OR c.scope=?2)
         ) WHERE {} AND {keyset} ORDER BY {order} LIMIT ?3",
        filter.predicate(),
        attention = *ATTENTION,
    ))?;
    let rows = query.query_map(
        params![
            specification_id,
            stored_scope,
            DISCUSSION_PAGE_SIZE as i64 + 1,
            after.map(|key| key.activity),
            after.map(|key| key.ordinal)
        ],
        |row| {
            let preview = match (
                row.get::<_, Option<String>>(11)?,
                row.get::<_, Option<Actor>>(12)?,
            ) {
                (Some(body), Some(author)) => Some(DiscussionPreview {
                    author,
                    text: preview_text(&body, DISCUSSION_PREVIEW_CHARACTERS),
                }),
                _ => None,
            };
            Ok(summary(
                conversation_row(row)?,
                row.get(10)?,
                preview,
                row.get(13)?,
            ))
        },
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Announces a change of the derived attention of `conversation_id`, or with `None` of every
/// discussion of `specification_id` that has a run (no attention arises without one). Call after
/// a commit that can change a run, question, proposal or queued request, inside the committing
/// writer section; it reads committed rows and publishes only what differs from the last notice.
pub(crate) fn publish_attention(
    state: &crate::WriterSection<'_>,
    specification_id: &str,
    conversation_id: Option<&str>,
) -> Result<(), WorkbenchError> {
    let mut query = state.store.connection.prepare(&format!(
        "SELECT c.id,{attention} FROM conversations c
         WHERE c.specification_id=?1 AND (?2 IS NULL OR c.id=?2)
           AND EXISTS(SELECT 1 FROM agent_runs WHERE conversation_id=c.id)
           AND NOT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=c.id)",
        attention = *ATTENTION,
    ))?;
    let observed = query
        .query_map(params![specification_id, conversation_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(query);
    state.publish_attention(specification_id, observed)?;
    Ok(())
}

#[cfg(test)]
#[path = "summaries_tests.rs"]
mod tests;

fn summary(
    conversation: Conversation,
    last_activity_at: Option<String>,
    preview: Option<DiscussionPreview>,
    attention: Option<DiscussionAttention>,
) -> DiscussionSummary {
    DiscussionSummary {
        last_activity_at,
        preview,
        attention,
        is_unread: conversation.message_version > conversation.read_message_version,
        id: conversation.id,
        specification_id: conversation.specification_id,
        scope: conversation.scope,
        title: conversation.title,
        ordinal: conversation.ordinal,
        message_version: conversation.message_version,
        resolution_version: conversation.resolution_version,
        read_message_version: conversation.read_message_version,
        resolved: conversation.resolved,
        latest_message_ordinal: conversation.latest_message_ordinal,
    }
}
