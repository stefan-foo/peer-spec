//! Revert (SPEC-016 DD-05, A5; SCN-314, SCN-315): the inverse comes from the applied operations'
//! evidence, is published as a `Revert` proposal and accepted through the normal path.
use super::super::test_support::{ProposalFixture, ProposedEdit, publish_edits};
use super::*;
use crate::agent::WorkspaceNote;
use crate::agent::workspace::{self, SettledState};

const ORIGINAL_README: &str = "# Original\r\nCafé 🚀\r\n";
const ORIGINAL_RULES: &str = "enabled: false\n";

fn read(fixture: &ProposalFixture, path: &str) -> String {
    std::fs::read_to_string(fixture.root.join("spec").join(path)).unwrap()
}

fn accept(fixture: &ProposalFixture, app: &Workbench, proposal: &ProposalDetail) {
    fixture.accept(app, proposal).unwrap();
}

fn proposal_count(fixture: &ProposalFixture) -> i64 {
    fixture
        .database()
        .query_row("SELECT COUNT(*) FROM proposals", [], |row| row.get(0))
        .unwrap()
}

/// SCN-314: an automatically applied proposal is reverted to the bytes it displaced; the inverse
/// is an accepted `Revert` proposal of the same discussion and the reverted one keeps its status.
#[test]
fn reverting_an_auto_accepted_proposal_restores_before_bytes() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    assert_eq!(
        apply_agent_proposal_with_policy(
            &app.core,
            &proposal.summary.proposal_id,
            None,
            crate::agent::scheduling::ConflictPolicy::CurrentBehavior,
        )
        .unwrap(),
        AutomaticApplication::Applied
    );
    assert_eq!(read(&fixture, "rules.yaml"), "enabled: true\n");
    assert_eq!(
        app.proposal_revertibility(&proposal.summary.proposal_id)
            .unwrap(),
        Revertibility::Revertible
    );

    let inverse = app.revert_proposal(&proposal.summary.proposal_id).unwrap();

    assert_eq!(read(&fixture, "README.md"), ORIGINAL_README);
    assert_eq!(read(&fixture, "rules.yaml"), ORIGINAL_RULES);
    assert_eq!(inverse.summary.status, ProposalStatus::Accepted);
    assert_eq!(
        inverse.summary.operation_status,
        Some(SourceOperationStatus::Applied)
    );
    assert_eq!(inverse.summary.conversation_id, fixture.conversation_id);
    assert_eq!(
        inverse.summary.origin,
        ProposalOrigin::Revert {
            reverted_proposal_id: proposal.summary.proposal_id.clone(),
            actor_person_id: "self".into(),
        }
    );
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        ProposalStatus::Accepted
    );
    // Nothing is left to revert twice: the files are no longer at the written bytes.
    assert!(matches!(
        app.proposal_revertibility(&proposal.summary.proposal_id)
            .unwrap(),
        Revertibility::Changed { .. }
    ));
}

/// SCN-315: a target edited after the operation refuses Revert with the file named; nothing is
/// published and no file changes.
#[test]
fn revert_is_refused_when_a_target_changed() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    accept(&fixture, &app, &proposal);
    std::fs::write(fixture.root.join("spec/README.md"), "# Edited by hand\n").unwrap();
    let count = proposal_count(&fixture);

    assert_eq!(
        app.proposal_revertibility(&proposal.summary.proposal_id)
            .unwrap(),
        Revertibility::Changed {
            files: vec!["README.md".into()]
        }
    );
    let error = app
        .revert_proposal(&proposal.summary.proposal_id)
        .unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::Conflict(message) if message.contains("README.md")),
        "{error:?}"
    );
    assert_eq!(proposal_count(&fixture), count);
    assert_eq!(read(&fixture, "README.md"), "# Edited by hand\n");
    assert_eq!(read(&fixture, "rules.yaml"), "enabled: true\n");
}

/// REQ-103.6: the inverse is itself an applied proposal and reverts by the same rule.
#[test]
fn an_inverse_can_be_reverted() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    accept(&fixture, &app, &proposal);
    let inverse = app.revert_proposal(&proposal.summary.proposal_id).unwrap();
    let reverted_by = |id: &str| app.read_proposal(id).unwrap().summary.reverted_by;
    assert_eq!(
        reverted_by(&proposal.summary.proposal_id),
        Some(inverse.summary.proposal_id.clone())
    );
    assert_eq!(reverted_by(&inverse.summary.proposal_id), None);

    let again = app.revert_proposal(&inverse.summary.proposal_id).unwrap();

    // Reverting the revert makes the original current again, so it no longer reads as reverted.
    assert_eq!(reverted_by(&proposal.summary.proposal_id), None);
    assert_eq!(
        reverted_by(&inverse.summary.proposal_id),
        Some(again.summary.proposal_id.clone())
    );

    assert_eq!(read(&fixture, "README.md"), "# Revised\r\nCafé 🚀\r\n");
    assert_eq!(read(&fixture, "rules.yaml"), "enabled: true\n");
    assert_eq!(
        again.summary.origin.reverted_proposal_id(),
        Some(inverse.summary.proposal_id.as_str())
    );
}

