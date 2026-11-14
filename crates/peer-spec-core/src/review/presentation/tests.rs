//! The proposal presentation rules, ported from the native app's review session, inline suggestion
//! views and `ProposalFlowContent` (and its `ProposalDiffDriver` checks), plus one run against real
//! proposals and documents.
use super::*;
use crate::SourceSpanKind;
use crate::review::ProposalBlock;
use crate::review::{blocks, test_support::ProposalFixture as Fixture};

fn summary(status: ProposalStatus, operation: Option<SourceOperationStatus>) -> ProposalSummary {
    ProposalSummary {
        ordinal: 1,
        proposal_id: "proposal".into(),
        predecessor_id: None,
        conversation_id: "conversation".into(),
        specification_id: "specification".into(),
        origin: crate::review::ProposalOrigin::LocalRun {
            run_id: "run".into(),
        },
        rationale: "Because".into(),
        group_digest: "group".into(),
        base_revision: "base".into(),
        affected_paths: vec!["README.md".into()],
        status,
        operation_status: operation,
        diagnostic: None,
        after_message_id: Some("answer".into()),
        reverted_by: None,
        applied_in_place: false,
        undone_paths: Vec::new(),
    }
}

fn available() -> DecisionAvailability {
    DecisionAvailability::Available
}

fn blocked(reason: DecisionBlocker) -> DecisionAvailability {
    DecisionAvailability::Blocked { reason }
}

#[test]
fn an_outstanding_proposal_with_a_current_preview_offers_every_decision() {
    for status in [ProposalStatus::Pending, ProposalStatus::Conflicted] {
        let result = decisions(&summary(status, None), true);
        assert_eq!(result.accept_all, available(), "{status:?}");
        assert_eq!(result.accept_block, available(), "{status:?}");
        assert_eq!(result.reject, available(), "{status:?}");
        assert_eq!(result.refresh, available(), "{status:?}");
    }
}

#[test]
fn without_a_current_preview_only_acceptance_is_blocked() {
    let result = decisions(&summary(ProposalStatus::Conflicted, None), false);
    assert_eq!(
        result.accept_all,
        blocked(DecisionBlocker::NoCurrentPreview)
    );
    assert_eq!(
        result.accept_block,
        blocked(DecisionBlocker::NoCurrentPreview)
    );
    assert_eq!(result.reject, available());
    assert_eq!(result.refresh, available());
}

#[test]
fn a_decided_proposal_offers_no_decision() {
    for status in [ProposalStatus::Accepted, ProposalStatus::Rejected] {
        for preview in [true, false] {
            let result = decisions(&summary(status, None), preview);
            for decision in [
                result.accept_all,
                result.accept_block,
                result.reject,
                result.refresh,
            ] {
                assert_eq!(decision, blocked(DecisionBlocker::AlreadyDecided));
            }
        }
    }
}

#[test]
fn an_unsettled_source_operation_blocks_every_decision_with_its_own_reason() {
    for (operation, reason) in [
        (
            SourceOperationStatus::Preparing,
            DecisionBlocker::SourceOperationPreparing,
        ),
        (
            SourceOperationStatus::RecoveryRequired,
            DecisionBlocker::RecoveryRequired,
        ),
    ] {
        let result = decisions(&summary(ProposalStatus::Pending, Some(operation)), true);
        for decision in [
            result.accept_all,
            result.accept_block,
            result.reject,
            result.refresh,
        ] {
            assert_eq!(decision, blocked(reason), "{operation:?}");
        }
    }
    // The operation's reason wins over a missing preview.
    assert_eq!(
        decisions(
            &summary(
                ProposalStatus::Pending,
                Some(SourceOperationStatus::RecoveryRequired)
            ),
            false
        )
        .accept_all,
        blocked(DecisionBlocker::RecoveryRequired)
    );
}

