//! Disposable real-store checks protect cleanup boundaries, retained review and restart behavior.
use super::*;
use crate::{agent::AgentRunStatus, review::test_support::ProposalFixture};
use std::os::unix::fs::symlink;

fn row(usage: &StorageUsage, category: StorageCategory) -> &StorageUsageRow {
    usage
        .rows
        .iter()
        .find(|row| row.category == category)
        .unwrap()
}

#[test]
fn many_run_folders_refresh_and_clear_with_a_low_file_limit() {
    const CHILD_ENV: &str = "PEER_SPEC_STORAGE_LOW_FILE_LIMIT";
    if std::env::var_os(CHILD_ENV).is_none() {
        // Limit only the isolated child so other tests retain their process-wide file budget.
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", "ulimit -n 128 && exec \"$@\"", "storage-regression"])
            .arg(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "storage_maintenance::tests::many_run_folders_refresh_and_clear_with_a_low_file_limit",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_ENV, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "Low-file-limit storage check failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let runs = fixture.root.join("state/agent-runs");
    for _ in 0..600 {
        let directory = runs.join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&directory).unwrap();
        std::fs::write(directory.join("scratch"), [b'x'; 32]).unwrap();
    }
    for _ in 0..2 {
        let usage = app.storage_usage(&Cancellation::new()).unwrap();
        assert_eq!(row(&usage, StorageCategory::AgentRuns).removable_items, 601);
        assert!(usage.reclaimable_bytes >= 600 * 32);
    }
    let result = app.clear_temporary_storage(&Cancellation::new()).unwrap();
    assert_eq!(result.removed_items, 601);
    assert_eq!(row(&result.usage, StorageCategory::AgentRuns).bytes, 0);
    assert_eq!(std::fs::read_dir(runs).unwrap().count(), 0);
    assert_eq!(
        app.clear_temporary_storage(&Cancellation::new())
            .unwrap()
            .removed_items,
        0
    );
}

#[test]
fn cleanup_rechecks_a_run_lease_acquired_after_inventory() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let state = app.state().unwrap();
    let temporary = TemporaryFilesLease::acquire(&state.store.directory, true)
        .unwrap()
        .unwrap();
    let transaction = rusqlite::Transaction::new_unchecked(
        &state.store.connection,
        TransactionBehavior::Immediate,
    )
    .unwrap();
    let (_, candidates) = inventory(&state.store, true, &Cancellation::new()).unwrap();
    let candidate = candidates
        .iter()
        .find(|candidate| candidate.run_id.as_deref() == Some(&fixture.run_id))
        .unwrap();
    let live_owner = crate::agent::RunLease::acquire(&state.store.directory, &fixture.run_id)
        .unwrap()
        .expect("Inventory must release each run lease");
    assert!(!candidate.remove_if_idle(&state.store).unwrap());
    assert!(candidate.path.is_dir());
    drop(live_owner);
    assert!(candidate.remove_if_idle(&state.store).unwrap());
    assert!(!candidate.path.exists());
    transaction.commit().unwrap();
    drop(temporary);
}

