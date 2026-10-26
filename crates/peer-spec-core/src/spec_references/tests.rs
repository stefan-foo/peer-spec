//! Reference codec round trips, older-build readability, resolution in the transcript (SCN-362),
//! the agent's capture (SCN-361), the `#` list's ranking and passage references (D19).
use super::*;
use crate::review::test_support::ProposalFixture;

const REQUIREMENTS: &str = "\u{feff}# Requirements\n\n## REQ-012: Retries\n\nHard declines: 05, 14.\n\n\
### Notes\n\nKeep 51 soft.\n\n## REQ-013: Notify\n\nNotify after the last retry.\n";

fn requirement(id: &str) -> SpecReferenceTarget {
    SpecReferenceTarget::Requirement(id.into())
}

fn path(value: &str) -> SpecPath {
    SpecPath::parse(value).unwrap()
}

/// A disposable specification folder with `files`, opened for references.
fn specification(files: &[(&str, &str)]) -> (PathBuf, SpecificationText) {
    let root = crate::test_support::non_repository_temp_dir()
        .join(format!("peer-spec-references-{}", uuid::Uuid::new_v4()));
    for (name, text) in files {
        let file = root.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    let text =
        SpecificationText::open(files::open_root(&root, None).unwrap(), &Cancellation::new())
            .unwrap();
    (root, text)
}

#[test]
fn references_round_trip_with_their_targets_and_ranges_outside_code_and_quotes() {
    let heading = SpecReferenceTarget::Heading {
        path: path("notes/Café plan.md"),
        slug: "plan-ž".into(),
    };
    let file = SpecReferenceTarget::File(path("design (draft).md"));
    let encoded = [
        encode(&requirement("REQ-012"), "#REQ-012"),
        encode(&heading, "#Plan [v2] `x`"),
        encode(&file, "#design (draft).md"),
    ];
    assert_eq!(encoded[0], "[#REQ-012](peer-ref:requirement/REQ-012)");
    assert_eq!(
        encoded[1],
        "[#Plan v2 x](peer-ref:heading/notes/Caf%C3%A9%20plan.md#md-plan-%C5%BE)"
    );
    assert_eq!(
        encoded[2],
        "[#design (draft).md](peer-ref:file/design%20%28draft%29.md)"
    );
    let body = format!(
        "Café 🚀 {} and {} then {}\n\n`{}`\n\n> {}\n\n[#x](peer-ref:requirement/not-an-id) \
         [#y](peer-ref:heading/a.md#h-12) [#z](peer-ref:file/..%2Fout.md) [#w](peer-ref:other/a)",
        encoded[0], encoded[1], encoded[2], encoded[0], encoded[0]
    );
    let references = decode(&body);
    assert_eq!(
        references
            .iter()
            .map(|reference| (&reference.target, reference.words.as_str()))
            .collect::<Vec<_>>(),
        [
            (&requirement("REQ-012"), "#REQ-012"),
            (&heading, "#Plan v2 x"),
            (&file, "#design (draft).md"),
        ]
    );
    for (reference, source) in references.iter().zip(&encoded) {
        assert_eq!(&body[reference.range.clone()], source);
    }
    let located = locate(&body);
    assert_eq!(located[1].kind, SpecReferenceKind::Heading);
    assert_eq!(
        located[0].start_utf16,
        "Café 🚀 ".encode_utf16().count() as u64
    );
    // Words are cut to a bounded length.
    let long = encode(&requirement("REQ-1"), &"a".repeat(200));
    assert_eq!(
        decode(&long)[0].words.chars().count(),
        MAXIMUM_WORDS_CHARACTERS
    );
}

/// An older build, or any rendering without the reference reader, shows the link's words as text.
#[test]
fn without_the_reference_reader_a_reference_reads_as_its_plain_words() {
    let html = crate::reader::render_message(&format!(
        "Check {} please",
        encode(&requirement("REQ-012"), "#REQ-012")
    ));
    assert!(
        html.contains("Check <span>#REQ-012</span> please"),
        "{html}"
    );
    assert!(!html.contains("peer-ref"), "{html}");
}

#[test]
fn requirements_headings_and_files_resolve_to_their_current_text_and_anchor() {
    let (root, text) = specification(&[
        ("requirements.md", REQUIREMENTS),
        (
            "design.md",
            "# Design\n\n## Retries\n\nBack off.\n\n## Retries\n\nAgain.\n",
        ),
        ("diagram.png", "raster"),
    ]);
    let cancellation = Cancellation::new();
    let Resolution::Found {
        path: found,
        anchor,
        text: section,
    } = text.resolve(&requirement("REQ-012"), &cancellation)
    else {
        panic!("REQ-012 resolves");
    };
    assert_eq!(found.as_str(), "requirements.md");
    let section = section.unwrap();
    assert!(section.starts_with("## REQ-012: Retries"), "{section}");
    assert!(
        section.contains("Keep 51 soft."),
        "a subsection belongs to it"
    );
    assert!(!section.contains("REQ-013"), "{section}");
    // The anchor is the slug the reader gives the heading.
    let rendered = crate::reader::render_with_cancellation(
        &files::open_root(&root, None).unwrap(),
        "spec",
        "requirements.md",
        crate::DocumentKind::Markdown,
        &cancellation,
    )
    .unwrap();
    let anchor = anchor.unwrap();
    assert!(
        rendered.html.contains(&format!("id=\"{anchor}\"")),
        "{anchor}"
    );
    // A repeated title is told apart as the reader does.
    let second = SpecReferenceTarget::Heading {
        path: path("design.md"),
        slug: "retries-2".into(),
    };
    assert!(matches!(
        text.resolve(&second, &cancellation),
        Resolution::Found { text: Some(text), .. } if text.contains("Again.")
    ));
    assert!(matches!(
        text.resolve(
            &SpecReferenceTarget::File(path("diagram.png")),
            &cancellation
        ),
        Resolution::Found {
            text: None,
            anchor: None,
            ..
        }
    ));
    for gone in [
        requirement("REQ-099"),
        SpecReferenceTarget::Heading {
            path: path("design.md"),
            slug: "gone".into(),
        },
        SpecReferenceTarget::File(path("gone.md")),
    ] {
        assert_eq!(text.resolve(&gone, &cancellation), Resolution::Missing);
    }
}

/// SCN-362: a reference whose requirement was deleted shows as missing, never re-pointed; the
/// transcript reads the specification the discussion belongs to.
#[test]
fn the_transcript_shows_a_found_reference_as_a_link_and_a_deleted_one_as_missing() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    std::fs::write(fixture.root.join("spec/requirements.md"), REQUIREMENTS).unwrap();
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let body = format!(
        "Check {} and `{}`",
        encode(&requirement("REQ-012"), "#REQ-012"),
        encode(&requirement("REQ-012"), "#REQ-012")
    );
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, &body)
        .unwrap();
    let posted = app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let html = |app: &Workbench| {
        app.message_page(&fixture.conversation_id, 0)
            .unwrap()
            .messages
            .into_iter()
            .find(|message| message.id == posted.message_id)
            .unwrap()
            .html
    };
    let found = html(&app);
    assert!(
        found.contains(
            "<a class=\"peer-ref\" data-ps-doc=\"requirements.md\" data-ps-doc-fragment=\"md-"
        ) && found.contains("\">#REQ-012</a>"),
        "{found}"
    );
    assert!(
        found.contains("<code>"),
        "a reference in code stays code: {found}"
    );
    std::fs::write(
        fixture.root.join("spec/requirements.md"),
        "# Requirements\n\n## REQ-013: Notify\n",
    )
    .unwrap();
    let missing = html(&app);
    assert!(
        missing.contains(
            "<span class=\"peer-ref is-missing\" title=\"This is no longer in the specification\">#REQ-012</span>"
        ),
        "{missing}"
    );
    assert!(!missing.contains("data-ps-doc"), "{missing}");
}