#[test]
fn a_settled_operation_does_not_block_a_decision_the_native_review_allowed() {
    for operation in [
        SourceOperationStatus::Applied,
        SourceOperationStatus::Failed,
        SourceOperationStatus::Reverted,
        SourceOperationStatus::Abandoned,
    ] {
        let result = decisions(&summary(ProposalStatus::Pending, Some(operation)), true);
        assert_eq!(result.accept_all, available(), "{operation:?}");
        assert_eq!(result.reject, available(), "{operation:?}");
    }
}

#[test]
fn the_transcript_places_a_suggestion_after_its_answer_or_its_run() {
    let placed = transcript_placement(&summary(ProposalStatus::Pending, None), false, true);
    assert_eq!(placed.after_message_id, "answer");
    let mut unanswered = summary(ProposalStatus::Pending, None);
    unanswered.after_message_id = None;
    assert_eq!(
        transcript_placement(&unanswered, false, true).after_message_id,
        "run"
    );
    // The list rows carry the same key without a presentation read.
    assert_eq!(placement_message_id(&unanswered), "run");
    assert_eq!(
        placement_message_id(&summary(ProposalStatus::Pending, None)),
        placed.after_message_id
    );
}

/// SPEC-020 D8: a suggestion that waits for a decision is an open card even after a person wrote;
/// an accepted change folds to one line once a person wrote after it; a rejected one, or one
/// without files, is a one-line record.
#[test]
fn only_an_accepted_change_folds_once_the_discussion_moved_on() {
    let open = transcript_placement(&summary(ProposalStatus::Pending, None), false, true);
    assert!(open.shows_card && !open.starts_collapsed);
    assert!(open.offers_inline_decisions);

    let continued = transcript_placement(&summary(ProposalStatus::Pending, None), true, true);
    assert!(continued.shows_card && !continued.starts_collapsed);
    assert!(!continued.offers_inline_decisions);
    assert!(continued.has_following_person_message);

    let applied = transcript_placement(&summary(ProposalStatus::Accepted, None), false, true);
    assert!(applied.shows_card && !applied.starts_collapsed);
    assert!(!applied.offers_inline_decisions);
    let folded = transcript_placement(&summary(ProposalStatus::Accepted, None), true, true);
    assert!(folded.shows_card && folded.starts_collapsed);

    let rejected = transcript_placement(&summary(ProposalStatus::Rejected, None), false, true);
    assert!(!rejected.shows_card && !rejected.offers_inline_decisions);
    assert!(
        !transcript_placement(&summary(ProposalStatus::Pending, None), false, false).shows_card
    );
}

#[test]
fn inline_transcript_decisions_are_withheld_while_any_operation_is_recorded() {
    for operation in [
        SourceOperationStatus::Preparing,
        SourceOperationStatus::RecoveryRequired,
        SourceOperationStatus::Failed,
    ] {
        let placed = transcript_placement(
            &summary(ProposalStatus::Conflicted, Some(operation)),
            false,
            true,
        );
        assert!(!placed.offers_inline_decisions, "{operation:?}");
        assert!(
            placed.shows_card && !placed.starts_collapsed,
            "{operation:?}"
        );
    }
}

fn span(start: u64, end: u64) -> SourceSpan {
    SourceSpan {
        start_utf8: start,
        end_utf8: end,
        text: String::new(),
        kind: SourceSpanKind::Text,
    }
}

#[test]
fn a_change_belongs_to_the_first_span_it_overlaps() {
    let spans = [span(0, 6), span(6, 20), span(20, 30)];
    assert_eq!(span_index(0, 3, &spans), Some(0));
    assert_eq!(span_index(5, 8, &spans), Some(0));
    assert_eq!(span_index(6, 7, &spans), Some(1));
    assert_eq!(span_index(19, 25, &spans), Some(1));
    assert_eq!(span_index(25, 30, &spans), Some(2));
    // Past every span, a replacement has nothing adjacent.
    assert_eq!(span_index(40, 50, &spans), None);
}

