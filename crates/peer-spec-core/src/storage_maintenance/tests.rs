//! Disposable real-store checks protect cleanup boundaries, retained review and restart behavior.
use super::*;

#[test]
fn cleanup_keeps_creation_evidence_objects_after_rejection() {
    let fixture = crate::review::creation::tests::Fixture::new();
    let proposal = fixture.propose();
    fixture
        .app()
        .reject_creation_proposal(&proposal.summary.proposal_id)
        .unwrap();
    let sweep = ObjectSweep::plan(&fixture.app().core.reads().unwrap(), Duration::ZERO).unwrap();
    for file in &proposal.files {
        assert!(sweep.referenced.contains(&file.revision));
    }
    fixture
        .app()
        .clear_storage(&Cancellation::new(), Duration::ZERO)
        .unwrap();
    let retained = fixture
        .app()
        .read_creation_proposal(&proposal.summary.proposal_id)
        .unwrap();
    assert_eq!(retained.files.len(), 3);
}
use crate::platform::symlink;
use crate::{agent::AgentRunStatus, review::test_support::ProposalFixture};
use std::time::Duration;

fn row(usage: &StorageUsage, category: StorageCategory) -> &StorageUsageRow {
    usage
        .rows
        .iter()
        .find(|row| row.category == category)
        .unwrap()
}

#[test]
fn temporary_files_leases_preserve_shared_and_exclusive_ownership() {
    let fixture = ProposalFixture::new();
    let directory = fixture.root.join("state");
    let first = TemporaryFilesLease::acquire(&directory, false)
        .unwrap()
        .unwrap();
    let second = TemporaryFilesLease::acquire(&directory, false)
        .unwrap()
        .unwrap();
    crate::platform::fixtures::assert_not_inheritable(&first._file);
    assert!(
        TemporaryFilesLease::acquire(&directory, true)
            .unwrap()
            .is_none()
    );
    drop(first);
    assert!(
        TemporaryFilesLease::acquire(&directory, true)
            .unwrap()
            .is_none()
    );
    drop(second);
    let exclusive = TemporaryFilesLease::acquire(&directory, true)
        .unwrap()
        .unwrap();
    assert!(
        TemporaryFilesLease::acquire(&directory, false)
            .unwrap()
            .is_none()
    );
    assert!(
        TemporaryFilesLease::acquire(&directory, true)
            .unwrap()
            .is_none()
    );
    drop(exclusive);
    assert!(
        TemporaryFilesLease::acquire(&directory, false)
            .unwrap()
            .is_some()
    );
}

#[cfg_attr(not(unix), ignore = "runs ulimit through /bin/sh")]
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
    let temporary = TemporaryFilesLease::acquire(app.core.directory(), true)
        .unwrap()
        .unwrap();
    let sweep = ObjectSweep::plan(&app.core.reads().unwrap(), OBJECT_GRACE).unwrap();
    let (_, candidates) = inventory(&app.core, true, &sweep, &Cancellation::new()).unwrap();
    let (candidate, path) = candidates
        .iter()
        .find_map(|candidate| match candidate {
            Candidate::Directory {
                path,
                run_id: Some(run_id),
                ..
            } if run_id == &fixture.run_id => Some((candidate, path)),
            _ => None,
        })
        .unwrap();
    let live_owner = crate::agent::RunLease::acquire(app.core.directory(), &fixture.run_id)
        .unwrap()
        .expect("Inventory must release each run lease");
    assert!(candidate.remove(&app.core, &sweep).unwrap().is_none());
    assert!(path.is_dir());
    drop(live_owner);
    assert!(candidate.remove(&app.core, &sweep).unwrap().is_some());
    assert!(!path.exists());
    drop(temporary);
}

