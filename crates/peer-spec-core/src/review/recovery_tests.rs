//! Crash at every journaled step of proposal application, restart, classification and the
//! confirmed resolve actions (REQ-049, REQ-072.3; SCN-158, SCN-159, SCN-161, SCN-209).
//! Crashes are injected panics at process-global journal fault points; restart drops the
//! workbench (releasing its data directory) and opens it again.
use super::{test_support::ProposalFixture as Fixture, *};
use crate::journal::{Phase, StepKind, faults};
use crate::{RecoveryAction, RecoveryBlocker, RecoveryBlockerKind, RecoveryScope};

const ORIGINAL_README: &str = "# Original\r\nCafé 🚀\r\n";
const REVISED_README: &str = "# Revised\r\nCafé 🚀\r\n";
const ORIGINAL_RULES: &str = "enabled: false\n";
const REVISED_RULES: &str = "enabled: true\n";

/// The classification a crash point must produce after restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expected {
    /// The crash rolled back the admission: no operation exists.
    NotAdmitted,
    /// No file changed: settled `Failed`, staging removed, reservation released.
    Failed,
    /// One of two files installed: blocked with Complete, Revert and Abandon.
    Partial,
    /// Both files installed: settled `Applied`.
    Applied,
}

/// Every journaled step of the two-file fixture (README.md, then rules.yaml), before and after
/// its row. A completion's `BeforeRecord` point is after its filesystem step.
const CRASH_POINTS: [(StepKind, Phase, u32, Expected); 24] = [
    (
        StepKind::Reserved,
        Phase::BeforeRecord,
        1,
        Expected::NotAdmitted,
    ),
    (StepKind::Reserved, Phase::AfterRecord, 1, Expected::Failed),
    (
        StepKind::StagingIntent,
        Phase::BeforeRecord,
        1,
        Expected::Failed,
    ),
    (
        StepKind::StagingIntent,
        Phase::AfterRecord,
        1,
        Expected::Failed,
    ),
    (
        StepKind::StagingCreated,
        Phase::BeforeRecord,
        1,
        Expected::Failed,
    ),
    (
        StepKind::StagingCreated,
        Phase::AfterRecord,
        1,
        Expected::Failed,
    ),
    (
        StepKind::StageIntent,
        Phase::AfterRecord,
        1,
        Expected::Failed,
    ),
    (StepKind::Staged, Phase::BeforeRecord, 1, Expected::Failed),
    (StepKind::Staged, Phase::AfterRecord, 1, Expected::Failed),
    (
        StepKind::StageIntent,
        Phase::AfterRecord,
        2,
        Expected::Failed,
    ),
    (StepKind::Staged, Phase::BeforeRecord, 2, Expected::Failed),
    (StepKind::Staged, Phase::AfterRecord, 2, Expected::Failed),
    (
        StepKind::SwapIntent,
        Phase::BeforeRecord,
        1,
        Expected::Failed,
    ),
    (
        StepKind::SwapIntent,
        Phase::AfterRecord,
        1,
        Expected::Failed,
    ),
    (StepKind::Swapped, Phase::BeforeRecord, 1, Expected::Partial),
    (StepKind::Swapped, Phase::AfterRecord, 1, Expected::Partial),
    (
        StepKind::SwapIntent,
        Phase::AfterRecord,
        2,
        Expected::Partial,
    ),
    (StepKind::Swapped, Phase::BeforeRecord, 2, Expected::Applied),
    (StepKind::Swapped, Phase::AfterRecord, 2, Expected::Applied),
    (
        StepKind::Verified,
        Phase::BeforeRecord,
        1,
        Expected::Applied,
    ),
    (
        StepKind::SettleIntent,
        Phase::BeforeRecord,
        1,
        Expected::Applied,
    ),
    (
        StepKind::SettleIntent,
        Phase::AfterRecord,
        1,
        Expected::Applied,
    ),
    (StepKind::Settled, Phase::BeforeRecord, 1, Expected::Applied),
    (StepKind::Settled, Phase::AfterRecord, 1, Expected::Applied),
];