#[test]
fn an_insertion_belongs_to_the_span_that_contains_it_else_the_nearest_before() {
    let spans = [span(0, 6), span(6, 20), span(20, 30)];
    // Beginning of file, and a boundary: the span that starts there.
    assert_eq!(span_index(0, 0, &spans), Some(0));
    assert_eq!(span_index(6, 6, &spans), Some(1));
    assert_eq!(span_index(12, 12, &spans), Some(1));
    // End of the last span: contained by none, so the last span that ends at or before it.
    assert_eq!(span_index(30, 30, &spans), Some(2));
    // A gap between spans: the span before the gap.
    let gapped = [span(0, 5), span(10, 20)];
    assert_eq!(span_index(7, 7, &gapped), Some(0));
    // Before the first span: the first span that starts after the offset.
    let late = [span(5, 10), span(10, 20)];
    assert_eq!(span_index(0, 0, &late), Some(0));
    assert_eq!(span_index(0, 0, &[]), None);
}

fn row(
    kind: ProposalDiffRowKind,
    before: Option<u64>,
    after: Option<u64>,
    source: &str,
    line_ending: ProposalDiffLineEnding,
) -> ProposalDiffRow {
    ProposalDiffRow {
        kind,
        before_line_number: before,
        after_line_number: after,
        source: source.into(),
        line_ending,
    }
}

#[test]
fn markup_escapes_every_source_character_and_labels_unusual_line_endings() {
    let html = markup(&[
        row(
            ProposalDiffRowKind::Context,
            Some(1),
            Some(1),
            "intro",
            ProposalDiffLineEnding::Lf,
        ),
        row(
            ProposalDiffRowKind::Removed,
            Some(2),
            None,
            "日本語 <tag> & \"q\" 'a'",
            ProposalDiffLineEnding::Crlf,
        ),
        row(
            ProposalDiffRowKind::Added,
            None,
            Some(2),
            "日本語 <changed>",
            ProposalDiffLineEnding::None,
        ),
    ]);
    assert!(html.starts_with("<div class=\"peer-spec-proposal-diff\">"));
    assert!(html.ends_with("</div>"));
    assert!(html.contains("日本語 &lt;tag&gt; &amp; &quot;q&quot; &#39;a&#39;"));
    assert!(html.contains("&lt;changed&gt;"));
    assert!(!html.contains("<tag>") && !html.contains("<changed>"));
    assert!(html.contains("peer-spec-proposal-context"));
    assert!(html.contains("peer-spec-proposal-removed"));
    assert!(html.contains("peer-spec-proposal-added"));
    assert!(html.contains("<span class=\"peer-spec-proposal-sign\">-</span>"));
    assert!(html.contains("<span class=\"peer-spec-proposal-sign\">+</span>"));
    assert!(html.contains("<span class=\"peer-spec-proposal-line-ending\">CRLF</span>"));
    assert!(html.contains("<span class=\"peer-spec-proposal-line-ending\">no newline</span>"));
    assert_eq!(html.matches("peer-spec-proposal-line-ending").count(), 2);
    assert!(html.contains("<span class=\"peer-spec-proposal-before-number\">2</span><span class=\"peer-spec-proposal-after-number\"></span>"));
    assert!(html.contains("<span class=\"peer-spec-proposal-before-number\"></span><span class=\"peer-spec-proposal-after-number\">2</span>"));
}

fn document(source: &str, revision: &str, spans: Vec<SourceSpan>) -> DocumentSnapshot {
    DocumentSnapshot {
        specification_id: "specification".into(),
        relative_path: "review.md".into(),
        source: source.into(),
        html: String::new(),
        revision: revision.into(),
        outline: Vec::new(),
        source_spans: spans,
        viewer: None,
    }
}

fn file(before: &str, after: &str, revision: &str) -> ProposalFile {
    ProposalFile {
        text_diff_available: true,
        relative_path: "review.md".into(),
        kind: crate::review::EntryKind::Modified,
        before_source: Some(before.into()),
        after_source: Some(after.into()),
        after_html: None,
        before_revision: Some(revision.into()),
        after_revision: Some("after".into()),
        renamed_from: None,
        blocks: blocks::compute(before, after).unwrap(),
    }
}

