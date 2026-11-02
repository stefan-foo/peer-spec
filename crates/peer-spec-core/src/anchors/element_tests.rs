//! Element anchors: capture, landmarks, digest and relocation across design revisions.
use super::*;
use crate::anchors::{AnchorResolution, AttachmentBasis, SourceSnapshot, revision_digest};

fn snapshot(source: &str) -> SourceSnapshot {
    SourceSnapshot::verified(
        "design.html",
        &revision_digest(source.as_bytes()),
        source.as_bytes(),
        "7:11".into(),
    )
    .unwrap()
}

/// An element anchor on the `occurrence`-th start tag beginning with `tag_start`.
fn capture(source: &str, tag_start: &str, occurrence: usize) -> SourceAnchor {
    let offset = source.match_indices(tag_start).nth(occurrence).unwrap().0;
    SourceAnchor::capture_element(
        &snapshot(source),
        ElementPlace::Element {
            offset: offset as u64,
            stand_in: None,
            point: None,
        },
    )
    .unwrap()
}

fn resolve(anchor: &SourceAnchor, old: &str, new: &str) -> AnchorResolution {
    anchor.resolve_current(&snapshot(new), Some(old.as_bytes()))
}

/// The source of the start tag a resolution attached to.
fn attached<'a>(resolution: &AnchorResolution, source: &'a str) -> &'a str {
    let AnchorResolution::Attached(attachment) = resolution else {
        panic!("expected an attachment, got {resolution:?}");
    };
    let range = attachment.range();
    &source[range.start() as usize..range.end() as usize]
}

#[test]
fn captures_the_start_tag_with_source_landmarks_and_resolves_in_the_same_revision() {
    let source = "<!doctype html>\n<html><body>\n<main id=\"app\" class=\"page wide\">\n\
        <button id=\"pay\" class=\"m-pay primary m-pay\" data-x=1>\n  Pay   <b>now</b>\n\
        <!-- not shown --><script>var hidden = 1;</script>&amp; go</button>\n</main></body></html>";
    let anchor = capture(source, "<button", 0);

    assert_eq!(anchor.kind(), AnchorKind::Element);
    assert_eq!(
        anchor.selected_source(),
        "<button id=\"pay\" class=\"m-pay primary m-pay\" data-x=1>"
    );
    let landmarks = anchor.element().unwrap();
    assert_eq!(landmarks.scope, ElementScope::Element);
    assert_eq!(landmarks.tag, "button");
    assert_eq!(landmarks.id.as_deref(), Some("pay"));
    assert_eq!(landmarks.classes, ["m-pay", "primary"]);
    assert_eq!(landmarks.path, ["html", "body", "main#app.page.wide"]);
    assert_eq!(landmarks.text_excerpt, "Pay now &amp; go");
    assert_eq!(landmarks.stand_in, None);
    assert_eq!(landmarks.region, None);

    let resolution = anchor.resolve(&snapshot(source));
    let AnchorResolution::Attached(attachment) = &resolution else {
        panic!("the same revision attaches");
    };
    assert_eq!(attachment.basis(), AttachmentBasis::SameRevision);
    assert_eq!(attached(&resolution, source), anchor.selected_source());
}