#[test]
fn cleanup_preserves_discussions_drafts_pending_proposals_and_history_after_restart() {
    let fixture = ProposalFixture::new_inline();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    {
        let state = app.writer().unwrap();
        let transaction = state.store.connection.unchecked_transaction().unwrap();
        crate::conversations::append_agent_message(
            &transaction,
            &fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            "Saved agent answer survives cleanup",
            "codex:fixture",
            &crate::conversations::newest_message_id(&transaction, &fixture.conversation_id),
            &[],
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
    assert_eq!(result.removed_items, 1 + TEMPORARY_DIRECTORIES.len() as u64);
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
    assert!(accepted.files.iter().any(|file| {
        file.before_source
            .as_deref()
            .is_some_and(|source| source.contains("Original"))
    }));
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
fn cleanup_skips_active_status_reservations_and_live_owners() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let directory = fixture.root.join("state");
    let run_path = directory.join("agent-runs").join(&fixture.run_id);
    let lease = crate::agent::RunLease::acquire(&directory, &fixture.run_id)
        .unwrap()
        .unwrap();
    assert_eq!(
        app.clear_temporary_storage(&Cancellation::new())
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
        app.clear_temporary_storage(&Cancellation::new())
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
        app.clear_temporary_storage(&Cancellation::new())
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
        app.clear_temporary_storage(&Cancellation::new())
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

#[cfg_attr(
    not(windows),
    ignore = "only Windows share modes let another process hold a file exclusively"
)]
#[test]
fn files_another_process_holds_exclusively_are_still_measured() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    // As the web view holds its cookie store inside the data directory.
    let profile = fixture.root.join("state/webview/cef/Network");
    std::fs::create_dir_all(&profile).unwrap();
    let cookies = profile.join("Cookies");
    std::fs::write(&cookies, [b'c'; 4096]).unwrap();
    let _held = crate::platform::fixtures::make_unreadable(&cookies);
    let usage = app.storage_usage(&Cancellation::new()).unwrap();
    assert!(row(&usage, StorageCategory::Other).bytes >= 4096);
}

#[test]
fn temporary_providers_fence_cleanup_and_can_recreate_cleared_directories() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let directory = fixture.root.join("state");
    std::fs::create_dir_all(directory.join("agent-setup")).unwrap();
    std::fs::write(directory.join("agent-setup/log"), "temporary").unwrap();
    let provider = app.temporary_files_lease().unwrap();
    let result = app.clear_temporary_storage(&Cancellation::new()).unwrap();
    assert!(result.usage.temporary_files_busy);
    assert_eq!(
        row(&result.usage, StorageCategory::TemporaryFiles).reclaimable_bytes,
        0
    );
    assert!(directory.join("agent-setup/log").exists());
    drop(provider);
    assert_eq!(
        app.clear_temporary_storage(&Cancellation::new())
            .unwrap()
            .removed_items,
        1
    );
    let _next_provider = app.temporary_files_lease().unwrap();
    std::fs::create_dir_all(directory.join("agent-setup")).unwrap();
    std::fs::write(directory.join("agent-setup/new-log"), "new").unwrap();
    assert_eq!(
        row(
            &app.storage_usage(&Cancellation::new()).unwrap(),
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
    // Measurement has no entry cap; only the directory depth is bounded.
    assert!(measure(&fixture.root, 0, &Cancellation::new()).is_ok());
    assert!(matches!(
        measure(&fixture.root, MAXIMUM_DEPTH + 1, &Cancellation::new()),
        Err(WorkbenchError::Limit(_))
    ));
}

#[test]
fn partial_deletion_failure_is_visible_and_retry_preserves_review_evidence() {
    use crate::platform::{self, AccessMode};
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
    platform::set_access_mode(&protected, AccessMode::OWNER_READ_EXECUTE).unwrap();
    let result = app.clear_temporary_storage(&Cancellation::new());
    platform::set_access_mode(&protected, AccessMode::SHARED_DIRECTORY).unwrap();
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

fn object_digests(data: &Path) -> std::collections::BTreeSet<String> {
    let mut digests = std::collections::BTreeSet::new();
    for shard in std::fs::read_dir(data.join("objects")).unwrap() {
        let shard = shard.unwrap();
        if shard.file_type().unwrap().is_dir() {
            for object in std::fs::read_dir(shard.path()).unwrap() {
                digests.insert(object.unwrap().file_name().into_string().unwrap());
            }
        }
    }
    digests
}

/// SCN-203: many image reads retain nothing; after cleanup only the objects that the anchor (and
/// the run's retained records) reference remain, and orphan captured assets are removed.
#[test]
fn sweep_keeps_only_anchor_objects_after_many_image_reads() {
    let fixture = ProposalFixture::new_inline();
    let mut gallery = String::from("# Gallery\n");
    for index in 0..20 {
        std::fs::create_dir_all(fixture.root.join("spec/images")).unwrap();
        std::fs::write(
            fixture.root.join(format!("spec/images/{index}.png")),
            format!("raster {index}"),
        )
        .unwrap();
        gallery.push_str(&format!("![Image {index}](images/{index}.png)\n"));
    }
    std::fs::write(fixture.root.join("spec/gallery.md"), gallery).unwrap();
    let app = fixture.app();
    let data = fixture.root.join("state");
    let anchored = object_digests(&data);
    for _ in 0..5 {
        app.read_document(&fixture.specification_id, "gallery.md")
            .unwrap();
        for index in 0..20 {
            app.read_asset(&fixture.specification_id, &format!("images/{index}.png"))
                .unwrap();
        }
    }
    assert_eq!(object_digests(&data), anchored);
    assert_eq!(
        anchored,
        [crate::files::digest("# Original\r\nCafé 🚀\r\n".as_bytes())].into()
    );
    // Evidence that no record references: an abandoned install and a legacy captured asset.
    let orphan = b"abandoned evidence";
    let digest = crate::files::digest(orphan);
    app.core.objects().install(&digest, orphan).unwrap();
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "INSERT INTO captured_assets(id,digest,mime_type) VALUES(?1,?2,'image/png')",
            rusqlite::params![format!("{digest}-image-png"), digest],
        )
        .unwrap();
    // The default grace period protects the new orphan.
    app.clear_temporary_storage(&Cancellation::new()).unwrap();
    assert!(object_digests(&data).contains(&digest));
    app.clear_storage(&Cancellation::new(), Duration::ZERO)
        .unwrap();
    assert_eq!(object_digests(&data), anchored);
    let rows: i64 = app
        .writer()
        .unwrap()
        .store
        .connection
        .query_row("SELECT COUNT(*) FROM captured_assets", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 0);
    assert!(
        app.read_conversation_anchor(&fixture.conversation_id, None)
            .unwrap()
            .is_some()
    );
}

/// The sweep is skipped while a source operation owns a reservation.
#[test]
fn sweep_waits_for_active_source_operations() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let orphan = b"unreferenced while a source operation runs";
    let digest = crate::files::digest(orphan);
    app.core.objects().install(&digest, orphan).unwrap();
    let database = fixture.database();
    database
        .execute(
            "INSERT INTO source_operations(id,proposal_id,specification_id,journal) VALUES('operation',?1,?2,'{}')",
            rusqlite::params![proposal.summary.proposal_id, fixture.specification_id],
        )
        .unwrap();
    database
        .execute(
            "INSERT INTO source_reservations(specification_id,operation_id) VALUES(?1,'operation')",
            [&fixture.specification_id],
        )
        .unwrap();
    app.clear_storage(&Cancellation::new(), Duration::ZERO)
        .unwrap();
    assert!(object_digests(&fixture.root.join("state")).contains(&digest));
    database
        .execute("DELETE FROM source_reservations", [])
        .unwrap();
    app.clear_storage(&Cancellation::new(), Duration::ZERO)
        .unwrap();
    assert!(!object_digests(&fixture.root.join("state")).contains(&digest));
}

/// SPEC-024 §8: a design place, drafted or sent, keeps the design revision and the anchor
/// evidence it names; once no place names them they are swept.
#[test]
fn sweep_keeps_the_objects_design_places_name() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let data = fixture.root.join("state");
    let [revision, evidence] = [&b"<main>design</main>"[..], b"anchored element"].map(|bytes| {
        let digest = crate::files::digest(bytes);
        app.core.objects().install(&digest, bytes).unwrap();
        digest
    });
    fixture
        .database()
        .execute(
            "INSERT INTO design_places(owner_kind,owner_id,number,kind,specification_id,
                screen_path,source_revision,evidence,evidence_digest,words,details)
             VALUES('Draft','draft',1,'Element',?1,'home.html',?2,?3,'d','','{}')",
            rusqlite::params![
                fixture.specification_id,
                revision,
                format!(r#"{{"revision":"{evidence}"}}"#)
            ],
        )
        .unwrap();
    app.clear_storage(&Cancellation::new(), Duration::ZERO)
        .unwrap();
    let kept = object_digests(&data);
    assert!(kept.contains(&revision) && kept.contains(&evidence));
    fixture
        .database()
        .execute("DELETE FROM design_places", [])
        .unwrap();
    app.clear_storage(&Cancellation::new(), Duration::ZERO)
        .unwrap();
    let kept = object_digests(&data);
    assert!(!kept.contains(&revision) && !kept.contains(&evidence));
}