const SOURCE: &str = "intro\n日本語 <tag>\nend\n";

fn two_spans() -> Vec<SourceSpan> {
    vec![span(0, 6), span(6, SOURCE.len() as u64)]
}

fn reason(placement: InlinePlacement) -> InlineUnplacedReason {
    match placement {
        InlinePlacement::Unplaced { reason } => reason,
        placed @ InlinePlacement::Placed { .. } => panic!("expected a refusal, got {placed:?}"),
    }
}

#[test]
fn a_changed_passage_is_escaped_and_placed_in_its_source_span() {
    let after = "intro\n日本語 <changed>\nend\n";
    let placement = place_inline(
        &file(SOURCE, after, "r1"),
        &document(SOURCE, "r1", two_spans()),
    );
    let InlinePlacement::Placed {
        document_revision,
        passages,
    } = placement
    else {
        panic!("expected a placement");
    };
    assert_eq!(document_revision, "r1");
    assert_eq!(passages.len(), 1);
    assert_eq!(passages[0].span_index, 1);
    assert!(passages[0].markup.contains("&lt;changed&gt;"));
    assert!(passages[0].markup.contains("peer-spec-proposal-added"));
    assert_eq!(
        passages[0].block_id,
        blocks::compute(SOURCE, after).unwrap()[0].id
    );
}

#[test]
fn an_insertion_at_the_start_of_the_file_is_placed_in_the_first_span() {
    let after = format!("BOF\n{SOURCE}");
    let InlinePlacement::Placed { passages, .. } = place_inline(
        &file(SOURCE, &after, "r1"),
        &document(SOURCE, "r1", two_spans()),
    ) else {
        panic!("expected a placement");
    };
    assert_eq!(passages[0].span_index, 0);
}

#[test]
fn separated_passages_of_a_large_file_are_each_placed() {
    let before: String = (1..=6_000).map(|i| format!("line {i}\n")).collect();
    let after = before
        .replace("line 30\n", "revised 30\n")
        .replace("line 5500\n", "revised 5500\n");
    let spans = vec![span(0, before.len() as u64)];
    let InlinePlacement::Placed { passages, .. } = place_inline(
        &file(&before, &after, "large"),
        &document(&before, "large", spans),
    ) else {
        panic!("expected a placement");
    };
    assert_eq!(passages.len(), 2);
    assert!(passages[0].markup.contains("revised 30"));
    assert!(passages[1].markup.contains("revised 5500"));
}

#[test]
fn placement_refuses_in_the_documented_order() {
    let after = format!("{SOURCE}tail\n");
    let good = file(SOURCE, &after, "r1");
    let doc = document(SOURCE, "r1", two_spans());

    let mut other = doc.clone();
    other.relative_path = "other.md".into();
    assert_eq!(
        reason(place_inline(&good, &other)),
        InlineUnplacedReason::WrongDocument
    );

    let mut stale = good.clone();
    stale.before_revision = Some("old".into());
    assert_eq!(
        reason(place_inline(&stale, &doc)),
        InlineUnplacedReason::StaleRevision
    );

    let mut edited = doc.clone();
    edited.source = "something else\n".into();
    assert_eq!(
        reason(place_inline(&good, &edited)),
        InlineUnplacedReason::SourceMismatch
    );

    let mut unchanged = good.clone();
    unchanged.blocks.clear();
    assert_eq!(
        reason(place_inline(&unchanged, &doc)),
        InlineUnplacedReason::NoChanges
    );

    assert_eq!(
        reason(place_inline(&good, &document(SOURCE, "r1", Vec::new()))),
        InlineUnplacedReason::NoSourceSpans
    );
}

#[test]
fn a_stale_proposal_is_refused_even_when_it_also_has_no_changes() {
    let stale = file(SOURCE, SOURCE, "old");
    assert!(stale.blocks.is_empty());
    assert_eq!(
        reason(place_inline(&stale, &document(SOURCE, "r1", two_spans()))),
        InlineUnplacedReason::StaleRevision
    );
}