#[test]
fn refuses_places_that_are_not_start_tags_and_invalid_interface_values() {
    let source = "<p class=\"a\">Text</p><!-- <p class=\"b\"> -->";
    let place = |offset: usize| ElementPlace::Element {
        offset: offset as u64,
        stand_in: None,
        point: None,
    };
    for offset in [
        1,
        source.find("Text").unwrap(),
        source.find("<!--").unwrap() + 5,
        999,
    ] {
        assert_eq!(
            SourceAnchor::capture_element(&snapshot(source), place(offset)),
            Err(AnchorError::NotAStartTag)
        );
    }
    assert_eq!(
        SourceAnchor::capture(
            &snapshot(source),
            Utf8Range::new(0, 13),
            AnchorKind::Element
        ),
        Err(AnchorError::ElementPlaceRequired)
    );
    assert_eq!(
        SourceAnchor::capture_element(
            &snapshot("only text"),
            ElementPlace::WholeDesign { region: None }
        ),
        Err(AnchorError::NoElement)
    );
    let region = Region {
        x: 0.0,
        y: 0.0,
        width: f64::NAN,
        height: 10.0,
        viewport_width: 393,
        viewport_height: 852,
    };
    assert_eq!(
        SourceAnchor::capture_element(
            &snapshot(source),
            ElementPlace::WholeDesign {
                region: Some(region)
            }
        ),
        Err(AnchorError::InvalidRegion)
    );
    let stand_in = StandIn {
        reason: StandInReason::ScriptMade,
        path: vec!["div".into(); ELEMENT_PATH_LIMIT + 1],
        text_excerpt: String::new(),
    };
    assert_eq!(
        SourceAnchor::capture_element(
            &snapshot(source),
            ElementPlace::Element {
                offset: 0,
                stand_in: Some(stand_in),
                point: None,
            }
        ),
        Err(AnchorError::StandInTooLarge)
    );
    let long_step = StandIn {
        reason: StandInReason::ScriptMade,
        path: vec!["d".repeat(STAND_IN_STEP_BYTES + 1)],
        text_excerpt: String::new(),
    };
    assert_eq!(
        SourceAnchor::capture_element(
            &snapshot(source),
            ElementPlace::Element {
                offset: 0,
                stand_in: Some(long_step),
                point: None,
            }
        ),
        Err(AnchorError::StandInTooLarge)
    );
}

#[test]
fn follows_a_moved_element_by_its_exact_start_tag() {
    let old = "<main>\n<p>Intro</p>\n<button class=\"m-pay\">Pay</button>\n<p>Outro</p>\n</main>";
    let new =
        "<main>\n<button class=\"m-pay\">Pay</button>\n<p>Intro</p>\n<p>Outro changed</p>\n</main>";
    let anchor = capture(old, "<button", 0);

    let resolution = resolve(&anchor, old, new);
    assert_eq!(attached(&resolution, new), "<button class=\"m-pay\">");
    let AnchorResolution::Attached(attachment) = resolution else {
        unreachable!()
    };
    assert_eq!(attachment.basis(), AttachmentBasis::UniqueChangedRevision);
    assert_eq!(
        attachment.range().start() as usize,
        new.find("<button").unwrap()
    );
}

#[test]
fn disambiguates_repeated_identical_tags_by_their_context() {
    let item = "<li class=\"item\">Same</li>\n";
    let old = format!("<ul>\n{item}{item}{item}</ul>\n");
    let new = format!("<h1>Title</h1>\n<ul>\n{item}{item}{item}</ul>\n<p>Added</p>\n");
    let anchor = capture(&old, "<li", 1);

    let resolution = resolve(&anchor, &old, &new);
    let AnchorResolution::Attached(attachment) = resolution else {
        panic!("the context singles out the second item");
    };
    let second = new.match_indices("<li").nth(1).unwrap().0;
    assert_eq!(attachment.range().start() as usize, second);
}

#[test]
fn relocates_by_landmarks_when_the_start_tag_changed() {
    // Same tag and id.
    let old = "<div><button id=\"pay\" class=\"a\">Pay</button><button>Back</button></div>";
    let new = "<div><button class=\"b\" id=\"pay\">Pay now</button><button>Back</button></div>";
    let resolution = resolve(&capture(old, "<button", 0), old, new);
    assert_eq!(
        attached(&resolution, new),
        "<button class=\"b\" id=\"pay\">"
    );

    // Same tag, class set and text.
    let old = "<div><p class=\"x y\">Hello</p><p class=\"x\">Hello</p></div>";
    let new = "<div><p class=\"x\">Hello</p><p class=\"y x\" title=\"t\">Hello</p></div>";
    let resolution = resolve(&capture(old, "<p", 0), old, new);
    assert_eq!(attached(&resolution, new), "<p class=\"y x\" title=\"t\">");

    // Class renamed: same path and text.
    let old = "<main class=\"page\"><button class=\"a\">Pay</button><button class=\"x\">Back</button></main>";
    let new = "<main class=\"page\"><button class=\"b\">Pay</button><button class=\"x\">Back</button></main>";
    let resolution = resolve(&capture(old, "<button", 0), old, new);
    assert_eq!(attached(&resolution, new), "<button class=\"b\">");
}

