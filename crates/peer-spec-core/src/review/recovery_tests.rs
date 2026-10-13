//! Crash at every journaled step of proposal application, restart, classification and the
//! confirmed resolve actions (REQ-049, REQ-072.3; SCN-158, SCN-159, SCN-161, SCN-209).
//! Crashes are injected panics at process-global journal fault points; restart drops the
//! workbench (releasing its data directory) and opens it again.
use super::test_support::{ProposalFixture as Fixture, installed_completion, replacement_intent};
use super::*;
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
    /// Some file changed but not both were installed: blocked with Complete, Revert and Abandon;
    /// the files hold these contents (`None`: the name is empty because its original was moved
    /// aside).
    Partial {
        readme: Option<&'static str>,
        rules: Option<&'static str>,
    },
    /// Both files installed: settled `Applied`.
    Applied,
}

/// One crash point: the step, its phase, its occurrence and the classification it must produce.
type CrashPoint = (StepKind, Phase, u32, Expected);

/// The steps before any file is replaced, shared by every platform.
const PREPARATION_CRASH_POINTS: [CrashPoint; 12] = [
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
];

/// The exchange path's replacement steps (SPEC-007 step 4).
const EXCHANGE_CRASH_POINTS: [CrashPoint; 7] = [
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
    (StepKind::Swapped, Phase::BeforeRecord, 1, FIRST_INSTALLED),
    (StepKind::Swapped, Phase::AfterRecord, 1, FIRST_INSTALLED),
    (StepKind::SwapIntent, Phase::AfterRecord, 2, FIRST_INSTALLED),
    (StepKind::Swapped, Phase::BeforeRecord, 2, Expected::Applied),
    (StepKind::Swapped, Phase::AfterRecord, 2, Expected::Applied),
];

/// The move-aside path's replacement steps (SPEC-008 design §4.5, steps 4a and 4b), including
/// the crashes between moving an original aside and installing its stage (SCN-221).
const MOVE_ASIDE_CRASH_POINTS: [CrashPoint; 13] = [
    (
        StepKind::OriginalMoveIntent,
        Phase::BeforeRecord,
        1,
        Expected::Failed,
    ),
    (
        StepKind::OriginalMoveIntent,
        Phase::AfterRecord,
        1,
        Expected::Failed,
    ),
    (
        StepKind::OriginalMoved,
        Phase::BeforeRecord,
        1,
        FIRST_MOVED_ASIDE,
    ),
    (
        StepKind::OriginalMoved,
        Phase::AfterRecord,
        1,
        FIRST_MOVED_ASIDE,
    ),
    (
        StepKind::InstallIntent,
        Phase::BeforeRecord,
        1,
        FIRST_MOVED_ASIDE,
    ),
    (
        StepKind::InstallIntent,
        Phase::AfterRecord,
        1,
        FIRST_MOVED_ASIDE,
    ),
    (StepKind::Installed, Phase::BeforeRecord, 1, FIRST_INSTALLED),
    (StepKind::Installed, Phase::AfterRecord, 1, FIRST_INSTALLED),
    (
        StepKind::OriginalMoveIntent,
        Phase::AfterRecord,
        2,
        FIRST_INSTALLED,
    ),
    (
        StepKind::OriginalMoved,
        Phase::BeforeRecord,
        2,
        SECOND_MOVED_ASIDE,
    ),
    (
        StepKind::InstallIntent,
        Phase::AfterRecord,
        2,
        SECOND_MOVED_ASIDE,
    ),
    (
        StepKind::Installed,
        Phase::BeforeRecord,
        2,
        Expected::Applied,
    ),
    (
        StepKind::Installed,
        Phase::AfterRecord,
        2,
        Expected::Applied,
    ),
];

