//! What the interface shows of one proposal (REQ-047.1; design §6, "Proposal eligibility,
//! placement, hunks and markup").
//!
//! The native app decided these things itself, in three places that could disagree:
//! `ProposalReviewSession.decide` and the inline, window and reader decision controls (which
//! decisions are possible and why not), `ConversationTranscript` and
//! `ProposalReviewSession.suggestions(after:)` (where a suggestion sits in its discussion, and
//! whether a later message collapses it) and `ProposalFlowContent` (which source span of the open
//! document a changed passage belongs to, and its inert HTML). [`Workbench::proposal_presentation`]
//! answers all of them from one read; the interface only maps the typed values to controls and
//! text.
//!
//! **Presentation never decides.** Every decision command (`accept_reviewed_proposal`,
//! `accept_proposal_block`, `reject_proposal`) still revalidates the proposal's status, source
//! operation, group digest, base revision and reviewed acceptance digest under the writer; the
//! eligibility here only says what the displayed evidence permits, so a stale answer can enable a
//! control whose command is then refused, never the other way round.
use super::{
    EntryKind, ProposalDetail, ProposalFile, ProposalStatus, ProposalSummary, SourceOperationStatus,
};
use crate::{
    DocumentSnapshot, SourceSpan, Workbench, WorkbenchError,
    renderer_protocol::MAXIMUM_INLINE_SLOT_MARKUP_CHARACTERS,
    source_diff::{ProposalDiffLineEnding, ProposalDiffRow, ProposalDiffRowKind},
};
use serde::Serialize;

/// Most changed passages one file places inline; a larger proposal is reviewed as a whole.
pub const MAXIMUM_INLINE_PASSAGES: usize = 64;

/// Most rows a change card shows (SPEC-018 REQ-120.4); larger changes are reviewed in full.
pub const MAXIMUM_EXCERPT_ROWS: usize = 6;

/// Why a decision cannot be made from the displayed evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DecisionBlocker {
    /// The proposal was accepted or rejected; no further decision is possible.
    AlreadyDecided,
    /// A source operation for this proposal is in flight (or interrupted until startup
    /// classifies it); wait for it to settle.
    SourceOperationPreparing,
    /// A source operation needs the user's resolution before any other decision.
    RecoveryRequired,
    /// No current preview applies (an affected file changed in a way that cannot be merged); the
    /// proposal can be rejected or refreshed but not accepted. `acceptance_diagnostic` says why.
    NoCurrentPreview,
}

/// Whether one decision is possible from the displayed evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DecisionAvailability {
    Available,
    Blocked { reason: DecisionBlocker },
}

impl DecisionAvailability {
    fn from_blocker(blocker: Option<DecisionBlocker>) -> Self {
        blocker.map_or(Self::Available, |reason| Self::Blocked { reason })
    }
}

/// The decisions one proposal currently offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProposalDecisions {
    /// Accept every remaining change of every file.
    pub accept_all: DecisionAvailability,
    /// Accept one displayed block; the same rule as `accept_all`.
    pub accept_block: DecisionAvailability,
    pub reject: DecisionAvailability,
    /// Recalculate the preview against the current files.
    pub refresh: DecisionAvailability,
}

/// Applies the decision rules to a proposal's summary and whether its preview is current.
///
/// A decision needs a pending or conflicted proposal and no source operation that is in flight
/// or needs recovery. Accepting also needs a current preview, whose digest the acceptance
/// reviews; rejecting and refreshing do not.
pub fn decisions(summary: &ProposalSummary, has_current_preview: bool) -> ProposalDecisions {
    let common = if !is_outstanding(summary.status) {
        Some(DecisionBlocker::AlreadyDecided)
    } else {
        match summary.operation_status {
            Some(SourceOperationStatus::Preparing) => {
                Some(DecisionBlocker::SourceOperationPreparing)
            }
            Some(SourceOperationStatus::RecoveryRequired) => {
                Some(DecisionBlocker::RecoveryRequired)
            }
            _ => None,
        }
    };
    let accept = common.or((!has_current_preview).then_some(DecisionBlocker::NoCurrentPreview));
    ProposalDecisions {
        accept_all: DecisionAvailability::from_blocker(accept),
        accept_block: DecisionAvailability::from_blocker(accept),
        reject: DecisionAvailability::from_blocker(common),
        refresh: DecisionAvailability::from_blocker(common),
    }
}

