//! Disposable filesystem/SQLite failures exercise staging ownership and restartable cleanup.
use super::{test_support::ProposalFixture as Fixture, *};
use crate::journal::{Phase, StepKind, faults};
use std::path::{Path, PathBuf};

fn operation_directory(root: &Path) -> PathBuf {
    let entries = std::fs::read_dir(root.join("spec/.peer-spec"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(entries.len(), 1);
    entries[0].clone()
}

/// The staging directory is gone and the only operation journaled `Settled` without a pending
/// cleanup diagnostic.
fn assert_clean(fixture: &Fixture) {
    assert_eq!(
        std::fs::read_dir(fixture.root.join("spec/.peer-spec"))
            .unwrap()
            .count(),
        0
    );
    let database = fixture.database();
    let journal: String = database
        .query_row("SELECT journal FROM source_operations", [], |row| {
            row.get(0)
        })
        .unwrap();
    let operation: SourceOperation = serde_json::from_str(&journal).unwrap();
    assert!(operation.cleanup_diagnostic.is_none());
    let settled: i64 = database
        .query_row(
            "SELECT count(*) FROM operation_steps WHERE operation_id=?1 AND kind='Settled'",
            [&operation.id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(settled, 1);
}

#[cfg_attr(not(unix), ignore = "needs the Windows install steps (T1.10)")]
#[test]
fn accepted_stages_are_private_and_reclaimed_without_removing_history_or_unowned_files() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let old_file = fixture.root.join("spec/.peer-spec-apply-existing");
    std::fs::write(&old_file, "Manually managed old file").unwrap();
    let root = fixture.root.clone();
    let observed = faults::arm_action(
        app.data_directory(),
        StepKind::SettleIntent,
        Phase::AfterRecord,
        1,
        move || {
            let directory = operation_directory(&root);
            assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 2);
            let sources = std::fs::read_dir(root.join("spec"))
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect::<Vec<_>>();
            assert_eq!(sources.len(), 4); // Two source files, one existing file, one private directory.
        },
    );
    assert_eq!(
        fixture.accept(&app, &proposal).unwrap().summary.status,
        ProposalStatus::Accepted
    );
    assert!(observed.fired());
    assert_clean(&fixture);
    assert_eq!(
        std::fs::read_to_string(&old_file).unwrap(),
        "Manually managed old file"
    );
    assert_eq!(
        app.list_documents(&fixture.specification_id).unwrap().len(),
        2
    );
    drop(app);
    let app = fixture.app();
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .files[0]
            .before_source,
        "# Original\r\nCafé 🚀\r\n"
    );
    assert_clean(&fixture);
}

#[cfg_attr(not(unix), ignore = "needs the Windows install steps (T1.10)")]
#[test]
fn changed_staging_is_retained_and_cleanup_retries_without_touching_newer_source() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let root = fixture.root.clone();
    let changed = faults::arm_action(
        app.data_directory(),
        StepKind::SettleIntent,
        Phase::AfterRecord,
        1,
        move || {
            let directory = operation_directory(&root);
            let first = std::fs::read_dir(directory)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .find(|path| path.to_string_lossy().ends_with("-0"))
                .unwrap();
            std::fs::write(first, "Unexpected bytes must survive").unwrap();
        },
    );
    let accepted = fixture.accept(&app, &proposal).unwrap();
    assert!(changed.fired());
    assert_eq!(accepted.summary.status, ProposalStatus::Accepted);
    assert_eq!(
        accepted.summary.operation_status,
        Some(SourceOperationStatus::Applied)
    );
    assert!(
        accepted
            .summary
            .diagnostic
            .unwrap()
            .contains("cleanup is pending")
    );
    let directory = operation_directory(&fixture.root);
    let first = std::fs::read_dir(&directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().ends_with("-0"))
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(&first).unwrap(),
        "Unexpected bytes must survive"
    );
    std::fs::write(fixture.root.join("spec/README.md"), "Newer source").unwrap();
    drop(app);
    let app = fixture.app();
    assert_eq!(
        std::fs::read_to_string(&first).unwrap(),
        "Unexpected bytes must survive"
    );
    assert_eq!(
        app.list_documents(&fixture.specification_id).unwrap().len(),
        2
    );
    // Restore the journalled bytes in the same file; restart may now remove the redundant copy.
    std::fs::write(&first, &proposal.files[0].before_source).unwrap();
    drop(app);
    let app = fixture.app();
    assert_clean(&fixture);
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
        "Newer source"
    );
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Accepted
    );
}

