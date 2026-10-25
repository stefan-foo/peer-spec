use super::*;

const VALID: &str = r#"
schema_version = 1
id = "hello-viewer"
name = "Hello viewer"
version = "1.0.0"
publisher = "Peer Spec examples"
description = "Draws .hello.json files as cards."
kind = "view"

[[contributes.viewers]]
suffix = ".hello.json"
entry = "viewer.html"
"#;

fn refusal(text: &str) -> String {
    match parse(text) {
        Err(WorkbenchError::InvalidInput(message)) => message,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_valid_manifest_parses() {
    let manifest = parse(VALID).unwrap();
    assert_eq!(manifest.id, "hello-viewer");
    assert_eq!(manifest.version, "1.0.0");
    assert_eq!(
        manifest.description.as_deref(),
        Some("Draws .hello.json files as cards.")
    );
    assert_eq!(
        manifest.viewers,
        vec![ViewerContribution {
            suffix: ".hello.json".into(),
            entry: "viewer.html".into(),
        }]
    );
}

#[test]
fn unknown_keys_and_contribution_points_are_named() {
    let message = refusal(&VALID.replace("kind = \"view\"", "kind = \"view\"\nhomepage = \"x\""));
    assert!(message.contains("`homepage`"), "{message}");
    let message = refusal(&format!(
        "{VALID}\n[[contributes.validators]]\nsuffix = \".x\"\n"
    ));
    assert!(
        message.contains("contribution point `validators`"),
        "{message}"
    );
    let message = refusal(&VALID.replace(
        "entry = \"viewer.html\"",
        "entry = \"viewer.html\"\nicon = \"i.png\"",
    ));
    assert!(message.contains("`icon`"), "{message}");
}

#[test]
fn another_schema_version_is_refused_with_the_version_named() {
    let message = refusal(&VALID.replace("schema_version = 1", "schema_version = 2"));
    assert!(message.contains("Schema version 2"), "{message}");
    // A newer schema's keys do not hide the version reason.
    let message = refusal(
        &VALID
            .replace("schema_version = 1", "schema_version = 3")
            .replace("kind = \"view\"", "kind = \"view\"\nfuture = true"),
    );
    assert!(message.contains("Schema version 3"), "{message}");
    let message = refusal(&VALID.replace("schema_version = 1\n", ""));
    assert!(message.contains("schema_version is missing"), "{message}");
}

#[test]
fn only_the_view_kind_is_accepted() {
    let message = refusal(&VALID.replace("kind = \"view\"", "kind = \"program\""));
    assert!(
        message.contains("Program extensions are not supported yet"),
        "{message}"
    );
    let message = refusal(&VALID.replace("kind = \"view\"", "kind = \"theme\""));
    assert!(message.contains("`theme`"), "{message}");
}

#[test]
fn ids_and_versions_follow_their_grammar() {
    for id in ["Hello", "-hello", "hello_viewer", "", &"a".repeat(65)] {
        let message = refusal(&VALID.replace("id = \"hello-viewer\"", &format!("id = \"{id}\"")));
        assert!(message.contains("is not valid"), "{id}: {message}");
    }
    parse(&VALID.replace(
        "id = \"hello-viewer\"",
        &format!("id = \"{}\"", "a".repeat(64)),
    ))
    .unwrap();
    for version in [
        "1.0",
        "1.0.0.0",
        "01.0.0",
        "1.00.0",
        "1.0.0-beta",
        "v1.0.0",
        "1..0",
    ] {
        let message =
            refusal(&VALID.replace("version = \"1.0.0\"", &format!("version = \"{version}\"")));
        assert!(message.contains("version"), "{version}: {message}");
    }
    parse(&VALID.replace("version = \"1.0.0\"", "version = \"0.10.20\"")).unwrap();
}

#[test]
fn built_in_and_malformed_suffixes_cannot_be_claimed() {
    for suffix in BUILT_IN_SUFFIXES {
        let message = refusal(&VALID.replace(".hello.json\"", &format!("{suffix}\"")));
        assert!(
            message.contains("opened by Peer Spec itself"),
            "{suffix}: {message}"
        );
    }
    for suffix in ["hello", ".Hello", ".", ".a/b", ".a b", ".x."] {
        let message = refusal(&VALID.replace(".hello.json\"", &format!("{suffix}\"")));
        assert!(message.contains("is not valid"), "{suffix}: {message}");
    }
    let twice = format!(
        "{VALID}\n[[contributes.viewers]]\nsuffix = \".hello.json\"\nentry = \"other.html\"\n"
    );
    assert!(refusal(&twice).contains("claimed twice"));
}

#[test]
fn a_view_extension_needs_a_viewer_with_an_html_entry() {
    let without = VALID
        .split("[[contributes.viewers]]")
        .next()
        .unwrap()
        .to_owned();
    assert!(refusal(&without).contains("at least one"));
    assert!(refusal(&VALID.replace("viewer.html", "viewer.js")).contains("not an .html file"));
    for entry in [
        "../viewer.html",
        "/viewer.html",
        "a\\\\viewer.html",
        "C:/viewer.html",
        "./viewer.html",
    ] {
        let message = refusal(&VALID.replace("\"viewer.html\"", &format!("\"{entry}\"")));
        assert!(message.contains("is refused"), "{entry}: {message}");
    }
    parse(&VALID.replace("\"viewer.html\"", "\"pages/Viewer.HTML\"")).unwrap();
}
