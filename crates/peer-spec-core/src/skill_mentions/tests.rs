//! Codec round trips and ranking parity with `SkillCompletionController.filtered` (the checks of
//! `ConversationSessionDriver.swift`, `NATIVE_SKILL_COMPLETION`), without a provider or a filesystem.
use super::*;

fn skill(name: &str, description: &str, path: &str, origin: &str, is_project: bool) -> AgentSkill {
    AgentSkill {
        name: name.into(),
        description: description.into(),
        path: path.into(),
        origin: origin.into(),
        is_project,
        mention: String::new(),
    }
}

fn paths<'a>(ranked: &[&'a AgentSkill]) -> Vec<&'a str> {
    ranked.iter().map(|skill| skill.path.as_str()).collect()
}

#[test]
fn encoded_mentions_round_trip_exact_paths_and_ranges() {
    let a = crate::test_support::absolute;
    let digest = "a".repeat(64);
    // A name Markdown reads as emphasis keeps its underscores.
    for name in ["_draft_", "__strict__", "a_b_c"] {
        let mention = encode(name, &a("/p/SKILL.md"), &digest).unwrap();
        assert_eq!(decode(&format!("Use {mention} now")).unwrap()[0].name, name);
    }
    for path in [
        &a("/project/.agents/skills/review/SKILL.md"),
        &a("/tmp/a space/#percent%/навигација/SKILL.md"),
        &a("/tmp/Café 🚀/(x)/SKILL.md"),
    ] {
        let mention = encode("review", path, &digest).unwrap();
        let body = format!("Café 🚀 {mention} after");
        let decoded = decode(&body).unwrap();
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].name, "review");
        assert_eq!(&decoded[0].path, path);
        assert_eq!(decoded[0].digest, digest);
        assert_eq!(&body[decoded[0].range.clone()], mention);
        let units: Vec<u16> = body.encode_utf16().collect();
        let range = decoded[0].utf16_range(&body);
        assert_eq!(String::from_utf16(&units[range]).unwrap(), mention);
    }
}

#[test]
fn only_active_markdown_links_decode_and_damaged_selections_are_errors() {
    let digest = "b".repeat(64);
    let mention = encode(
        "test",
        &crate::test_support::absolute("/p/SKILL.md"),
        &digest,
    )
    .unwrap();
    let body = format!(
        "{mention}

`{mention}`

```
{mention}
```

> {mention}
"
    );
    assert_eq!(decode(&body).unwrap().len(), 1);
    assert!(decode("Just $test and $HOME").unwrap().is_empty());
    // The encoded absolute folder `/p`, so each case below fails only for its stated defect.
    let p = encode_path(&crate::test_support::absolute("/p"));
    assert!(decode(&format!("[$test](<{p}/SKILL.md#peer-skill=bad>)")).is_err());
    assert!(decode(&format!("[test](<{p}/SKILL.md{MARKER}{digest}>)")).is_err());
    assert!(decode(&format!("[$test](<{p}/%ZZ/SKILL.md{MARKER}{digest}>)")).is_err());
    assert!(decode(&format!("[$test](<{p}/%+f/SKILL.md{MARKER}{digest}>)")).is_err());
    assert!(
        decode(&format!(
            "[$test](<{p}/SKILL.md{MARKER}{}>)",
            "A".repeat(64)
        ))
        .is_err()
    );
    assert!(decode(&format!("[$test](<{p}/SKILL.md{MARKER}{digest}>)")).is_ok());
}

#[test]
fn typed_names_are_plain_text_outside_links_code_and_quotes() {
    let mention = encode(
        "picked",
        &crate::test_support::absolute("/p/SKILL.md"),
        &"d".repeat(64),
    )
    .unwrap();
    let body = format!(
        "$grill-me first, then $my_skill.\nCost: US$5, a\\$escaped and $HOME/x {mention}\n\n`$code`\n\n```\n$fenced\n```\n\n> $quoted\n\n[$label](https://example.com) ($paren) $"
    );
    let typed = typed_names(&body);
    let names: Vec<&str> = typed.iter().map(|typed| typed.name.as_str()).collect();
    assert_eq!(names, ["grill-me", "my_skill", "HOME", "paren"]);
    for found in &typed {
        assert_eq!(&body[found.range.clone()], format!("${}", found.name));
    }
}