fn block(id: usize, start: u64, end: u64) -> ProposalBlock {
    ProposalBlock {
        id: id.to_string(),
        before_start: start,
        before_end: end,
        after_source: "x\n".into(),
        rows: vec![row(
            ProposalDiffRowKind::Added,
            None,
            Some(1),
            "x",
            ProposalDiffLineEnding::Lf,
        )],
    }
}

#[test]
fn more_passages_than_the_inline_maximum_are_reviewed_as_a_whole() {
    let mut proposed = file(SOURCE, &format!("{SOURCE}tail\n"), "r1");
    proposed.blocks = (0..=MAXIMUM_INLINE_PASSAGES)
        .map(|id| block(id, 0, 0))
        .collect();
    assert_eq!(
        reason(place_inline(
            &proposed,
            &document(SOURCE, "r1", two_spans())
        )),
        InlineUnplacedReason::TooManyPassages {
            count: MAXIMUM_INLINE_PASSAGES as u64 + 1,
            maximum: MAXIMUM_INLINE_PASSAGES as u64,
        }
    );
    proposed.blocks.truncate(MAXIMUM_INLINE_PASSAGES);
    assert!(matches!(
        place_inline(&proposed, &document(SOURCE, "r1", two_spans())),
        InlinePlacement::Placed { .. }
    ));
}

#[test]
fn a_passage_without_an_adjacent_span_names_its_block() {
    let mut proposed = file(SOURCE, &format!("{SOURCE}tail\n"), "r1");
    proposed.blocks = vec![block(0, 0, 0), block(1, 4_000, 4_010)];
    assert_eq!(
        reason(place_inline(
            &proposed,
            &document(SOURCE, "r1", two_spans())
        )),
        InlineUnplacedReason::NoAdjacentSpan {
            block_id: "1".into()
        }
    );
}

#[test]
fn markup_over_the_inline_limit_is_refused_by_utf16_length() {
    let mut proposed = file(SOURCE, &format!("{SOURCE}tail\n"), "r1");
    // Each four-byte scalar is two UTF-16 units, and `&amp;` escaping inflates the markup too.
    let limit = MAXIMUM_INLINE_SLOT_MARKUP_CHARACTERS as usize;
    proposed.blocks = vec![block(0, 0, 0)];
    proposed.blocks[0].rows[0].source = "𝒜".repeat(limit / 2 + 1);
    assert!(markup(&proposed.blocks[0].rows).encode_utf16().count() > limit);
    assert_eq!(
        reason(place_inline(
            &proposed,
            &document(SOURCE, "r1", two_spans())
        )),
        InlineUnplacedReason::MarkupTooLarge {
            block_id: "0".into()
        }
    );
}

/// An added file has no document yet and a deleted one no passage: the core presents both as
/// whole-file changes, so interfaces review them as blocks instead of reporting a missing document.
#[test]
fn added_and_deleted_files_are_whole_file_changes_not_missing_documents() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::write(
            workspace.join("added.md"),
            "# Added
",
        )
        .unwrap();
        std::fs::remove_file(workspace.join("rules.yaml")).unwrap();
    });

    let presentation = app
        .proposal_presentation(&proposal.summary.proposal_id)
        .unwrap();

    let reasons: Vec<(&str, &InlinePlacement)> = presentation
        .files
        .iter()
        .map(|file| (file.relative_path.as_str(), &file.placement))
        .collect();
    assert_eq!(reasons.len(), 2, "{reasons:?}");
    for (path, placement) in reasons {
        assert_eq!(
            *placement,
            InlinePlacement::Unplaced {
                reason: InlineUnplacedReason::WholeFileChange
            },
            "{path}"
        );
    }
}

