//! Discussion summaries: ordering, filtering, unread state and paging (REQ-047.1, 047.3; design §6).
//!
//! These rules used to live in the native app: `DiscussionNavigator.matchesFilter` (the filter),
//! `ConversationWorkspace.reorderDiscussions` (latest activity first), the unread dot
//! (`messageVersion > readMessageVersion`) and the fixed page size of 50 with its "More
//! discussions" restart. [`Workbench::discussion_summaries`] now returns one page of posted
//! discussions for a specification and scope, already ordered and filtered:
//!
//! - **Ordering.** [`DiscussionSort::LatestActivity`] is the app's order: the newest committed
//!   message first, discussions without a message after those with one, newer creation first on
//!   ties. The creation orders ignore activity.
//! - **Filters.** Open and Resolved follow the resolved flag; Unread is a message version beyond
//!   the acknowledged one (`is_unread`); Unattached is an inline discussion whose original
//!   passage has no verified current location, including an unavailable source. Global
//!   discussions are never unattached.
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

/// Which discussions of a scope a page contains.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DiscussionFilter {
    All,
    /// Not resolved.
    Open,
    /// Messages beyond the acknowledged read version.
    Unread,
    /// Inline discussions without a verified current location for their passage.
    Unattached,
    Resolved,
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
    /// The SQL part of the filter. Unattached is decided afterwards from current source.
    fn predicate(self) -> &'static str {
        match self {
            Self::All | Self::Unattached => "1=1",
            Self::Open => "resolved=0",
            Self::Unread => "message_version>read_message_version",
            Self::Resolved => "resolved=1",
        }
    }
}

impl Workbench {
    /// One page of the posted discussions of `specification_id` in `scope`, filtered and ordered.
    /// Pass the previous page's `next_cursor` to continue; a cursor from another sort is invalid.
    pub fn discussion_summaries(
        &self,
        specification_id: &str,
        scope: DiscussionScope,
        filter: DiscussionFilter,
        sort: DiscussionSort,
        cursor: Option<&DiscussionCursor>,
    ) -> Result<DiscussionPage, WorkbenchError> {
        crate::storage::spec_identity(&*self.core.reads()?, specification_id)?;
        let mut after = cursor.map(|cursor| sort.decode(cursor)).transpose()?;
        let mut items = Vec::new();
        // Global discussions have no passage, so none can be unattached.
        let mut exhausted =
            filter == DiscussionFilter::Unattached && scope == DiscussionScope::Global;
        while !exhausted && items.len() <= DISCUSSION_PAGE_SIZE {
            let batch = {
                let reads = self.core.reads()?;
                batch(&reads, specification_id, scope, filter, sort, after)?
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
    scope: DiscussionScope,
    filter: DiscussionFilter,
    sort: DiscussionSort,
    after: Option<Key>,
) -> Result<Vec<DiscussionSummary>, WorkbenchError> {
    let (order, keyset) = sort.clauses();
    let mut query = connection.prepare(&format!(
        "SELECT id,specification_id,title,ordinal,message_version,resolution_version,resolved,
                scope,read_message_version,latest
         FROM (
             SELECT id,specification_id,title,ordinal,message_version,resolution_version,resolved,
                    scope,read_message_version,
                    (SELECT MAX(ordinal) FROM messages WHERE conversation_id=conversations.id) AS latest,
                    COALESCE((SELECT MAX(ordinal) FROM messages
                              WHERE conversation_id=conversations.id),-1) AS activity
             FROM conversations
             WHERE NOT EXISTS(SELECT 1 FROM discussion_deletions
                              WHERE conversation_id=conversations.id)
               AND specification_id=?1 AND scope=?2 AND {}
         ) WHERE {keyset} ORDER BY {order} LIMIT ?3",
        filter.predicate()
    ))?;
    let rows = query.query_map(
        params![
            specification_id,
            scope.as_str(),
            DISCUSSION_PAGE_SIZE as i64 + 1,
            after.map(|key| key.activity),
            after.map(|key| key.ordinal)
        ],
        conversation_row,
    )?;
    rows.map(|row| Ok(summary(row?))).collect()
}

fn summary(conversation: Conversation) -> DiscussionSummary {
    DiscussionSummary {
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