#[test]
fn a_quote_left_in_a_comment_is_not_the_element() {
    let old = "<section><p class=\"a\">Text</p></section>";
    let new = "<section><!-- <p class=\"a\"> --><p class=\"b\">Text</p></section>";
    let resolution = resolve(&capture(old, "<p", 0), old, new);
    assert_eq!(attached(&resolution, new), "<p class=\"b\">");
}

#[test]
fn equal_candidates_and_deleted_elements_are_unattached() {
    let old = "<section><p class=\"n\">Hi</p></section>";
    let anchor = capture(old, "<p", 0);

    let doubled = "<section><p class=\"m\">Hi</p><p class=\"m\">Hi</p></section>";
    assert_eq!(
        resolve(&anchor, old, doubled),
        AnchorResolution::Unattached(UnattachedReason::DuplicateMatch { occurrences: 2 })
    );
    let deleted = "<section><span>Hi</span></section>";
    assert_eq!(
        resolve(&anchor, old, deleted),
        AnchorResolution::Unattached(UnattachedReason::RemovedContent)
    );
}

#[test]
fn a_deleted_element_does_not_reattach_to_a_look_alike() {
    let old = "<div><img class=\"avatar\"><img class=\"avatar\"></div>";
    let new = "<div><img class=\"avatar\"></div>";
    assert!(matches!(
        resolve(&capture(old, "<img", 0), old, new),
        AnchorResolution::Unattached(_)
    ));

    let old = "<ul>\n<li><img class=\"avatar\" src=\"a.png\"></li>\n<li><img class=\"avatar\" src=\"b.png\"></li>\n</ul>";
    let new = "<ul>\n<li></li>\n<li><img class=\"avatar\" src=\"b.png\"></li>\n</ul>";
    let anchor = capture(old, "<img", 0);
    assert_eq!(
        resolve(&anchor, old, new),
        AnchorResolution::Unattached(UnattachedReason::DuplicateMatch { occurrences: 2 })
    );
    // The surviving image still follows its own exact start tag.
    let survivor = capture(old, "<img", 1);
    assert_eq!(
        attached(&resolve(&survivor, old, new), new),
        "<img class=\"avatar\" src=\"b.png\">"
    );
}

#[test]
fn text_excerpts_skip_comments_as_the_tokenizer_ends_them() {
    let source = "<p>One<!-- a --!> Two<!--> Three<?pi> Four</b> Five</p>";
    let anchor = capture(source, "<p", 0);
    assert_eq!(
        anchor.element().unwrap().text_excerpt,
        "One Two Three Four Five"
    );
}

#[test]
fn whole_design_follows_the_first_start_tag_and_keeps_its_region() {
    let old = "<!doctype html>\n<html lang=\"en\"><body><p>One</p></body></html>";
    let new = "<!doctype html>\n<!-- edited -->\n<html lang=\"de\" class=\"dark\"><body><p>Eins</p></body></html>";
    let region = Region {
        x: 12.5,
        y: 40.0,
        width: 200.0,
        height: 120.25,
        viewport_width: 393,
        viewport_height: 852,
    };
    let anchor = SourceAnchor::capture_element(
        &snapshot(old),
        ElementPlace::WholeDesign {
            region: Some(region),
        },
    )
    .unwrap();
    assert_eq!(anchor.selected_source(), "<html lang=\"en\">");
    let landmarks = anchor.element().unwrap();
    assert_eq!(landmarks.scope, ElementScope::WholeDesign);
    assert_eq!(landmarks.text_excerpt, "One");

    let resolution = resolve(&anchor, old, new);
    assert_eq!(
        attached(&resolution, new),
        "<html lang=\"de\" class=\"dark\">"
    );
    assert_eq!(anchor.element().unwrap().region, Some(region));
    assert_eq!(
        resolve(&anchor, old, "no markup left"),
        AnchorResolution::Unattached(UnattachedReason::RemovedContent)
    );
}