/// SCN-361: the agent receives each referenced target's text, bounded by the capture limits.
#[test]
fn the_capture_carries_referenced_text_within_its_limits() {
    let big = "x".repeat(MAXIMUM_CAPTURED_TEXT_BYTES);
    let (_root, text) = specification(&[("requirements.md", REQUIREMENTS), ("big.md", &big)]);
    let cancellation = Cancellation::new();
    let body = format!(
        "{} {} {} {}",
        encode(&requirement("REQ-012"), "#REQ-012"),
        encode(&requirement("REQ-012"), "#again"),
        encode(&requirement("REQ-099"), "#REQ-099"),
        encode(&SpecReferenceTarget::File(path("big.md")), "#big.md"),
    );
    let captured = capture(&body, Some(&text), &cancellation).unwrap();
    assert_eq!(captured.len(), 3, "a repeated target is sent once");
    let CapturedReferenceStatus::Found {
        text: Some(section),
        truncated: false,
        path,
        ..
    } = &captured[0].status
    else {
        panic!("{:?}", captured[0]);
    };
    assert_eq!(path, "requirements.md");
    assert!(section.contains("Hard declines: 05, 14."));
    assert_eq!(captured[1].status, CapturedReferenceStatus::Missing);
    let CapturedReferenceStatus::Found {
        text: Some(cut),
        truncated: true,
        ..
    } = &captured[2].status
    else {
        panic!("{:?}", captured[2]);
    };
    assert_eq!(section.len() + cut.len(), MAXIMUM_CAPTURED_TEXT_BYTES);
    // Beyond the count limit references are recorded as omitted, not resolved.
    let many: String = (0..MAXIMUM_CAPTURED_REFERENCES + 2)
        .map(|index| encode(&requirement(&format!("REQ-{}", 100 + index)), "#r"))
        .collect::<Vec<_>>()
        .join(" ");
    let captured = capture(&many, Some(&text), &cancellation).unwrap();
    assert_eq!(captured.len(), MAXIMUM_CAPTURED_REFERENCES + 2);
    assert!(
        captured[MAXIMUM_CAPTURED_REFERENCES..]
            .iter()
            .all(|reference| reference.status == CapturedReferenceStatus::Omitted)
    );
    // Without a specification (a project discussion) every reference is missing.
    assert_eq!(
        capture(&body, None, &cancellation).unwrap()[0].status,
        CapturedReferenceStatus::Missing
    );
}

