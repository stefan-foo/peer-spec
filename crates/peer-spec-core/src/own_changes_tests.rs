//! Own changes (SPEC-024 T3.1): writing and recording, refusals, the shared source reservation,
//! interrupted writes and their recovery, the objects the journal names, undo, redo and restore,
//! and an agent proposal for a file changed since by an own change (SCN-577's core part).
use super::*;
use crate::journal::{Phase, StepKind, faults};
use crate::review::test_support::{ProposalFixture as Fixture, installed_completion};
use crate::{HistorySide, RecoveryAction, RecoveryBlockerKind};
use std::collections::HashSet;

const ORIGINAL_README: &str = "# Original\r\nCafé 🚀\r\n";
const EDITED_README: &str = "# Original\r\nCafé 🚀 tonight\r\n";

fn readme(fixture: &Fixture) -> String {
    std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap()
}

fn digest(text: &str) -> String {
    files::digest(text.as_bytes())
}

fn record(summary: &str) -> OwnChangeRecord {
    OwnChangeRecord {
        kind: OwnChangeKind::OwnChange,
        summary: summary.into(),
        undoes: None,
    }
}

fn edit(
    app: &Workbench,
    fixture: &Fixture,
    from: &str,
    to: &str,
) -> Result<OwnChangeReceipt, WorkbenchError> {
    write_own_change(
        &app.core,
        &fixture.specification_id,
        "README.md",
        &digest(from),
        to.as_bytes(),
        record("Text “Café 🚀” → “Café 🚀 tonight”"),
    )
}

fn count(fixture: &Fixture, sql: &str) -> i64 {
    fixture
        .database()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

fn refusal(error: WorkbenchError) -> OwnChangeRefusal {
    match error {
        WorkbenchError::OwnChangeRefused { refusal, .. } => refusal,
        error => panic!("not an own change refusal: {error}"),
    }
}

/// The staging container holds no operation folder.
fn assert_no_staging(fixture: &Fixture) {
    let container = fixture.root.join("spec/.peer-spec");
    if container.exists() {
        assert_eq!(std::fs::read_dir(container).unwrap().count(), 0);
    }
}

#[test]
fn an_own_change_is_written_and_recorded_with_no_operation_left() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let receipt = edit(&app, &fixture, ORIGINAL_README, EDITED_README).unwrap();
    assert_eq!(readme(&fixture), EDITED_README);
    assert_eq!(receipt.revision, digest(EDITED_README));
    let history = app
        .version_history(&fixture.specification_id, "README.md")
        .unwrap();
    assert_eq!(history.entries.len(), 1);
    let entry = &history.entries[0];
    assert_eq!(entry.entry_id, receipt.entry_id);
    assert_eq!(entry.kind, HistoryKind::OwnChange);
    assert_eq!(entry.person_id.as_deref(), Some(SELF_PERSON_ID));
    assert_eq!(entry.before_revision, Some(digest(ORIGINAL_README)));
    assert_eq!(entry.after_revision, Some(digest(EDITED_README)));
    assert!(entry.stored);
    assert_eq!(
        history
            .oldest
            .as_ref()
            .map(|oldest| oldest.revision.clone()),
        Some(digest(ORIGINAL_README))
    );
    assert_eq!(
        count(&fixture, "SELECT COUNT(*) FROM own_change_operations"),
        0
    );
    assert_eq!(
        count(&fixture, "SELECT COUNT(*) FROM source_reservations"),
        0
    );
    assert_eq!(count(&fixture, "SELECT COUNT(*) FROM proposals"), 0);
    assert_no_staging(&fixture);
}