/// SCN-178: ten thousand stored objects, most unreferenced: measurement succeeds, cleanup removes
/// the unreferenced ones and every object a proposal references remains readable.
#[test]
fn ten_thousand_mostly_unreferenced_objects_are_measured_and_swept() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let data = fixture.root.join("state");
    let referenced = object_digests(&data);
    assert!(!referenced.is_empty());
    for index in 0..10_000 {
        let bytes = format!("unreferenced object {index}");
        let path =
            crate::storage::object_path(&data, &crate::files::digest(bytes.as_bytes())).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let stale_stage = data.join("objects/.stage-interrupted");
    std::fs::write(&stale_stage, "partial").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&stale_stage)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(2 * 60 * 60))
        .unwrap();
    let usage = app.storage_usage(&Cancellation::new()).unwrap();
    let saved = row(&usage, StorageCategory::SavedHistory);
    assert_eq!(saved.retained_items, referenced.len() as u64 + 10_000);
    // The stale stage is older than its one-hour bound; new objects are within their grace.
    assert_eq!(saved.removable_items, 1);
    let sweep = ObjectSweep::plan(&app.core.reads().unwrap(), Duration::ZERO).unwrap();
    let (usage, _) = inventory(&app.core, true, &sweep, &Cancellation::new()).unwrap();
    assert_eq!(
        row(&usage, StorageCategory::SavedHistory).removable_items,
        10_001
    );
    let result = app
        .clear_storage(&Cancellation::new(), Duration::ZERO)
        .unwrap();
    assert!(result.removed_items >= 10_001);
    assert_eq!(object_digests(&data), referenced);
    assert!(!stale_stage.exists());
    assert!(data.join("objects/LAYOUT").exists());
    let retained = app.read_proposal(&proposal.summary.proposal_id).unwrap();
    assert_eq!(retained.files.len(), 2);
    assert_eq!(
        row(&result.usage, StorageCategory::SavedHistory).removable_items,
        0
    );
}

