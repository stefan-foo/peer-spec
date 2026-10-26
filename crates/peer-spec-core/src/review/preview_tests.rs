//! Preview of each entry kind (SPEC-016 T4, REQ-104.1, REQ-104.7): absent `Added` targets, unchanged
//! `Deleted` targets, rename blocks and the acceptance digest.
use super::*;
use crate::Workbench;
use crate::agent::scheduling::ConflictPolicy;
use crate::review::AutomaticApplication;
use crate::review::test_support::ProposalFixture as Fixture;
use std::path::PathBuf;

const ORIGINAL_RULES: &str = "enabled: false\n";

fn spec(fixture: &Fixture, path: &str) -> std::path::PathBuf {
    fixture.root.join("spec").join(path)
}

fn operations(fixture: &Fixture) -> i64 {
    fixture
        .database()
        .query_row("SELECT count(*) FROM source_operations", [], |row| {
            row.get(0)
        })
        .unwrap()
}

fn accept_reviewed(
    app: &Workbench,
    detail: &ProposalDetail,
) -> Result<ProposalDetail, WorkbenchError> {
    app.accept_reviewed_proposal(
        &detail.summary.proposal_id,
        &detail.summary.group_digest,
        &detail.summary.base_revision,
        detail.acceptance_digest.as_deref().unwrap(),
    )
}

/// SCN-317 before admission: a file that appears at an `Added` path is never overwritten; the
/// reviewed acceptance is refused before any operation is admitted, and the preview says why.
#[test]
fn an_added_target_that_exists_is_a_conflict() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::write(workspace.join("notes.md"), "# Notes\n").unwrap();
    });
    let reviewed = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    assert!(reviewed.acceptance_digest.is_some());
    std::fs::write(spec(&fixture, "notes.md"), "Written by hand\n").unwrap();
    let error = accept_reviewed(&app, &reviewed).unwrap_err();
    assert!(matches!(error, WorkbenchError::Conflict(_)), "{error}");
    assert_eq!(operations(&fixture), 0);
    assert_eq!(
        std::fs::read_to_string(spec(&fixture, "notes.md")).unwrap(),
        "Written by hand\n"
    );
    let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    assert_eq!(preview.acceptance_digest, None);
    let diagnostic = preview.acceptance_diagnostic.unwrap();
    assert!(
        diagnostic.contains("notes.md: a file now exists"),
        "{diagnostic}"
    );
}

/// Review finding (T4): a proposal that replaces a file by a folder of the same name (`Deleted`
/// `rules.yaml` with `Added` `rules.yaml/x.md`) is refused with a named conflict before any file
/// is touched, not with the I/O error of opening a file as a folder.
#[test]
fn a_file_replaced_by_a_folder_is_a_named_conflict() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::remove_file(workspace.join("rules.yaml")).unwrap();
    });
    let mut stored = persistence::load(&fixture.database(), &proposal.summary.proposal_id).unwrap();
    stored.entries.push(Entry {
        relative_path: "rules.yaml/x.md".into(),
        kind: EntryKind::Added,
        before_digest: None,
        after_digest: Some(files::digest(b"# X\n")),
    });
    let root = files::open_root(&fixture.root.join("spec"), None).unwrap();
    let error = target_inventory(&root, &stored).unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::Conflict(message)
            if message.contains("replaces the file rules.yaml with a folder")),
        "{error:?}"
    );
    assert_eq!(
        std::fs::read_to_string(spec(&fixture, "rules.yaml")).unwrap(),
        ORIGINAL_RULES
    );
}