/// The steps after every file is installed, shared by every platform.
const SETTLEMENT_CRASH_POINTS: [CrashPoint; 5] = [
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

/// README.md installed, rules.yaml unchanged.
const FIRST_INSTALLED: Expected = Expected::Partial {
    readme: Some(REVISED_README),
    rules: Some(ORIGINAL_RULES),
};
/// README.md moved aside and not installed (its name is empty), rules.yaml unchanged.
const FIRST_MOVED_ASIDE: Expected = Expected::Partial {
    readme: None,
    rules: Some(ORIGINAL_RULES),
};
/// README.md installed, rules.yaml moved aside and not installed.
const SECOND_MOVED_ASIDE: Expected = Expected::Partial {
    readme: Some(REVISED_README),
    rules: None,
};

/// Every journaled step of the two-file fixture (README.md, then rules.yaml) on this platform,
/// before and after its row. A completion's `BeforeRecord` point is after its filesystem step.
fn crash_points() -> Vec<CrashPoint> {
    let replacement: &[CrashPoint] = match crate::platform::SOURCE_REPLACEMENT {
        crate::platform::SourceReplacement::Exchange => &EXCHANGE_CRASH_POINTS,
        crate::platform::SourceReplacement::MoveAsideThenInstall => &MOVE_ASIDE_CRASH_POINTS,
    };
    [
        &PREPARATION_CRASH_POINTS[..],
        replacement,
        &SETTLEMENT_CRASH_POINTS[..],
    ]
    .concat()
}

/// The content of a specification file, or `None` when its name is empty.
fn read_optional(fixture: &Fixture, path: &str) -> Option<String> {
    match std::fs::read_to_string(fixture.root.join("spec").join(path)) {
        Ok(content) => Some(content),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => panic!("{path}: {error}"),
    }
}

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
    crash_and_restart_with(fixture, Fixture::propose, kind, phase, occurrence)
}

