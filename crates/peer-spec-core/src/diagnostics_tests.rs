use super::*;
use crate::agent::ModelRef;
use crate::agent::prompts::AgentPromptTemplates;
use crate::agent::refinement::PromptRefinementSettings;
use crate::diagnostics_log::LogLevel;
use crate::preferences::InlineChatDefaults;

/// Removes its directory last: the workbench field before it is dropped (closed) first.
struct TemporaryRoot(PathBuf);

impl Drop for TemporaryRoot {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

struct Fixture {
    app: Workbench,
    root: TemporaryRoot,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("peer-diagnostics-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::write(root.join("spec/README.md"), "# SPEC-BODY-MARKER\n").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        Self {
            app,
            root: TemporaryRoot(root),
        }
    }

    fn data(&self) -> PathBuf {
        self.root.0.join("state")
    }

    /// Specification text, a posted discussion message and a draft, personal prompt text.
    fn seed_user_text(&self) {
        let specification = self
            .app
            .open_specification(self.root.0.join("spec").to_str().unwrap())
            .unwrap();
        let id = || uuid::Uuid::new_v4().to_string();
        let draft = self
            .app
            .start_chat_draft(
                &crate::conversations::DiscussionOwner::specification(&specification.id),
                &id(),
            )
            .unwrap();
        let saved = self
            .app
            .save_draft(
                &draft.id,
                draft.revision,
                "TITLE-MARKER",
                "DISCUSSION-MARKER",
            )
            .unwrap();
        self.app
            .submit_message(&saved.id, saved.revision, &id())
            .unwrap();
        let unsent = self
            .app
            .start_chat_draft(
                &crate::conversations::DiscussionOwner::specification(&specification.id),
                &id(),
            )
            .unwrap();
        self.app
            .save_draft(
                &unsent.id,
                unsent.revision,
                "DRAFT-TITLE-MARKER",
                "DRAFT-MARKER",
            )
            .unwrap();
        self.app
            .save_agent_prompt_templates(AgentPromptTemplates {
                ask: "PROMPT-MARKER {{comment}}".into(),
                request_edit: "Edit. {{comment}}".into(),
                steer: "{{comment}}".into(),
            })
            .unwrap();
        self.app
            .save_prompt_refinement_settings(PromptRefinementSettings {
                instructions: "REFINEMENT-MARKER".into(),
                model: crate::preferences::ModelDefault::Inherit,
            })
            .unwrap();
    }

    fn export(&self) -> (DiagnosticsExport, String, Value) {
        let export = self.app.export_diagnostics(&host()).unwrap();
        let text = std::fs::read_to_string(&export.path).unwrap();
        let bundle = serde_json::from_str(&text).unwrap();
        (export, text, bundle)
    }
}

fn host() -> HostDiagnosticFacts {
    HostDiagnosticFacts {
        application_version: "9.8.7".into(),
        interface: "Test interface".into(),
        web_engine: "Test engine 1.2.3".into(),
        renderer_sandbox: "Off in tests".into(),
    }
}

fn home() -> PathBuf {
    platform::user_folders()
        .home
        .expect("the test user has a home folder")
}