/// SPEC-016 Q3, DD-12: the budget removes only idle `Synced` workspaces, least recently used
/// first; folders without a record and records of a context its owner no longer uses are removed
/// whatever their state; a workspace reserved by a turn after inventory is kept.
#[test]
fn maintenance_keeps_running_collected_and_needs_sync_workspaces() {
    use crate::agent::workspace::{self, SettledState, WorkspaceOwner, WorkspaceRecord};
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let data = fixture.root.join("state");
    // Records the workspace as last used at `at`; every record write sets the current time.
    let used = |context_id: &str, at: &str| {
        app.writer()
            .unwrap()
            .store
            .connection
            .execute(
                "UPDATE agent_workspaces SET last_used_at=?2 WHERE context_id=?1",
                rusqlite::params![context_id, at],
            )
            .unwrap();
    };
    // A workspace of a discussion's agent context, open or closed.
    let make = |settled: SettledState, running: bool, last_used_at: &str, open: bool| {
        let context_id = uuid::Uuid::new_v4().to_string();
        let conversation_id = uuid::Uuid::new_v4().to_string();
        let folder = workspace::working_directory(&data, &context_id).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("design.md"), "# Design\n").unwrap();
        let record = WorkspaceRecord {
            context_id: context_id.clone(),
            owner: WorkspaceOwner::Conversation(conversation_id.clone()),
            specification_id: fixture.specification_id.clone(),
            settled,
            running_run_id: running.then(|| fixture.run_id.clone()),
            carried: false,
            root_identity: "root".into(),
            base: Vec::new(),
            base_stamps: Default::default(),
            base_revision: "revision".into(),
            proposal_id: None,
            notes: Vec::new(),
            synced_at: "2026-01-01T00:00:00Z".into(),
            copy: Vec::new(),
        };
        {
            let state = app.writer().unwrap();
            let connection = &state.store.connection;
            connection
                .execute(
                    "INSERT INTO conversations(id,specification_id,title,scope)
                     VALUES(?1,?2,'Workspace','global')",
                    rusqlite::params![conversation_id, fixture.specification_id],
                )
                .unwrap();
            connection
                .execute(
                    "INSERT INTO agent_contexts(conversation_id,context_id,closed_reason)
                     VALUES(?1,?2,?3)",
                    rusqlite::params![conversation_id, context_id, (!open).then_some("Compacted")],
                )
                .unwrap();
            workspace::store(connection, &record).unwrap();
        }
        used(&context_id, last_used_at);
        record
    };
    let running = make(SettledState::Synced, true, "2026-01-01T00:00:00Z", true);
    let collected = make(SettledState::Collected, false, "2026-01-01T00:00:00Z", true);
    let needs_sync = make(SettledState::NeedsSync, false, "2026-01-01T00:00:00Z", true);
    let synced: Vec<_> = (0..21)
        .map(|day| {
            make(
                SettledState::Synced,
                false,
                &format!("2026-02-{:02}T00:00:00Z", day + 1),
                true,
            )
        })
        .collect();
    // The record of a closed context, waiting for review when its context closed.
    let closed = make(
        SettledState::Collected,
        false,
        "2026-03-01T00:00:00Z",
        false,
    );
    let orphan = uuid::Uuid::new_v4().to_string();
    std::fs::create_dir_all(workspace::working_directory(&data, &orphan).unwrap()).unwrap();
    let folder = |context_id: &str| data.join(workspace::WORKSPACES_DIRECTORY).join(context_id);

    let usage = app.storage_usage(&Cancellation::new()).unwrap();
    let workspaces = row(&usage, StorageCategory::AgentWorkspaces);
    assert!(workspaces.bytes > 0);
    assert_eq!(
        workspaces.removable_items, 3,
        "the least recently used Synced one, the closed context's and the folder without a record"
    );
    assert_eq!(workspaces.retained_items, 23);

    // A deletion attempt while a turn prepares the workspace inventory had listed: the turn's
    // reservation wins and the folder stays. The turn then ends.
    let listed = &synced[0];
    let mut taken = listed.clone();
    taken.running_run_id = Some(fixture.run_id.clone());
    workspace::store(&app.writer().unwrap().store.connection, &taken).unwrap();
    assert!(
        !remove_workspace(
            &app.core,
            &folder(&listed.context_id),
            &listed.context_id,
            &WorkspaceRemoval::OverBudget {
                last_used_at: "2026-02-01T00:00:00Z".into()
            },
        )
        .unwrap()
    );
    assert!(folder(&listed.context_id).exists());
    workspace::store(&app.writer().unwrap().store.connection, listed).unwrap();
    used(&listed.context_id, "2026-02-01T00:00:00Z");

    let result = app
        .clear_storage(&Cancellation::new(), Duration::ZERO)
        .unwrap();
    assert!(!folder(&synced[0].context_id).exists());
    assert!(!folder(&closed.context_id).exists());
    assert!(!folder(&orphan).exists());
    for kept in [&running, &collected, &needs_sync]
        .into_iter()
        .chain(&synced[1..])
    {
        assert!(folder(&kept.context_id).exists(), "{kept:?}");
    }
    {
        let state = app.writer().unwrap();
        let connection = &state.store.connection;
        assert!(
            workspace::load(connection, &synced[0].context_id)
                .unwrap()
                .is_none()
        );
        assert!(
            workspace::load(connection, &running.context_id)
                .unwrap()
                .is_some()
        );
        assert!(
            workspace::load(connection, &closed.context_id)
                .unwrap()
                .is_none()
        );
    }
    assert_eq!(
        row(&result.usage, StorageCategory::AgentWorkspaces).removable_items,
        0
    );
}

#[test]
fn the_workspace_budget_keeps_the_newest_within_count_and_bytes() {
    let workspace = |id: &str, day: u32, bytes: u64| BudgetedWorkspace {
        context_id: id.into(),
        last_used_at: format!("2026-03-{day:02}T00:00:00Z"),
        bytes,
    };
    let all = vec![
        workspace("old", 1, 10),
        workspace("new", 4, 10),
        workspace("big", 3, 50),
        workspace("mid", 2, 10),
    ];
    let ids = |removed: Vec<BudgetedWorkspace>| -> Vec<String> {
        removed.into_iter().map(|w| w.context_id).collect()
    };
    let bytes = WorkspaceBudget {
        bytes: 40,
        count: 20,
    };
    // "big" does not fit, so it and everything older go, although "mid" and "old" would fit.
    assert_eq!(ids(over_budget(all.clone(), bytes)), ["big", "mid", "old"]);
    let count = WorkspaceBudget {
        bytes: u64::MAX,
        count: 2,
    };
    assert_eq!(ids(over_budget(all, count)), ["mid", "old"]);
}
