//! Memory held by live inline composers that were opened and left without typing.
use crate::anchors::Utf16Range;
use crate::review::test_support::ProposalFixture;
use std::collections::HashSet;

/// The desktop opens every comment target with a new draft identity and has no discard, so each
/// abandoned empty composer stays live; together they must keep one copy of the document.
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
    let mut copies = HashSet::new();
    let mut retained = 0;
    for id in &ids {
        let source = &state.transient_drafts[id].inline.as_ref().unwrap().source;
        assert_eq!(&source[..], document.source.as_bytes());
        if copies.insert(source.as_ptr()) {
            retained += source.len();
        }
    }
    println!(
        "{STARTS} abandoned composers on a {} byte document retain {retained} source bytes",
        document.source.len()
    );
    assert_eq!(copies.len(), 1, "one shared copy per document revision");
    assert_eq!(retained, document.source.len());
}