#[test]
fn the_bundle_holds_versions_settings_and_redacted_logs_and_no_user_text() {
    let fixture = Fixture::new();
    fixture.seed_user_text();
    fixture
        .app
        .save_agent_switches(crate::agent::AgentSwitches {
            debug_diagnostics: true,
            ..Default::default()
        })
        .unwrap();
    fixture
        .app
        .save_inline_chat_defaults(InlineChatDefaults {
            model: ModelRef::codex("fixture-model"),
            reasoning_effort: "high".into(),
        })
        .unwrap();
    let home = home().to_string_lossy().into_owned();
    let log = ApplicationLog::new(&fixture.data());
    log.record(
        LogLevel::Warning,
        "agent.stop",
        &format!("could not read {home}/spec/notes.md with api_key=sk-abcdefghijklmnopqrstuvwx"),
    )
    .unwrap();
    let run = fixture.data().join("agent-runs/run-1/scratch");
    std::fs::create_dir_all(&run).unwrap();
    std::fs::write(
        run.join("provider-startup-1.jsonl"),
        format!(
            "{{\"event\":\"spawn\",\"detail\":{{\"cwd\":{:?}}}}}\n",
            format!("{home}/project")
        ),
    )
    .unwrap();

    let (export, text, bundle) = fixture.export();

    assert_eq!(bundle["format"], "peer-spec-diagnostics");
    assert_eq!(bundle["versions"]["application"], "9.8.7");
    assert_eq!(bundle["versions"]["interface"], "Test interface");
    assert_eq!(bundle["versions"]["web_engine"], "Test engine 1.2.3");
    assert_eq!(bundle["versions"]["renderer_sandbox"], "Off in tests");
    assert_eq!(bundle["versions"]["core"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        bundle["versions"]["schema_version"],
        crate::storage::SCHEMA_VERSION
    );
    assert!(bundle["versions"]["operating_system"]["family"].is_string());
    assert!(bundle["versions"]["codex"]["version"].is_null());

    let settings = &bundle["settings"];
    assert_eq!(settings["provider_switches"]["debug_diagnostics"], true);
    assert_eq!(settings["inline_chat_defaults"]["model"], "fixture-model");
    assert_eq!(settings["comment_prompts_customised"], true);
    assert_eq!(
        settings["prompt_refinement"]["instructions_customised"],
        true
    );
    assert_eq!(settings["presentation"]["appearance"], "system");

    let application = bundle["logs"]["application"].as_array().unwrap();
    let entries: Vec<&str> = application
        .iter()
        .flat_map(|file| file["lines"].as_array().unwrap())
        .map(|line| line.as_str().unwrap())
        .collect();
    assert!(
        entries
            .iter()
            .any(|line| line.contains("could not read ~/spec/notes.md with api_key=[redacted]")),
        "{entries:?}"
    );
    let traces = bundle["logs"]["provider_startup_traces"]
        .as_array()
        .unwrap();
    assert_eq!(traces.len(), 1);
    assert!(
        traces[0]["lines"][0]
            .as_str()
            .unwrap()
            .contains("~/project")
    );

    for private in [
        "SPEC-BODY-MARKER",
        "TITLE-MARKER",
        "DISCUSSION-MARKER",
        "DRAFT-MARKER",
        "PROMPT-MARKER",
        "REFINEMENT-MARKER",
        "sk-abcdefghijklmnopqrstuvwx",
    ] {
        assert!(!text.contains(private), "{private} reached the bundle");
    }
    for spelling in [home.clone(), home.replace('\\', "\\\\")] {
        assert!(
            !text.contains(&spelling),
            "the home folder reached the bundle"
        );
    }
    assert_eq!(
        Path::new(&export.path),
        fixture.data().join(DIRECTORY).join(&export.file_name)
    );
    assert_eq!(export.size_bytes, text.len() as u64);
}

#[test]
fn an_unreadable_settings_file_is_reported_by_code_and_does_not_stop_the_export() {
    let fixture = Fixture::new();
    std::fs::write(
        fixture.data().join("presentation.json"),
        "{ not json PRIVATE-MARKER",
    )
    .unwrap();

    let (_, text, bundle) = fixture.export();

    assert_eq!(bundle["settings"]["presentation"]["unreadable"], true);
    assert!(bundle["settings"]["presentation"]["error_code"].is_string());
    assert_eq!(
        bundle["settings"]["provider_switches"]["debug_diagnostics"],
        false
    );
    assert!(
        !text.contains("PRIVATE-MARKER"),
        "only the code is reported"
    );
}

#[test]
fn only_a_bundle_the_core_wrote_can_be_revealed() {
    let fixture = Fixture::new();
    let (export, _, _) = fixture.export();

    let revealed = fixture.app.diagnostics_export_path(&export.path).unwrap();
    assert_eq!(
        revealed.file_name().unwrap().to_str().unwrap(),
        export.file_name
    );

    let outside = fixture
        .data()
        .join(DIRECTORY)
        .join("..")
        .join("workbench.sqlite");
    let impostor = fixture.data().join(DIRECTORY).join("notes.json");
    std::fs::write(&impostor, "{}").unwrap();
    for refused in [
        fixture.root.0.join("spec/README.md"),
        outside,
        impostor,
        fixture
            .data()
            .join(DIRECTORY)
            .join("peer-spec-diagnostics-missing.json"),
    ] {
        assert!(
            fixture
                .app
                .diagnostics_export_path(refused.to_str().unwrap())
                .is_err(),
            "{} was accepted",
            refused.display()
        );
    }
}

#[test]
fn the_newest_traces_come_from_all_run_folders_and_each_is_redacted() {
    let fixture = Fixture::new();
    let home = home().to_string_lossy().into_owned();
    let base = SystemTime::now() - std::time::Duration::from_secs(10_000);
    let runs = TRACE_COUNT + 4;
    for number in 0..runs {
        let scratch = fixture
            .data()
            .join(format!("agent-runs/run-{number:02}/scratch"));
        std::fs::create_dir_all(&scratch).unwrap();
        let trace = scratch.join(format!("provider-startup-{number}.jsonl"));
        std::fs::write(
            &trace,
            format!("{{\"event\":\"{number}\",\"cwd\":{home:?}}}\n"),
        )
        .unwrap();
        std::fs::File::options()
            .write(true)
            .open(&trace)
            .unwrap()
            .set_modified(base + std::time::Duration::from_secs(60 * number as u64))
            .unwrap();
        // Run folders are ordered by their own modification time.
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    let (_, text, bundle) = fixture.export();

    let files: Vec<&str> = bundle["logs"]["provider_startup_traces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|trace| trace["file"].as_str().unwrap())
        .collect();
    let expected: Vec<String> = (runs - TRACE_COUNT..runs)
        .rev()
        .map(|number| format!("provider-startup-{number}.jsonl"))
        .collect();
    assert_eq!(files, expected);
    assert!(!text.contains(&home.replace('\\', "\\\\")));
}

#[test]
fn a_trace_that_cannot_be_read_is_reported_by_code_and_a_vanished_one_is_not() {
    let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    let report = unreadable_trace(Some("provider-startup-1.jsonl"), denied).unwrap();
    assert_eq!(report["file"], "provider-startup-1.jsonl");
    assert_eq!(report["unreadable"], true);
    assert!(report["error_code"].is_string());
    assert!(report.get("message").is_none());
    assert!(unreadable_trace(None, std::io::ErrorKind::NotFound.into()).is_none());
}

#[test]
fn a_second_bundle_in_the_same_second_gets_a_numbered_name_and_replaces_nothing() {
    let folder = std::env::temp_dir().join(format!("peer-bundles-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut names = Vec::new();
    for _ in 0..3 {
        let name = unused_file_name(&folder, "20261006T100803Z").unwrap();
        std::fs::write(folder.join(&name), "{}").unwrap();
        names.push(name);
    }
    assert_eq!(
        names,
        [
            "peer-spec-diagnostics-20261006T100803Z.json",
            "peer-spec-diagnostics-20261006T100803Z-2.json",
            "peer-spec-diagnostics-20261006T100803Z-3.json",
        ]
    );
    std::fs::remove_dir_all(folder).unwrap();
}
