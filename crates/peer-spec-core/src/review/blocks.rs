//! Exact review blocks shared by native presentation and checked partial application.
//!
//! A `Modified` file has one block per contiguous line edit ([`compute`]). An `Added` or
//! `Deleted` file is one whole-file block, and a rename (a `Deleted` and an `Added` entry with the
//! same bytes, [`rename_pairs`]) is one block whose id both halves carry, so it is accepted whole
//! (SPEC-016 REQ-104.7).
use super::{Entry, EntryKind, ProposalBlock};
use crate::{
    WorkbenchError, files,
    source_diff::{self, ProposalDiffLineEnding, ProposalDiffRowKind},
};

/// Pairs each `Deleted` entry with an `Added` entry whose after bytes are its before bytes: a
/// rename. Pairs are one to one, in entry order (each `Added` entry takes the first unpaired
/// `Deleted` match); returns the `Deleted` and the `Added` entry's indices.
pub(super) fn rename_pairs(entries: &[Entry]) -> Vec<(usize, usize)> {
    let mut deleted: Vec<usize> = (0..entries.len())
        .filter(|&index| entries[index].kind == EntryKind::Deleted)
        .collect();
    let mut pairs = Vec::new();
    for (added, entry) in entries.iter().enumerate() {
        if entry.kind != EntryKind::Added {
            continue;
        }
        if let Some(position) = deleted
            .iter()
            .position(|&candidate| entries[candidate].before_digest == entry.after_digest)
        {
            pairs.push((deleted.remove(position), added));
        }
    }
    pairs
}

/// The entries that form the whole-file block of the `Added` or `Deleted` entry at `index`: the
/// rename pair it belongs to (`Deleted` first), else the entry alone.
pub(super) fn whole_file_group(pairs: &[(usize, usize)], index: usize) -> Vec<usize> {
    pairs
        .iter()
        .find(|(deleted, added)| *deleted == index || *added == index)
        .map_or_else(|| vec![index], |(deleted, added)| vec![*deleted, *added])
}

/// `digest-v2` id of the whole-file block of `entries` (one entry, or a rename pair): domain
/// `proposal-entry-block`, a list of (path, kind name, optional before, optional after).
pub(super) fn whole_file_block_id(entries: &[&Entry]) -> String {
    let mut encoder = crate::digest::DigestEncoder::new("proposal-entry-block");
    encoder.list(entries, |encoder, entry| {
        encoder
            .text(&entry.relative_path)
            .text(entry.kind.name())
            .optional_text(entry.before_digest.as_deref())
            .optional_text(entry.after_digest.as_deref());
    });
    encoder.finish()
}

/// The one block of an `Added` file (empty before range, the whole after text) or a `Deleted`
/// file (the whole before range, no after text). Diff rows are not computed: the file's sources
/// show the whole change.
pub(super) fn whole_file_block(
    id: String,
    before: Option<&str>,
    after: Option<&str>,
) -> ProposalBlock {
    ProposalBlock {
        id,
        before_start: 0,
        before_end: before.map_or(0, |before| before.len() as u64),
        after_source: after.unwrap_or_default().to_owned(),
        rows: Vec::new(),
    }
}

pub(super) fn compute(before: &str, after: &str) -> Result<Vec<ProposalBlock>, WorkbenchError> {
    let diff = source_diff::proposal_diff(before, after);
    let rows = diff.rows.ok_or_else(|| {
        WorkbenchError::Limit(
            diff.diagnostic
                .unwrap_or_else(|| "The proposal comparison is unavailable.".into()),
        )
    })?;
    let before_digest = files::digest(before.as_bytes());
    let after_digest = files::digest(after.as_bytes());
    let mut result = Vec::new();
    let mut index = 0;
    let mut offset = 0;
    while index < rows.len() {
        if rows[index].kind == ProposalDiffRowKind::Context {
            offset += line(&rows[index]).len();
            index += 1;
            continue;
        }
        let first = index;
        let start = offset;
        let mut replacement = String::new();
        while index < rows.len() && rows[index].kind != ProposalDiffRowKind::Context {
            let text = line(&rows[index]);
            if rows[index].kind == ProposalDiffRowKind::Removed {
                offset += text.len();
            } else {
                replacement.push_str(&text);
            }
            index += 1;
        }
        let id = {
            let mut encoder = crate::digest::DigestEncoder::new("proposal-block");
            encoder
                .text(&before_digest)
                .text(&after_digest)
                .number(start as u64)
                .number(offset as u64)
                .text(&replacement);
            encoder.finish()
        };
        let mut context_start = first;
        while context_start > first.saturating_sub(2)
            && rows[context_start - 1].kind == ProposalDiffRowKind::Context
        {
            context_start -= 1;
        }
        let mut context_end = index;
        while context_end < (index + 2).min(rows.len())
            && rows[context_end].kind == ProposalDiffRowKind::Context
        {
            context_end += 1;
        }
        result.push(ProposalBlock {
            id,
            before_start: start as u64,
            before_end: offset as u64,
            after_source: replacement,
            rows: rows[context_start..context_end].to_vec(),
        });
    }
    Ok(result)
}

