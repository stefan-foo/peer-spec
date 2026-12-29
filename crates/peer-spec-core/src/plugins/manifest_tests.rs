use super::*;

const VALID: &str = r#"
schema_version = 1
id = "hello-viewer"
name = "Hello viewer"
version = "1.0.0"
publisher = "PeerSpec examples"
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
            requests: false,
            request_snapshots: false,
            reveal_artifacts: false,
            private_state: false,
            importer: None,
            preview_methods: Vec::new(),
            edits: false,
        }]
    );
    assert_eq!(manifest.program, None);
    assert!(manifest.validators.is_empty() && !manifest.agent_tools);
    assert_eq!(manifest.agent_note, None);
}

#[test]
fn imports_require_an_explicit_menu_and_a_portable_format_specific_file() {
    let prefix = format!("{VALID}\nprivate_state = true\nimport_label = \"Import cards\"\n");
    assert!(refusal(&prefix).contains("together"));
    let valid =
        format!("{prefix}import_file = \"Cards.hello.json\"\nimport_entry = \"import.html\"\n");
    let viewer = parse(&valid).unwrap().viewers.remove(0);
    assert!(viewer.private_state);
    assert!(refusal(&format!("{valid}request_snapshots = true\n")).contains("private_state"));
    assert!(
        refusal(&PROGRAM.replace("requests = true", "requests = true\nprivate_state = true"))
            .contains("private_state")
    );
    assert_eq!(viewer.importer.unwrap().file, "Cards.hello.json");
    for path in [
        "../Cards.hello.json",
        "CON.hello.json",
        ".hello.json",
        "a/b.hello.json",
        "package.json",
        "x.other.json",
    ] {
        assert!(refusal(&valid.replace("Cards.hello.json", path)).contains("import_file"));
    }
    assert!(refusal(&valid.replace(".hello.json", ".json")).contains("import_file"));
    assert!(refusal(&valid.replace("import.html", "viewer.html")).contains("separate"));
    assert!(
        refusal(&valid.replace("private_state = true", "private_state = 1")).contains("boolean")
    );
}

#[test]
fn request_sessions_and_private_snapshots_are_explicit_opt_ins() {
    let manifest =
        parse(&PROGRAM.replace("[program]", "[program]\nrequest_mode = \"session\"")).unwrap();
    assert!(manifest.program.unwrap().request_session);
    assert!(!parse(PROGRAM).unwrap().program.unwrap().request_session);
    assert!(
        refusal(&PROGRAM.replace("[program]", "[program]\nrequest_mode = \"detached\""))
            .contains("request_mode")
    );
    assert!(
        parse(&(VALID.to_owned() + "request_snapshots = true\n"))
            .unwrap()
            .viewers[0]
            .request_snapshots
    );
    assert!(
        refusal(&(VALID.to_owned() + "request_snapshots = \"yes\"\n"))
            .contains("request_snapshots")
    );
}