/// A proposal can still be decided while it is pending or conflicted.
pub fn is_outstanding(status: ProposalStatus) -> bool {
    matches!(status, ProposalStatus::Pending | ProposalStatus::Conflicted)
}

/// SQL condition, for a `proposals` row aliased `p`, that the proposal waits for review: it is
/// [`is_outstanding`] (the status list changes with it) and no later version of the discussion
/// revises it.
pub(crate) const CURRENT_OUTSTANDING_PROPOSAL: &str = "json_extract(p.status,'$') IN('Pending','Conflicted') AND NOT EXISTS(SELECT 1 FROM proposals successor WHERE successor.conversation_id=p.conversation_id AND successor.predecessor_id=p.id)";

/// Where a suggestion sits in its discussion's transcript and what its inline controls offer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProposalTranscriptPlacement {
    /// The message the suggestion follows: the answer the run committed, else the last message at
    /// publication, else the run identity.
    pub after_message_id: String,
    /// A message written by the person follows `after_message_id`; the discussion has moved on.
    /// `false` also when no such message exists in the conversation.
    pub has_following_person_message: bool,
    /// The inline suggestion starts collapsed: it is decided, or the discussion has moved on.
    pub starts_collapsed: bool,
    /// The inline transcript controls offer decisions: outstanding, not followed by a person's
    /// message and no settled or in-flight source operation recorded. The reader and the review
    /// window offer decisions from [`ProposalDecisions`] alone.
    pub offers_inline_decisions: bool,
}

/// The message a suggestion follows in its discussion: the answer the run committed, else the last
/// message at publication, else the run identity (a peer publication: its own identity). Stored
/// rows alone decide it, so list rows carry it without a presentation read.
pub fn placement_message_id(summary: &ProposalSummary) -> &str {
    summary.after_message_id.as_deref().unwrap_or(
        summary
            .origin
            .run_id()
            .unwrap_or(summary.proposal_id.as_str()),
    )
}

/// Places a suggestion in the transcript.
pub fn transcript_placement(
    summary: &ProposalSummary,
    has_following_person_message: bool,
) -> ProposalTranscriptPlacement {
    let outstanding = is_outstanding(summary.status);
    ProposalTranscriptPlacement {
        after_message_id: placement_message_id(summary).to_owned(),
        has_following_person_message,
        starts_collapsed: !outstanding || has_following_person_message,
        offers_inline_decisions: outstanding
            && !has_following_person_message
            && summary.operation_status.is_none(),
    }
}

/// One changed passage placed over a verified source span of the open document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct InlinePassage {
    /// The `ProposalBlock` this passage shows.
    pub block_id: String,
    /// Index into the document's `source_spans`; valid for `InlinePlacement::Placed::document_revision`.
    pub span_index: u32,
    /// Escaped, inert HTML: one `peer-spec-proposal-diff` element of context, removed and added rows.
    pub markup: String,
}

/// Why a file's passages cannot be placed inline in the open document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum InlineUnplacedReason {
    /// The proposal was decided; only outstanding proposals are placed.
    NotOutstanding,
    /// The file could not be read as a document: it is outside the inventory, not UTF-8 text, or
    /// unavailable. `code` is the error's stable code.
    DocumentUnavailable { code: String, message: String },
    /// The proposal file is not the document it was placed against.
    WrongDocument,
    /// The document's saved revision differs from the revision the proposal's file is based on:
    /// refresh the proposal before placing it.
    StaleRevision,
    /// The document's bytes differ from the proposal file's before-source.
    SourceMismatch,
    /// The file has no source changes to place.
    NoChanges,
    /// The file is added or deleted as a whole; there is no passage of the document to place.
    WholeFileChange,
    /// More changed passages than [`MAXIMUM_INLINE_PASSAGES`]; review the whole proposal.
    TooManyPassages { count: u64, maximum: u64 },
    /// The document has no source spans (plain source text), so nothing can be placed over it.
    NoSourceSpans,
    /// A changed passage has no adjacent document span.
    NoAdjacentSpan { block_id: String },
    /// A passage's markup exceeds the inline content limit; review its exact source in full review.
    MarkupTooLarge { block_id: String },
}

