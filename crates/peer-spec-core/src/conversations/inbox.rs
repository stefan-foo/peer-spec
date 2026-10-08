//! Cross-specification inbox over the published catalog (SPEC-014 REQ-077): the discussions of
//! every published specification and the project discussions of every published (opened)
//! project. One SQLite statement returns a page and open-group counts, including on empty pages.
//! The summary module owns group derivation; this module owns membership and continuation.
use super::summaries::{SUMMARY_ROWS, summary_row};
use super::*;

/// Inbox visibility. Open is the default; resolved rows have no group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DiscussionInboxFilter {
    #[default]
    Open,
    Resolved,
}

/// Opaque, versioned continuation. Valid only for the project scope and filter that produced it.
/// It records a key, not a snapshot: a discussion that changes group/activity may move across it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DiscussionInboxCursor(String);

impl DiscussionInboxCursor {
    /// Wraps a previously returned token; the inbox validates it when used.
    pub fn new(token: String) -> Self {
        Self(token)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn decode(
        &self,
        project_id: Option<&str>,
        filter: DiscussionInboxFilter,
    ) -> Result<InboxKey, WorkbenchError> {
        let invalid = || {
            WorkbenchError::InvalidInput(
                "The inbox cursor is not valid for this filter and project.".into(),
            )
        };
        let payload = self.0.strip_prefix("i1.").ok_or_else(invalid)?;
        let (scope, stored_filter, rank, activity, ordinal): (
            Option<String>,
            DiscussionInboxFilter,
            i64,
            i64,
            i64,
        ) = serde_json::from_str(payload).map_err(|_| invalid())?;
        if scope.as_deref() != project_id
            || stored_filter != filter
            || activity < -1
            || ordinal <= 0
            || !(match filter {
                DiscussionInboxFilter::Open => 0..=4,
                DiscussionInboxFilter::Resolved => 5..=5,
            })
            .contains(&rank)
        {
            return Err(invalid());
        }
        Ok(InboxKey {
            rank,
            activity,
            ordinal,
        })
    }
}

/// A posted discussion and where it lives in the catalog. `project_id` and `project_title` (the
/// project's label) name the owning project of a project discussion or the project of a
/// specification; a standalone specification has none. A project discussion has no
/// specification, so `specification_id` and `specification_title` are absent.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DiscussionInboxRow {
    pub discussion: DiscussionSummary,
    pub project_id: Option<String>,
    pub project_title: Option<String>,
    pub specification_id: Option<String>,
    pub specification_title: Option<String>,
}

/// Counts of all open discussions in the requested catalog/project scope, independent of paging
/// and of the visibility filter. Waiting for you is `needs_input + ready_for_review` (REQ-078.1).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DiscussionGroupCounts {
    pub needs_input: u64,
    pub ready_for_review: u64,
    pub working: u64,
    pub unread: u64,
    pub recent: u64,
}

/// A bounded page and open-group counts read by the same SQLite statement/snapshot.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DiscussionInboxPage {
    pub items: Vec<DiscussionInboxRow>,
    pub counts: DiscussionGroupCounts,
    /// Needs input plus Ready for review, from the same snapshot (REQ-078.1).
    pub waiting_for_you_count: u64,
    /// Present exactly when `has_more`; return unchanged with the same project scope and filter.
    pub next_cursor: Option<DiscussionInboxCursor>,
    pub has_more: bool,
}

/// Total inbox key: ascending group, descending committed message order, descending creation.
struct InboxKey {
    rank: i64,
    activity: i64,
    ordinal: i64,
}

impl InboxKey {
    fn of(row: &DiscussionInboxRow) -> Self {
        Self {
            rank: row.discussion.group.map(DiscussionGroup::rank).unwrap_or(5),
            activity: row.discussion.latest_message_ordinal.unwrap_or(-1),
            ordinal: row.discussion.ordinal,
        }
    }

    fn cursor(
        &self,
        project_id: Option<&str>,
        filter: DiscussionInboxFilter,
    ) -> Result<DiscussionInboxCursor, WorkbenchError> {
        Ok(DiscussionInboxCursor(format!(
            "i1.{}",
            serde_json::to_string(&(project_id, filter, self.rank, self.activity, self.ordinal))?
        )))
    }
}

/// Catalog membership of a summary row, given the [`catalog_membership`] document as `?1`: a
/// discussion of a published specification, or a project discussion of a published project. Each
/// side is answered by its owner index (`conversations_specification`, `conversations_project`).
pub(super) const IN_CATALOG: &str =
    "(specification_id IN (SELECT value FROM json_each(?1,'$.specifications'))
      OR owner_project_id IN (SELECT value FROM json_each(?1,'$.projects')))";