#[test]
fn element_evidence_is_digested_and_checked_on_decode() {
    let source = "<main><button id=\"pay\">Pay</button></main>";
    let anchor = capture(source, "<button", 0);
    let encoded = anchor.encode().unwrap();
    let digest = anchor.evidence_digest();
    assert_eq!(
        SourceAnchor::decode(&encoded, &digest, source.as_bytes()).unwrap(),
        anchor
    );

    // Landmarks are part of the digest: a changed excerpt with its digest recomputed is still
    // refused because it no longer matches the source.
    let mut forged = anchor.clone();
    forged.element.as_mut().unwrap().text_excerpt = "Refund".into();
    assert_ne!(forged.evidence_digest(), digest);
    assert!(SourceAnchor::decode(&forged.encode().unwrap(), &digest, source.as_bytes()).is_err());
    assert!(
        SourceAnchor::decode(
            &forged.encode().unwrap(),
            &forged.evidence_digest(),
            source.as_bytes()
        )
        .is_err()
    );

    // A whole-design anchor keeps its region through the store.
    let region = Region {
        x: 1.0,
        y: 2.0,
        width: 3.0,
        height: 4.0,
        viewport_width: 5,
        viewport_height: 6,
    };
    let whole = SourceAnchor::capture_element(
        &snapshot(source),
        ElementPlace::WholeDesign {
            region: Some(region),
        },
    )
    .unwrap();
    let decoded = SourceAnchor::decode(
        &whole.encode().unwrap(),
        &whole.evidence_digest(),
        source.as_bytes(),
    )
    .unwrap();
    assert_eq!(decoded.element().unwrap().region, Some(region));
    assert_ne!(whole.evidence_digest(), {
        let mut moved = whole.clone();
        moved.element.as_mut().unwrap().region.as_mut().unwrap().x = 1.5;
        moved.evidence_digest()
    });
}

#[test]
fn element_anchors_have_a_pinned_wire_shape_and_passages_keep_theirs() {
    let source = "<p class=\"a\">Hi</p>";
    let anchor = SourceAnchor::capture_element(
        &snapshot(source),
        ElementPlace::Element {
            offset: 0,
            stand_in: Some(StandIn {
                reason: StandInReason::ScriptMade,
                path: vec!["p.a".into(), "span".into()],
                text_excerpt: "Made".into(),
            }),
            point: None,
        },
    )
    .unwrap();
    let encoded = serde_json::to_value(&anchor).unwrap();
    assert_eq!(encoded["kind"], serde_json::json!("Element"));
    assert_eq!(
        encoded["element"],
        serde_json::json!({
            "scope": "Element",
            "tag": "p",
            "id": null,
            "classes": ["a"],
            "path": [],
            "text_excerpt": "Hi",
            "stand_in": {"reason": "ScriptMade", "path": ["p.a", "span"], "text_excerpt": "Made"},
            "region": null,
            "point": null
        })
    );
    assert_eq!(
        serde_json::from_value::<SourceAnchor>(encoded).unwrap(),
        anchor
    );

    let passage = SourceAnchor::capture(
        &snapshot(source),
        Utf8Range::new(13, 15),
        AnchorKind::Passage,
    )
    .unwrap();
    let encoded = serde_json::to_value(&passage).unwrap();
    assert_eq!(encoded["element"], serde_json::Value::Null);
    // Anchors stored before element anchors existed have no `element` field.
    let mut stored = encoded;
    stored.as_object_mut().unwrap().remove("element");
    assert_eq!(
        serde_json::from_value::<SourceAnchor>(stored).unwrap(),
        passage
    );
    assert_eq!(passage.element(), None);
}

#[test]
fn text_excerpts_collapse_whitespace_and_stop_at_their_limit() {
    let long = "word ".repeat(100);
    let source = format!("<div>\n  {long}<style>p{{}}</style></div>");
    let anchor = capture(&source, "<div", 0);
    let excerpt = &anchor.element().unwrap().text_excerpt;
    assert_eq!(excerpt.chars().count(), ELEMENT_TEXT_EXCERPT_CHARS);
    assert!(excerpt.starts_with("word word"));
    assert!(!excerpt.contains("  "));

    // Void and unclosed elements have no text of their own.
    let source = "<ul><li>One<li>Two</ul><img src=x>";
    assert_eq!(
        capture(source, "<li", 0).element().unwrap().text_excerpt,
        ""
    );
    assert_eq!(
        capture(source, "<img", 0).element().unwrap().text_excerpt,
        ""
    );
}