#[test]
fn refused_changes_write_nothing() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let stale = edit(&app, &fixture, "# Older\n", EDITED_README).unwrap_err();
    assert_eq!(refusal(stale), OwnChangeRefusal::DocumentChanged);
    for path in [
        "../outside.md",
        "missing.md",
        ".peer-spec/x.md",
        "picture.png",
    ] {
        let error = write_own_change(
            &app.core,
            &fixture.specification_id,
            path,
            &digest(ORIGINAL_README),
            b"x",
            record("Edit"),
        )
        .unwrap_err();
        assert_eq!(
            refusal(error),
            OwnChangeRefusal::OutsideSpecification,
            "{path}"
        );
    }
    assert!(matches!(
        edit(&app, &fixture, ORIGINAL_README, ORIGINAL_README),
        Err(WorkbenchError::InvalidInput(_))
    ));
    let long = OwnChangeRecord {
        summary: "x".repeat(201),
        ..record("")
    };
    assert!(matches!(
        write_own_change(
            &app.core,
            &fixture.specification_id,
            "README.md",
            &digest(ORIGINAL_README),
            EDITED_README.as_bytes(),
            long,
        ),
        Err(WorkbenchError::InvalidInput(_))
    ));
    // A guest's replica makes no own changes (D60).
    let database = fixture.database();
    database.execute_batch("PRAGMA foreign_keys=OFF;").unwrap();
    database
        .execute(
            "INSERT INTO replica_bindings(specification_id,project_id,session,link_target,
                 host_label,role,state)
             VALUES(?1,'p',?2,'{}','Host','editor','active')",
            params![fixture.specification_id, uuid::Uuid::new_v4().to_string()],
        )
        .unwrap();
    let guest = edit(&app, &fixture, ORIGINAL_README, EDITED_README).unwrap_err();
    assert_eq!(refusal(guest), OwnChangeRefusal::NotForGuests);
    assert_eq!(readme(&fixture), ORIGINAL_README);
    assert_eq!(count(&fixture, "SELECT COUNT(*) FROM local_history"), 0);
    assert_eq!(
        count(&fixture, "SELECT COUNT(*) FROM own_change_operations"),
        0
    );
}

/// A reservation names exactly one operation, so an acceptance and an own change never run on one
/// specification at once.
#[test]
fn an_acceptance_and_an_own_change_never_overlap() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let database = fixture.database();
    database
        .execute_batch(&format!(
            "INSERT INTO own_change_operations(id,specification_id,relative_path,person_id,state,
                 record,journal)
             VALUES('00000000-0000-4000-8000-000000000001','{0}','README.md','self','preparing',
                 '{{}}','{{}}');
             INSERT INTO source_reservations(specification_id,own_change_operation_id)
             VALUES('{0}','00000000-0000-4000-8000-000000000001');",
            fixture.specification_id
        ))
        .unwrap();
    let refused = fixture.accept(&app, &proposal).unwrap_err();
    assert!(
        matches!(refused, WorkbenchError::RecoveryRequired(_)),
        "{refused}"
    );
    let refused = edit(&app, &fixture, ORIGINAL_README, EDITED_README).unwrap_err();
    assert!(
        matches!(refused, WorkbenchError::RecoveryRequired(_)),
        "{refused}"
    );
    assert!(
        database
            .execute(
                "INSERT INTO source_reservations(specification_id) VALUES('another')",
                [],
            )
            .is_err(),
        "a reservation names an operation"
    );
    assert_eq!(readme(&fixture), ORIGINAL_README);
}

/// Crashes at `kind`/`phase` while writing, then restarts.
fn crash_and_restart(fixture: &Fixture, kind: StepKind, phase: Phase) -> Workbench {
    let app = fixture.app();
    let crash = faults::arm(app.data_directory(), kind, phase, 1);
    let written = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        edit(&app, fixture, ORIGINAL_README, EDITED_README)
    }));
    assert!(written.is_err(), "{kind:?} {phase:?} did not crash");
    assert!(crash.fired(), "{kind:?} {phase:?} never fired");
    drop(app);
    fixture.app()
}

fn own_change_blocker(app: &Workbench) -> (String, Vec<RecoveryAction>) {
    let blockers = app.recovery_blockers().unwrap();
    assert_eq!(blockers.len(), 1, "{blockers:?}");
    match &blockers[0].kind {
        RecoveryBlockerKind::SourceOperation {
            operation_id,
            proposal_id: None,
            ..
        } => (operation_id.clone(), blockers[0].actions.clone()),
        kind => panic!("not an own change blocker: {kind:?}"),
    }
}