/// A design asset is no document the reader shows, so a changed stylesheet is reviewed as a
/// whole-file block rather than listed as a passage no document could place.
#[test]
fn a_modified_design_asset_is_a_whole_file_change() {
    let fixture = Fixture::new();
    std::fs::write(
        fixture.root.join("spec/tokens.css"),
        ":root { --accent: #06a; }\n",
    )
    .unwrap();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::write(workspace.join("tokens.css"), ":root { --accent: #0a6; }\n").unwrap();
    });

    let presentation = app
        .proposal_presentation(&proposal.summary.proposal_id)
        .unwrap();

    assert_eq!(proposal.files.len(), 1, "{:?}", proposal.files);
    assert_eq!(proposal.files[0].kind, crate::review::EntryKind::Modified);
    let [file] = presentation.files.as_slice() else {
        panic!("{:?}", presentation.files);
    };
    assert_eq!(file.relative_path, "tokens.css");
    assert_eq!(
        file.placement,
        InlinePlacement::Unplaced {
            reason: InlineUnplacedReason::WholeFileChange
        }
    );
}

#[test]
fn presentation_of_a_real_proposal_places_it_and_offers_its_decisions() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let presentation = app
        .proposal_presentation(&proposal.summary.proposal_id)
        .unwrap();

    assert_eq!(presentation.detail.summary.status, ProposalStatus::Pending);
    assert_eq!(presentation.decisions.accept_all, available());
    assert_eq!(presentation.decisions.reject, available());
    assert!(presentation.detail.acceptance_digest.is_some());
    // This device's own specification: its person decides.
    assert!(presentation.may_decide);
    assert_eq!(
        presentation.overview,
        overview(&presentation.detail.files),
        "the presentation carries the card of its own files"
    );
    assert_eq!(
        presentation.overview.as_ref().unwrap().files[0].relative_path,
        "README.md"
    );
    // The fixture run did not choose auto-accept, so nothing was held by it.
    assert_eq!(presentation.held, None);
    assert_eq!(
        presentation
            .files
            .iter()
            .map(|file| file.relative_path.as_str())
            .collect::<Vec<_>>(),
        ["README.md", "rules.yaml"]
    );

    let readme = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let InlinePlacement::Placed {
        document_revision,
        passages,
    } = &presentation.files[0].placement
    else {
        panic!("README.md should be placed: {:?}", presentation.files[0]);
    };
    assert_eq!(*document_revision, readme.revision);
    assert_eq!(
        passages.len(),
        presentation.detail.files[0].blocks.len(),
        "one passage per block, in block order"
    );
    assert!(passages[0].markup.contains("Revised"));
    assert!((passages[0].span_index as usize) < readme.source_spans.len());
    // rules.yaml is source text without spans: its passages cannot be placed over a span.
    assert_eq!(
        reason(presentation.files[1].placement.clone()),
        InlineUnplacedReason::NoSourceSpans
    );

    let transcript = &presentation.transcript;
    assert_eq!(
        Some(transcript.after_message_id.as_str()),
        proposal
            .summary
            .after_message_id
            .as_deref()
            .or(proposal.summary.origin.run_id())
    );
    assert!(!transcript.has_following_person_message);
    assert!(transcript.offers_inline_decisions);
}

#[test]
fn a_person_message_after_the_suggestion_collapses_it_in_the_presentation() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(
            &draft.id,
            draft.revision,
            &draft.title,
            "Thanks, one more thing",
        )
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let presentation = app
        .proposal_presentation(&proposal.summary.proposal_id)
        .unwrap();
    assert!(presentation.transcript.has_following_person_message);
    // A card that waits for a decision stays open.
    assert!(presentation.transcript.shows_card && !presentation.transcript.starts_collapsed);
    assert!(!presentation.transcript.offers_inline_decisions);
    // Posting keeps the suggestion pending (SPEC-016 D11): it can still be rejected.
    assert_eq!(presentation.decisions.reject, available());
}