/// Inline placement of one file's changed passages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum InlinePlacement {
    /// Every changed passage has a span of the document at `document_revision`, in block order.
    Placed {
        document_revision: String,
        passages: Vec<InlinePassage>,
    },
    Unplaced {
        reason: InlineUnplacedReason,
    },
}

/// The displayed form of one affected file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProposalFilePresentation {
    pub relative_path: String,
    pub placement: InlinePlacement,
}

/// What a change card shows of a proposal (SPEC-018 REQ-120): where its first change is, its
/// size and its first lines. The old name of a rename is not a file of its own here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProposalOverview {
    /// The first affected file; a rename by its new path.
    pub relative_path: String,
    /// How the first affected file changes.
    pub kind: ProposalOverviewKind,
    /// The affected files, a rename counted once.
    pub file_count: u64,
    /// The headings above the first change of a modified Markdown file, outermost first. Empty
    /// for a change before the first heading, a whole-file change and source text.
    pub section: Vec<String>,
    /// Lines added and removed over every file: a modified file's changed lines, every line of an
    /// added or deleted file; a rename changes none.
    pub added: u64,
    pub removed: u64,
    /// The first file's first rows, at most [`MAXIMUM_EXCERPT_ROWS`]: a modified file's removed
    /// and added rows, the first lines of an added (`Added`), deleted (`Removed`) or renamed
    /// (`Context`) file.
    pub excerpt: Vec<ProposalDiffRow>,
}

/// How the first file of a change card changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ProposalOverviewKind {
    Modified,
    Added,
    Deleted,
    /// Renamed from `from`.
    Renamed {
        from: String,
    },
}

/// The change card of `files` (in proposal order); `None` without files.
pub fn overview(files: &[ProposalFile]) -> Option<ProposalOverview> {
    let renamed: std::collections::HashSet<&str> = files
        .iter()
        .filter_map(|file| file.renamed_from.as_deref())
        .collect();
    let shown: Vec<&ProposalFile> = files
        .iter()
        .filter(|file| {
            !(file.kind == EntryKind::Deleted && renamed.contains(file.relative_path.as_str()))
        })
        .collect();
    let first = *shown.first()?;
    let (mut added, mut removed) = (0, 0);
    for file in &shown {
        match file.kind {
            EntryKind::Modified => {
                for row in file.blocks.iter().flat_map(|block| &block.rows) {
                    match row.kind {
                        ProposalDiffRowKind::Added => added += 1,
                        ProposalDiffRowKind::Removed => removed += 1,
                        ProposalDiffRowKind::Context => {}
                    }
                }
            }
            // A rename changes no line.
            EntryKind::Added if file.renamed_from.is_some() => {}
            EntryKind::Added => added += line_count(file.after_source.as_deref()),
            EntryKind::Deleted => removed += line_count(file.before_source.as_deref()),
        }
    }
    let excerpt = match first.kind {
        EntryKind::Modified => first
            .blocks
            .iter()
            .flat_map(|block| &block.rows)
            .filter(|row| row.kind != ProposalDiffRowKind::Context)
            .take(MAXIMUM_EXCERPT_ROWS)
            .cloned()
            .collect(),
        EntryKind::Added | EntryKind::Deleted => {
            whole_file_rows(first).take(MAXIMUM_EXCERPT_ROWS).collect()
        }
    };
    let section = match (first.kind, &first.before_source, first.blocks.first()) {
        (EntryKind::Modified, Some(before), Some(block))
            if matches!(
                crate::files::kind(&first.relative_path),
                crate::DocumentKind::Markdown
            ) =>
        {
            crate::reader::heading_path(before, block.before_start as usize)
        }
        _ => Vec::new(),
    };
    let kind = match (first.kind, &first.renamed_from) {
        (EntryKind::Modified, _) => ProposalOverviewKind::Modified,
        (EntryKind::Added, Some(from)) => ProposalOverviewKind::Renamed { from: from.clone() },
        (EntryKind::Added, None) => ProposalOverviewKind::Added,
        (EntryKind::Deleted, _) => ProposalOverviewKind::Deleted,
    };
    Some(ProposalOverview {
        relative_path: first.relative_path.clone(),
        kind,
        file_count: shown.len() as u64,
        section,
        added,
        removed,
        excerpt,
    })
}