fn line(row: &source_diff::ProposalDiffRow) -> String {
    let ending = match row.line_ending {
        ProposalDiffLineEnding::Lf => "\n",
        ProposalDiffLineEnding::Crlf => "\r\n",
        ProposalDiffLineEnding::None => "",
    };
    format!("{}{ending}", row.source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::{test_support::ProposalFixture, *};

    fn accept_block(
        app: &Workbench,
        detail: &ProposalDetail,
        file: usize,
        block: usize,
    ) -> Result<ProposalDetail, WorkbenchError> {
        app.accept_proposal_block(
            &detail.summary.proposal_id,
            &detail.summary.group_digest,
            &detail.summary.base_revision,
            detail.acceptance_digest.as_deref().unwrap(),
            &detail.files[file].relative_path,
            &detail.files[file].blocks[block].id,
        )
    }

    #[test]
    fn accepts_only_selected_block_then_remaining_files_across_restart() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut edits = fixture.edits();
        edits[0].after_source = "# Revised\r\nCafé 🚀\r\nAdded ending\n".into();
        let proposal = app
            .publish_run_proposal(
                &fixture.run_id,
                &uuid::Uuid::new_v4().to_string(),
                None,
                "Two blocks",
                edits,
            )
            .unwrap();
        let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
        assert_eq!(preview.files[0].blocks.len(), 2);
        let partial = accept_block(&app, &preview, 0, 1).unwrap();
        assert_eq!(partial.summary.status, ProposalStatus::Pending);
        assert_eq!(partial.summary.operation_status, None);
        assert_eq!(partial.accepted_block_count, 1);
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
            "# Original\r\nCafé 🚀\r\nAdded ending\n"
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
            "enabled: false\n"
        );
        assert!(
            accept_block(&app, &preview, 0, 1).is_err(),
            "stale click must not apply another block"
        );
        drop(app);
        let app = fixture.app();
        let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
        assert_eq!(preview.files[0].blocks.len(), 1);
        let accepted = app
            .accept_reviewed_proposal(
                &preview.summary.proposal_id,
                &preview.summary.group_digest,
                &preview.summary.base_revision,
                preview.acceptance_digest.as_deref().unwrap(),
            )
            .unwrap();
        assert_eq!(accepted.summary.status, ProposalStatus::Accepted);
        assert_eq!(accepted.accepted_block_count, 3);
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
            "# Revised\r\nCafé 🚀\r\nAdded ending\n"
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
            "enabled: true\n"
        );
        let original = app.read_proposal(&proposal.summary.proposal_id).unwrap();
        assert_eq!(
            original.files[0].before_source.as_deref(),
            Some("# Original\r\nCafé 🚀\r\n")
        );
        assert_eq!(
            fixture
                .database()
                .query_row("SELECT COUNT(*) FROM source_operations", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            2
        );
    }

    #[test]
    fn rejects_remaining_changes_without_reversing_accepted_blocks() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let proposal = fixture.propose(&app);
        let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
        let partial = accept_block(&app, &preview, 0, 0).unwrap();
        assert_eq!(partial.files.len(), 1);
        assert_eq!(partial.files[0].relative_path, "rules.yaml");
        let rejected = app
            .reject_proposal(
                &proposal.summary.proposal_id,
                &proposal.summary.group_digest,
                &proposal.summary.base_revision,
            )
            .unwrap();
        assert_eq!(rejected.summary.status, ProposalStatus::Rejected);
        assert_eq!(rejected.accepted_block_count, 1);
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
            "# Revised\r\nCafé 🚀\r\n"
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
            "enabled: false\n"
        );
        assert!(
            !app.read_conversation(&fixture.conversation_id)
                .unwrap()
                .resolved
        );
    }

    #[test]
    fn partial_decision_requires_exact_preview_and_valid_block() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let proposal = fixture.propose(&app);
        let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
        assert!(
            app.accept_proposal_block(
                &proposal.summary.proposal_id,
                &proposal.summary.group_digest,
                &proposal.summary.base_revision,
                preview.acceptance_digest.as_deref().unwrap(),
                "README.md",
                "invented"
            )
            .is_err()
        );
        std::fs::write(
            fixture.root.join("spec/README.md"),
            "prefix\n# Original\r\nCafé 🚀\r\n",
        )
        .unwrap();
        assert!(accept_block(&app, &preview, 0, 0).is_err());
        let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
        accept_block(&app, &preview, 0, 0).unwrap();
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
            "prefix\n# Revised\r\nCafé 🚀\r\n"
        );
    }

    #[test]
    fn partial_application_recovers_remaining_work_after_finalization_failure() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let proposal = fixture.propose(&app);
        let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
        fixture.database().execute_batch("CREATE TRIGGER fail_finalize BEFORE UPDATE OF status ON proposals BEGIN SELECT RAISE(FAIL,'test failure'); END;").unwrap();
        assert!(accept_block(&app, &preview, 0, 0).is_err());
        fixture
            .database()
            .execute_batch("DROP TRIGGER fail_finalize;")
            .unwrap();
        drop(app);
        let app = fixture.app();
        app.recover_source_review(&fixture.specification_id)
            .unwrap();
        let recovered = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
        assert_eq!(recovered.summary.status, ProposalStatus::Pending);
        assert_eq!(recovered.accepted_block_count, 1);
        assert_eq!(recovered.files.len(), 1);
        assert_eq!(recovered.files[0].relative_path, "rules.yaml");
        let accepted = accept_block(&app, &recovered, 0, 0).unwrap();
        assert_eq!(accepted.summary.status, ProposalStatus::Accepted);
    }
}