#[test]
fn a_decided_proposal_is_retained_evidence_without_placement() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    app.reject_proposal(
        &proposal.summary.proposal_id,
        &proposal.summary.group_digest,
        &proposal.summary.base_revision,
    )
    .unwrap();
    let presentation = app
        .proposal_presentation(&proposal.summary.proposal_id)
        .unwrap();
    assert_eq!(
        presentation.decisions.reject,
        blocked(DecisionBlocker::AlreadyDecided)
    );
    assert_eq!(
        presentation.decisions.accept_all,
        blocked(DecisionBlocker::AlreadyDecided)
    );
    for file in &presentation.files {
        assert_eq!(
            reason(file.placement.clone()),
            InlineUnplacedReason::NotOutstanding
        );
    }
    assert!(!presentation.transcript.shows_card);
}

#[test]
fn a_target_edited_beyond_merging_blocks_acceptance_and_leaves_the_passages_stale() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    std::fs::write(
        fixture.root.join("spec/README.md"),
        "# External\r\nCafé 🚀\r\n",
    )
    .unwrap();
    let presentation = app
        .proposal_presentation(&proposal.summary.proposal_id)
        .unwrap();
    assert!(presentation.detail.acceptance_diagnostic.is_some());
    assert_eq!(
        presentation.decisions.accept_all,
        blocked(DecisionBlocker::NoCurrentPreview)
    );
    assert_eq!(presentation.decisions.reject, available());
    assert_eq!(presentation.decisions.refresh, available());
    assert_eq!(
        reason(presentation.files[0].placement.clone()),
        InlineUnplacedReason::StaleRevision
    );
}

#[test]
fn an_unreadable_target_is_a_typed_unavailable_document_not_an_error() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    std::fs::write(fixture.root.join("spec/README.md"), [0xff]).unwrap();
    let presentation = app
        .proposal_presentation(&proposal.summary.proposal_id)
        .unwrap();
    match reason(presentation.files[0].placement.clone()) {
        InlineUnplacedReason::DocumentUnavailable { code, message } => {
            assert_eq!(code, "invalid_encoding");
            assert!(!message.is_empty());
        }
        other => panic!("unexpected reason {other:?}"),
    }
}

#[test]
fn an_unknown_proposal_is_an_error() {
    let fixture = Fixture::new();
    let app = fixture.app();
    assert!(
        app.proposal_presentation(&uuid::Uuid::new_v4().to_string())
            .is_err()
    );
}

#[test]
fn outstanding_proposals_are_current_versions_including_resolved_and_conflicted() {
    let fixture = Fixture::new();
    let app = fixture.app();
    assert!(
        app.outstanding_proposals(&fixture.specification_id)
            .unwrap()
            .proposals
            .is_empty()
    );
    assert!(app.outstanding_proposals("missing").is_err());
    let first = fixture.propose(&app);
    let successor = crate::review::test_support::publish_edits(
        &app,
        &fixture.run_id,
        &uuid::Uuid::new_v4().to_string(),
        Some(first.summary.proposal_id.clone()),
        "Revision",
        fixture.edits(),
    )
    .unwrap();
    let connection = fixture.database();
    connection
        .execute(
            "UPDATE proposals SET status='\"Conflicted\"' WHERE id=?1",
            [&successor.summary.proposal_id],
        )
        .unwrap();
    connection
        .execute(
            "UPDATE conversations SET resolved=1 WHERE id=?1",
            [&fixture.conversation_id],
        )
        .unwrap();
    std::fs::remove_file(fixture.root.join("spec/README.md")).unwrap();
    let result = app
        .outstanding_proposals(&fixture.specification_id)
        .unwrap();
    assert_eq!(result.proposals.len(), 1);
    assert_eq!(
        result.proposals[0].proposal_id,
        successor.summary.proposal_id
    );
    assert_eq!(result.proposals[0].status, ProposalStatus::Conflicted);
    assert_eq!(result.affected_paths, ["README.md", "rules.yaml"]);
    connection
        .execute(
            "UPDATE proposals SET status='\"Rejected\"' WHERE id=?1",
            [&successor.summary.proposal_id],
        )
        .unwrap();
    let result = app
        .outstanding_proposals(&fixture.specification_id)
        .unwrap();
    assert!(result.proposals.is_empty());
    assert!(result.affected_paths.is_empty());
}