/// A `Deleted` target is never relocated: any change refuses it, whatever the conflict policy,
/// and is not a reason for agent reconciliation.
#[test]
fn a_changed_deleted_target_is_a_conflict_under_every_policy() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::remove_file(workspace.join("rules.yaml")).unwrap();
    });
    std::fs::write(
        spec(&fixture, "rules.yaml"),
        "enabled: false\nextra: true\n",
    )
    .unwrap();
    let stored = persistence::load(&fixture.database(), &proposal.summary.proposal_id).unwrap();
    let failure = match prepare_checked(
        &app.core,
        None,
        &stored,
        fixture.root.join("spec").to_str().unwrap(),
    ) {
        Err(failure) => failure,
        Ok(_) => panic!("a changed deleted target was previewed"),
    };
    assert!(matches!(failure.error, WorkbenchError::Conflict(_)));
    assert_eq!(failure.cause, FailureCause::Source);
    assert!(
        !crate::review::permits_agent_reconciliation(&app.core, &proposal.summary.proposal_id)
            .unwrap()
    );
    for policy in [
        ConflictPolicy::CurrentBehavior,
        ConflictPolicy::CleanMerge,
        ConflictPolicy::ReconcileOverlap,
    ] {
        let applied = crate::review::apply_agent_proposal_with_policy(
            &app.core,
            &proposal.summary.proposal_id,
            None,
            policy,
        );
        assert!(
            matches!(
                applied,
                Ok(AutomaticApplication::LeftForReview(_)) | Err(WorkbenchError::Conflict(_))
            ),
            "{policy:?}: {applied:?}"
        );
        assert!(spec(&fixture, "rules.yaml").exists(), "{policy:?}");
    }
    assert_eq!(operations(&fixture), 0);
}

/// A rename is one block: both halves show the same block, which accepts both; naming one half
/// is refused (REQ-104.7).
#[test]
fn half_a_rename_cannot_be_selected() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::rename(workspace.join("rules.yaml"), workspace.join("config.yaml")).unwrap();
    });
    let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    let file = |path: &str| {
        preview
            .files
            .iter()
            .find(|file| file.relative_path == path)
            .unwrap()
    };
    let (added, deleted) = (file("config.yaml"), file("rules.yaml"));
    assert_eq!(added.renamed_from.as_deref(), Some("rules.yaml"));
    assert_eq!(added.blocks.len(), 1);
    assert_eq!(added.blocks[0].id, deleted.blocks[0].id);
    let half = crate::review::blocks::whole_file_block_id(&[&Entry {
        relative_path: "rules.yaml".into(),
        kind: EntryKind::Deleted,
        before_digest: deleted.before_revision.clone(),
        after_digest: None,
    }]);
    let error = app
        .accept_proposal_block(
            &preview.summary.proposal_id,
            &preview.summary.group_digest,
            &preview.summary.base_revision,
            preview.acceptance_digest.as_deref().unwrap(),
            "rules.yaml",
            &half,
        )
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("A rename is accepted as one block"),
        "{error}"
    );
    assert!(spec(&fixture, "rules.yaml").exists());
    assert!(!spec(&fixture, "config.yaml").exists());
    let accepted = app
        .accept_proposal_block(
            &preview.summary.proposal_id,
            &preview.summary.group_digest,
            &preview.summary.base_revision,
            preview.acceptance_digest.as_deref().unwrap(),
            "rules.yaml",
            &deleted.blocks[0].id,
        )
        .unwrap();
    assert_eq!(accepted.summary.status, ProposalStatus::Accepted);
    assert_eq!(accepted.accepted_block_count, 1);
    assert!(!spec(&fixture, "rules.yaml").exists());
    assert_eq!(
        std::fs::read_to_string(spec(&fixture, "config.yaml")).unwrap(),
        ORIGINAL_RULES
    );
}

/// The acceptance digest binds each entry's kind and the absence of every `Added` target (A2).
#[test]
fn acceptance_digest_covers_kind_and_absence() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::write(workspace.join("notes.md"), "# Notes\n").unwrap();
        std::fs::remove_file(workspace.join("rules.yaml")).unwrap();
    });
    let stored = persistence::load(&fixture.database(), &proposal.summary.proposal_id).unwrap();
    let digest = acceptance_digest("group", None, &stored);
    let encode = |absent: &[&str]| {
        let mut encoder = crate::digest::DigestEncoder::new("acceptance-preview");
        encoder.text("group").optional_text(None);
        crate::review::encode_inventory(&mut encoder, &stored.inventory);
        crate::review::encode_entries(&mut encoder, &stored.entries);
        encoder.list(absent, |encoder, path| {
            encoder.text(path);
        });
        encoder.finish()
    };
    assert_eq!(digest, encode(&["notes.md"]));
    assert_ne!(digest, encode(&[]));
    let mut other_kind = stored.clone();
    other_kind.entries[0].kind = EntryKind::Modified;
    assert_ne!(acceptance_digest("group", None, &other_kind), digest);
    // The preview binds the same digest for the same files.
    let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    assert_eq!(
        preview.acceptance_digest.as_deref(),
        Some(acceptance_digest(&stored.summary.group_digest, None, &stored).as_str())
    );
}