/// An added and a deleted file invert to a deleted and an added one.
#[test]
fn added_and_deleted_files_are_reverted() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::create_dir_all(workspace.join("adrs")).unwrap();
        std::fs::write(workspace.join("adrs/001.md"), "# Decision\n").unwrap();
        std::fs::remove_file(workspace.join("rules.yaml")).unwrap();
    });
    accept(&fixture, &app, &proposal);
    assert!(!fixture.root.join("spec/rules.yaml").exists());

    let inverse = app.revert_proposal(&proposal.summary.proposal_id).unwrap();

    assert_eq!(read(&fixture, "rules.yaml"), ORIGINAL_RULES);
    assert!(!fixture.root.join("spec/adrs/001.md").exists());
    let kinds: Vec<(String, EntryKind)> = inverse
        .files
        .iter()
        .map(|file| (file.relative_path.clone(), file.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("adrs/001.md".into(), EntryKind::Deleted),
            ("rules.yaml".into(), EntryKind::Added),
        ]
    );
}

/// An automatic application that found every file already changed writes no operation, so there
/// is nothing to revert.
#[test]
fn already_satisfied_has_nothing_to_revert() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    std::fs::write(
        fixture.root.join("spec/README.md"),
        "# Revised\r\nCafé 🚀\r\n",
    )
    .unwrap();
    std::fs::write(fixture.root.join("spec/rules.yaml"), "enabled: true\n").unwrap();
    assert_eq!(
        apply_agent_proposal_with_policy(
            &app.core,
            &proposal.summary.proposal_id,
            None,
            crate::agent::scheduling::ConflictPolicy::CleanMerge,
        )
        .unwrap(),
        AutomaticApplication::AlreadySatisfied
    );

    assert_eq!(
        app.proposal_revertibility(&proposal.summary.proposal_id)
            .unwrap(),
        Revertibility::NotApplied
    );
    assert!(matches!(
        app.revert_proposal(&proposal.summary.proposal_id),
        Err(WorkbenchError::Conflict(_))
    ));
}

/// Q4: a guest replica never reverts; only its host does.
#[test]
fn a_replica_cannot_revert() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    accept(&fixture, &app, &proposal);
    let database = fixture.database();
    // The binding alone decides the authority; its project and link are not read here.
    database.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
    database
        .execute(
            "INSERT INTO replica_bindings(specification_id,project_id,session,link_target,host_label,role,state)
             VALUES(?1,'project',?2,'{}','Host','editor','paused')",
            params![fixture.specification_id, uuid::Uuid::new_v4().to_string()],
        )
        .unwrap();

    assert_eq!(
        app.proposal_revertibility(&proposal.summary.proposal_id)
            .unwrap(),
        Revertibility::NotAvailableHere
    );
    assert!(app.revert_proposal(&proposal.summary.proposal_id).is_err());
    assert_eq!(read(&fixture, "rules.yaml"), "enabled: true\n");
}