/// [`crash_and_restart`] for the proposal `propose` publishes.
fn crash_and_restart_with(
    fixture: &Fixture,
    propose: impl FnOnce(&Fixture, &Workbench) -> ProposalDetail,
    kind: StepKind,
    phase: Phase,
    occurrence: u32,
) -> (Workbench, ProposalDetail) {
    let app = fixture.app();
    let proposal = propose(fixture, &app);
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

#[test]
fn a_crash_at_every_journaled_step_is_classified_after_restart() {
    for (kind, phase, occurrence, expected) in crash_points() {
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
            Expected::Partial { readme, rules } => {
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
                assert_eq!(
                    read_optional(&fixture, "README.md").as_deref(),
                    readme,
                    "{point}"
                );
                assert_eq!(
                    read_optional(&fixture, "rules.yaml").as_deref(),
                    rules,
                    "{point}"
                );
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

#[test]
fn complete_installs_the_remaining_file_and_settles_applied() {
    let fixture = Fixture::new();
    let (app, proposal) =
        crash_and_restart(&fixture, installed_completion(), Phase::AfterRecord, 1);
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
    // Each replacement of the action was journaled before it happened.
    assert_eq!(
        count(
            &fixture,
            &format!(
                "SELECT count(*) FROM operation_steps WHERE kind='{}' AND relative_path='rules.yaml'",
                replacement_intent().name()
            )
        ),
        1
    );
}

#[test]
fn revert_swaps_installed_files_back_and_settles_reverted() {
    let fixture = Fixture::new();
    let (app, proposal) =
        crash_and_restart(&fixture, installed_completion(), Phase::AfterRecord, 1);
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

#[test]
fn abandon_keeps_every_file_and_releases_the_specification() {
    let fixture = Fixture::new();
    let (app, proposal) =
        crash_and_restart(&fixture, installed_completion(), Phase::AfterRecord, 1);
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

#[test]
fn changed_files_refuse_complete_and_revert_and_keep_the_blocker() {
    let fixture = Fixture::new();
    let (app, _) = crash_and_restart(&fixture, installed_completion(), Phase::AfterRecord, 1);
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

#[test]
fn unobservable_staging_offers_abandon_only() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let crash = faults::arm(
        app.data_directory(),
        installed_completion(),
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

#[test]
fn an_unreadable_proposal_record_opens_with_a_blocker() {
    let fixture = Fixture::new();
    let (app, proposal) =
        crash_and_restart(&fixture, installed_completion(), Phase::AfterRecord, 1);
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

/// Whether this platform replaces files by moving the original aside, then installing.
fn moves_aside() -> bool {
    crate::platform::SOURCE_REPLACEMENT == crate::platform::SourceReplacement::MoveAsideThenInstall
}

/// The original slots of the single operation's private staging directory, by name.
fn original_slots(fixture: &Fixture) -> Vec<(String, String)> {
    let mut slots = Vec::new();
    for operation in std::fs::read_dir(fixture.root.join("spec/.peer-spec")).unwrap() {
        for entry in std::fs::read_dir(operation.unwrap().path()).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("original-") {
                slots.push((name, std::fs::read_to_string(entry.path()).unwrap()));
            }
        }
    }
    slots.sort();
    slots
}

#[test]
fn complete_after_a_crash_between_move_and_install_installs_both_files() {
    if !moves_aside() {
        return;
    }
    let fixture = Fixture::new();
    // SCN-221: README.md is in its original slot and its name is empty.
    let (app, proposal) =
        crash_and_restart(&fixture, StepKind::InstallIntent, Phase::AfterRecord, 1);
    assert_eq!(read_optional(&fixture, "README.md"), None);
    assert_eq!(
        original_slots(&fixture),
        [("original-0".to_owned(), ORIGINAL_README.to_owned())]
    );
    let operation = blocked_operation(&app);
    assert_eq!(
        source_blockers(&app)[0].actions,
        [
            RecoveryAction::Complete,
            RecoveryAction::Revert,
            RecoveryAction::Abandon
        ]
    );
    app.resolve_source_operation(&operation, SourceRecoveryAction::Complete)
        .unwrap();
    assert_eq!(read(&fixture, "README.md"), REVISED_README);
    assert_eq!(read(&fixture, "rules.yaml"), REVISED_RULES);
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Accepted
    );
    assert_staging_removed(&fixture);
    // README.md was not moved twice: its one move and both installs are journaled.
    assert_eq!(
        count(
            &fixture,
            "SELECT count(*) FROM operation_steps WHERE kind='OriginalMoveIntent'"
        ),
        2
    );
    assert_eq!(
        count(
            &fixture,
            "SELECT count(*) FROM operation_steps WHERE kind='Installed'"
        ),
        2
    );
}

#[test]
fn revert_after_a_crash_between_move_and_install_moves_the_original_back() {
    if !moves_aside() {
        return;
    }
    let fixture = Fixture::new();
    let (app, proposal) =
        crash_and_restart(&fixture, StepKind::OriginalMoved, Phase::AfterRecord, 1);
    let operation = blocked_operation(&app);
    app.resolve_source_operation(&operation, SourceRecoveryAction::Revert)
        .unwrap();
    assert_eq!(read(&fixture, "README.md"), ORIGINAL_README);
    assert_eq!(read(&fixture, "rules.yaml"), ORIGINAL_RULES);
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .operation_status,
        Some(SourceOperationStatus::Reverted)
    );
    assert_staging_removed(&fixture);
}

#[test]
fn revert_of_an_installed_file_restores_the_original_identity() {
    if !moves_aside() {
        return;
    }
    let fixture = Fixture::new();
    let original = crate::platform::file_index(
        &std::fs::File::open(fixture.root.join("spec/README.md")).unwrap(),
    )
    .unwrap();
    let (app, _) = crash_and_restart(&fixture, StepKind::Installed, Phase::AfterRecord, 1);
    let operation = blocked_operation(&app);
    app.resolve_source_operation(&operation, SourceRecoveryAction::Revert)
        .unwrap();
    assert_eq!(read(&fixture, "README.md"), ORIGINAL_README);
    // The original file itself is back, not a copy of its bytes.
    assert_eq!(
        crate::platform::file_index(
            &std::fs::File::open(fixture.root.join("spec/README.md")).unwrap()
        )
        .unwrap(),
        original
    );
    assert_staging_removed(&fixture);
}

#[test]
fn abandon_after_a_crash_between_move_and_install_keeps_the_original_in_its_slot() {
    if !moves_aside() {
        return;
    }
    let fixture = Fixture::new();
    let (app, _) = crash_and_restart(&fixture, StepKind::InstallIntent, Phase::AfterRecord, 1);
    let operation = blocked_operation(&app);
    app.resolve_source_operation(&operation, SourceRecoveryAction::Abandon)
        .unwrap();
    assert_eq!(read_optional(&fixture, "README.md"), None);
    assert_eq!(
        original_slots(&fixture),
        [("original-0".to_owned(), ORIGINAL_README.to_owned())]
    );
    assert_eq!(
        count(&fixture, "SELECT count(*) FROM source_reservations"),
        0
    );
}

#[test]
fn a_target_recreated_before_install_keeps_both_files_and_blocks() {
    if !moves_aside() {
        return;
    }
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let path = fixture.root.join("spec/README.md");
    // SCN-222: an editor saves README.md again after its original moved aside.
    let recreated = faults::arm_action(
        app.data_directory(),
        StepKind::InstallIntent,
        Phase::AfterRecord,
        1,
        move || std::fs::write(path, "Saved again by an editor\n").unwrap(),
    );
    let error = fixture.accept(&app, &proposal).unwrap_err();
    assert!(recreated.fired());
    assert!(
        matches!(error, WorkbenchError::RecoveryRequired(_)),
        "{error}"
    );
    assert_eq!(read(&fixture, "README.md"), "Saved again by an editor\n");
    assert_eq!(read(&fixture, "rules.yaml"), ORIGINAL_RULES);
    assert_eq!(
        original_slots(&fixture),
        [("original-0".to_owned(), ORIGINAL_README.to_owned())]
    );
    let operation = blocked_operation(&app);
    // Neither Complete nor Revert may replace the editor's file.
    for action in [SourceRecoveryAction::Complete, SourceRecoveryAction::Revert] {
        assert!(matches!(
            app.resolve_source_operation(&operation, action),
            Err(WorkbenchError::Conflict(_))
        ));
        assert_eq!(read(&fixture, "README.md"), "Saved again by an editor\n");
    }
    app.resolve_source_operation(&operation, SourceRecoveryAction::Abandon)
        .unwrap();
    assert_eq!(
        count(&fixture, "SELECT count(*) FROM source_reservations"),
        0
    );
}

#[test]
fn an_editor_holding_the_target_without_delete_sharing_settles_a_conflict_before_any_change() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let held = crate::platform::fixtures::hold_without_delete_sharing(
        &fixture.root.join("spec/README.md"),
    );
    let result = fixture.accept(&app, &proposal);
    drop(held);
    if !moves_aside() {
        // An exchange is not blocked by an open file.
        assert_eq!(result.unwrap().summary.status, ProposalStatus::Accepted);
        return;
    }
    let error = result.unwrap_err();
    assert!(matches!(error, WorkbenchError::Conflict(_)), "{error}");
    assert!(error.to_string().contains("No file was changed"), "{error}");
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .operation_status,
        Some(SourceOperationStatus::Failed)
    );
    assert_eq!(
        count(&fixture, "SELECT count(*) FROM source_reservations"),
        0
    );
    assert_staging_removed(&fixture);
    assert_eq!(read(&fixture, "README.md"), ORIGINAL_README);
    assert_eq!(read(&fixture, "rules.yaml"), ORIGINAL_RULES);
}

#[test]
fn an_editor_holding_the_target_with_delete_sharing_does_not_block_application() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let held =
        crate::platform::fixtures::hold_with_delete_sharing(&fixture.root.join("spec/README.md"));
    let accepted = fixture.accept(&app, &proposal).unwrap();
    drop(held);
    assert_eq!(accepted.summary.status, ProposalStatus::Accepted);
    assert_eq!(read(&fixture, "README.md"), REVISED_README);
    assert_eq!(read(&fixture, "rules.yaml"), REVISED_RULES);
    assert_staging_removed(&fixture);
}

#[test]
fn an_installed_file_keeps_the_access_of_its_folder() {
    let fixture = Fixture::new();
    let path = fixture.root.join("spec/README.md");
    let before = crate::platform::fixtures::access_mode(&path);
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    fixture.accept(&app, &proposal).unwrap();
    assert_eq!(read(&fixture, "README.md"), REVISED_README);
    // The stage was written in the owner-only staging folder; the installed file must not keep
    // that access.
    assert_eq!(crate::platform::fixtures::access_mode(&path), before);
    assert_eq!(
        crate::platform::fixtures::access_mode(&fixture.root.join("spec/rules.yaml")),
        before
    );
}

#[test]
fn completing_after_a_crash_before_the_access_step_restores_the_folder_access() {
    if !moves_aside() {
        return;
    }
    let fixture = Fixture::new();
    let path = fixture.root.join("spec/README.md");
    let before = crate::platform::fixtures::access_mode(&path);
    // The crash follows the install of both files, before the second access step is recorded.
    let (app, proposal) = crash_and_restart(&fixture, StepKind::Installed, Phase::BeforeRecord, 2);
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Accepted
    );
    assert_eq!(
        crate::platform::fixtures::access_mode(&fixture.root.join("spec/rules.yaml")),
        before
    );
}

// Entry kinds (SPEC-016 T5): a mixed proposal that deletes rules.yaml, modifies README.md and adds
// adrs/004-x.md in a new folder, crashed at every journaled step (SCN-316, SCN-321).

const ADDED_ADR: &str = "# ADR 4\n";
const ADR: &str = "adrs/004-x.md";

/// What the mixed proposal's three files hold after a crash (`None`: the name is empty).
#[derive(Clone, Debug, PartialEq, Eq)]
struct MixedFiles {
    readme: Option<String>,
    rules: Option<String>,
    adr: Option<String>,
}

impl MixedFiles {
    fn new(readme: Option<&str>, rules: Option<&str>, adr: Option<&str>) -> Self {
        Self {
            readme: readme.map(str::to_owned),
            rules: rules.map(str::to_owned),
            adr: adr.map(str::to_owned),
        }
    }

    /// The files as found.
    fn read(fixture: &Fixture) -> Self {
        Self {
            readme: read_optional(fixture, "README.md"),
            rules: read_optional(fixture, "rules.yaml"),
            adr: read_optional(fixture, ADR),
        }
    }

    fn original() -> Self {
        Self::new(Some(ORIGINAL_README), Some(ORIGINAL_RULES), None)
    }
}

/// The contents a partly applied mixed proposal leaves: README.md, rules.yaml, the ADR.
type MixedContents = (
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
);

/// The classification a crash of the mixed proposal must produce after restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MixedExpected {
    NotAdmitted,
    Failed,
    Partial(MixedContents),
    Applied,
}

type MixedCrashPoint = (StepKind, Phase, u32, MixedExpected);

/// rules.yaml moved aside (deleted), nothing else changed.
const RULES_DELETED: MixedExpected = MixedExpected::Partial((Some(ORIGINAL_README), None, None));
/// rules.yaml deleted and README.md moved aside, not installed.
const README_MOVED_ASIDE: MixedExpected = MixedExpected::Partial((None, None, None));
/// rules.yaml deleted and README.md installed; the ADR not installed.
const README_INSTALLED: MixedExpected = MixedExpected::Partial((Some(REVISED_README), None, None));

/// Admission, staging (README.md, then the ADR; a `Deleted` file stages nothing) and the
/// `Deleted` file's move aside, shared by every platform.
const MIXED_PREPARATION_CRASH_POINTS: [MixedCrashPoint; 15] = [
    (
        StepKind::Reserved,
        Phase::BeforeRecord,
        1,
        MixedExpected::NotAdmitted,
    ),
    (
        StepKind::Reserved,
        Phase::AfterRecord,
        1,
        MixedExpected::Failed,
    ),
    (
        StepKind::StagingIntent,
        Phase::AfterRecord,
        1,
        MixedExpected::Failed,
    ),
    (
        StepKind::StagingCreated,
        Phase::BeforeRecord,
        1,
        MixedExpected::Failed,
    ),
    (
        StepKind::StagingCreated,
        Phase::AfterRecord,
        1,
        MixedExpected::Failed,
    ),
    (
        StepKind::StageIntent,
        Phase::AfterRecord,
        1,
        MixedExpected::Failed,
    ),
    (
        StepKind::Staged,
        Phase::BeforeRecord,
        1,
        MixedExpected::Failed,
    ),
    (
        StepKind::Staged,
        Phase::AfterRecord,
        1,
        MixedExpected::Failed,
    ),
    (
        StepKind::StageIntent,
        Phase::AfterRecord,
        2,
        MixedExpected::Failed,
    ),
    (
        StepKind::Staged,
        Phase::BeforeRecord,
        2,
        MixedExpected::Failed,
    ),
    (
        StepKind::Staged,
        Phase::AfterRecord,
        2,
        MixedExpected::Failed,
    ),
    (
        StepKind::OriginalMoveIntent,
        Phase::BeforeRecord,
        1,
        MixedExpected::Failed,
    ),
    (
        StepKind::OriginalMoveIntent,
        Phase::AfterRecord,
        1,
        MixedExpected::Failed,
    ),
    (
        StepKind::OriginalMoved,
        Phase::BeforeRecord,
        1,
        RULES_DELETED,
    ),
    (
        StepKind::OriginalMoved,
        Phase::AfterRecord,
        1,
        RULES_DELETED,
    ),
];

/// README.md on the move-aside path (Windows): its own move aside and install.
const MIXED_MOVE_ASIDE_CRASH_POINTS: [MixedCrashPoint; 8] = [
    (
        StepKind::OriginalMoveIntent,
        Phase::BeforeRecord,
        2,
        RULES_DELETED,
    ),
    (
        StepKind::OriginalMoveIntent,
        Phase::AfterRecord,
        2,
        RULES_DELETED,
    ),
    (
        StepKind::OriginalMoved,
        Phase::BeforeRecord,
        2,
        README_MOVED_ASIDE,
    ),
    (
        StepKind::OriginalMoved,
        Phase::AfterRecord,
        2,
        README_MOVED_ASIDE,
    ),
    (
        StepKind::InstallIntent,
        Phase::BeforeRecord,
        1,
        README_MOVED_ASIDE,
    ),
    (
        StepKind::InstallIntent,
        Phase::AfterRecord,
        1,
        README_MOVED_ASIDE,
    ),
    (
        StepKind::Installed,
        Phase::BeforeRecord,
        1,
        README_INSTALLED,
    ),
    (StepKind::Installed, Phase::AfterRecord, 1, README_INSTALLED),
];

/// README.md on the exchange path (macOS; written here, run there): one atomic exchange.
const MIXED_EXCHANGE_CRASH_POINTS: [MixedCrashPoint; 4] = [
    (StepKind::SwapIntent, Phase::BeforeRecord, 1, RULES_DELETED),
    (StepKind::SwapIntent, Phase::AfterRecord, 1, RULES_DELETED),
    (StepKind::Swapped, Phase::BeforeRecord, 1, README_INSTALLED),
    (StepKind::Swapped, Phase::AfterRecord, 1, README_INSTALLED),
];

/// The ADR's folder and install, then settlement; `install` is the occurrence of the ADR's
/// `InstallIntent`/`Installed` (after README.md's own on the move-aside path).
fn mixed_addition_crash_points(install: u32) -> [MixedCrashPoint; 13] {
    [
        (
            StepKind::FolderIntent,
            Phase::BeforeRecord,
            1,
            README_INSTALLED,
        ),
        (
            StepKind::FolderIntent,
            Phase::AfterRecord,
            1,
            README_INSTALLED,
        ),
        (
            StepKind::FolderCreated,
            Phase::BeforeRecord,
            1,
            README_INSTALLED,
        ),
        (
            StepKind::FolderCreated,
            Phase::AfterRecord,
            1,
            README_INSTALLED,
        ),
        (
            StepKind::InstallIntent,
            Phase::BeforeRecord,
            install,
            README_INSTALLED,
        ),
        (
            StepKind::InstallIntent,
            Phase::AfterRecord,
            install,
            README_INSTALLED,
        ),
        (
            StepKind::Installed,
            Phase::BeforeRecord,
            install,
            MixedExpected::Applied,
        ),
        (
            StepKind::Installed,
            Phase::AfterRecord,
            install,
            MixedExpected::Applied,
        ),
        (
            StepKind::Verified,
            Phase::BeforeRecord,
            1,
            MixedExpected::Applied,
        ),
        (
            StepKind::SettleIntent,
            Phase::BeforeRecord,
            1,
            MixedExpected::Applied,
        ),
        (
            StepKind::SettleIntent,
            Phase::AfterRecord,
            1,
            MixedExpected::Applied,
        ),
        (
            StepKind::Settled,
            Phase::BeforeRecord,
            1,
            MixedExpected::Applied,
        ),
        (
            StepKind::Settled,
            Phase::AfterRecord,
            1,
            MixedExpected::Applied,
        ),
    ]
}

/// Every journaled step of the mixed proposal on this platform, in application order: rules.yaml
/// (`Deleted`), README.md (`Modified`), the ADR (`Added`). Only this platform's `Modified` rows
/// run; the other platform's are written beside them.
fn mixed_crash_points() -> Vec<MixedCrashPoint> {
    let (modified, install): (&[MixedCrashPoint], u32) = match crate::platform::SOURCE_REPLACEMENT {
        crate::platform::SourceReplacement::Exchange => (&MIXED_EXCHANGE_CRASH_POINTS, 1),
        crate::platform::SourceReplacement::MoveAsideThenInstall => {
            (&MIXED_MOVE_ASIDE_CRASH_POINTS, 2)
        }
    };
    [
        &MIXED_PREPARATION_CRASH_POINTS[..],
        modified,
        &mixed_addition_crash_points(install)[..],
    ]
    .concat()
}

/// Proposes the mixed change as an agent's workspace edit.
fn propose_mixed(fixture: &Fixture, app: &Workbench) -> ProposalDetail {
    fixture.propose_workspace(app, |workspace| {
        std::fs::write(workspace.join("README.md"), REVISED_README).unwrap();
        std::fs::remove_file(workspace.join("rules.yaml")).unwrap();
        std::fs::create_dir_all(workspace.join("adrs")).unwrap();
        std::fs::write(workspace.join(ADR), ADDED_ADR).unwrap();
    })
}

#[test]
fn a_crash_at_every_journaled_step_of_each_kind_is_classified_after_restart() {
    for (kind, phase, occurrence, expected) in mixed_crash_points() {
        let fixture = Fixture::new();
        let (app, proposal) =
            crash_and_restart_with(&fixture, propose_mixed, kind, phase, occurrence);
        let point = format!("{kind:?} {phase:?} {occurrence}");
        let summary = app
            .read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary;
        let reserved = count(&fixture, "SELECT count(*) FROM source_reservations");
        match expected {
            MixedExpected::NotAdmitted => {
                assert_eq!(summary.operation_status, None, "{point}");
                assert_eq!(reserved, 0, "{point}");
                assert_eq!(
                    MixedFiles::read(&fixture),
                    MixedFiles::original(),
                    "{point}"
                );
            }
            MixedExpected::Failed => {
                assert_eq!(
                    summary.operation_status,
                    Some(SourceOperationStatus::Failed),
                    "{point}"
                );
                assert_eq!(reserved, 0, "{point}");
                assert_staging_removed(&fixture);
                assert_eq!(
                    MixedFiles::read(&fixture),
                    MixedFiles::original(),
                    "{point}"
                );
            }
            MixedExpected::Partial((readme, rules, adr)) => {
                assert_eq!(
                    summary.operation_status,
                    Some(SourceOperationStatus::RecoveryRequired),
                    "{point}"
                );
                assert_eq!(
                    source_blockers(&app)[0].actions,
                    [
                        RecoveryAction::Complete,
                        RecoveryAction::Revert,
                        RecoveryAction::Abandon
                    ],
                    "{point}"
                );
                assert_eq!(
                    MixedFiles::read(&fixture),
                    MixedFiles::new(readme, rules, adr),
                    "{point}"
                );
                // Revert restores every kind from any partial state (REQ-104.4).
                app.resolve_source_operation(
                    &blocked_operation(&app),
                    SourceRecoveryAction::Revert,
                )
                .unwrap_or_else(|error| panic!("{point}: {error}"));
                assert_eq!(
                    MixedFiles::read(&fixture),
                    MixedFiles::original(),
                    "{point}"
                );
                assert_staging_removed(&fixture);
            }
            MixedExpected::Applied => {
                assert_eq!(summary.status, ProposalStatus::Accepted, "{point}");
                assert_eq!(reserved, 0, "{point}");
                assert_staging_removed(&fixture);
                assert_eq!(
                    MixedFiles::read(&fixture),
                    MixedFiles::new(Some(REVISED_README), None, Some(ADDED_ADR)),
                    "{point}"
                );
            }
        }
    }
}

/// SCN-316: killed after the deleted file was moved aside, before settlement; Revert puts the
/// original file itself back. (A proposal that only deletes is complete once its file is moved
/// aside, so it settles `Applied`; the blocker needs another file still to change.)
#[test]
fn revert_after_a_crash_between_move_aside_and_settle_restores_a_deleted_file() {
    let fixture = Fixture::new();
    let original = crate::platform::file_index(
        &std::fs::File::open(fixture.root.join("spec/rules.yaml")).unwrap(),
    )
    .unwrap();
    let propose = |fixture: &Fixture, app: &Workbench| {
        fixture.propose_workspace(app, |workspace| {
            std::fs::write(workspace.join("README.md"), REVISED_README).unwrap();
            std::fs::remove_file(workspace.join("rules.yaml")).unwrap();
        })
    };
    let (app, proposal) = crash_and_restart_with(
        &fixture,
        propose,
        StepKind::OriginalMoved,
        Phase::AfterRecord,
        1,
    );
    assert_eq!(read_optional(&fixture, "rules.yaml"), None);
    assert_eq!(
        source_blockers(&app)[0].actions,
        [
            RecoveryAction::Complete,
            RecoveryAction::Revert,
            RecoveryAction::Abandon
        ]
    );
    app.resolve_source_operation(&blocked_operation(&app), SourceRecoveryAction::Revert)
        .unwrap();
    assert_eq!(read(&fixture, "rules.yaml"), ORIGINAL_RULES);
    assert_eq!(read(&fixture, "README.md"), ORIGINAL_README);
    assert_eq!(
        crate::platform::file_index(
            &std::fs::File::open(fixture.root.join("spec/rules.yaml")).unwrap()
        )
        .unwrap(),
        original
    );
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .operation_status,
        Some(SourceOperationStatus::Reverted)
    );
    assert_staging_removed(&fixture);
}