#[test]
fn readable_text_shows_selections_by_their_name() {
    let mention = encode(
        "grill-me",
        &crate::test_support::absolute("/p/SKILL.md"),
        &"e".repeat(64),
    )
    .unwrap();
    let body = format!("Grill me with {mention} now. `{mention}`");
    assert_eq!(
        readable(&body),
        format!("Grill me with $grill-me now. `{mention}`")
    );
    let damaged = "Use [$x](</p/SKILL.md#peer-skill=short>).";
    assert_eq!(readable(damaged), damaged);
}

#[test]
fn encoding_refuses_identities_that_decoding_would_not_accept() {
    let digest = "c".repeat(64);
    assert!(encode("", "/p/SKILL.md", &digest).is_err());
    assert!(encode("bad name", "/p/SKILL.md", &digest).is_err());
    assert!(encode("ok", "relative/SKILL.md", &digest).is_err());
    assert!(encode("ok", "/p/OTHER.md", &digest).is_err());
    assert!(encode("ok", "/p/\nSKILL.md", &digest).is_err());
    assert!(encode("ok", "/p/SKILL.md", "short").is_err());
    assert!(encode("ok", "/p/SKILL.md", &"C".repeat(64)).is_err());
}

#[test]
fn ranking_keeps_duplicate_origins_project_first_and_description_filtering() {
    let personal = skill(
        "review",
        "Check requirements",
        "/personal/SKILL.md",
        "Personal",
        false,
    );
    let project = skill(
        "review",
        "Project conventions",
        "/project/SKILL.md",
        "example-storefront",
        true,
    );
    let catalog = [personal.clone(), project.clone()];
    let rows = rank(&catalog, "REV");
    assert_eq!(paths(&rows), ["/project/SKILL.md", "/personal/SKILL.md"]);
    let owned: Vec<AgentSkill> = rows.into_iter().cloned().collect();
    assert_eq!(paths(&rank(&owned, "conventions")), ["/project/SKILL.md"]);
    assert_eq!(paths(&rank(&owned, "storefront")), ["/project/SKILL.md"]);
    assert!(rank(&owned, "unmatched").is_empty());
}

#[test]
fn ranking_matches_hyphenated_name_words_before_description_text() {
    let hyphenated = skill(
        "sdd-update-change",
        "Update an SDD change",
        "/project/sdd-update-change/SKILL.md",
        "example-storefront",
        true,
    );
    let described = skill(
        "release-helper",
        "Review sdd-change notes",
        "/project/release-helper/SKILL.md",
        "example-storefront",
        true,
    );
    let only_hyphenated = [hyphenated.clone()];
    assert_eq!(
        paths(&rank(&only_hyphenated, "sdd-u")),
        [hyphenated.path.as_str()]
    );
    assert_eq!(
        paths(&rank(&only_hyphenated, "sdd-change")),
        [hyphenated.path.as_str()]
    );
    assert!(rank(&only_hyphenated, ".").is_empty());
    let both = [hyphenated.clone(), described.clone()];
    assert_eq!(
        paths(&rank(&both, "sdd-change")),
        [hyphenated.path.as_str(), described.path.as_str()]
    );
}

#[test]
fn ranking_buckets_fold_case_and_diacritics_and_order_names_naturally() {
    let entry = |name: &str, path: &str| skill(name, "", path, "Personal", false);
    let catalog = [
        entry("spec-ten10", "/10/SKILL.md"),
        entry("spec-ten2", "/2/SKILL.md"),
        entry("zeta-spec", "/z/SKILL.md"),
        entry("Spec", "/exact/SKILL.md"),
        entry("Spéc-long", "/prefix/SKILL.md"),
    ];
    assert_eq!(
        paths(&rank(&catalog, "SPEC")),
        [
            "/exact/SKILL.md",
            "/prefix/SKILL.md",
            "/2/SKILL.md",
            "/10/SKILL.md",
            "/z/SKILL.md"
        ]
    );
    // An empty query keeps every skill, ordered by name in natural order and then path.
    let numbered = [
        entry("item10", "/10/SKILL.md"),
        entry("item2", "/2/SKILL.md"),
        entry("Item1", "/1/SKILL.md"),
        entry("item1", "/0/SKILL.md"),
    ];
    assert_eq!(
        paths(&rank(&numbered, "")),
        ["/0/SKILL.md", "/1/SKILL.md", "/2/SKILL.md", "/10/SKILL.md"]
    );
    // Earlier word matches beat later ones: both names contain the query's two words in order.
    let words = [
        skill("a-x-update-change", "", "/late/SKILL.md", "Personal", false),
        skill("update-change", "", "/early/SKILL.md", "Personal", false),
    ];
    assert_eq!(
        paths(&rank(&words, "update change")),
        ["/early/SKILL.md", "/late/SKILL.md"]
    );
}