/// The lines of a whole added or deleted file, as [`whole_file_rows`] splits them.
fn line_count(source: Option<&str>) -> u64 {
    source.unwrap_or_default().split_inclusive('\n').count() as u64
}

/// The lines of a whole-file change: an added file's after source, a deleted file's before
/// source, and the unchanged bytes of a rename as context.
fn whole_file_rows(file: &ProposalFile) -> impl Iterator<Item = ProposalDiffRow> + '_ {
    let (source, kind) = match (file.kind, &file.renamed_from) {
        (EntryKind::Added, Some(_)) => (&file.after_source, ProposalDiffRowKind::Context),
        (EntryKind::Added, None) => (&file.after_source, ProposalDiffRowKind::Added),
        _ => (&file.before_source, ProposalDiffRowKind::Removed),
    };
    crate::source_diff::whole_file_rows(source.as_deref().unwrap_or_default(), kind)
}

/// One proposal as the interface shows it: the retained or current evidence plus every derived
/// rule, from one read.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProposalPresentation {
    /// The exact evidence: a current preview of an outstanding proposal, the retained versions
    /// of a decided one. Exact-source views, diffs and acceptance digests come from here.
    pub detail: ProposalDetail,
    pub decisions: ProposalDecisions,
    pub transcript: ProposalTranscriptPlacement,
    /// One entry per `detail.files`, in the same order.
    pub files: Vec<ProposalFilePresentation>,
    /// The rejected proposal whose edits this one may still contain: its turn started from that
    /// proposal's changes, which were rejected while the turn ran (SPEC-016 REQ-102.6).
    pub may_contain_rejected: Option<String>,
    /// The change card's file, section, counts and first lines; `None` without files.
    pub overview: Option<ProposalOverview>,
    /// Whether this person may accept or reject it at all (SPEC-018 REQ-120.3): on a joined
    /// specification only an Editor. `decisions` says which decisions the evidence permits.
    pub may_decide: bool,
}

/// Places a file's changed passages over the source spans of `document`, and prepares their markup.
///
/// The checks run in this order, and the first failure is the reason: the file is the document;
/// the document's revision and bytes are those the proposal's file is based on; there are
/// changes, at most [`MAXIMUM_INLINE_PASSAGES`]; the document has source spans; every passage has
/// an adjacent span; no passage's markup exceeds the inline limit.
pub fn place_inline(file: &ProposalFile, document: &DocumentSnapshot) -> InlinePlacement {
    match place(file, document) {
        Ok(passages) => InlinePlacement::Placed {
            document_revision: document.revision.clone(),
            passages,
        },
        Err(reason) => InlinePlacement::Unplaced { reason },
    }
}