#[test]
fn the_list_offers_requirements_headings_and_files_and_ranks_what_was_typed() {
    let (_root, text) = specification(&[
        ("requirements.md", REQUIREMENTS),
        (
            "usage.md",
            "# Usage\n\n## REQ-012 again\n\n## Retry policy\n",
        ),
    ]);
    let candidates = text.candidates(&Cancellation::new()).unwrap();
    let requirements: Vec<_> = candidates
        .iter()
        .filter(|candidate| candidate.kind == SpecReferenceKind::Requirement)
        .map(|candidate| {
            (
                candidate.label.as_str(),
                candidate.title.as_str(),
                candidate.path.as_str(),
            )
        })
        .collect();
    // The first heading with an ID is the requirement; a later one is not offered again.
    assert_eq!(
        requirements,
        [
            ("#REQ-012", "Retries", "requirements.md"),
            ("#REQ-013", "Notify", "requirements.md")
        ]
    );
    assert!(candidates.iter().any(
        |candidate| candidate.kind == SpecReferenceKind::File && candidate.label == "#usage.md"
    ));
    let typed: Vec<_> = rank(&candidates, "REQ-0")
        .into_iter()
        .map(|candidate| candidate.label.as_str())
        .collect();
    assert_eq!(typed, ["#REQ-012", "#REQ-013"]);
    let retry: Vec<_> = rank(&candidates, "#retry")
        .into_iter()
        .map(|candidate| candidate.name.as_str())
        .collect();
    assert_eq!(retry[0], "Retry policy");
    // Each candidate's source decodes to the target it names, with its label as words.
    for candidate in &candidates {
        let decoded = decode(&candidate.source);
        assert_eq!(decoded.len(), 1, "{}", candidate.source);
        assert_eq!(decoded[0].words, candidate.label);
        assert_eq!(decoded[0].target.kind(), candidate.kind);
    }
    assert_eq!(
        rank(&candidates, "")[0].kind,
        SpecReferenceKind::Requirement
    );
}