/// Installs the program extension `rules` ("Rules check"), whose viewer claims and validates
/// `.yaml` files, with a fake program that answers as `script` says and logs to the returned file.
fn install_validator(fixture: &Fixture, app: &Workbench, script: serde_json::Value) -> PathBuf {
    let packages = fixture.root.join("packages");
    std::fs::create_dir_all(&packages).unwrap();
    let program = crate::plugins::test_support::install_program(
        app,
        &packages,
        "rules",
        "Rules check",
        ".yaml",
    );
    let log = fixture.root.join("validations.jsonl");
    let mut script = script;
    script["log"] = serde_json::json!(log);
    crate::plugins::test_support::write_script(&program, &script);
    log
}

/// SPEC-031 §4: an error a validator reports for a proposed file blocks Accept and auto-accept
/// under every policy, without marking the proposal conflicted; the diagnostic names the
/// extension, the error count and the first error. The answer is kept for the same text.
#[test]
fn a_validator_error_blocks_acceptance_and_auto_accept() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let log = install_validator(
        &fixture,
        &app,
        serde_json::json!({"answer": {"result": {"problems": [
            {"severity": "warning", "message": "Style.", "line": 1},
            {"severity": "error", "message": "enabled must stay false.", "element": "enabled",
                "line": 1, "column": 1},
            {"severity": "error", "message": "Second."},
        ]}}}),
    );
    let proposal = fixture.propose(&app);
    let id = &proposal.summary.proposal_id;
    let preview = app.preview_proposal(id).unwrap();
    assert_eq!(preview.acceptance_digest, None);
    assert_eq!(
        preview.acceptance_diagnostic.as_deref(),
        Some(
            "Cannot apply this suggestion: Rules check found 2 problems in rules.yaml. Line 1: enabled must stay false."
        )
    );
    let requests = crate::plugins::test_support::logged(&log);
    assert_eq!(requests.len(), 1, "only the claimed file is validated");
    assert_eq!(
        requests[0]["request"],
        serde_json::json!({"version": 1, "method": "validate",
            "params": {"base": ORIGINAL_RULES},
            "document": {"path": "rules.yaml", "source": "enabled: true\n"}})
    );
    app.preview_proposal(id).unwrap();
    assert_eq!(
        crate::plugins::test_support::logged(&log).len(),
        1,
        "the answer for the same text is kept"
    );

    let error = fixture.accept(&app, &proposal).unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::Conflict(message) if message.contains("Rules check found 2 problems")),
        "{error:?}"
    );
    for policy in [
        ConflictPolicy::CurrentBehavior,
        ConflictPolicy::CleanMerge,
        ConflictPolicy::ReconcileOverlap,
    ] {
        let applied =
            crate::review::apply_agent_proposal_with_policy(&app.core, id, None, policy).unwrap();
        assert!(
            matches!(&applied, AutomaticApplication::LeftForReview(message) if message.contains("Rules check found")),
            "{policy:?}: {applied:?}"
        );
    }
    assert!(!crate::review::permits_agent_reconciliation(&app.core, id).unwrap());
    assert_eq!(
        app.read_proposal(id).unwrap().summary.status,
        ProposalStatus::Pending
    );
    assert_eq!(operations(&fixture), 0);
    assert_eq!(
        std::fs::read_to_string(spec(&fixture, "rules.yaml")).unwrap(),
        ORIGINAL_RULES
    );
}

/// SPEC-031 §4: a validator that does not answer blocks too (deny by default) and is asked again;
/// warnings alone allow the reviewed acceptance.
#[test]
fn a_failing_validator_blocks_and_warnings_allow_acceptance() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let log = install_validator(&fixture, &app, serde_json::json!({"exit_code": 1}));
    let proposal = fixture.propose(&app);
    let id = &proposal.summary.proposal_id;
    let preview = app.preview_proposal(id).unwrap();
    assert_eq!(preview.acceptance_digest, None);
    assert_eq!(
        preview.acceptance_diagnostic.as_deref(),
        Some("Cannot apply this suggestion: Rules check did not answer: it exited with an error.")
    );

    let program = crate::plugins::test_support::program_entry("rules")
        .split('/')
        .fold(app.data_directory().join("plugins/rules"), |path, part| {
            path.join(part)
        });
    crate::plugins::test_support::write_script(
        &program,
        &serde_json::json!({"log": log, "answer": {"result": {"problems": [
            {"severity": "warning", "message": "Style."}
        ]}}}),
    );
    let preview = app.preview_proposal(id).unwrap();
    assert!(preview.acceptance_digest.is_some(), "{preview:?}");
    assert_eq!(
        crate::plugins::test_support::logged(&log).len(),
        2,
        "a failed validation is not kept"
    );
    accept_reviewed(&app, &preview).unwrap();
    assert_eq!(
        std::fs::read_to_string(spec(&fixture, "rules.yaml")).unwrap(),
        "enabled: true\n"
    );
}