/// Two block acceptances of one file compose: the inverse goes from the last written bytes back
/// to the bytes before the first.
#[test]
fn two_block_acceptances_compose() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let original = "a\nb\nc\nd\ne\n";
    std::fs::write(fixture.root.join("spec/README.md"), original).unwrap();
    let proposal = publish_edits(
        &app,
        &fixture.run_id,
        &uuid::Uuid::new_v4().to_string(),
        None,
        "Capitalize both ends",
        vec![ProposedEdit {
            relative_path: "README.md".into(),
            expected_revision: files::digest(original.as_bytes()),
            after_source: "A\nb\nc\nd\nE\n".into(),
        }],
    )
    .unwrap();
    for _ in 0..2 {
        let preview = app.preview_proposal(&proposal.summary.proposal_id).unwrap();
        let file = &preview.files[0];
        app.accept_proposal_block(
            &proposal.summary.proposal_id,
            &proposal.summary.group_digest,
            &proposal.summary.base_revision,
            preview.acceptance_digest.as_deref().unwrap(),
            &file.relative_path,
            &file.blocks[0].id,
        )
        .unwrap();
    }
    assert_eq!(read(&fixture, "README.md"), "A\nb\nc\nd\nE\n");
    let operations: i64 = fixture
        .database()
        .query_row(
            "SELECT COUNT(*) FROM source_operations WHERE proposal_id=?1",
            [&proposal.summary.proposal_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(operations, 2);

    let inverse = app.revert_proposal(&proposal.summary.proposal_id).unwrap();

    assert_eq!(read(&fixture, "README.md"), original);
    assert_eq!(inverse.files.len(), 1);
    assert_eq!(inverse.files[0].kind, EntryKind::Modified);
}

/// DD-04: the revert is noted on the workspace of the context that produced the reverted
/// proposal, which then synchronizes at its next turn.
#[test]
fn revert_marks_the_reverted_proposals_context() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::write(workspace.join("rules.yaml"), "enabled: true\n").unwrap();
    });
    accept(&fixture, &app, &proposal);
    let context_id = app.agent_run(&fixture.run_id).unwrap().context_id;

    let inverse = app.revert_proposal(&proposal.summary.proposal_id).unwrap();

    let record = workspace::load(&fixture.database(), &context_id)
        .unwrap()
        .unwrap();
    assert_eq!(record.settled, SettledState::NeedsSync);
    assert_eq!(
        record.notes.last(),
        Some(&WorkspaceNote::Reverted {
            proposal_id: proposal.summary.proposal_id.clone(),
            inverse_id: inverse.summary.proposal_id.clone(),
        })
    );
}

/// A case-only rename (`README.md` → `Readme.md`) reverts on a case-insensitive folder: the old
/// name opens the renamed file, which is not a change, and the inverse is the opposite rename pair
/// that acceptance applies.
#[test]
fn a_case_only_rename_is_reverted() {
    let fixture = ProposalFixture::new();
    let root = files::open_root(&fixture.root.join("spec"), None).unwrap();
    if files::name_case(&root).unwrap() != crate::platform::NameCase::Insensitive {
        // Only a case-insensitive folder (NTFS, APFS by default) opens the old name.
        return;
    }
    drop(root);
    let app = fixture.app();
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::rename(workspace.join("README.md"), workspace.join("Readme.md")).unwrap();
    });
    accept(&fixture, &app, &proposal);
    assert_eq!(
        app.proposal_revertibility(&proposal.summary.proposal_id)
            .unwrap(),
        Revertibility::Revertible
    );

    let inverse = app.revert_proposal(&proposal.summary.proposal_id).unwrap();

    let kinds: Vec<(&str, EntryKind, Option<&str>)> = inverse
        .files
        .iter()
        .map(|file| {
            (
                file.relative_path.as_str(),
                file.kind,
                file.renamed_from.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        kinds,
        [
            ("README.md", EntryKind::Added, Some("Readme.md")),
            ("Readme.md", EntryKind::Deleted, None),
        ]
    );
    assert_eq!(inverse.summary.status, ProposalStatus::Accepted);
    let names: Vec<String> = std::fs::read_dir(fixture.root.join("spec"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".md"))
        .collect();
    assert_eq!(names, ["README.md"]);
    assert_eq!(read(&fixture, "README.md"), ORIGINAL_README);
}

/// Revert while the first inverse still waits for a decision returns that inverse and publishes
/// no second one.
#[test]
fn a_second_revert_returns_the_waiting_inverse() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    accept(&fixture, &app, &proposal);
    let records = RevertRecords::read(&fixture.database(), &proposal.summary.proposal_id).unwrap();
    let (_, inverse) = plan(&app.core, &proposal.summary.proposal_id).unwrap();
    let waiting = {
        let state = app.writer().unwrap();
        publish_inverse(&state.store.connection, &records, inverse.ok().unwrap()).unwrap()
    };
    let count = proposal_count(&fixture);

    let again = app.revert_proposal(&proposal.summary.proposal_id).unwrap();

    assert_eq!(again.summary.proposal_id, waiting.proposal_id);
    assert_eq!(again.summary.status, ProposalStatus::Pending);
    assert_eq!(proposal_count(&fixture), count);
    let records = RevertRecords::read(&fixture.database(), &proposal.summary.proposal_id).unwrap();
    let (_, inverse) = plan(&app.core, &proposal.summary.proposal_id).unwrap();
    let state = app.writer().unwrap();
    assert!(matches!(
        publish_inverse(&state.store.connection, &records, inverse.ok().unwrap()),
        Err(WorkbenchError::Conflict(_))
    ));
}