/// One statement: materialize scoped summaries once, count all open groups, then left-join a
/// bounded keyset page. The count row survives even when the page is empty or beyond its end.
/// The project filter matches both owners: `project_id` is the owning project of a project
/// discussion and the project of a specification discussion.
fn inbox_sql() -> String {
    format!(
        "WITH scoped AS MATERIALIZED (
            SELECT * FROM ({rows}) WHERE {IN_CATALOG}
              AND (?2 IS NULL OR project_id=?2)
         ), counts AS (
            SELECT COUNT(*) FILTER(WHERE inbox_group=0) AS needs_input,
                   COUNT(*) FILTER(WHERE inbox_group=1) AS ready_for_review,
                   COUNT(*) FILTER(WHERE inbox_group=2) AS working,
                   COUNT(*) FILTER(WHERE inbox_group=3) AS unread,
                   COUNT(*) FILTER(WHERE inbox_group=4) AS recent FROM scoped
         ), page AS (
            SELECT * FROM scoped WHERE resolved=?3
              AND (?4 IS NULL OR COALESCE(inbox_group,5)>?4
                   OR (COALESCE(inbox_group,5)=?4 AND (activity,ordinal)<(?5,?6)))
            ORDER BY COALESCE(inbox_group,5),activity DESC,ordinal DESC LIMIT ?7
         ) SELECT page.*,counts.* FROM counts LEFT JOIN page ON 1=1
           ORDER BY COALESCE(inbox_group,5),activity DESC,ordinal DESC",
        rows = *SUMMARY_ROWS,
    )
}

/// SQLite COUNT returns a signed integer; reject an impossible negative value at the boundary.
pub(super) fn count(row: &rusqlite::Row<'_>, name: &str) -> rusqlite::Result<u64> {
    let index = row.as_ref().column_index(name)?;
    let value: i64 = row.get(index)?;
    u64::try_from(value).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(index, value))
}

/// Catalog membership shared by the inbox and durable bell, as the JSON document [`IN_CATALOG`]
/// reads: the published specifications and the published projects. The published catalog lists
/// opened projects only, so a removed project's discussions leave the inbox and return when the
/// project is added again. Never probes source files.
pub(super) fn catalog_membership(app: &Workbench) -> Result<String, WorkbenchError> {
    let catalog = app.core.catalog();
    let specifications: Vec<&str> = catalog
        .projects
        .iter()
        .flat_map(|project| &project.specifications)
        .chain(&catalog.standalone_specs)
        .map(|spec| spec.id.as_str())
        .collect();
    let projects: Vec<&str> = catalog
        .projects
        .iter()
        .map(|project| project.id.as_str())
        .collect();
    Ok(serde_json::to_string(&serde_json::json!({
        "specifications": specifications,
        "projects": projects,
    }))?)
}

/// Shared catalog destination mapping for inbox and bell rows.
pub(super) fn inbox_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DiscussionInboxRow> {
    Ok(DiscussionInboxRow {
        discussion: summary_row(row)?,
        project_id: row.get("project_id")?,
        project_title: row.get("project_title")?,
        specification_id: row.get("specification_id")?,
        specification_title: row.get("specification_title")?,
    })
}

impl Workbench {
    /// Lists posted discussions of the published open catalog, including unavailable sources,
    /// standalone specifications and project discussions of opened projects; optionally
    /// restricts to one project (its project discussions and its specifications' discussions). Reads no files,
    /// anchors or providers. Groups, then newest message activity, then newest creation break ties.
    /// A cursor from another project/filter or unknown version is invalid. Counts always cover
    /// all open discussions in the same scope, including when requesting resolved rows.
    pub fn discussion_inbox(
        &self,
        project_id: Option<&str>,
        filter: DiscussionInboxFilter,
        cursor: Option<&DiscussionInboxCursor>,
    ) -> Result<DiscussionInboxPage, WorkbenchError> {
        let after = cursor
            .map(|cursor| cursor.decode(project_id, filter))
            .transpose()?;
        let membership = catalog_membership(self)?;
        let reads = self.core.reads()?;
        let mut query = reads.prepare(&inbox_sql())?;
        let mut rows = query.query(params![
            membership,
            project_id,
            filter == DiscussionInboxFilter::Resolved,
            after.as_ref().map(|key| key.rank),
            after.as_ref().map(|key| key.activity),
            after.as_ref().map(|key| key.ordinal),
            DISCUSSION_PAGE_SIZE as i64 + 1
        ])?;
        let mut items = Vec::new();
        let mut counts = DiscussionGroupCounts::default();
        while let Some(row) = rows.next()? {
            counts = DiscussionGroupCounts {
                needs_input: count(row, "needs_input")?,
                ready_for_review: count(row, "ready_for_review")?,
                working: count(row, "working")?,
                unread: count(row, "unread")?,
                recent: count(row, "recent")?,
            };
            if row.get::<_, Option<String>>("id")?.is_some() {
                items.push(inbox_row(row)?);
            }
        }
        let has_more = items.len() > DISCUSSION_PAGE_SIZE;
        items.truncate(DISCUSSION_PAGE_SIZE);
        let next_cursor = if has_more {
            items
                .last()
                .map(|row| InboxKey::of(row).cursor(project_id, filter))
                .transpose()?
        } else {
            None
        };
        Ok(DiscussionInboxPage {
            items,
            waiting_for_you_count: counts.needs_input + counts.ready_for_review,
            counts,
            next_cursor,
            has_more,
        })
    }
}

#[cfg(test)]
#[path = "inbox_tests.rs"]
mod tests;