/// SPEC-031 §4a: validator findings carry every error with its line and column, and every
/// refused file; a validator that does not answer gives no findings, so no automatic fix starts.
#[test]
fn validator_findings_hold_every_error_of_every_refused_file() {
    let fixture = Fixture::new();
    let app = fixture.app();
    install_validator(
        &fixture,
        &app,
        serde_json::json!({"answer": {"result": {"problems": [
            {"severity": "error", "message": "First.", "line": 2, "column": 7},
            {"severity": "warning", "message": "Style."},
            {"severity": "error", "message": "Second."},
        ]}}}),
    );
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::write(workspace.join("rules.yaml"), "enabled: true\n").unwrap();
        std::fs::write(workspace.join("other.yaml"), "other: true\n").unwrap();
    });
    let id = &proposal.summary.proposal_id;
    let stored = persistence::load(&fixture.database(), id).unwrap();
    let failure = match prepare_checked(
        &app.core,
        None,
        &stored,
        fixture.root.join("spec").to_str().unwrap(),
    ) {
        Err(failure) => failure,
        Ok(_) => panic!("refused files were previewed"),
    };
    assert_eq!(failure.cause, FailureCause::Validator);
    assert_eq!(failure.refusals.len(), 2, "every validated file is checked");
    assert_eq!(
        failure.error.to_string(),
        WorkbenchError::Conflict(failure.refusals[0].message.clone()).to_string()
    );
    let findings = crate::review::validator_findings(&app.core, id)
        .unwrap()
        .unwrap();
    let found: Vec<_> = findings
        .iter()
        .map(|file| {
            let errors: Vec<_> = file
                .errors
                .iter()
                .map(|error| (error.message.as_str(), error.line, error.column))
                .collect();
            (file.extension.as_str(), file.path.as_str(), errors)
        })
        .collect();
    let errors = vec![("First.", Some(2), Some(7)), ("Second.", None, None)];
    assert_eq!(
        found,
        [
            ("Rules check", "other.yaml", errors.clone()),
            ("Rules check", "rules.yaml", errors)
        ]
    );

    let program = crate::plugins::test_support::program_entry("rules")
        .split('/')
        .fold(app.data_directory().join("plugins/rules"), |path, part| {
            path.join(part)
        });
    crate::plugins::test_support::write_script(&program, &serde_json::json!({"exit_code": 1}));
    let unanswered = fixture.propose_workspace(&app, |workspace| {
        std::fs::write(workspace.join("rules.yaml"), "enabled: maybe\n").unwrap();
    });
    assert_eq!(
        crate::review::validator_findings(&app.core, &unanswered.summary.proposal_id).unwrap(),
        None
    );
}

