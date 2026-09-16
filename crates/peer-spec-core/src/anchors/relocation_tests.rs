//! Regression cases for source correspondence, including ambiguous duplicates.
use super::*;

fn resolve(old: &str, new: &str, quote: &str, occurrence: usize) -> AnchorResolution {
    let old_snapshot = SourceSnapshot::verified(
        "spec.md",
        &revision_digest(old.as_bytes()),
        old.as_bytes(),
        "original".into(),
    )
    .unwrap();
    let start = old.match_indices(quote).nth(occurrence).unwrap().0;
    let anchor = SourceAnchor::capture(
        &old_snapshot,
        Utf8Range::new(start as u64, (start + quote.len()) as u64),
        AnchorKind::Passage,
    )
    .unwrap();
    let new_snapshot = SourceSnapshot::verified(
        "spec.md",
        &revision_digest(new.as_bytes()),
        new.as_bytes(),
        "atomic-save".into(),
    )
    .unwrap();
    anchor.resolve_current(&new_snapshot, Some(old.as_bytes()))
}

#[test]
fn keeps_exact_passages_across_nearby_edits_moves_and_atomic_saves() {
    let old = "# Heading\n\nA 🚀 selected passage.\n\nAfter.\n";
    let quote = "A 🚀 selected passage.";
    for new in [
        "# Heading\n\nA 🚀 selected passage.\n\nAfter changed.\n",
        "New introduction.\n# Heading\n\nA 🚀 selected passage.\n\nAfter.\n",
        "A 🚀 selected passage.\n\nAfter.\n",
        "# Heading\n\nAfter.\n\nA 🚀 selected passage.\n",
        "# Heading\n\nBefore.A 🚀 selected passage.Appended\n",
        "# Heading\r\n\r\nA 🚀 selected passage.\r\n\r\nAfter.\r\n",
    ] {
        let AnchorResolution::Attached(attachment) = resolve(old, new, quote, 0) else {
            panic!("lost passage in {new:?}");
        };
        let start = new.find(quote).unwrap();
        assert_eq!(
            attachment.range(),
            Utf8Range::new(start as u64, (start + quote.len()) as u64)
        );
        assert_eq!(attachment.revision(), revision_digest(new.as_bytes()));
    }
}

#[test]
fn diff_distinguishes_repeated_quotes_after_surrounding_context_changes() {
    let old = "# A\nselected\n# B\nselected\nfooter old\n";
    let new = "intro\n# A\nselected\n# B\nselected\nfooter new\n";
    for occurrence in 0..2 {
        let AnchorResolution::Attached(attachment) = resolve(old, new, "selected", occurrence)
        else {
            panic!("unique unchanged section should locate duplicate quote");
        };
        assert_eq!(
            attachment.range().start(),
            new.match_indices("selected").nth(occurrence).unwrap().0 as u64
        );
    }
}

#[test]
fn refuses_indistinguishable_duplicates_and_deleted_original_occurrence() {
    assert!(matches!(
        resolve(
            "before selected after",
            "before selected after before selected after",
            "selected",
            0
        ),
        AnchorResolution::Unattached(UnattachedReason::DuplicateMatch { .. })
    ));
    for occurrence in 0..2 {
        assert!(matches!(
            resolve("A\nQ\nX\nQ\nB\n", "A\nQ\nB\n", "Q", occurrence),
            AnchorResolution::Unattached(_)
        ));
    }
    assert!(matches!(
        resolve(
            "# A\nselected\n# B\nselected\n",
            "# A\nselected\n",
            "selected",
            1
        ),
        AnchorResolution::Unattached(_)
    ));
    assert!(matches!(
        resolve(
            "before selected after",
            "before rewritten after",
            "selected",
            0
        ),
        AnchorResolution::Unattached(UnattachedReason::RemovedContent)
    ));
    assert!(matches!(
        resolve("aaa", "aaaa", "aa", 0),
        AnchorResolution::Unattached(_)
    ));
}

#[test]
fn repetitive_input_exhausts_candidate_budget_without_guessing() {
    assert!(matches!(
        resolve("selected", &"selected\n".repeat(10_000), "selected", 0),
        AnchorResolution::Unattached(UnattachedReason::RelocationLimit)
    ));
}

#[test]
fn whole_diagram_must_still_be_a_complete_rendered_diagram() {
    let diagram = "```mermaid\ngraph TD\nA-->B\n```";
    let old = SourceSnapshot::verified(
        "spec.md",
        &revision_digest(diagram.as_bytes()),
        diagram.as_bytes(),
        "file".into(),
    )
    .unwrap();
    let anchor = SourceAnchor::capture(
        &old,
        Utf8Range::new(0, diagram.len() as u64),
        AnchorKind::WholeDiagram,
    )
    .unwrap();
    for (text, attaches) in [
        (format!("# New heading\n\n{diagram}\nNew footer"), true),
        (format!("````text\n{diagram}\n````\n"), false),
    ] {
        let current = SourceSnapshot::verified(
            "spec.md",
            &revision_digest(text.as_bytes()),
            text.as_bytes(),
            "replaced".into(),
        )
        .unwrap();
        assert_eq!(
            matches!(
                anchor.resolve_current(&current, Some(diagram.as_bytes())),
                AnchorResolution::Attached(_)
            ),
            attaches
        );
    }
}