#[test]
fn a_write_interrupted_before_the_file_changed_is_released_at_restart() {
    let fixture = Fixture::new();
    let app = crash_and_restart(&fixture, StepKind::Staged, Phase::AfterRecord);
    assert!(app.recovery_blockers().unwrap().is_empty());
    assert_eq!(readme(&fixture), ORIGINAL_README);
    assert_eq!(
        count(&fixture, "SELECT COUNT(*) FROM own_change_operations"),
        0
    );
    assert_eq!(
        count(&fixture, "SELECT COUNT(*) FROM source_reservations"),
        0
    );
    assert_eq!(count(&fixture, "SELECT COUNT(*) FROM local_history"), 0);
    assert_no_staging(&fixture);
    // The specification takes changes again.
    edit(&app, &fixture, ORIGINAL_README, EDITED_README).unwrap();
}

/// SCN-583's core part: a write interrupted after the file changed offers Complete, Revert and
/// Abandon; only Complete lists its entry.
#[test]
fn an_interrupted_write_is_recovered_and_only_complete_records_it() {
    for action in [
        SourceRecoveryAction::Complete,
        SourceRecoveryAction::Revert,
        SourceRecoveryAction::Abandon,
    ] {
        let fixture = Fixture::new();
        let app = crash_and_restart(&fixture, installed_completion(), Phase::AfterRecord);
        let (operation_id, actions) = own_change_blocker(&app);
        assert_eq!(
            actions,
            [
                RecoveryAction::Complete,
                RecoveryAction::Revert,
                RecoveryAction::Abandon
            ]
        );
        assert_eq!(readme(&fixture), EDITED_README);
        assert_eq!(count(&fixture, "SELECT COUNT(*) FROM local_history"), 0);
        app.resolve_source_operation(&operation_id, action).unwrap();
        assert!(app.recovery_blockers().unwrap().is_empty(), "{action:?}");
        assert_eq!(
            count(&fixture, "SELECT COUNT(*) FROM own_change_operations"),
            0
        );
        assert_eq!(
            count(&fixture, "SELECT COUNT(*) FROM source_reservations"),
            0
        );
        let entries = count(&fixture, "SELECT COUNT(*) FROM local_history");
        match action {
            SourceRecoveryAction::Complete => {
                assert_eq!(readme(&fixture), EDITED_README);
                assert_eq!(entries, 1);
                assert_no_staging(&fixture);
            }
            SourceRecoveryAction::Revert => {
                assert_eq!(readme(&fixture), ORIGINAL_README);
                assert_eq!(entries, 0);
                assert_no_staging(&fixture);
            }
            SourceRecoveryAction::Abandon => {
                // Every file is kept as found, the private staging folder included.
                assert_eq!(readme(&fixture), EDITED_README);
                assert_eq!(entries, 0);
                assert!(
                    fixture
                        .root
                        .join("spec/.peer-spec")
                        .join(&operation_id)
                        .exists()
                );
            }
        }
    }
}