const DESIGN: &str = "# Design\n\n## Retries\n\nRetries: the retries stop on a hard failure after three attempts.\n\n\
## Notify\n\nAs before: the retries stop on a hard failure after three attempts.\n";
const QUOTE: &str = "the retries stop on a hard failure after three attempts";

fn passage(quote: &str, before: &str, after: &str) -> SpecReferenceTarget {
    SpecReferenceTarget::Passage {
        path: path("design.md"),
        quote: quote.into(),
        before: before.into(),
        after: after.into(),
    }
}

/// D19: a passage reference is a self-contained link an older build shows as its words; a link
/// with a missing part or an oversized quote or context is ordinary text.
#[test]
fn a_passage_reference_round_trips_and_reads_as_its_words_elsewhere() {
    let quoted = passage("a [b](c) & d=e?\nf", "As before: ", ".\n");
    let body = format!("See {} now", encode(&quoted, "#a b c d…"));
    let decoded = decode(&body);
    assert_eq!(decoded.len(), 1, "{body}");
    assert_eq!(decoded[0].target, quoted);
    assert_eq!(decoded[0].words, "#a b c d…");
    let located = locate(&body);
    assert_eq!(located[0].kind, SpecReferenceKind::Passage);
    assert_eq!(located[0].passage.as_deref(), Some("a [b](c) & d=e?\nf"));
    let html = crate::reader::render_message(&body);
    assert!(html.contains("<span>#a b c d…</span>"), "{html}");
    for invalid in [
        "peer-ref:passage/design.md?text=&before=&after=".to_owned(),
        "peer-ref:passage/design.md?text=x&after=".to_owned(),
        "peer-ref:passage/design.md?text=x&before=&after=&more=".to_owned(),
        format!(
            "peer-ref:passage/design.md?text=x&before={}&after=",
            "y".repeat(PASSAGE_CONTEXT_BYTES + 1)
        ),
        format!(
            "peer-ref:passage/design.md?text={}&before=&after=",
            "y".repeat(MAXIMUM_PASSAGE_BYTES + 1)
        ),
    ] {
        assert_eq!(target(&invalid), None, "{invalid}");
    }
    assert_eq!(passage_label(QUOTE), "#the retries stop on a…");
    assert_eq!(passage_label("**Hard** declines"), "#Hard declines");
    assert_eq!(passage_label("---"), "#passage");
}