#[test]
fn unknown_keys_and_contribution_points_are_named() {
    let message = refusal(&VALID.replace("kind = \"view\"", "kind = \"view\"\nhomepage = \"x\""));
    assert!(message.contains("`homepage`"), "{message}");
    let message = refusal(&format!(
        "{VALID}\n[[contributes.themes]]\nsuffix = \".x\"\n"
    ));
    assert!(message.contains("contribution point `themes`"), "{message}");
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
fn only_the_view_and_program_kinds_are_accepted() {
    let message = refusal(&VALID.replace("kind = \"view\"", "kind = \"program\""));
    assert!(message.contains("needs a [program] table"), "{message}");
    let message = refusal(&VALID.replace("kind = \"view\"", "kind = \"theme\""));
    assert!(message.contains("`theme`"), "{message}");
}

const PROGRAM: &str = r#"
schema_version = 1
id = "event-demo"
name = "Event demo viewer"
version = "0.1.0"
publisher = "PeerSpec"
kind = "program"

[program]
windows-x86_64 = "bin/windows-x86_64/event-demo.exe"
linux-x86_64 = "bin/linux-x86_64/event-demo"

[[contributes.viewers]]
suffix = ".demo.yaml"
entry = "viewer/viewer.html"
requests = true

[[contributes.validators]]
suffix = ".demo.yaml"

[contributes.agent_tools]

[contributes.agent_notes]
text = "This project uses Event demo viewer (*.demo.yaml)."
"#;

#[test]
fn a_program_manifest_parses_with_every_contribution() {
    let manifest = parse(PROGRAM).unwrap();
    let program = manifest.program.as_ref().unwrap();
    assert_eq!(
        program.for_system("linux-x86_64"),
        Some("bin/linux-x86_64/event-demo")
    );
    assert_eq!(program.for_system("macos-aarch64"), None);
    assert_eq!(
        manifest.current_program(),
        program.for_system(&current_system())
    );
    assert!(manifest.viewers[0].requests);
    assert_eq!(manifest.validators, vec![".demo.yaml".to_owned()]);
    assert!(manifest.agent_tools);
    assert_eq!(
        manifest.agent_note.as_deref(),
        Some("This project uses Event demo viewer (*.demo.yaml).")
    );
    // Only the program is required: an extension can give agents tools without a viewer.
    let tools_only = PROGRAM
        .split("[[contributes.viewers]]")
        .next()
        .unwrap()
        .to_owned()
        + "[contributes.agent_tools]\n";
    let manifest = parse(&tools_only).unwrap();
    assert!(manifest.viewers.is_empty() && manifest.agent_tools);
}

#[test]
fn program_only_keys_need_the_program_kind_and_are_named() {
    for (addition, key) in [
        ("[program]\nlinux-x86_64 = \"bin/x\"\n", "`program`"),
        (
            "[[contributes.validators]]\nsuffix = \".hello.json\"\n",
            "`contributes.validators`",
        ),
        ("[contributes.agent_tools]\n", "`contributes.agent_tools`"),
        (
            "[contributes.agent_notes]\ntext = \"Note\"\n",
            "`contributes.agent_notes`",
        ),
    ] {
        let message = refusal(&format!("{VALID}\n{addition}"));
        assert!(
            message.contains(key) && message.contains("needs kind = \"program\""),
            "{key}: {message}"
        );
    }
    let message = refusal(&VALID.replace(
        "entry = \"viewer.html\"",
        "entry = \"viewer.html\"\nrequests = true",
    ));
    assert!(message.contains("`requests` needs kind"), "{message}");
    // `requests = false` is the default and allowed in a view extension.
    parse(&VALID.replace(
        "entry = \"viewer.html\"",
        "entry = \"viewer.html\"\nrequests = false",
    ))
    .unwrap();
}

#[test]
fn preview_methods_are_read_methods_of_a_viewer_that_makes_requests() {
    let with = |methods: &str| {
        PROGRAM.replace(
            "requests = true",
            &format!(
                "requests = true
preview_methods = {methods}"
            ),
        )
    };
    let manifest = parse(&with(r#"["analyze", "simulate"]"#)).unwrap();
    assert_eq!(
        manifest.viewers[0].preview_methods,
        vec!["analyze".to_owned(), "simulate".to_owned()]
    );
    assert!(
        parse(PROGRAM).unwrap().viewers[0]
            .preview_methods
            .is_empty()
    );

    let message = refusal(&with(r#"["Analyze"]"#));
    assert!(message.contains("`Analyze`"), "{message}");
    let message = refusal(&with(r#"["analyze", "analyze"]"#));
    assert!(message.contains("`analyze` twice"), "{message}");
    let many: Vec<String> = (0..17).map(|n| format!("\"m{n}\"")).collect();
    let message = refusal(&with(&format!("[{}]", many.join(", "))));
    assert!(message.contains("more than 16"), "{message}");
    // Without requests there is no program to ask.
    let message = refusal(&VALID.replace(
        "entry = \"viewer.html\"",
        "entry = \"viewer.html\"
preview_methods = [\"analyze\"]",
    ));
    assert!(message.contains("needs `requests = true`"), "{message}");
}

#[test]
fn a_viewer_edits_only_when_its_manifest_opts_in_with_requests() {
    assert!(!parse(PROGRAM).unwrap().viewers[0].edits);
    let opted = PROGRAM.replace("requests = true", "requests = true\nedits = true");
    assert!(parse(&opted).unwrap().viewers[0].edits);
    // Edits are computed by the program, so a viewer that asks it nothing makes none.
    let message = refusal(&VALID.replace(
        "entry = \"viewer.html\"",
        "entry = \"viewer.html\"\nedits = true",
    ));
    assert!(
        message.contains("`edits`") && message.contains("needs `requests = true`"),
        "{message}"
    );
}

#[test]
fn artifact_reveal_is_an_explicit_program_request_capability() {
    assert!(!parse(PROGRAM).unwrap().viewers[0].reveal_artifacts);
    let opted = PROGRAM.replace(
        "requests = true",
        "requests = true\nreveal_artifacts = true",
    );
    assert!(parse(&opted).unwrap().viewers[0].reveal_artifacts);
    assert!(
        refusal(&opted.replace("requests = true", "requests = false")).contains("reveal_artifacts")
    );
    assert!(
        refusal(&opted.replace("reveal_artifacts = true", "reveal_artifacts = \"yes\""))
            .contains("boolean")
    );
}

#[test]
fn program_tables_and_contributions_refuse_what_they_do_not_describe() {
    let message = refusal(&PROGRAM.replace(
        "linux-x86_64 = \"bin/linux-x86_64/event-demo\"",
        "freebsd-x86_64 = \"bin/x\"",
    ));
    assert!(message.contains("`freebsd-x86_64` in program"), "{message}");
    let empty = PROGRAM
        .replace(
            "windows-x86_64 = \"bin/windows-x86_64/event-demo.exe\"\n",
            "",
        )
        .replace("linux-x86_64 = \"bin/linux-x86_64/event-demo\"\n", "");
    assert!(refusal(&empty).contains("at least one of"));
    let message = refusal(&PROGRAM.replace("\"bin/linux-x86_64/event-demo\"", "\"../event-demo\""));
    assert!(message.contains("is refused"), "{message}");
    for (from, to, named) in [
        (
            "[contributes.agent_tools]",
            "[contributes.agent_tools]\nall = true",
            "`all` in contributes.agent_tools",
        ),
        (
            "[[contributes.validators]]\nsuffix = \".demo.yaml\"",
            "[[contributes.validators]]\nsuffix = \".demo.yaml\"\nstrict = true",
            "`strict` in contributes.validators",
        ),
        (
            "text = \"This project",
            "format = \"md\"\ntext = \"This project",
            "`format` in contributes.agent_notes",
        ),
    ] {
        let message = refusal(&PROGRAM.replace(from, to));
        assert!(message.contains(named), "{named}: {message}");
    }
}

#[test]
fn validators_need_their_own_viewer_and_notes_are_short_plain_text() {
    let message = refusal(&PROGRAM.replace(
        "[[contributes.validators]]\nsuffix = \".demo.yaml\"",
        "[[contributes.validators]]\nsuffix = \".other.yaml\"",
    ));
    assert!(
        message.contains("`.other.yaml` in contributes.validators is not claimed"),
        "{message}"
    );
    let twice = PROGRAM.replace(
        "[contributes.agent_tools]",
        "[[contributes.validators]]\nsuffix = \".demo.yaml\"\n\n[contributes.agent_tools]",
    );
    assert!(refusal(&twice).contains("validated twice"));
    let note = |text: &str| {
        PROGRAM.replace(
            "\"This project uses Event demo viewer (*.demo.yaml).\"",
            &format!("\"{text}\""),
        )
    };
    parse(&note(&"n".repeat(1000))).unwrap();
    assert!(refusal(&note(&"n".repeat(1001))).contains("longer than 1000"));
    assert!(refusal(&note(" ")).contains("is empty"));
    assert!(refusal(&note("one\\ntwo")).contains("control characters"));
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
            message.contains("opened by PeerSpec itself"),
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

#[test]
fn extension_commands_support_viewers_and_reject_ambiguous_or_incomplete_workflows() {
    let command = "\n[[contributes.commands]]\nname = \"design\"\ndescription = \"Design the model\"\ninstructions = \"Inspect and validate the requested model.\"\n";
    let manifest = parse(&format!("{VALID}{command}")).unwrap();
    assert_eq!(manifest.commands.len(), 1);
    assert!(manifest.program.is_none());
    assert!(refusal(&format!("{VALID}{command}{command}")).contains("declared twice"));
    assert!(
        refusal(&format!(
            "{VALID}{}",
            command.replace("name = \"design\"", "name = \"/design\"")
        ))
        .contains("not valid")
    );
    assert!(
        refusal(&format!(
            "{VALID}{}",
            command.replace("description = \"Design the model\"", "description = \"\"")
        ))
        .contains("empty")
    );
    assert!(
        refusal(&format!(
            "{VALID}{}",
            command.replace(
                "instructions = \"Inspect and validate the requested model.\"",
                "instructions = \"\""
            )
        ))
        .contains("empty")
    );
}
