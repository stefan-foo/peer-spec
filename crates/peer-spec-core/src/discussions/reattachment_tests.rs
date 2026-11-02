//! The one-call anchors read of a specification against real disposable stores.
use super::*;
use crate::anchors::AnchorResolution;
use crate::discussions::DiscussionAttachment;
use crate::review::test_support::ProposalFixture;

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Posts an inline discussion on `selected` of `path`.
fn post_inline(app: &Workbench, specification_id: &str, path: &str, selected: &str) -> String {
    let document = app.read_document(specification_id, path).unwrap();
    let text = document.source.as_str();
    let start = text[..text.find(selected).unwrap()].encode_utf16().count() as u64;
    let end = start + selected.encode_utf16().count() as u64;
    let draft = app
        .start_discussion_draft(
            specification_id,
            &id(),
            path,
            &document.revision,
            Utf16Range::new(start, end),
        )
        .unwrap();
    let saved = app
        .save_draft(&draft.id, draft.revision, "", "About this")
        .unwrap();
    app.submit_message(&saved.id, saved.revision, &id())
        .unwrap()
        .conversation_id
}

#[test]
fn discussion_anchors_lists_every_inline_anchor_and_keeps_a_failed_one() {
    let fixture = ProposalFixture::new_inline();
    let app = fixture.app();
    let specification_id = fixture.specification_id.as_str();
    let readme = fixture.conversation_id.clone();
    let global = app
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(specification_id),
            &id(),
        )
        .unwrap();
    let global = app
        .save_draft(&global.id, global.revision, "", "Whole specification")
        .unwrap();
    app.submit_message(&global.id, global.revision, &id())
        .unwrap();
    let rules = post_inline(&app, specification_id, "rules.yaml", "enabled");

    let anchors = app.discussion_anchors(specification_id).unwrap();
    // Inline discussions only, oldest first, each with the anchor the single read returns.
    assert_eq!(
        anchors
            .iter()
            .map(|item| item.summary.id.as_str())
            .collect::<Vec<_>>(),
        [readme.as_str(), rules.as_str()]
    );
    for item in &anchors {
        let InlineAnchorRead::Read(anchor) = &item.anchor else {
            panic!("every anchor should be readable");
        };
        let single = app
            .read_conversation_anchor(&item.summary.id, None)
            .unwrap()
            .unwrap();
        assert_eq!(anchor.original, single.original);
        assert_eq!(anchor.attachment_version, single.attachment_version);
        assert!(matches!(
            anchor.current,
            DiscussionAttachment::Located(AnchorResolution::Attached(_))
        ));
    }

    // A missing retained source fails only its own discussion.
    let InlineAnchorRead::Read(rules_anchor) = &anchors[1].anchor else {
        unreachable!()
    };
    std::fs::remove_file(
        crate::storage::object_path(
            &fixture.root.join("state"),
            rules_anchor.original.original_revision(),
        )
        .unwrap(),
    )
    .unwrap();
    let anchors = app.discussion_anchors(specification_id).unwrap();
    assert!(matches!(anchors[0].anchor, InlineAnchorRead::Read(_)));
    assert!(matches!(anchors[1].anchor, InlineAnchorRead::Failed(_)));
    assert!(app.discussion_anchors(&id()).is_err());
}

#[test]
fn a_design_discussion_is_reattached_to_a_clicked_element_append_only() {
    use crate::anchors::{ElementPlace, UnattachedReason};
    let fixture = ProposalFixture::new_inline();
    let app = fixture.app();
    let specification_id = fixture.specification_id.as_str();
    let design = fixture.root.join("spec/design.html");
    let original_source = "<main><button class=\"pay\">Pay</button><p>Total</p></main>";
    std::fs::write(&design, original_source).unwrap();
    // Until design requests post element anchors (T2.3), the posted passage's evidence is
    // replaced by an element anchor captured from the same revision.
    let conversation_id = post_inline(&app, specification_id, "design.html", "<button");
    let snapshot = app
        .source_snapshot_with_cancellation(specification_id, "design.html", &Cancellation::new())
        .unwrap();
    let original = SourceAnchor::capture_element(
        &snapshot,
        ElementPlace::Element {
            offset: original_source.find("<button").unwrap() as u64,
            stand_in: None,
            point: None,
        },
    )
    .unwrap();
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE discussion_anchors SET original_evidence=?1, evidence_digest=?2
             WHERE draft_id=(SELECT draft_id FROM conversation_anchors WHERE conversation_id=?3)",
            params![
                original.encode().unwrap(),
                original.evidence_digest(),
                conversation_id
            ],
        )
        .unwrap();

    // The button is gone: the discussion is not attached, and keeps its evidence.
    let changed = "<main><a class=\"link\">Pay</a><p>Total</p></main>";
    std::fs::write(&design, changed).unwrap();
    let anchor = app
        .read_conversation_anchor(&conversation_id, None)
        .unwrap()
        .unwrap();
    assert_eq!(anchor.original, original);
    assert!(matches!(
        anchor.current,
        crate::discussions::DiscussionAttachment::Located(AnchorResolution::Unattached(
            UnattachedReason::RemovedContent
        ))
    ));

    let revision = crate::files::digest(changed.as_bytes());
    let element = |offset: usize| ElementReattachmentRequest {
        expected_anchor_version: 1,
        relative_path: "design.html",
        expected_revision: &revision,
        target: crate::DesignPlaceTarget::Element {
            offset: offset as u64,
            stand_in: None,
        },
    };
    // Only an element, not the whole screen.
    assert!(matches!(
        app.reattach_discussion_to_element(
            &conversation_id,
            &id(),
            ElementReattachmentRequest {
                target: crate::DesignPlaceTarget::Screen,
                ..element(0)
            }
        ),
        Err(WorkbenchError::InvalidInput(_))
    ));
    // A design discussion takes an element, not a source range.
    assert!(matches!(
        app.reattach_discussion(
            &conversation_id,
            &id(),
            ReattachmentRequest {
                expected_anchor_version: 1,
                relative_path: "design.html",
                expected_revision: &revision,
                selection: Utf16Range::new(0, 6),
                kind: AnchorKind::Passage,
            },
        ),
        Err(WorkbenchError::Conflict(_))
    ));
    // Text is not a place.
    assert!(matches!(
        app.reattach_discussion_to_element(&conversation_id, &id(), element(2)),
        Err(WorkbenchError::InvalidInput(_))
    ));

    let request_id = id();
    let link = changed.find("<a").unwrap();
    let reattached = app
        .reattach_discussion_to_element(&conversation_id, &request_id, element(link))
        .unwrap();
    assert_eq!(reattached.original, original);
    assert_eq!(reattached.attachment_version, 2);
    assert!(matches!(
        reattached.current,
        crate::discussions::DiscussionAttachment::Located(AnchorResolution::Attached(_))
    ));
    // Replaying the same request returns it; the same request id with another element conflicts.
    assert_eq!(
        app.reattach_discussion_to_element(&conversation_id, &request_id, element(link))
            .unwrap()
            .attachment_version,
        2
    );
    assert!(matches!(
        app.reattach_discussion_to_element(
            &conversation_id,
            &request_id,
            element(changed.find("<p").unwrap())
        ),
        Err(WorkbenchError::Conflict(_))
    ));
    let events = app.list_reattachments(&conversation_id, 1).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].anchor.selected_source(), "<a class=\"link\">");
    assert_eq!(events[0].anchor.element().unwrap().tag, "a");
}