/// SCN-317 after admission: a file that appears at an `Added` path once the operation holds the
/// specification is never replaced; the partly applied operation needs a decision.
#[test]
fn a_target_created_after_admission_blocks_an_added_install() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::write(workspace.join("README.md"), REVISED_README).unwrap();
        std::fs::create_dir_all(workspace.join("adrs")).unwrap();
        std::fs::write(workspace.join(ADR), ADDED_ADR).unwrap();
    });
    let path = fixture.root.join("spec").join(ADR);
    let created = faults::arm_action(
        app.data_directory(),
        StepKind::FolderCreated,
        Phase::AfterRecord,
        1,
        move || std::fs::write(path, "Created by an editor\n").unwrap(),
    );
    let error = fixture.accept(&app, &proposal).unwrap_err();
    assert!(created.fired());
    assert!(
        matches!(error, WorkbenchError::RecoveryRequired(_)),
        "{error}"
    );
    assert_eq!(read(&fixture, ADR), "Created by an editor\n");
    assert_eq!(read(&fixture, "README.md"), REVISED_README);
    let operation = blocked_operation(&app);
    assert!(matches!(
        app.resolve_source_operation(&operation, SourceRecoveryAction::Complete),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(read(&fixture, ADR), "Created by an editor\n");
    app.resolve_source_operation(&operation, SourceRecoveryAction::Revert)
        .unwrap();
    assert_eq!(read(&fixture, "README.md"), ORIGINAL_README);
    assert_eq!(read(&fixture, ADR), "Created by an editor\n");
    assert_eq!(
        count(&fixture, "SELECT count(*) FROM source_reservations"),
        0
    );
    assert_staging_removed(&fixture);
}

/// Complete moves the remaining deleted file aside, creates the new folder (or takes over the one
/// an interrupted step created) and installs the added file.
#[test]
fn complete_finishes_added_and_deleted_files() {
    // After the first deletion; after the folder was created, before its completion row.
    for (kind, phase) in [
        (StepKind::OriginalMoved, Phase::AfterRecord),
        (StepKind::FolderCreated, Phase::BeforeRecord),
    ] {
        let fixture = Fixture::new();
        let propose = |fixture: &Fixture, app: &Workbench| {
            fixture.propose_workspace(app, |workspace| {
                std::fs::remove_file(workspace.join("README.md")).unwrap();
                std::fs::remove_file(workspace.join("rules.yaml")).unwrap();
                std::fs::create_dir_all(workspace.join("adrs")).unwrap();
                std::fs::write(workspace.join(ADR), ADDED_ADR).unwrap();
            })
        };
        let (app, proposal) = crash_and_restart_with(&fixture, propose, kind, phase, 1);
        let point = format!("{kind:?} {phase:?}");
        app.resolve_source_operation(&blocked_operation(&app), SourceRecoveryAction::Complete)
            .unwrap_or_else(|error| panic!("{point}: {error}"));
        assert_eq!(read_optional(&fixture, "README.md"), None, "{point}");
        assert_eq!(read_optional(&fixture, "rules.yaml"), None, "{point}");
        assert_eq!(read(&fixture, ADR), ADDED_ADR, "{point}");
        assert_eq!(
            app.read_proposal(&proposal.summary.proposal_id)
                .unwrap()
                .summary
                .status,
            ProposalStatus::Accepted,
            "{point}"
        );
        assert_staging_removed(&fixture);
    }
}
