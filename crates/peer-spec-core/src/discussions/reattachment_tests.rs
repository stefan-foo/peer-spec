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
