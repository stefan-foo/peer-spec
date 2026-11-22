//! Memory held by live inline composers that were opened and left without typing.
use crate::anchors::Utf16Range;
use crate::review::test_support::ProposalFixture;

/// Opening successive empty inline anchors replaces the previous inline composer. Only the
/// current anchor retains the document, including when a large source is repeatedly selected.
#[test]
fn abandoned_inline_composers_share_one_copy_of_the_document() {
    const STARTS: usize = 40;
    let fixture = ProposalFixture::new();
    let line = "A paragraph of the specification under review.\n";
    std::fs::write(
        fixture.root.join("spec/README.md"),
        line.repeat(256 * 1024 / line.len()),
    )
    .unwrap();
    let app = fixture.app();
    let document = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let ids: Vec<String> = (0..STARTS)
        .map(|_| {
            app.start_discussion_draft(
                &fixture.specification_id,
                &uuid::Uuid::new_v4().to_string(),
                "README.md",
                &document.revision,
                Utf16Range::new(2, 10),
            )
            .unwrap()
            .id
        })
        .collect();

    let state = app.writer().unwrap();
    let held: Vec<_> = ids
        .iter()
        .filter_map(|id| state.transient_drafts.get(id))
        .collect();
    assert_eq!(held.len(), 1);
    assert_eq!(&held[0].draft.id, ids.last().unwrap());
    assert_eq!(
        held[0].inline.as_ref().unwrap().source.as_ref(),
        document.source.as_bytes()
    );
}