#[test]
fn outstanding_proposals_drop_fully_accepted_file_after_partial_decision_and_restart() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let presentation = app
        .proposal_presentation(&proposal.summary.proposal_id)
        .unwrap();
    let file = &presentation.detail.files[0];
    app.accept_proposal_block(
        &proposal.summary.proposal_id,
        &proposal.summary.group_digest,
        &proposal.summary.base_revision,
        presentation.detail.acceptance_digest.as_deref().unwrap(),
        &file.relative_path,
        &file.blocks[0].id,
    )
    .unwrap();
    drop(app);
    let app = fixture.app();
    let result = app
        .outstanding_proposals(&fixture.specification_id)
        .unwrap();
    assert_eq!(result.proposals.len(), 1);
    assert_eq!(result.affected_paths, ["rules.yaml"]);
    let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    app.accept_reviewed_proposal(
        &proposal.summary.proposal_id,
        &proposal.summary.group_digest,
        &proposal.summary.base_revision,
        preview.acceptance_digest.as_deref().unwrap(),
    )
    .unwrap();
    assert!(
        app.outstanding_proposals(&fixture.specification_id)
            .unwrap()
            .affected_paths
            .is_empty()
    );
}

fn whole_file(path: &str, kind: crate::review::EntryKind, source: &str) -> ProposalFile {
    let added = kind == crate::review::EntryKind::Added;
    ProposalFile {
        text_diff_available: true,
        relative_path: path.into(),
        kind,
        before_source: (!added).then(|| source.into()),
        after_source: added.then(|| source.into()),
        after_html: None,
        before_revision: (!added).then(|| "before".into()),
        after_revision: added.then(|| "after".into()),
        renamed_from: None,
        blocks: vec![blocks::whole_file_block(
            "block".into(),
            (!added).then_some(source),
            added.then_some(source),
        )],
    }
}

/// SPEC-020 D8: the card lists every affected file with its own counts and the totals in the title.
#[test]
fn the_overview_lists_every_file_with_its_counts() {
    use crate::review::EntryKind;
    let before = "# Plan\n\nIntro\n\none\ntwo\nthree\nfour\n";
    let after = "# Plan\n\nIntro\n\n1\n2\n3\n4\n";
    let added = whole_file("notes.md", EntryKind::Added, "a\nb\nc\nd\ne\nf\ng\nh");
    let deleted = whole_file("old.md", EntryKind::Deleted, "x\r\ny");
    let overview = overview(&[file(before, after, "base"), added, deleted]).unwrap();
    let listed: Vec<_> = overview
        .files
        .iter()
        .map(|file| {
            (
                file.relative_path.as_str(),
                file.file_index,
                file.kind.clone(),
                file.added,
                file.removed,
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("review.md", 0, ProposalOverviewKind::Modified, 4, 4),
            ("notes.md", 1, ProposalOverviewKind::Added, 8, 0),
            ("old.md", 2, ProposalOverviewKind::Deleted, 0, 2),
        ]
    );
    assert_eq!((overview.added, overview.removed), (12, 6));
}

/// A rename is one row under its new path, with no changed line; the old name is not a file.
#[test]
fn a_rename_is_one_file_without_changed_lines() {
    use crate::review::EntryKind;
    let source = "1\n2\n3\n";
    let mut new_name = whole_file("renamed.md", EntryKind::Added, source);
    new_name.renamed_from = Some("old.md".into());
    let overview = overview(&[whole_file("old.md", EntryKind::Deleted, source), new_name]).unwrap();
    assert_eq!(overview.files.len(), 1);
    assert_eq!(overview.files[0].relative_path, "renamed.md");
    assert_eq!(
        overview.files[0].file_index, 1,
        "the added half carries the lines"
    );
    assert_eq!(
        overview.files[0].kind,
        ProposalOverviewKind::Renamed {
            from: "old.md".into()
        }
    );
    assert_eq!((overview.added, overview.removed), (0, 0));
    assert!(super::overview(&[]).is_none());
}