fn read(fixture: &Fixture, path: &str) -> String {
    std::fs::read_to_string(fixture.root.join("spec").join(path)).unwrap()
}

fn count(fixture: &Fixture, sql: &str) -> i64 {
    fixture
        .database()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

/// Accepts with a crash armed at one point, asserts it fired, then restarts.
fn crash_and_restart(
    fixture: &Fixture,
    kind: StepKind,
    phase: Phase,
    occurrence: u32,
) -> (Workbench, ProposalDetail) {
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let crash = faults::arm(app.data_directory(), kind, phase, occurrence);
    let accepted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fixture.accept(&app, &proposal)
    }));
    assert!(
        accepted.is_err(),
        "{kind:?} {phase:?} {occurrence} did not crash"
    );
    assert!(crash.fired(), "{kind:?} {phase:?} {occurrence} never fired");
    drop(app);
    (fixture.app(), proposal)
}

fn source_blockers(app: &Workbench) -> Vec<RecoveryBlocker> {
    app.recovery_blockers()
        .unwrap()
        .into_iter()
        .filter(|blocker| matches!(blocker.kind, RecoveryBlockerKind::SourceOperation { .. }))
        .collect()
}

fn blocked_operation(app: &Workbench) -> String {
    let blockers = source_blockers(app);
    assert_eq!(blockers.len(), 1);
    match &blockers[0].kind {
        RecoveryBlockerKind::SourceOperation { operation_id, .. } => operation_id.clone(),
        _ => unreachable!("filtered to source operations"),
    }
}

/// The staging directory is gone and the operation journaled `Settled` with no pending cleanup.
fn assert_staging_removed(fixture: &Fixture) {
    let container = fixture.root.join("spec/.peer-spec");
    if container.exists() {
        assert_eq!(std::fs::read_dir(container).unwrap().count(), 0);
    }
    assert_eq!(
        count(
            fixture,
            "SELECT count(*) FROM operation_steps WHERE kind='Settled'"
        ),
        1
    );
}

#[cfg_attr(not(unix), ignore = "needs the Windows install steps (T1.10)")]
#[test]
fn a_crash_at_every_journaled_step_is_classified_after_restart() {
    for (kind, phase, occurrence, expected) in CRASH_POINTS {
        let fixture = Fixture::new();
        let (app, proposal) = crash_and_restart(&fixture, kind, phase, occurrence);
        let point = format!("{kind:?} {phase:?} {occurrence}");
        let summary = app
            .read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary;
        let reserved = count(&fixture, "SELECT count(*) FROM source_reservations");
        match expected {
            Expected::NotAdmitted => {
                assert_eq!(
                    count(&fixture, "SELECT count(*) FROM source_operations"),
                    0,
                    "{point}"
                );
                assert_eq!(summary.status, ProposalStatus::Pending, "{point}");
                assert_eq!(reserved, 0, "{point}");
                assert_eq!(read(&fixture, "README.md"), ORIGINAL_README, "{point}");
            }
            Expected::Failed => {
                // REQ-049.1, SCN-158, SCN-209: released, staging removed, no lasting diagnostic.
                assert_eq!(
                    summary.operation_status,
                    Some(SourceOperationStatus::Failed),
                    "{point}"
                );
                assert_eq!(summary.status, ProposalStatus::Conflicted, "{point}");
                assert_eq!(reserved, 0, "{point}");
                assert!(source_blockers(&app).is_empty(), "{point}");
                assert_staging_removed(&fixture);
                assert_eq!(read(&fixture, "README.md"), ORIGINAL_README, "{point}");
                assert_eq!(read(&fixture, "rules.yaml"), ORIGINAL_RULES, "{point}");
                assert!(
                    !summary
                        .diagnostic
                        .unwrap_or_default()
                        .contains("cleanup is pending"),
                    "{point}"
                );
            }
            Expected::Partial => {
                // REQ-049.2, SCN-159: reserved with all three actions; files as found.
                assert_eq!(
                    summary.operation_status,
                    Some(SourceOperationStatus::RecoveryRequired),
                    "{point}"
                );
                assert_eq!(reserved, 1, "{point}");
                let blockers = source_blockers(&app);
                assert_eq!(blockers.len(), 1, "{point}");
                assert_eq!(
                    blockers[0].scope,
                    RecoveryScope::Specification {
                        specification_id: fixture.specification_id.clone()
                    }
                );
                assert_eq!(
                    blockers[0].actions,
                    [
                        RecoveryAction::Complete,
                        RecoveryAction::Revert,
                        RecoveryAction::Abandon
                    ],
                    "{point}"
                );
                assert_eq!(read(&fixture, "README.md"), REVISED_README, "{point}");
                assert_eq!(read(&fixture, "rules.yaml"), ORIGINAL_RULES, "{point}");
            }
            Expected::Applied => {
                assert_eq!(summary.status, ProposalStatus::Accepted, "{point}");
                assert_eq!(reserved, 0, "{point}");
                assert_staging_removed(&fixture);
                assert_eq!(read(&fixture, "README.md"), REVISED_README, "{point}");
                assert_eq!(read(&fixture, "rules.yaml"), REVISED_RULES, "{point}");
            }
        }
    }
}