/// SPEC-031 §4b: the model changes a validator reports are listed with their file in the
/// suggestion's detail whether the validator accepts the suggestion or refuses it; longer
/// sentences are cut.
#[test]
fn validator_model_changes_are_listed_with_the_verdict() {
    use crate::plugins::{ModelChange, ModelChangeKind};
    let fixture = Fixture::new();
    let app = fixture.app();
    install_validator(
        &fixture,
        &app,
        serde_json::json!({"answer": {"result": {"problems": [
            {"severity": "warning", "message": "Style."}
        ], "changes": [
            {"group": "Invariants", "change": "added", "element": "Order/EntryHandler",
                "id": "total-not-negative", "text": "total is never negative"},
            {"group": "Rules", "change": "changed", "element": "Order/EntryHandler",
                "id": "PriceOrder.priced", "text": "a".repeat(600),
                "before": "every sku has a price"},
        ]}}}),
    );
    let proposal = fixture.propose(&app);
    let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    assert!(preview.acceptance_digest.is_some(), "{preview:?}");
    assert_eq!(
        preview.model_changes,
        [
            ModelChange {
                path: "rules.yaml".into(),
                group: "Invariants".into(),
                change: ModelChangeKind::Added,
                element: "Order/EntryHandler".into(),
                id: "total-not-negative".into(),
                text: "total is never negative".into(),
                before: None,
            },
            ModelChange {
                path: "rules.yaml".into(),
                group: "Rules".into(),
                change: ModelChangeKind::Changed,
                element: "Order/EntryHandler".into(),
                id: "PriceOrder.priced".into(),
                text: format!("{}\u{2026}", "a".repeat(500)),
                before: Some("every sku has a price".into()),
            },
        ]
    );
    assert_eq!(
        serde_json::to_value(&preview.model_changes[0]).unwrap(),
        serde_json::json!({"path": "rules.yaml", "group": "Invariants", "change": "Added",
            "element": "Order/EntryHandler", "id": "total-not-negative",
            "text": "total is never negative", "before": null})
    );

    let program = crate::plugins::test_support::program_entry("rules")
        .split('/')
        .fold(app.data_directory().join("plugins/rules"), |path, part| {
            path.join(part)
        });
    crate::plugins::test_support::write_script(
        &program,
        &serde_json::json!({"answer": {"result": {"problems": [
            {"severity": "error", "message": "Broken."}
        ], "changes": [
            {"group": "Invariants", "change": "removed", "element": "Order",
                "id": "one-currency", "text": "one currency per order"}
        ]}}}),
    );
    let refused = fixture.propose_workspace(&app, |workspace| {
        std::fs::write(workspace.join("rules.yaml"), "enabled: maybe\n").unwrap();
    });
    let preview = app.preview_proposal(&refused.summary.proposal_id).unwrap();
    assert_eq!(preview.acceptance_digest, None);
    assert_eq!(
        preview
            .model_changes
            .iter()
            .map(|change| (change.change, change.id.as_str()))
            .collect::<Vec<_>>(),
        [(ModelChangeKind::Removed, "one-currency")],
        "a refused suggestion still lists its changes"
    );
}

/// SPEC-031 §4b: malformed changes make the whole report malformed (deny by default): the file
/// is refused without findings or changes, and the answer is not kept.
#[test]
fn malformed_model_changes_refuse_and_are_not_kept() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let log = install_validator(
        &fixture,
        &app,
        serde_json::json!({"answer": {"result": {"problems": [], "changes": [
            {"group": "Invariants", "change": "added", "element": "Order", "id": "one-currency",
                "text": "one currency per order", "before": "two currencies"}
        ]}}}),
    );
    let proposal = fixture.propose(&app);
    let id = &proposal.summary.proposal_id;
    let preview = app.preview_proposal(id).unwrap();
    assert_eq!(preview.acceptance_digest, None);
    assert_eq!(preview.model_changes, []);
    assert_eq!(
        preview.acceptance_diagnostic.as_deref(),
        Some(
            "Cannot apply this suggestion: Rules check did not answer: its validation result is malformed: the model change one-currency of Order must have `before` exactly when it is changed."
        )
    );
    assert_eq!(
        crate::review::validator_findings(&app.core, id).unwrap(),
        None
    );
    app.preview_proposal(id).unwrap();
    assert_eq!(
        crate::plugins::test_support::logged(&log).len(),
        3,
        "a malformed answer is not kept"
    );
}

/// SPEC-031 §4b: a kept answer is for the same proposed text against the same base; the changes
/// it lists depend on the base, so another base asks the program again.
#[test]
fn a_kept_validation_is_for_the_same_base() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let log = install_validator(
        &fixture,
        &app,
        serde_json::json!({"answer": {"result": {"problems": []}}}),
    );
    let claims = app.core.plugin_claims().unwrap();
    let validator = claims.validator("rules.yaml").unwrap();
    let proposed = "enabled: true\n";
    let digest = files::digest(proposed.as_bytes());
    for base in [
        Some(ORIGINAL_RULES),
        Some(ORIGINAL_RULES),
        Some("enabled: maybe\n"),
        None,
    ] {
        app.core
            .validate_proposed(validator, "rules.yaml", base, proposed, &digest);
    }
    assert_eq!(crate::plugins::test_support::logged(&log).len(), 3);
}
