//! The navigator's specification state marks (SPEC-015 REQ-087.2): per specification, how many
//! of its open discussions need the person, have changes to review or have the agent working.
//! The counts come from the same exclusive discussion groups as the discussion list and the
//! inbox ([`DiscussionGroup`]), so "needs you" has one definition ([`super::summaries::NEEDS_YOU`]).
use super::inbox::count;
use super::summaries::GROUP;
use super::*;

/// Marks need only the exclusive group and specification identity, never message previews.
static MARK_COUNTS: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    format!(
        "SELECT specification_id,
                COUNT(*) FILTER(WHERE inbox_group=0) AS needs_you,
                COUNT(*) FILTER(WHERE inbox_group=1) AS changes_to_review,
                COUNT(*) FILTER(WHERE inbox_group=2) AS working
         FROM (SELECT c.specification_id,{group} AS inbox_group FROM conversations c
               WHERE c.specification_id IN (SELECT value FROM json_each(?1))
                 AND (?2 IS NULL OR c.specification_id IN
                      (SELECT id FROM specifications WHERE project_id=?2))
                 AND c.resolved=0
                 AND NOT EXISTS(SELECT 1 FROM discussion_deletions WHERE conversation_id=c.id))
         GROUP BY specification_id ORDER BY specification_id",
        group = *GROUP,
    )
});

/// The one state mark a specification row shows, by priority: what needs the person first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SpecificationMark {
    /// At least one discussion needs the person ([`DiscussionGroup::NeedsInput`]).
    NeedsYou,
    /// None needs the person and at least one has changes to review ([`DiscussionGroup::ReadyForReview`]).
    ChangesToReview,
    /// Neither applies and the agent is working in at least one ([`DiscussionGroup::Working`]).
    AgentWorking,
}

/// A specification with at least one state mark, and the counts behind it. Each open discussion
/// counts in the one group the discussion list shows it in, so a discussion that is working and
/// has a suggestion to review counts as changes to review only.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SpecificationMarks {
    pub specification_id: String,
    pub mark: SpecificationMark,
    /// Discussions that need the person.
    pub needs_you: u64,
    /// Discussions with changes to review that do not need the person.
    pub changes_to_review: u64,
    /// Discussions where the agent is working that need nothing from the person and have nothing to review.
    pub working: u64,
}

impl SpecificationMarks {
    fn from_counts(
        specification_id: String,
        needs_you: u64,
        changes_to_review: u64,
        working: u64,
    ) -> Option<Self> {
        let mark = if needs_you > 0 {
            SpecificationMark::NeedsYou
        } else if changes_to_review > 0 {
            SpecificationMark::ChangesToReview
        } else if working > 0 {
            SpecificationMark::AgentWorking
        } else {
            return None;
        };
        Some(Self {
            specification_id,
            mark,
            needs_you,
            changes_to_review,
            working,
        })
    }
}

impl Workbench {
    /// The state marks of the published specifications that have one, optionally of one project.
    /// A specification without a mark is absent: nothing needs the person, nothing awaits review
    /// and no agent works there. Project discussions belong to no specification and are not
    /// counted; resolved and deleted discussions never count. Reads committed rows only: no files
    /// or providers.
    pub fn specification_marks(
        &self,
        project_id: Option<&str>,
    ) -> Result<Vec<SpecificationMarks>, WorkbenchError> {
        let catalog = self.core.catalog();
        let specifications: Vec<&str> = catalog
            .projects
            .iter()
            .flat_map(|project| &project.specifications)
            .chain(&catalog.standalone_specs)
            .map(|spec| spec.id.as_str())
            .collect();
        let reads = self.core.reads()?;
        if specifications.is_empty() {
            return Ok(Vec::new());
        }
        let membership = serde_json::to_string(&specifications)?;
        let mut query = reads.prepare(&MARK_COUNTS)?;
        let rows = query.query_map(params![membership, project_id], |row| {
            Ok(SpecificationMarks::from_counts(
                row.get("specification_id")?,
                count(row, "needs_you")?,
                count(row, "changes_to_review")?,
                count(row, "working")?,
            ))
        })?;
        let mut marks = Vec::new();
        for row in rows {
            marks.extend(row?);
        }
        Ok(marks)
    }
}

#[cfg(test)]
#[path = "marks_tests.rs"]
mod tests;