/// A write interrupted after its staging folder was removed (settled `Applied`, before or after
/// the `Settled` row) holds the change and keeps no original to revert to: restart records it
/// without a blocker. Interrupted just before the folder is removed it still offers all three.
#[test]
fn a_write_interrupted_after_settling_is_recorded_at_restart() {
    for phase in [Phase::BeforeRecord, Phase::AfterRecord] {
        let fixture = Fixture::new();
        let app = crash_and_restart(&fixture, StepKind::Settled, phase);
        assert!(app.recovery_blockers().unwrap().is_empty(), "{phase:?}");
        assert_eq!(readme(&fixture), EDITED_README);
        let history = app
            .version_history(&fixture.specification_id, "README.md")
            .unwrap();
        assert_eq!(history.entries.len(), 1, "{phase:?}");
        assert_eq!(
            history.entries[0].after_revision,
            Some(digest(EDITED_README))
        );
        assert_eq!(
            count(&fixture, "SELECT COUNT(*) FROM own_change_operations"),
            0
        );
        assert_eq!(
            count(&fixture, "SELECT COUNT(*) FROM source_reservations"),
            0
        );
        assert_no_staging(&fixture);
        edit(&app, &fixture, EDITED_README, ORIGINAL_README).unwrap();
    }
    let fixture = Fixture::new();
    let app = crash_and_restart(&fixture, StepKind::SettleIntent, Phase::AfterRecord);
    let (operation_id, actions) = own_change_blocker(&app);
    assert_eq!(
        actions,
        [
            RecoveryAction::Complete,
            RecoveryAction::Revert,
            RecoveryAction::Abandon
        ]
    );
    app.resolve_source_operation(&operation_id, SourceRecoveryAction::Revert)
        .unwrap();
    assert_eq!(readme(&fixture), ORIGINAL_README);
    assert_no_staging(&fixture);
}