#[test]
fn cleanup_preserves_discussions_drafts_pending_proposals_and_history_after_restart() {
    let fixture = ProposalFixture::new_inline();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    {
        let state = app.state().unwrap();
        let transaction = state.store.connection.unchecked_transaction().unwrap();
        crate::conversations::append_agent_message(
            &transaction,
            &fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            "Saved agent answer survives cleanup",
            "codex:fixture",
        )
        .unwrap();
        transaction.commit().unwrap();
    }
    let run_before = app.agent_run(&fixture.run_id).unwrap();
    let action_before = app.agent_action(&fixture.run_id).unwrap();
    let messages_before = app.list_messages(&fixture.conversation_id, 0).unwrap();
    let anchor_before = app
        .read_conversation_anchor(&fixture.conversation_id, None)
        .unwrap()
        .unwrap();
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(
            &draft.id,
            draft.revision,
            &draft.title,
            "Unsent text survives",
        )
        .unwrap();
    let state_dir = fixture.root.join("state");
    let scratch = state_dir
        .join("agent-runs")
        .join(&fixture.run_id)
        .join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    std::fs::write(scratch.join("diagnostic.jsonl"), vec![b'x'; 4096]).unwrap();
    for directory in TEMPORARY_DIRECTORIES {
        std::fs::create_dir_all(state_dir.join(directory)).unwrap();
        std::fs::write(state_dir.join(directory).join("temporary"), [b'y'; 200]).unwrap();
    }
    std::fs::create_dir_all(state_dir.join("worktrees/review")).unwrap();
    std::fs::write(
        state_dir.join("worktrees/review/source.md"),
        "Keep worktree",
    )
    .unwrap();
    let usage = app.storage_usage(&Cancellation::new()).unwrap();
    assert_eq!(row(&usage, StorageCategory::AgentRuns).removable_items, 1);
    assert!(usage.reclaimable_bytes >= 4696);
    assert!(row(&usage, StorageCategory::SavedHistory).bytes > 0);
    let result = app.clear_temporary_storage(&Cancellation::new()).unwrap();
    assert_eq!(result.removed_bytes, usage.reclaimable_bytes);
    assert_eq!(result.removed_items, 4);
    assert_eq!(result.usage.reclaimable_bytes, 0);
    assert!(!scratch.exists());
    assert_eq!(
        std::fs::read_to_string(state_dir.join("worktrees/review/source.md")).unwrap(),
        "Keep worktree"
    );
    assert_eq!(app.agent_action(&fixture.run_id).unwrap(), action_before);
    assert_eq!(
        app.agent_run(&fixture.run_id).unwrap().status,
        run_before.status
    );
    drop(app);

    let app = fixture.app();
    let retained_messages = app.list_messages(&fixture.conversation_id, 0).unwrap();
    assert_eq!(retained_messages.len(), 2);
    assert_eq!(
        retained_messages[1].body,
        "Saved agent answer survives cleanup"
    );
    assert_eq!(retained_messages[1].actor, "codex:fixture");
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0).unwrap()[0].body,
        messages_before[0].body
    );
    assert_eq!(app.read_draft(&draft.id).unwrap().body, draft.body);
    assert_eq!(
        app.read_conversation_anchor(&fixture.conversation_id, None)
            .unwrap()
            .unwrap()
            .original,
        anchor_before.original
    );
    assert_eq!(
        app.preview_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .files
            .len(),
        2
    );
    fixture.accept(&app, &proposal).unwrap();
    assert!(
        app.read_document(&fixture.specification_id, "README.md")
            .unwrap()
            .source
            .contains("Revised")
    );
    assert_eq!(
        app.clear_temporary_storage(&Cancellation::new())
            .unwrap()
            .removed_items,
        0
    );
    drop(app);
    let app = fixture.app();
    let accepted = app.read_proposal(&proposal.summary.proposal_id).unwrap();
    assert_eq!(
        accepted.summary.status,
        crate::review::ProposalStatus::Accepted
    );
    assert!(
        accepted
            .files
            .iter()
            .any(|file| file.before_source.contains("Original"))
    );
    // An unavailable old specification keeps its discussion and captured proposal history.
    std::fs::remove_dir_all(fixture.root.join("spec")).unwrap();
    let catalog = app
        .refresh_standalone_specifications(&Cancellation::new())
        .unwrap();
    assert!(
        !catalog
            .standalone_specs
            .iter()
            .find(|spec| spec.id == fixture.specification_id)
            .unwrap()
            .available
    );
    assert_eq!(
        app.list_conversations(&fixture.specification_id, 0)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0).unwrap()[0].body,
        messages_before[0].body
    );
    assert!(
        !app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .files
            .is_empty()
    );
}

#[test]
fn cleanup_skips_active_status_reservations_and_live_owners_across_instances() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let directory = fixture.root.join("state");
    let run_path = directory.join("agent-runs").join(&fixture.run_id);
    let lease = crate::agent::RunLease::acquire(&directory, &fixture.run_id)
        .unwrap()
        .unwrap();
    let other = fixture.app();
    assert_eq!(
        other
            .clear_temporary_storage(&Cancellation::new())
            .unwrap()
            .removed_items,
        0
    );
    assert!(run_path.exists());
    drop(lease);
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    run.status = AgentRunStatus::Running;
    let database = fixture.database();
    database
        .execute(
            "UPDATE agent_runs SET snapshot=?2 WHERE id=?1",
            rusqlite::params![run.run_id, serde_json::to_string(&run).unwrap()],
        )
        .unwrap();
    assert_eq!(
        other
            .clear_temporary_storage(&Cancellation::new())
            .unwrap()
            .removed_items,
        0
    );
    run.status = AgentRunStatus::Completed;
    database
        .execute(
            "UPDATE agent_runs SET snapshot=?2 WHERE id=?1",
            rusqlite::params![run.run_id, serde_json::to_string(&run).unwrap()],
        )
        .unwrap();
    database.execute(
        "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,?4)",
        rusqlite::params![run.run_id, run.conversation_id, run.specification_id, "pending-owner"],
    ).unwrap();
    assert_eq!(
        other
            .clear_temporary_storage(&Cancellation::new())
            .unwrap()
            .removed_items,
        0
    );
    database
        .execute(
            "DELETE FROM agent_reservations WHERE run_id=?1",
            [&run.run_id],
        )
        .unwrap();
    assert_eq!(
        other
            .clear_temporary_storage(&Cancellation::new())
            .unwrap()
            .removed_items,
        1
    );
    assert!(!run_path.exists());
}