#[cfg_attr(not(unix), ignore = "needs the Windows install steps (T1.10)")]
#[test]
fn complete_installs_the_remaining_file_and_settles_applied() {
    let fixture = Fixture::new();
    let (app, proposal) = crash_and_restart(&fixture, StepKind::Swapped, Phase::AfterRecord, 1);
    let operation = blocked_operation(&app);
    app.resolve_source_operation(&operation, SourceRecoveryAction::Complete)
        .unwrap();
    assert_eq!(read(&fixture, "README.md"), REVISED_README);
    assert_eq!(read(&fixture, "rules.yaml"), REVISED_RULES);
    let summary = app
        .read_proposal(&proposal.summary.proposal_id)
        .unwrap()
        .summary;
    assert_eq!(summary.status, ProposalStatus::Accepted);
    assert_eq!(
        count(&fixture, "SELECT count(*) FROM source_reservations"),
        0
    );
    assert_staging_removed(&fixture);
    // Each exchange of the action was journaled before it happened.
    assert_eq!(
        count(
            &fixture,
            "SELECT count(*) FROM operation_steps WHERE kind='SwapIntent' AND relative_path='rules.yaml'"
        ),
        1
    );
}

#[cfg_attr(not(unix), ignore = "needs the Windows install steps (T1.10)")]
#[test]
fn revert_swaps_installed_files_back_and_settles_reverted() {
    let fixture = Fixture::new();
    let (app, proposal) = crash_and_restart(&fixture, StepKind::Swapped, Phase::AfterRecord, 1);
    let operation = blocked_operation(&app);
    app.resolve_source_operation(&operation, SourceRecoveryAction::Revert)
        .unwrap();
    assert_eq!(read(&fixture, "README.md"), ORIGINAL_README);
    assert_eq!(read(&fixture, "rules.yaml"), ORIGINAL_RULES);
    let summary = app
        .read_proposal(&proposal.summary.proposal_id)
        .unwrap()
        .summary;
    assert_eq!(
        summary.operation_status,
        Some(SourceOperationStatus::Reverted)
    );
    assert_eq!(
        count(&fixture, "SELECT count(*) FROM source_reservations"),
        0
    );
    assert_eq!(
        count(
            &fixture,
            "SELECT count(*) FROM operation_steps WHERE kind IN ('RevertIntent','Reverted')"
        ),
        2
    );
    assert_staging_removed(&fixture);
    // The specification accepts a new proposal again.
    let fresh = fixture.propose(&app);
    fixture.accept(&app, &fresh).unwrap();
    assert_eq!(read(&fixture, "rules.yaml"), REVISED_RULES);
}