#[cfg_attr(not(unix), ignore = "needs the Windows install steps (T1.10)")]
#[test]
fn cleanup_resumes_after_its_settled_receipt_fails() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let database = fixture.database();
    database
        .execute_batch(
            "CREATE TRIGGER fail_cleanup BEFORE INSERT ON operation_steps WHEN NEW.kind='Settled'
             BEGIN SELECT RAISE(ABORT,'injected cleanup receipt failure'); END;",
        )
        .unwrap();
    assert!(matches!(
        fixture.accept(&app, &proposal),
        Err(WorkbenchError::Storage(_))
    ));
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Accepted
    );
    assert_eq!(
        database
            .query_row("SELECT count(*) FROM source_reservations", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    database
        .execute_batch("DROP TRIGGER fail_cleanup;")
        .unwrap();
    drop(app);
    let app = fixture.app();
    assert_clean(&fixture);
    assert_eq!(
        fixture.accept(&app, &proposal).unwrap().summary.status,
        ProposalStatus::Accepted
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
        "enabled: true\n"
    );
}

#[test]
fn interrupted_preparation_reclaims_verified_unused_stages_after_restart() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let crash = faults::arm(
        app.data_directory(),
        StepKind::SwapIntent,
        Phase::AfterRecord,
        1,
    );
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || fixture.accept(&app, &proposal)
        ))
        .is_err()
    );
    assert!(crash.fired());
    assert_eq!(
        std::fs::read_dir(operation_directory(&fixture.root))
            .unwrap()
            .count(),
        2
    );
    drop(app);
    let app = fixture.app();
    assert_clean(&fixture);
    let detail = app.read_proposal(&proposal.summary.proposal_id).unwrap();
    assert_eq!(
        detail.summary.operation_status,
        Some(SourceOperationStatus::Failed)
    );
    assert_eq!(detail.summary.status, ProposalStatus::Conflicted);
    assert_eq!(
        fixture
            .database()
            .query_row("SELECT count(*) FROM source_reservations", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    app.recover_source_review(&fixture.specification_id)
        .unwrap();
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .operation_status,
        Some(SourceOperationStatus::Failed)
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
        "enabled: false\n"
    );
}

#[cfg_attr(not(unix), ignore = "needs the Windows install steps (T1.10)")]
#[test]
fn replaced_staging_identity_symlinks_and_unknown_contents_are_never_deleted() {
    for replacement in ["identity", "symlink", "extra"] {
        let fixture = Fixture::new();
        let app = fixture.app();
        let proposal = fixture.propose(&app);
        let root = fixture.root.clone();
        let replaced = faults::arm_action(
            app.data_directory(),
            StepKind::SettleIntent,
            Phase::AfterRecord,
            1,
            move || {
                let directory = operation_directory(&root);
                match replacement {
                    "identity" => {
                        std::fs::rename(&directory, root.join("retained-staging")).unwrap();
                        std::fs::create_dir(&directory).unwrap();
                        std::fs::write(directory.join("unknown"), "Keep").unwrap();
                    }
                    "symlink" => {
                        std::fs::rename(&directory, root.join("retained-staging")).unwrap();
                        crate::platform::symlink(root.join("retained-staging"), &directory)
                            .unwrap();
                    }
                    "extra" => std::fs::write(directory.join("unknown"), "Keep").unwrap(),
                    _ => unreachable!(),
                }
            },
        );
        let result = fixture.accept(&app, &proposal).unwrap();
        assert!(replaced.fired());
        assert_eq!(result.summary.status, ProposalStatus::Accepted);
        assert!(
            result
                .summary
                .diagnostic
                .unwrap()
                .contains("cleanup is pending")
        );
        drop(app);
        let app = fixture.app();
        assert!(
            app.read_proposal(&proposal.summary.proposal_id)
                .unwrap()
                .summary
                .diagnostic
                .is_some()
        );
        let directory = operation_directory(&fixture.root);
        if replacement == "symlink" {
            assert!(
                std::fs::symlink_metadata(&directory)
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
            assert_eq!(
                std::fs::read_dir(fixture.root.join("retained-staging"))
                    .unwrap()
                    .count(),
                2
            );
        } else {
            assert_eq!(
                std::fs::read_to_string(directory.join("unknown")).unwrap(),
                "Keep"
            );
        }
    }
}

#[test]
fn a_symlinked_staging_container_cannot_write_outside_the_specification() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let outside = fixture.root.join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("sentinel"), "Keep").unwrap();
    crate::platform::symlink(&outside, fixture.root.join("spec/.peer-spec")).unwrap();
    // Nothing was exchanged, so the operation settles failed and releases the specification.
    assert!(fixture.accept(&app, &proposal).is_err());
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .operation_status,
        Some(SourceOperationStatus::Failed)
    );
    drop(app);
    let _app = fixture.app();
    assert_eq!(std::fs::read_dir(outside).unwrap().count(), 1);
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
        "enabled: false\n"
    );
    assert_eq!(
        fixture
            .database()
            .query_row("SELECT count(*) FROM source_reservations", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}