#[test]
fn cleanup_reclaims_orphans_without_following_links_or_deleting_unknown_files() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let directory = fixture.root.join("state");
    let runs = directory.join("agent-runs");
    let orphan = runs.join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&orphan).unwrap();
    std::fs::write(orphan.join("scratch"), [b'o'; 35]).unwrap();
    symlink(fixture.root.join("spec"), orphan.join("external")).unwrap();
    let unknown = runs.join("unrecognized-backup");
    std::fs::create_dir(&unknown).unwrap();
    std::fs::write(unknown.join("retained"), "Keep").unwrap();
    symlink(
        fixture.root.join("spec"),
        runs.join(uuid::Uuid::new_v4().to_string()),
    )
    .unwrap();
    app.clear_temporary_storage(&Cancellation::new()).unwrap();
    assert!(!orphan.exists());
    assert!(unknown.join("retained").exists());
    assert!(fixture.root.join("spec/README.md").exists());
    symlink(fixture.root.join("spec"), directory.join("agent-setup")).unwrap();
    assert!(app.clear_temporary_storage(&Cancellation::new()).is_err());
    assert!(fixture.root.join("spec/README.md").exists());
}

#[test]
fn temporary_providers_fence_cleanup_and_can_recreate_cleared_directories() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let directory = fixture.root.join("state");
    std::fs::create_dir_all(directory.join("agent-setup")).unwrap();
    std::fs::write(directory.join("agent-setup/log"), "temporary").unwrap();
    let provider = app.temporary_files_lease().unwrap();
    let other = fixture.app();
    let result = other.clear_temporary_storage(&Cancellation::new()).unwrap();
    assert!(result.usage.temporary_files_busy);
    assert_eq!(
        row(&result.usage, StorageCategory::TemporaryFiles).reclaimable_bytes,
        0
    );
    assert!(directory.join("agent-setup/log").exists());
    drop(provider);
    assert_eq!(
        other
            .clear_temporary_storage(&Cancellation::new())
            .unwrap()
            .removed_items,
        1
    );
    let _next_provider = other.temporary_files_lease().unwrap();
    std::fs::create_dir_all(directory.join("agent-setup")).unwrap();
    std::fs::write(directory.join("agent-setup/new-log"), "new").unwrap();
    assert_eq!(
        row(
            &other.storage_usage(&Cancellation::new()).unwrap(),
            StorageCategory::TemporaryFiles
        )
        .bytes,
        3
    );
}

#[test]
fn cancelled_or_incomplete_inventory_deletes_nothing() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let cancellation = Cancellation::new();
    cancellation.cancel();
    assert!(app.clear_temporary_storage(&cancellation).is_err());
    assert!(
        fixture
            .root
            .join("state/agent-runs")
            .join(&fixture.run_id)
            .exists()
    );
    let mut entries = 0;
    assert!(measure(&fixture.root, 0, &mut entries, &Cancellation::new()).is_err());
}

#[test]
fn partial_deletion_failure_is_visible_and_retry_preserves_review_evidence() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let protected = fixture
        .root
        .join("state/agent-runs")
        .join(&fixture.run_id)
        .join("scratch/locked");
    std::fs::create_dir_all(&protected).unwrap();
    std::fs::write(protected.join("temporary"), "cannot remove yet").unwrap();
    std::fs::set_permissions(&protected, std::fs::Permissions::from_mode(0o555)).unwrap();
    let result = app.clear_temporary_storage(&Cancellation::new());
    std::fs::set_permissions(&protected, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(result.unwrap_err().to_string().contains("Cleanup stopped"));
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        app.clear_temporary_storage(&Cancellation::new())
            .unwrap()
            .removed_items,
        1
    );
    fixture.accept(&app, &proposal).unwrap();
    assert!(
        app.read_document(&fixture.specification_id, "README.md")
            .unwrap()
            .source
            .contains("Revised")
    );
}