#[cfg_attr(not(unix), ignore = "needs the Windows install steps (T1.10)")]
#[test]
fn abandon_keeps_every_file_and_releases_the_specification() {
    let fixture = Fixture::new();
    let (app, proposal) = crash_and_restart(&fixture, StepKind::Swapped, Phase::AfterRecord, 1);
    let operation = blocked_operation(&app);
    app.resolve_source_operation(&operation, SourceRecoveryAction::Abandon)
        .unwrap();
    assert_eq!(read(&fixture, "README.md"), REVISED_README);
    assert_eq!(read(&fixture, "rules.yaml"), ORIGINAL_RULES);
    // The private staging with the displaced original is kept as evidence.
    assert_eq!(
        std::fs::read_dir(fixture.root.join("spec/.peer-spec"))
            .unwrap()
            .count(),
        1
    );
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .operation_status,
        Some(SourceOperationStatus::Abandoned)
    );
    assert_eq!(
        count(&fixture, "SELECT count(*) FROM source_reservations"),
        0
    );
    assert!(source_blockers(&app).is_empty());
    assert!(matches!(
        app.resolve_source_operation(&operation, SourceRecoveryAction::Abandon),
        Err(WorkbenchError::Conflict(_))
    ));
}

#[cfg_attr(not(unix), ignore = "needs the Windows install steps (T1.10)")]
#[test]
fn changed_files_refuse_complete_and_revert_and_keep_the_blocker() {
    let fixture = Fixture::new();
    let (app, _) = crash_and_restart(&fixture, StepKind::Swapped, Phase::AfterRecord, 1);
    let operation = blocked_operation(&app);
    std::fs::write(fixture.root.join("spec/rules.yaml"), "edited: elsewhere\n").unwrap();
    assert!(matches!(
        app.resolve_source_operation(&operation, SourceRecoveryAction::Complete),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(read(&fixture, "rules.yaml"), "edited: elsewhere\n");
    std::fs::write(
        fixture.root.join("spec/README.md"),
        "Edited after install\n",
    )
    .unwrap();
    assert!(matches!(
        app.resolve_source_operation(&operation, SourceRecoveryAction::Revert),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(read(&fixture, "README.md"), "Edited after install\n");
    // Still blocked, with every action, and Abandon still releases it.
    assert_eq!(source_blockers(&app)[0].actions.len(), 3);
    assert_eq!(
        count(&fixture, "SELECT count(*) FROM source_reservations"),
        1
    );
    app.resolve_source_operation(&operation, SourceRecoveryAction::Abandon)
        .unwrap();
    assert_eq!(
        count(&fixture, "SELECT count(*) FROM source_reservations"),
        0
    );
}

#[cfg_attr(not(unix), ignore = "needs the Windows install steps (T1.10)")]
#[test]
fn unobservable_staging_offers_abandon_only() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let crash = faults::arm(
        app.data_directory(),
        StepKind::Swapped,
        Phase::AfterRecord,
        1,
    );
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            fixture.accept(&app, &proposal)
        }))
        .is_err()
    );
    assert!(crash.fired());
    drop(app);
    std::fs::rename(
        fixture.root.join("spec/.peer-spec"),
        fixture.root.join("moved-staging"),
    )
    .unwrap();
    let app = fixture.app();
    let blockers = source_blockers(&app);
    assert_eq!(blockers.len(), 1);
    assert!(matches!(
        blockers[0].kind,
        RecoveryBlockerKind::SourceOperation {
            recovery: SourceRecoveryKind::Unobservable,
            ..
        }
    ));
    assert_eq!(blockers[0].actions, [RecoveryAction::Abandon]);
    let operation = blocked_operation(&app);
    assert!(matches!(
        app.resolve_source_operation(&operation, SourceRecoveryAction::Complete),
        Err(WorkbenchError::InvalidInput(_))
    ));
    app.resolve_source_operation(&operation, SourceRecoveryAction::Abandon)
        .unwrap();
    assert_eq!(
        count(&fixture, "SELECT count(*) FROM source_reservations"),
        0
    );
    assert_eq!(read(&fixture, "README.md"), REVISED_README);
}