fn place(
    file: &ProposalFile,
    document: &DocumentSnapshot,
) -> Result<Vec<InlinePassage>, InlineUnplacedReason> {
    if file.relative_path != document.relative_path {
        return Err(InlineUnplacedReason::WrongDocument);
    }
    let (super::EntryKind::Modified, Some(before_revision), Some(before_source)) =
        (file.kind, &file.before_revision, &file.before_source)
    else {
        return Err(InlineUnplacedReason::WholeFileChange);
    };
    if before_revision != &document.revision {
        return Err(InlineUnplacedReason::StaleRevision);
    }
    if before_source.as_bytes() != document.source.as_bytes() {
        return Err(InlineUnplacedReason::SourceMismatch);
    }
    if file.blocks.is_empty() {
        return Err(InlineUnplacedReason::NoChanges);
    }
    if file.blocks.len() > MAXIMUM_INLINE_PASSAGES {
        return Err(InlineUnplacedReason::TooManyPassages {
            count: file.blocks.len() as u64,
            maximum: MAXIMUM_INLINE_PASSAGES as u64,
        });
    }
    if document.source_spans.is_empty() {
        return Err(InlineUnplacedReason::NoSourceSpans);
    }
    let spans = file
        .blocks
        .iter()
        .map(|block| {
            span_index(block.before_start, block.before_end, &document.source_spans)
                .and_then(|index| u32::try_from(index).ok())
                .ok_or_else(|| InlineUnplacedReason::NoAdjacentSpan {
                    block_id: block.id.clone(),
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    file.blocks
        .iter()
        .zip(spans)
        .map(|(block, span_index)| {
            let markup = markup(&block.rows);
            if markup.encode_utf16().count() > MAXIMUM_INLINE_SLOT_MARKUP_CHARACTERS as usize {
                return Err(InlineUnplacedReason::MarkupTooLarge {
                    block_id: block.id.clone(),
                });
            }
            Ok(InlinePassage {
                block_id: block.id.clone(),
                span_index,
                markup,
            })
        })
        .collect()
}

/// The span a changed byte range `start..end` belongs to.
///
/// A replacement or deletion belongs to the first span it overlaps. An insertion (an empty
/// range) belongs to the span that contains its offset; at a boundary or past the last span, to
/// the last span that ends at or before it, and before the first span, to the first span that
/// starts at or after it.
pub fn span_index(start: u64, end: u64, spans: &[SourceSpan]) -> Option<usize> {
    let overlapping = spans.iter().position(|span| {
        if start < end {
            span.start_utf8 < end && start < span.end_utf8
        } else {
            span.start_utf8 <= start && start < span.end_utf8
        }
    });
    if overlapping.is_some() || start != end {
        return overlapping;
    }
    spans
        .iter()
        .rposition(|span| span.end_utf8 <= start)
        .or_else(|| spans.iter().position(|span| span.start_utf8 >= start))
}

/// Escaped, inert HTML for the rows of one passage. Every source byte is text: nothing a
/// proposal contains becomes markup, an attribute or a reference.
pub fn markup(rows: &[ProposalDiffRow]) -> String {
    let rows: String = rows.iter().map(row_markup).collect();
    format!("<div class=\"peer-spec-proposal-diff\">{rows}</div>")
}

fn row_markup(row: &ProposalDiffRow) -> String {
    let (kind, sign) = match row.kind {
        ProposalDiffRowKind::Context => ("context", " "),
        ProposalDiffRowKind::Removed => ("removed", "-"),
        ProposalDiffRowKind::Added => ("added", "+"),
    };
    let number = |line: Option<u64>| line.map(|line| line.to_string()).unwrap_or_default();
    let ending = match row.line_ending {
        ProposalDiffLineEnding::Lf => String::new(),
        ProposalDiffLineEnding::Crlf => line_ending_markup("CRLF"),
        ProposalDiffLineEnding::None => line_ending_markup("no newline"),
    };
    format!(
        "<div class=\"peer-spec-proposal-row peer-spec-proposal-{kind}\">\
         <span class=\"peer-spec-proposal-number\">\
         <span class=\"peer-spec-proposal-before-number\">{}</span>\
         <span class=\"peer-spec-proposal-after-number\">{}</span></span> \
         <span class=\"peer-spec-proposal-sign\">{sign}</span> \
         <span class=\"peer-spec-proposal-source\">{}</span>{ending}</div>",
        number(row.before_line_number),
        number(row.after_line_number),
        crate::reader::escape(&row.source),
    )
}

fn line_ending_markup(label: &str) -> String {
    format!(
        " <span class=\"peer-spec-proposal-line-ending\">{}</span>",
        crate::reader::escape(label)
    )
}

impl Workbench {
    /// Reads every current outstanding version in creation order, independently of discussion
    /// attention or resolution. Uses one read transaction and verifies immutable evidence; does
    /// not read source, start providers or mutate the store. Applied partial decisions contribute
    /// only their remaining files; preparing/recovery operations remain visible for review.
    pub fn outstanding_proposals(
        &self,
        specification_id: &str,
    ) -> Result<super::OutstandingProposals, WorkbenchError> {
        crate::specification(&self.core.catalog(), specification_id)?;
        let reads = self.core.reads()?;
        let transaction = reads.unchecked_transaction()?;
        let ids = {
            let mut query = transaction.prepare(&format!(
                "SELECT p.id FROM conversations c JOIN proposals p ON p.conversation_id=c.id
                 WHERE c.specification_id=?1 AND p.specification_id=?1
                 AND {CURRENT_OUTSTANDING_PROPOSAL}
                 AND NOT EXISTS(SELECT 1 FROM discussion_deletions d WHERE d.conversation_id=c.id)
                 ORDER BY p.ordinal"
            ))?;
            query
                .query_map([specification_id], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?
        };
        let mut proposals = Vec::with_capacity(ids.len());
        let mut paths = std::collections::BTreeSet::new();
        for id in ids {
            let proposal = super::persistence::load(&transaction, &id)?;
            let operation = super::persistence::operation(&transaction, &id)?;
            let remaining = operation
                .as_ref()
                .filter(|op| op.status == SourceOperationStatus::Applied)
                .and_then(|op| op.remaining.as_ref())
                .unwrap_or(&proposal.entries);
            paths.extend(
                remaining
                    .iter()
                    .map(|replacement| replacement.relative_path.clone()),
            );
            proposals.push(proposal.summary);
        }
        transaction.commit()?;
        Ok(super::OutstandingProposals {
            proposals,
            affected_paths: paths.into_iter().collect(),
        })
    }

    /// Reads one proposal for display: its current preview (retained evidence once decided), the
    /// decisions it offers, its place in the discussion and, for each affected file of an
    /// outstanding proposal, the passages placed over the file's current document.
    ///
    /// Reads the read pool, source and object files and renders each affected document; it
    /// writes nothing, installs nothing beyond what a preview installs and starts no process. The
    /// decision commands revalidate everything, so a presentation that became stale cannot
    /// authorize a decision.
    ///
    /// # Errors
    ///
    /// The errors of [`Self::preview_proposal`], and any failure of reading a document that is
    /// not a reason to leave its passages unplaced (cancellation, storage failure, recovery).
    pub fn proposal_presentation(
        &self,
        proposal_id: &str,
    ) -> Result<ProposalPresentation, WorkbenchError> {
        let detail = self.proposal_preview(proposal_id)?;
        let summary = &detail.summary;
        let (has_following_person_message, may_contain_rejected, may_decide) = {
            let reads = self.core.reads()?;
            let placement_message = placement_message_id(summary);
            let following = crate::conversations::has_following_person_message(
                &reads,
                &summary.conversation_id,
                placement_message,
            )?;
            let rejected = match summary.origin.run_id() {
                Some(run_id) => crate::agent::load_run(&reads, run_id)?
                    .and_then(|run| run.may_contain_rejected().map(str::to_owned)),
                None => None,
            };
            let may_decide = crate::collaboration::replica::decides_proposals(
                &reads,
                &summary.specification_id,
            )?;
            (following, rejected, may_decide)
        };
        let outstanding = is_outstanding(summary.status);
        let files = detail
            .files
            .iter()
            .map(|file| {
                let placement = if outstanding {
                    self.inline_placement(&summary.specification_id, file)?
                } else {
                    InlinePlacement::Unplaced {
                        reason: InlineUnplacedReason::NotOutstanding,
                    }
                };
                Ok(ProposalFilePresentation {
                    relative_path: file.relative_path.clone(),
                    placement,
                })
            })
            .collect::<Result<Vec<_>, WorkbenchError>>()?;
        Ok(ProposalPresentation {
            decisions: decisions(summary, detail.acceptance_digest.is_some()),
            transcript: transcript_placement(summary, has_following_person_message),
            files,
            overview: overview(&detail.files),
            detail,
            may_contain_rejected,
            may_decide,
        })
    }

    fn inline_placement(
        &self,
        specification_id: &str,
        file: &ProposalFile,
    ) -> Result<InlinePlacement, WorkbenchError> {
        // An added file has no document to read yet and a deleted one has no passage to place:
        // both are reviewed as whole-file blocks, never as an unavailable document.
        if file.kind != super::EntryKind::Modified {
            return Ok(InlinePlacement::Unplaced {
                reason: InlineUnplacedReason::WholeFileChange,
            });
        }
        match self.read_document(specification_id, &file.relative_path) {
            Ok(document) => Ok(place_inline(file, &document)),
            Err(
                error @ (WorkbenchError::Unavailable(_)
                | WorkbenchError::InvalidEncoding(_)
                | WorkbenchError::InvalidInput(_)
                | WorkbenchError::NotFound(_)
                | WorkbenchError::Io(_)
                | WorkbenchError::Limit(_)),
            ) => Ok(InlinePlacement::Unplaced {
                reason: InlineUnplacedReason::DocumentUnavailable {
                    code: error.code().into(),
                    message: error.to_string(),
                },
            }),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests;