/// D19: a passage is found while its text exists, at the occurrence its context still matches,
/// and opens at the heading that holds it; it is missing once the text is gone. The agent receives
/// the quoted text.
#[test]
fn a_passage_is_found_while_its_text_exists_and_missing_once_it_is_gone() {
    let (_root, text) = specification(&[("design.md", DESIGN)]);
    let cancellation = Cancellation::new();
    let second = passage(QUOTE, "As before: ", ".\n");
    assert_eq!(
        text.resolve(&second, &cancellation),
        Resolution::Found {
            path: path("design.md"),
            anchor: Some("md-notify".into()),
            text: Some(Rc::from(QUOTE)),
        }
    );
    // Context that no longer matches falls back to the first occurrence.
    assert!(matches!(
        text.resolve(&passage(QUOTE, "changed ", ""), &cancellation),
        Resolution::Found { anchor: Some(anchor), .. } if anchor == "md-retries"
    ));
    let captured = capture(&encode(&second, "#the retries"), Some(&text), &cancellation).unwrap();
    assert!(matches!(
        &captured[0].status,
        CapturedReferenceStatus::Found { text: Some(quote), truncated: false, .. } if quote == QUOTE
    ));
    let (_root, edited) = specification(&[("design.md", "# Design\n\nRetries continue.\n")]);
    assert_eq!(edited.resolve(&second, &cancellation), Resolution::Missing);
    let gone = SpecReferenceTarget::Passage {
        path: path("gone.md"),
        quote: QUOTE.into(),
        before: String::new(),
        after: String::new(),
    };
    assert_eq!(text.resolve(&gone, &cancellation), Resolution::Missing);
}

/// A design (`.html`) is a text file elsewhere but never a specification reference target: a file
/// reference finds it without text and a passage in it is missing.
#[test]
fn a_design_file_is_found_without_text_and_holds_no_passage() {
    let (_root, text) =
        specification(&[("mockup.html", "<p>Back off after three attempts.</p>\n")]);
    let cancellation = Cancellation::new();
    assert!(matches!(
        text.resolve(
            &SpecReferenceTarget::File(path("mockup.html")),
            &cancellation
        ),
        Resolution::Found {
            text: None,
            anchor: None,
            ..
        }
    ));
    let quote = SpecReferenceTarget::Passage {
        path: path("mockup.html"),
        quote: "Back off".into(),
        before: String::new(),
        after: String::new(),
    };
    assert_eq!(text.resolve(&quote, &cancellation), Resolution::Missing);
}

/// D19: Reference in message writes the reference to the selection the reader showed, with its
/// surrounding source, and refuses a document that changed since; the transcript's chip has the
/// whole passage as its tooltip.
#[test]
fn reference_in_message_references_the_shown_selection() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    std::fs::write(fixture.root.join("spec/design.md"), DESIGN).unwrap();
    let shown = app
        .read_document(&fixture.specification_id, "design.md")
        .unwrap();
    let start = DESIGN.find(QUOTE).unwrap();
    let selection = crate::anchors::Utf16Range::new(start as u64, (start + QUOTE.len()) as u64);
    let candidate = app
        .passage_reference(
            &fixture.specification_id,
            "design.md",
            &shown.revision,
            selection,
            &Cancellation::new(),
        )
        .unwrap();
    assert_eq!(candidate.kind, SpecReferenceKind::Passage);
    assert_eq!(candidate.label, "#the retries stop on a…");
    assert_eq!(candidate.title, QUOTE);
    let decoded = decode(&candidate.source);
    let SpecReferenceTarget::Passage { before, after, .. } = &decoded[0].target else {
        panic!("{}", candidate.source);
    };
    assert_eq!(
        before,
        &DESIGN[start.saturating_sub(PASSAGE_CONTEXT_BYTES)..start]
    );
    let end = start + QUOTE.len();
    assert_eq!(after, &DESIGN[end..end + PASSAGE_CONTEXT_BYTES]);
    assert!(matches!(
        app.passage_reference(
            &fixture.specification_id,
            "design.md",
            &"0".repeat(64),
            selection,
            &Cancellation::new(),
        ),
        Err(WorkbenchError::Conflict(_))
    ));
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, &candidate.source)
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let chip = format!(
        "data-ps-doc=\"design.md\" data-ps-doc-fragment=\"md-retries\" title=\"{QUOTE}\">#the retries stop on a…</a>"
    );
    let page = app.message_page(&fixture.conversation_id, 0).unwrap();
    assert!(
        page.messages
            .iter()
            .any(|message| message.html.contains(&chip)),
        "{:?}",
        page.messages
            .iter()
            .map(|message| &message.html)
            .collect::<Vec<_>>()
    );
}