#[cfg_attr(not(unix), ignore = "needs the Windows install steps (T1.10)")]
#[test]
fn an_unreadable_proposal_record_opens_with_a_blocker() {
    let fixture = Fixture::new();
    let (app, proposal) = crash_and_restart(&fixture, StepKind::Swapped, Phase::AfterRecord, 1);
    drop(app);
    fixture
        .database()
        .execute(
            "UPDATE proposals SET evidence=json_set(evidence,'$.summary.rationale','tampered') WHERE id=?1",
            [&proposal.summary.proposal_id],
        )
        .unwrap();
    // SCN-161: the app opens; the specification shows a blocker; other reads work.
    let app = fixture.app();
    assert!(app.list_catalog().is_ok());
    let blockers = source_blockers(&app);
    assert_eq!(blockers.len(), 1);
    assert_eq!(blockers[0].actions, [RecoveryAction::Abandon]);
    let operation = blocked_operation(&app);
    app.resolve_source_operation(&operation, SourceRecoveryAction::Abandon)
        .unwrap();
    assert_eq!(
        count(&fixture, "SELECT count(*) FROM source_reservations"),
        0
    );
}

#[cfg_attr(not(unix), ignore = "needs the Windows install steps (T1.10)")]
#[test]
fn a_target_changed_during_application_settles_failed_and_releases_at_once() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let path = fixture.root.join("spec/README.md");
    // After staging, before any exchange, an editor saves the first target (SCN-158).
    let edited = faults::arm_action(
        app.data_directory(),
        StepKind::Staged,
        Phase::AfterRecord,
        2,
        move || std::fs::write(path, "Saved by an editor\n").unwrap(),
    );
    let error = fixture.accept(&app, &proposal).unwrap_err();
    assert!(edited.fired());
    assert!(matches!(error, WorkbenchError::Conflict(_)), "{error}");
    assert!(error.to_string().contains("No file was changed"), "{error}");
    assert_eq!(
        count(&fixture, "SELECT count(*) FROM source_reservations"),
        0
    );
    assert_staging_removed(&fixture);
    assert_eq!(read(&fixture, "README.md"), "Saved by an editor\n");
    assert_eq!(read(&fixture, "rules.yaml"), ORIGINAL_RULES);
    // The next proposal can be reviewed and accepted.
    let fresh = app
        .publish_run_proposal(
            &fixture.run_id,
            &uuid::Uuid::new_v4().to_string(),
            None,
            "Only configuration",
            vec![fixture.edits().remove(1)],
        )
        .unwrap();
    fixture.accept(&app, &fresh).unwrap();
    assert_eq!(read(&fixture, "rules.yaml"), REVISED_RULES);
}

#[test]
fn conflict_evidence_retains_affected_files_only() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    std::fs::write(
        fixture.root.join("spec/unrelated.md"),
        "Unrelated document\n",
    )
    .unwrap();
    std::fs::write(
        fixture.root.join("spec/README.md"),
        "# Original\r\nCafé 🚀\r\nLater line\r\n",
    )
    .unwrap();
    assert!(matches!(
        fixture.accept(&app, &proposal),
        Err(WorkbenchError::Conflict(_))
    ));
    let inventory: String = fixture
        .database()
        .query_row("SELECT inventory FROM proposal_conflicts", [], |row| {
            row.get(0)
        })
        .unwrap();
    let entries: Vec<SourceEntry> = serde_json::from_str(&inventory).unwrap();
    let mut paths = entries
        .iter()
        .map(|entry| entry.relative_path.as_str())
        .collect::<Vec<_>>();
    paths.sort();
    assert_eq!(paths, ["README.md", "rules.yaml"]);
}

#[test]
fn a_retention_failure_is_appended_to_the_primary_preview_error() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    std::fs::write(fixture.root.join("spec/README.md"), [0xff, 0xfe, b'\n']).unwrap();
    fixture
        .database()
        .execute_batch(
            "CREATE TRIGGER fail_retention BEFORE INSERT ON proposal_conflicts
             BEGIN SELECT RAISE(ABORT,'injected retention failure'); END;",
        )
        .unwrap();
    let error = fixture.accept(&app, &proposal).unwrap_err();
    let message = error.to_string();
    // F-10: the preview's own error stays primary; the retention failure is appended.
    assert!(matches!(error, WorkbenchError::Conflict(_)), "{message}");
    assert!(message.contains("not valid UTF-8"), "{message}");
    assert!(
        message.contains("Conflict evidence was not retained"),
        "{message}"
    );
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Conflicted
    );
}