/// The digests every journal step and the operation record of one own change name.
fn named_objects(fixture: &Fixture, operation_id: &str) -> HashSet<String> {
    let database = fixture.database();
    let mut named = HashSet::new();
    let mut query = database
        .prepare("SELECT observed FROM operation_steps WHERE operation_id=?1")
        .unwrap();
    let observed = query
        .query_map([operation_id], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    for text in observed {
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        if let Some(digest) = value.get("digest").and_then(|digest| digest.as_str()) {
            named.insert(digest.to_owned());
        }
    }
    named
}

#[test]
fn the_journal_names_only_the_before_and_after_objects() {
    let fixture = Fixture::new();
    let app = crash_and_restart(&fixture, installed_completion(), Phase::AfterRecord);
    let (operation_id, _) = own_change_blocker(&app);
    let expected = HashSet::from([digest(ORIGINAL_README), digest(EDITED_README)]);
    let journal: String = fixture
        .database()
        .query_row(
            "SELECT journal FROM own_change_operations WHERE id=?1",
            [&operation_id],
            |row| row.get(0),
        )
        .unwrap();
    let mut in_record = HashSet::new();
    for word in journal.split(|c: char| !c.is_ascii_hexdigit()) {
        if word.len() == 64 {
            in_record.insert(word.to_owned());
        }
    }
    assert_eq!(in_record, expected);
    app.resolve_source_operation(&operation_id, SourceRecoveryAction::Complete)
        .unwrap();
    assert_eq!(named_objects(&fixture, &operation_id), expected);
}

#[test]
fn undo_and_redo_walk_own_changes_by_entry() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let first = edit(&app, &fixture, ORIGINAL_README, EDITED_README).unwrap();
    let undo = app.undo_own_change(first.entry_id).unwrap();
    assert_eq!(readme(&fixture), ORIGINAL_README);
    let undone = |app: &Workbench| {
        app.version_history(&fixture.specification_id, "README.md")
            .unwrap()
            .entries
            .into_iter()
            .find(|entry| entry.entry_id == first.entry_id)
            .unwrap()
            .undone
    };
    assert!(undone(&app));
    assert!(matches!(
        app.undo_own_change(first.entry_id),
        Err(WorkbenchError::InvalidInput(_))
    ));
    // Undo and Redo are recorded but are not themselves undoable.
    assert!(matches!(
        app.undo_own_change(undo.entry_id),
        Err(WorkbenchError::InvalidInput(_))
    ));
    let redo = app.redo_own_change(first.entry_id).unwrap();
    assert_eq!(readme(&fixture), EDITED_README);
    assert!(!undone(&app));
    let entries: Vec<(HistoryKind, Option<i64>)> = fixture
        .database()
        .prepare("SELECT kind,undoes FROM local_history ORDER BY id")
        .unwrap()
        .query_map([], |row| {
            Ok((
                HistoryKind::parse(&row.get::<_, String>(0)?).unwrap(),
                row.get(1)?,
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        entries,
        [
            (HistoryKind::OwnChange, None),
            (HistoryKind::Undo, Some(first.entry_id)),
            (HistoryKind::Redo, Some(undo.entry_id)),
        ]
    );
    assert!(redo.entry_id > undo.entry_id);
    // Undo again after a redo.
    app.undo_own_change(first.entry_id).unwrap();
    assert_eq!(readme(&fixture), ORIGINAL_README);
    app.redo_own_change(first.entry_id).unwrap();
    // Changed outside the app since: refused, nothing written.
    std::fs::write(fixture.root.join("spec/README.md"), "# Elsewhere\n").unwrap();
    let error = app.undo_own_change(first.entry_id).unwrap_err();
    assert_eq!(refusal(error), OwnChangeRefusal::ChangedSince);
    assert_eq!(readme(&fixture), "# Elsewhere\n");
    // Cleared: no longer in history.
    app.clear_local_history(&crate::HistoryScope::All).unwrap();
    let error = app.undo_own_change(first.entry_id).unwrap_err();
    assert_eq!(refusal(error), OwnChangeRefusal::NoLongerInHistory);
    let error = app.redo_own_change(first.entry_id).unwrap_err();
    assert_eq!(refusal(error), OwnChangeRefusal::NoLongerInHistory);
}

#[test]
fn a_kept_version_is_restored_as_a_new_own_change() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let first = edit(&app, &fixture, ORIGINAL_README, EDITED_README).unwrap();
    let restored = app
        .restore_version(
            &fixture.specification_id,
            "README.md",
            first.entry_id,
            HistorySide::Before,
            &digest(EDITED_README),
        )
        .unwrap();
    assert_eq!(readme(&fixture), ORIGINAL_README);
    let history = app
        .version_history(&fixture.specification_id, "README.md")
        .unwrap();
    assert_eq!(history.entries[0].entry_id, restored.entry_id);
    assert_eq!(history.entries[0].kind, HistoryKind::Restore);
    assert!(history.entries[0].summary.starts_with("Restored "));
    // A restore can be undone like an own change.
    app.undo_own_change(restored.entry_id).unwrap();
    assert_eq!(readme(&fixture), EDITED_README);
    let stale = app
        .restore_version(
            &fixture.specification_id,
            "README.md",
            first.entry_id,
            HistorySide::Before,
            &digest(ORIGINAL_README),
        )
        .unwrap_err();
    assert_eq!(refusal(stale), OwnChangeRefusal::DocumentChanged);
    let other = app
        .restore_version(
            &fixture.specification_id,
            "rules.yaml",
            first.entry_id,
            HistorySide::Before,
            &digest(EDITED_README),
        )
        .unwrap_err();
    assert_eq!(refusal(other), OwnChangeRefusal::NoLongerInHistory);
}

/// SCN-577's core part (D54): plain accept refuses a pending proposal for a file changed since
/// by an own change; its refreshed preview accepts it with the own change kept.
#[test]
fn a_proposal_for_a_file_changed_by_an_own_change_is_accepted_through_its_refreshed_preview() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    edit(&app, &fixture, ORIGINAL_README, EDITED_README).unwrap();
    let refused = fixture.accept(&app, &proposal).unwrap_err();
    assert!(matches!(refused, WorkbenchError::Conflict(_)), "{refused}");
    assert_eq!(readme(&fixture), EDITED_README);
    let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
    let accepted = app
        .accept_reviewed_proposal(
            &preview.summary.proposal_id,
            &preview.summary.group_digest,
            &preview.summary.base_revision,
            preview.acceptance_digest.as_deref().unwrap(),
        )
        .unwrap();
    assert_eq!(
        accepted.summary.status,
        crate::review::ProposalStatus::Accepted
    );
    assert_eq!(readme(&fixture), "# Revised\r\nCafé 🚀 tonight\r\n");
    let kinds: Vec<String> = fixture
        .database()
        .prepare("SELECT kind FROM local_history WHERE relative_path='README.md' ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(kinds, ["OwnChange", "AgentChange"]);
}
