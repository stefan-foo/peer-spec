//! Workspace synchronization and derivation on real folders (SPEC-016 T1): resets, discards,
//! all-or-nothing re-apply, recreation, link refusal and the derivation walk's exclusions.
use super::*;
use crate::Workbench;
use std::io::{Read, Seek, SeekFrom};

/// The turn that holds the fixture's workspace when it derives.
const RUN: &str = "1b2c3d4e-0000-4000-8000-000000000001";

/// A live specification, a disposable data directory with its object store, and one context.
struct Fixture {
    root: PathBuf,
    app: Workbench,
    specification: SpecificationRoot,
    context_id: String,
    owner: WorkspaceOwner,
}

impl Fixture {
    fn new() -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-spec-workspace-{}", uuid::Uuid::new_v4()));
        let spec = root.join("spec");
        std::fs::create_dir_all(spec.join("adrs")).unwrap();
        std::fs::create_dir_all(spec.join(".peer-spec")).unwrap();
        std::fs::create_dir_all(spec.join(".git")).unwrap();
        std::fs::write(spec.join("requirements.md"), "# Requirements\n").unwrap();
        std::fs::write(spec.join("design.md"), "# Design\n").unwrap();
        std::fs::write(spec.join("adrs/001.md"), "# ADR 1\n").unwrap();
        std::fs::write(spec.join(".peer-spec/state.json"), "{}").unwrap();
        std::fs::write(spec.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let (path, identity) = files::canonical_directory(&spec).unwrap();
        Self {
            root,
            app,
            specification: SpecificationRoot {
                specification_id: uuid::Uuid::new_v4().to_string(),
                path,
                identity,
            },
            context_id: uuid::Uuid::new_v4().to_string(),
            owner: WorkspaceOwner::Conversation(uuid::Uuid::new_v4().to_string()),
        }
    }

    fn data(&self) -> &Path {
        self.app.core.directory()
    }

    fn prepare(
        &self,
        record: Option<WorkspaceRecord>,
        pending: Option<&PendingEntries>,
    ) -> Preparation {
        let preparation = prepare(
            self.data(),
            PreparationRequest {
                context_id: &self.context_id,
                owner: &self.owner,
                record,
                specification: &self.specification,
                pending,
                collected: None,
                refine: None,
            },
            self.app.core.objects(),
            &Cancellation::new(),
        )
        .unwrap();
        finish_preparation(&preparation).unwrap();
        preparation
    }

    /// Derives as the turn `RUN`, which holds the workspace.
    fn derive(&self, record: &WorkspaceRecord) -> Derivation {
        let mut held = record.clone();
        held.running_run_id = Some(RUN.into());
        derive(
            self.data(),
            &held,
            RUN,
            self.app.core.objects(),
            &Cancellation::new(),
        )
        .unwrap()
    }

    /// The context's copy: the turns' working directory.
    fn copy(&self) -> PathBuf {
        working_directory(self.data(), &self.context_id).unwrap()
    }

    fn workspace(&self, relative: &str) -> PathBuf {
        self.copy().join(relative)
    }

    fn spec(&self, relative: &str) -> PathBuf {
        self.specification.path.join(relative)
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.workspace(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(&self, relative: &str) -> String {
        std::fs::read_to_string(self.workspace(relative)).unwrap()
    }

    /// The trash folders left beside the copy.
    fn trash_folders(&self) -> Vec<String> {
        std::fs::read_dir(self.copy().parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.starts_with(TRASH_PREFIX))
            .collect()
    }

    /// The record after a turn published `entries` as the pending proposal `proposal_id`.
    fn collected(
        &self,
        record: &WorkspaceRecord,
        entries: Vec<Entry>,
    ) -> (WorkspaceRecord, PendingEntries) {
        let proposal_id = uuid::Uuid::new_v4().to_string();
        let mut record = record.clone();
        record.settled = SettledState::Collected;
        record.proposal_id = Some(proposal_id.clone());
        (
            record,
            PendingEntries {
                proposal_id,
                entries,
            },
        )
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn entries(derivation: Derivation) -> Vec<Entry> {
    match derivation.proposal {
        DerivedProposal::Entries(entries) => entries,
        other => panic!("unexpected derivation: {other:?}"),
    }
}

fn discarded(notes: &[WorkspaceNote]) -> Vec<String> {
    notes
        .iter()
        .find_map(|note| match note {
            WorkspaceNote::Discarded { paths } => Some(paths.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn digest(text: &str) -> String {
    files::digest(text.as_bytes())
}

#[test]
fn reset_from_empty_copies_the_complete_inventory() {
    let fixture = Fixture::new();
    let preparation = fixture.prepare(None, None);
    assert!(preparation.notes.is_empty());
    let record = &preparation.record;
    assert_eq!(record.settled, SettledState::Synced);
    assert!(!record.carried);
    let paths: Vec<_> = record
        .base
        .iter()
        .map(|e| e.relative_path.as_str())
        .collect();
    assert_eq!(paths, ["adrs/001.md", "design.md", "requirements.md"]);
    assert_eq!(
        record.base_revision,
        crate::review::base_revision(&record.base)
    );
    assert_eq!(record.root_identity, fixture.specification.identity);
    for entry in &record.base {
        assert_eq!(
            std::fs::read(fixture.workspace(&entry.relative_path)).unwrap(),
            std::fs::read(fixture.spec(&entry.relative_path)).unwrap()
        );
        assert!(
            crate::storage::object_path(fixture.data(), &entry.digest)
                .unwrap()
                .exists(),
            "base objects are installed"
        );
    }
    assert_eq!(
        preparation.working_directory,
        crate::platform::canonicalize(&fixture.copy()).unwrap()
    );

    // Unchanged on both sides: the copy is continued as it is.
    let continued = fixture.prepare(Some(preparation.record.clone()), None);
    assert!(continued.notes.is_empty());
    assert!(continued.trash.is_none());
    assert_eq!(continued.record, preparation.record);
}

#[test]
fn large_incidental_files_do_not_block_workspace_preparation_or_text_edits() {
    let fixture = Fixture::new();
    let large_size = 201 * 1024 * 1024;
    let mut large = std::fs::File::create(fixture.spec("large.md")).unwrap();
    large.write_all(b"large source").unwrap();
    large.set_len(large_size).unwrap();
    drop(large);

    let record = fixture.prepare(None, None).record;
    let entry = record
        .base
        .iter()
        .find(|entry| entry.relative_path == "large.md")
        .unwrap();
    assert_eq!(entry.size as u64, large_size);
    assert!(
        !crate::storage::object_path(fixture.data(), &entry.digest)
            .unwrap()
            .exists()
    );
    let mut copied = std::fs::File::open(fixture.workspace("large.md")).unwrap();
    assert_eq!(copied.metadata().unwrap().len(), large_size);
    let mut prefix = [0; 12];
    copied.read_exact(&mut prefix).unwrap();
    assert_eq!(&prefix, b"large source");
    drop(copied);

    // An unchanged large file is kept; changing a small file still produces its proposal.
    let record = fixture.prepare(Some(record), None).record;
    fixture.write("requirements.md", "# Updated requirements\n");
    let derivation = fixture.derive(&record);
    assert!(derivation.excluded.is_empty());
    let changes = entries(derivation);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].relative_path, "requirements.md");

    // Even a same-size large-file change is classified without loading it into memory.
    let mut changed = std::fs::OpenOptions::new()
        .write(true)
        .open(fixture.workspace("large.md"))
        .unwrap();
    changed.seek(SeekFrom::Start(large_size - 1)).unwrap();
    changed.write_all(b"x").unwrap();
    drop(changed);
    let derivation = fixture.derive(&record);
    assert_eq!(
        derivation.excluded,
        [ExcludedFile {
            relative_path: "large.md".into(),
            reason: ExcludedReason::TooLarge
        }]
    );
    assert_eq!(entries(derivation).len(), 1);

    // A small replacement must not publish a proposal against unretained large before bytes.
    fixture.write("large.md", "# Now small\n");
    let derivation = fixture.derive(&record);
    assert_eq!(
        derivation.excluded,
        [ExcludedFile {
            relative_path: "large.md".into(),
            reason: ExcludedReason::TooLarge
        }]
    );
    let changes = entries(derivation);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].relative_path, "requirements.md");
}

#[test]
fn incidental_file_count_does_not_block_workspace_preparation() {
    let fixture = Fixture::new();
    for index in 0..2_000 {
        std::fs::File::create(fixture.spec(&format!("file-{index:04}.md"))).unwrap();
    }
    let record = fixture.prepare(None, None).record;
    assert_eq!(record.base.len(), 2_003);
    fixture.write("requirements.md", "# Updated requirements\n");
    let changes = entries(fixture.derive(&record));
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].relative_path, "requirements.md");
}

/// Review finding (T8, performance): a turn start reads and hashes only the live files whose
/// size, modification time or identity changed since the last synchronization. A file rewritten
/// in place with its size and time kept is not read again; one whose time changed is.
#[test]
fn unchanged_live_files_are_not_read_again() {
    let fixture = Fixture::new();
    let first = fixture.prepare(None, None).record;
    assert_eq!(first.base_stamps.len(), first.base.len());
    let digest_of = |record: &WorkspaceRecord, path: &str| {
        record
            .base
            .iter()
            .find(|entry| entry.relative_path == path)
            .unwrap()
            .digest
            .clone()
    };
    let path = fixture.spec("design.md");
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    std::io::Write::write_all(&mut &file, b"# DESIGN\n").unwrap();
    file.set_modified(modified).unwrap();
    drop(file);
    let kept = fixture.prepare(Some(first.clone()), None).record;
    assert_eq!(
        digest_of(&kept, "design.md"),
        digest_of(&first, "design.md")
    );

    std::fs::write(&path, "# DESIGN\n").unwrap();
    let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_modified(modified + std::time::Duration::from_secs(5))
        .unwrap();
    drop(file);
    let read = fixture.prepare(Some(kept), None).record;
    assert_eq!(digest_of(&read, "design.md"), files::digest(b"# DESIGN\n"));
    assert_eq!(read.base_revision, crate::review::base_revision(&read.base));
}

#[test]
fn reset_reports_changed_added_and_removed_files_as_discarded() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    fixture.write("design.md", "# Stray edit\n");
    fixture.write("notes/new.md", "# Stray file\n");
    std::fs::remove_file(fixture.workspace("adrs/001.md")).unwrap();
    // An external edit of the specification is synchronized, not discarded.
    std::fs::write(fixture.spec("requirements.md"), "# Requirements v2\n").unwrap();

    let preparation = fixture.prepare(Some(record), None);
    assert_eq!(
        preparation.notes,
        [WorkspaceNote::Discarded {
            paths: vec![
                "adrs/001.md".into(),
                "design.md".into(),
                "notes/new.md".into()
            ]
        }]
    );
    assert_eq!(fixture.read("design.md"), "# Design\n");
    assert_eq!(fixture.read("adrs/001.md"), "# ADR 1\n");
    assert_eq!(fixture.read("requirements.md"), "# Requirements v2\n");
    assert!(!fixture.workspace("notes").exists());
    assert!(!preparation.trash.unwrap().exists(), "trash is removed");
    assert_eq!(preparation.record.settled, SettledState::Synced);
}

#[test]
fn peer_spec_and_git_folders_are_never_copied() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    assert!(!fixture.workspace(".peer-spec").exists());
    assert!(!fixture.workspace(".git").exists());
    assert!(
        record
            .base
            .iter()
            .all(|entry| !entry.relative_path.starts_with('.'))
    );
}

#[test]
fn workspace_links_and_hard_links_are_refused_and_reported() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    std::fs::remove_file(fixture.workspace("design.md")).unwrap();
    std::fs::hard_link(fixture.spec("design.md"), fixture.workspace("design.md")).unwrap();
    crate::platform::symlink(
        fixture.spec("requirements.md"),
        fixture.workspace("link.md"),
    )
    .unwrap();

    let derivation = fixture.derive(&record);
    let mut excluded: Vec<_> = derivation
        .excluded
        .iter()
        .map(|e| (e.relative_path.as_str(), e.reason))
        .collect();
    excluded.sort_by_key(|(path, _)| *path);
    assert_eq!(
        excluded,
        [
            ("design.md", ExcludedReason::Link),
            ("link.md", ExcludedReason::Link)
        ]
    );
    assert!(
        entries(derivation).is_empty(),
        "a linked base file is not deleted"
    );

    let preparation = fixture.prepare(Some(record), None);
    assert_eq!(discarded(&preparation.notes), ["design.md", "link.md"]);
    assert!(!fixture.workspace("link.md").exists());
    let copy = files::open_relative(
        &files::open_root(&fixture.copy(), None).unwrap(),
        &SpecPath::name("design.md").unwrap(),
        false,
    )
    .unwrap();
    assert_eq!(platform::link_count(&copy).unwrap(), 1);
    // The live files were never written through the links.
    assert_eq!(
        std::fs::read_to_string(fixture.spec("design.md")).unwrap(),
        "# Design\n"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.spec("requirements.md")).unwrap(),
        "# Requirements\n"
    );
}

#[test]
fn stopped_turn_edits_are_discarded_and_pending_entries_kept() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    fixture.write("design.md", "# Design, revised\n");
    fixture.write("adrs/004-x.md", "# ADR 4\n");
    let (record, pending) = fixture.collected(&record, entries(fixture.derive(&record)));

    // The revision turn is stopped midway with unfinished edits.
    fixture.write("requirements.md", "# Half done\n");
    fixture.write("adrs/004-x.md", "# ADR 4, half done\n");
    let preparation = fixture.prepare(Some(record), Some(&pending));
    assert_eq!(
        discarded(&preparation.notes),
        ["adrs/004-x.md", "requirements.md"]
    );
    assert!(preparation.notes.contains(&WorkspaceNote::Reapplied {
        proposal_id: pending.proposal_id.clone(),
        paths: vec!["adrs/004-x.md".into(), "design.md".into()],
    }));
    assert_eq!(fixture.read("design.md"), "# Design, revised\n");
    assert_eq!(fixture.read("adrs/004-x.md"), "# ADR 4\n");
    assert_eq!(fixture.read("requirements.md"), "# Requirements\n");
    assert_eq!(preparation.record.settled, SettledState::Collected);
    assert!(preparation.record.carried);
    assert_eq!(preparation.record.proposal_id, Some(pending.proposal_id));
}

#[test]
fn collected_drift_is_detected() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    fixture.write("design.md", "# Design, revised\n");
    let (record, pending) = fixture.collected(&record, entries(fixture.derive(&record)));

    // Without drift the copy is continued with the pending changes carried.
    let continued = fixture.prepare(Some(record.clone()), Some(&pending));
    assert!(continued.notes.is_empty());
    assert!(continued.record.carried);
    assert_eq!(continued.record.settled, SettledState::Collected);

    // A lingering script writes after derivation (SCN-324).
    fixture.write("design.md", "# Written after the turn\n");
    let preparation = fixture.prepare(Some(record), Some(&pending));
    assert_eq!(discarded(&preparation.notes), ["design.md"]);
    assert_eq!(fixture.read("design.md"), "# Design, revised\n");
    assert!(preparation.record.carried);
}

#[test]
fn a_moved_target_blocks_every_reapply() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    fixture.write("design.md", "# Design, revised\n");
    fixture.write("adrs/004-x.md", "# ADR 4\n");
    let (record, pending) = fixture.collected(&record, entries(fixture.derive(&record)));
    std::fs::write(fixture.spec("design.md"), "# Design, edited by the user\n").unwrap();

    let preparation = fixture.prepare(Some(record), Some(&pending));
    assert_eq!(
        preparation.notes,
        [WorkspaceNote::NotReapplied {
            proposal_id: pending.proposal_id,
            blocking: vec!["design.md".into()],
            skipped: vec!["adrs/004-x.md".into()],
        }]
    );
    assert_eq!(fixture.read("design.md"), "# Design, edited by the user\n");
    assert!(!fixture.workspace("adrs/004-x.md").exists());
    assert_eq!(preparation.record.settled, SettledState::Synced);
    assert!(!preparation.record.carried);
    assert_eq!(preparation.record.proposal_id, None);
}

#[test]
fn a_missing_workspace_is_recreated() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    std::fs::remove_dir_all(fixture.copy()).unwrap();
    let preparation = fixture.prepare(Some(record.clone()), None);
    assert_eq!(preparation.notes, [WorkspaceNote::Recreated]);
    assert_eq!(fixture.read("design.md"), "# Design\n");

    // A file in place of the copy is moved aside unopened and the copy recreated.
    std::fs::remove_dir_all(fixture.copy()).unwrap();
    std::fs::write(fixture.copy(), "not a folder").unwrap();
    let preparation = fixture.prepare(Some(record.clone()), None);
    assert_eq!(preparation.notes, [WorkspaceNote::Recreated]);
    assert_eq!(fixture.read("adrs/001.md"), "# ADR 1\n");

    // An unverifiable record is synchronized even when its files look right.
    let mut unverifiable = preparation.record;
    unverifiable.settled = SettledState::Unverifiable;
    let preparation = fixture.prepare(Some(unverifiable), None);
    assert!(preparation.notes.is_empty());
    assert_eq!(preparation.record.settled, SettledState::Synced);
}

#[test]
fn a_crash_before_the_record_write_leaves_the_previous_record() {
    let fixture = Fixture::new();
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch("PRAGMA foreign_keys=OFF;")
        .unwrap();
    connection.execute_batch(SCHEMA).unwrap();
    let mut first = fixture.prepare(None, None).record;
    first.notes = vec![WorkspaceNote::Rejected {
        proposal_id: "p1".into(),
    }];
    store(&connection, &first).unwrap();
    assert_eq!(
        load(&connection, &fixture.context_id).unwrap(),
        Some(first.clone())
    );

    std::fs::write(fixture.spec("design.md"), "# Design v2\n").unwrap();
    let interrupted = fixture.prepare(load(&connection, &fixture.context_id).unwrap(), None);
    assert_ne!(interrupted.record.base, first.base);
    // The process ends before the capture-publication transaction writes the record.
    drop(interrupted);
    assert_eq!(
        load(&connection, &fixture.context_id).unwrap(),
        Some(first.clone())
    );

    // The next preparation starts from the previous record; the files the interrupted
    // synchronization already wrote are not reported as discarded edits.
    let preparation = fixture.prepare(load(&connection, &fixture.context_id).unwrap(), None);
    assert_eq!(
        preparation.notes,
        [WorkspaceNote::Rejected {
            proposal_id: "p1".into()
        }]
    );
    assert_eq!(fixture.read("design.md"), "# Design v2\n");
    store(&connection, &preparation.record).unwrap();
    assert_eq!(
        load(&connection, &fixture.context_id).unwrap(),
        Some(preparation.record)
    );
}

#[test]
fn derivation_reports_each_kind_and_rename() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    fixture.write("design.md", "# Design, revised\n");
    fixture.write("adrs/004-x.md", "# ADR 4\n");
    std::fs::remove_file(fixture.workspace("requirements.md")).unwrap();
    std::fs::rename(
        fixture.workspace("adrs/001.md"),
        fixture.workspace("adrs/001-renamed.md"),
    )
    .unwrap();

    let derivation = fixture.derive(&record);
    assert!(derivation.excluded.is_empty());
    let entry = |path: &str, kind, before: Option<&str>, after: Option<&str>| Entry {
        relative_path: path.into(),
        kind,
        before_digest: before.map(digest),
        after_digest: after.map(digest),
    };
    let derived = entries(derivation);
    assert_eq!(
        derived,
        [
            entry(
                "adrs/001-renamed.md",
                EntryKind::Added,
                None,
                Some("# ADR 1\n")
            ),
            entry("adrs/001.md", EntryKind::Deleted, Some("# ADR 1\n"), None),
            entry("adrs/004-x.md", EntryKind::Added, None, Some("# ADR 4\n")),
            entry(
                "design.md",
                EntryKind::Modified,
                Some("# Design\n"),
                Some("# Design, revised\n")
            ),
            entry(
                "requirements.md",
                EntryKind::Deleted,
                Some("# Requirements\n"),
                None
            ),
        ]
    );
    for after in derived.iter().filter_map(|e| e.after_digest.as_ref()) {
        assert!(
            crate::storage::object_path(fixture.data(), after)
                .unwrap()
                .exists()
        );
    }
    // A2 JSON: absent digests are omitted.
    assert_eq!(
        serde_json::to_value(&derived[2]).unwrap(),
        serde_json::json!({"relative_path": "adrs/004-x.md", "kind": "Added", "after_digest": digest("# ADR 4\n")})
    );

    // A turn that does not hold the workspace cannot claim its edits.
    let error = derive(
        fixture.data(),
        &record,
        RUN,
        fixture.app.core.objects(),
        &Cancellation::new(),
    )
    .unwrap_err();
    assert!(
        matches!(error, WorkbenchError::RecoveryRequired(_)),
        "{error:?}"
    );
}

#[test]
fn derivation_keeps_design_assets_and_excludes_non_text_oversized_and_skipped_folders() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    fixture.write("requirements.md", "# Requirements, revised\n");
    // Design assets are no document kind, but text a proposal may add.
    fixture.write("designs/tokens.css", ":root { --accent: #0a6; }\n");
    fixture.write("designs/app.js", "document.body.dataset.ready = '1';\n");
    fixture.write(
        "designs/logo.svg",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n",
    );
    std::fs::write(fixture.workspace("diagram.png"), [0x89, b'P', b'N', b'G']).unwrap();
    fixture.write("fix.py", "print('helper')\n");
    fixture.write("nul.md", "# Text\0with a null byte\n");
    fixture.write("big.md", &"x".repeat(files::TEXT_LIMIT as usize + 1));
    fixture.write(".git/HEAD", "ref: refs/heads/main\n");

    let derivation = fixture.derive(&record);
    let mut excluded: Vec<_> = derivation
        .excluded
        .iter()
        .map(|e| (e.relative_path.as_str(), e.reason))
        .collect();
    excluded.sort_by_key(|(path, _)| *path);
    assert_eq!(
        excluded,
        [
            (".git", ExcludedReason::SkippedFolder),
            ("big.md", ExcludedReason::TooLarge),
            ("diagram.png", ExcludedReason::NotText),
            ("fix.py", ExcludedReason::NotText),
            ("nul.md", ExcludedReason::NotText),
        ]
    );
    let mut derived: Vec<_> = entries(derivation)
        .into_iter()
        .map(|e| (e.relative_path, e.kind))
        .collect();
    derived.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        derived,
        [
            ("designs/app.js".to_owned(), EntryKind::Added),
            ("designs/logo.svg".to_owned(), EntryKind::Added),
            ("designs/tokens.css".to_owned(), EntryKind::Added),
            ("requirements.md".to_owned(), EntryKind::Modified),
        ]
    );
}

/// Review finding (T3): a proposal changes only text files, so a non-text or oversized base file
/// that is gone from the copy (an image renamed, a large file removed) is reported as excluded and
/// never derived as `Deleted`, which acceptance would remove unreviewed; a file replaced by a
/// folder of the same name is left out on both sides.
#[test]
fn derivation_never_deletes_non_text_or_oversized_files_or_swaps_a_file_for_a_folder() {
    let fixture = Fixture::new();
    std::fs::write(fixture.spec("diagram.png"), [0x89, b'P', b'N', b'G']).unwrap();
    std::fs::write(
        fixture.spec("big.md"),
        "x".repeat(files::TEXT_LIMIT as usize + 1),
    )
    .unwrap();
    let record = fixture.prepare(None, None).record;
    fixture.write("requirements.md", "# Requirements, revised\n");
    std::fs::rename(
        fixture.workspace("diagram.png"),
        fixture.workspace("diagram-2.png"),
    )
    .unwrap();
    std::fs::remove_file(fixture.workspace("big.md")).unwrap();
    std::fs::remove_file(fixture.workspace("design.md")).unwrap();
    fixture.write("design.md/x.md", "# Design as a folder\n");

    let derivation = fixture.derive(&record);
    let mut excluded: Vec<_> = derivation
        .excluded
        .iter()
        .map(|e| (e.relative_path.as_str(), e.reason))
        .collect();
    excluded.sort_by_key(|(path, _)| *path);
    assert_eq!(
        excluded,
        [
            ("big.md", ExcludedReason::TooLarge),
            ("design.md", ExcludedReason::FileFolderSwap),
            ("design.md/x.md", ExcludedReason::FileFolderSwap),
            ("diagram-2.png", ExcludedReason::NotText),
            ("diagram.png", ExcludedReason::NotText),
        ]
    );
    let derived = entries(derivation);
    assert_eq!(derived.len(), 1);
    assert_eq!(derived[0].relative_path, "requirements.md");
    assert_eq!(derived[0].kind, EntryKind::Modified);
}

#[test]
fn derivation_over_bounds_is_too_large() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    let text = "y".repeat(1_500_000);
    for name in ["a.md", "b.md", "c.md"] {
        fixture.write(name, &text);
    }
    assert_eq!(
        fixture.derive(&record).proposal,
        DerivedProposal::TooLarge {
            entry_count: 3,
            after_text_bytes: 4_500_000,
        }
    );
}

#[test]
fn forgetting_a_closed_context_removes_its_workspace_record_and_files() {
    let fixture = Fixture::new();
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch("PRAGMA foreign_keys=OFF;")
        .unwrap();
    connection.execute_batch(SCHEMA).unwrap();
    store(&connection, &fixture.prepare(None, None).record).unwrap();
    forget(&connection, &fixture.context_id).unwrap();
    remove_files(fixture.data(), &fixture.context_id).unwrap();
    assert!(load(&connection, &fixture.context_id).unwrap().is_none());
    assert!(!fixture.copy().parent().unwrap().exists());
    // Removing again finds nothing to remove.
    remove_files(fixture.data(), &fixture.context_id).unwrap();
    assert!(fixture.spec("design.md").exists());
}

/// The notes keep the A7 JSON shape that the turn context carries to the agent.
#[test]
fn workspace_notes_keep_their_json_shape() {
    let json = serde_json::json!([
        {"kind": "Accepted", "proposal_id": "p1", "paths": ["design.md"]},
        {"kind": "PartlyAccepted", "proposal_id": "p2", "kept": ["design.md"], "remaining": ["adrs/004-x.md"]},
        {"kind": "Rejected", "proposal_id": "p3"},
        {"kind": "AlreadySatisfied", "proposal_id": "p4"},
        {"kind": "Conflicted", "proposal_id": "p5", "paths": ["tasks.md"]},
        {"kind": "Reverted", "proposal_id": "p6", "inverse_id": "p7"},
        {"kind": "RecoveryResolved", "proposal_id": "p8", "action": "Revert"},
        {"kind": "HostDecided", "proposal_id": "p9", "accepted": false},
        {"kind": "Excluded", "files": [{"relative_path": "diagram.png", "reason": "NotText"}]},
        {"kind": "Discarded", "paths": ["requirements.md"]},
        {"kind": "Reapplied", "proposal_id": "p10", "paths": ["design.md"]},
        {"kind": "NotReapplied", "proposal_id": "p10", "blocking": ["design.md"], "skipped": ["adrs/004-x.md"]},
        {"kind": "Recreated"},
        {"kind": "MayContainRejected", "proposal_id": "p3"}
    ]);
    let notes: Vec<WorkspaceNote> = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(notes.len(), 14);
    assert_eq!(serde_json::to_value(&notes).unwrap(), json);
}

/// A copy deeper than 20 folder levels or with more than 10,000 entries cannot be walked: it is
/// replaced whole instead of failing every later turn's preparation.
#[test]
fn a_copy_too_deep_or_too_large_to_walk_is_recreated() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    let deep = vec!["d"; 22].join("/");
    fixture.write(&format!("{deep}/x.md"), "# Deep\n");
    let preparation = fixture.prepare(Some(record), None);
    assert_eq!(preparation.notes, [WorkspaceNote::Recreated]);
    assert!(!fixture.workspace("d").exists());
    assert_eq!(fixture.read("design.md"), "# Design\n");
    assert!(fixture.trash_folders().is_empty());

    let many = fixture.workspace("many");
    std::fs::create_dir_all(&many).unwrap();
    for index in 0..10_001 {
        std::fs::File::create(many.join(format!("{index}.md"))).unwrap();
    }
    let preparation = fixture.prepare(Some(preparation.record), None);
    assert_eq!(preparation.notes, [WorkspaceNote::Recreated]);
    assert!(!many.exists());
    assert_eq!(fixture.read("adrs/001.md"), "# ADR 1\n");
    assert!(fixture.trash_folders().is_empty());
}

/// A changed read-only file (which Windows refuses to replace by a rename) moves into the trash
/// and the base bytes are written under its free name.
#[test]
fn a_read_only_changed_file_is_replaced_through_the_trash() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    fixture.write("design.md", "# Stray edit\n");
    let mut permissions = std::fs::metadata(fixture.workspace("design.md"))
        .unwrap()
        .permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(fixture.workspace("design.md"), permissions).unwrap();

    let preparation = fixture.prepare(Some(record), None);
    assert_eq!(
        preparation.notes,
        [WorkspaceNote::Discarded {
            paths: vec!["design.md".into()]
        }]
    );
    assert_eq!(fixture.read("design.md"), "# Design\n");
    assert!(fixture.trash_folders().is_empty());
}

/// A leftover trash folder that cannot be removed yet does not hold up the preparation; a later
/// one removes it.
#[test]
fn leftover_trash_that_cannot_be_removed_does_not_block_preparation() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    let leftover = fixture.copy().parent().unwrap().join("trash-leftover");
    std::fs::create_dir_all(&leftover).unwrap();
    std::fs::write(leftover.join("held.md"), "# Held\n").unwrap();
    let held = platform::fixtures::hold_without_delete_sharing(&leftover.join("held.md"));

    let preparation = fixture.prepare(Some(record), None);
    assert!(preparation.notes.is_empty());
    drop(held);
    fixture.prepare(Some(preparation.record), None);
    assert!(!leftover.exists());
}

/// A folder in which the agent took the owner's write permission away cannot be changed in
/// place, and one the owner cannot list cannot be walked: both copies are replaced whole and
/// their trash is removed after the owner's access is restored.
#[cfg_attr(not(unix), ignore = "Unix permission bits deny owner removal")]
#[test]
fn folders_without_owner_access_are_replaced_whole() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    fixture.write("adrs/stray.md", "# Stray\n");
    platform::set_access_mode(&fixture.workspace("adrs"), AccessMode::OWNER_READ_EXECUTE).unwrap();
    let preparation = fixture.prepare(Some(record), None);
    assert_eq!(preparation.notes, [WorkspaceNote::Recreated]);
    assert_eq!(fixture.read("adrs/001.md"), "# ADR 1\n");
    assert!(!fixture.workspace("adrs/stray.md").exists());
    assert!(fixture.trash_folders().is_empty());

    std::fs::create_dir_all(fixture.workspace("locked")).unwrap();
    // The folder is moved into the trash and removed, so its mode is never restored by path.
    std::mem::forget(platform::fixtures::make_unreadable(
        &fixture.workspace("locked"),
    ));
    let preparation = fixture.prepare(Some(preparation.record), None);
    assert_eq!(preparation.notes, [WorkspaceNote::Recreated]);
    assert!(!fixture.workspace("locked").exists());
    assert_eq!(fixture.read("design.md"), "# Design\n");
    assert!(fixture.trash_folders().is_empty());
}

/// The workspace base is the complete specification (DD-02): an entry the walk must skip fails the
/// preparation closed, naming the entry. (Moved from the capture, which no longer reads it.)
#[test]
fn an_unreadable_specification_entry_fails_preparation() {
    let fixture = Fixture::new();
    let locked = fixture.spec("Locked.md");
    std::fs::write(&locked, "# Locked\n").unwrap();
    let held = platform::fixtures::make_unreadable(&locked);
    let result = prepare(
        fixture.data(),
        PreparationRequest {
            context_id: &fixture.context_id,
            owner: &fixture.owner,
            record: None,
            specification: &fixture.specification,
            pending: None,
            collected: None,
            refine: None,
        },
        fixture.app.core.objects(),
        &Cancellation::new(),
    );
    drop(held);
    match result {
        Err(WorkbenchError::Io(message)) => assert!(message.contains("Locked.md"), "{message}"),
        Err(other) => panic!("unexpected error: {other:?}"),
        Ok(_) => panic!("a preparation that skipped an entry succeeded"),
    }
}

/// A base file below a folder that became a link is excluded with the folder, not derived as
/// deleted.
#[test]
fn files_below_an_excluded_folder_are_not_deleted() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    std::fs::remove_dir_all(fixture.workspace("adrs")).unwrap();
    crate::platform::symlink(fixture.spec("adrs"), fixture.workspace("adrs")).unwrap();

    let derivation = fixture.derive(&record);
    assert_eq!(
        derivation.excluded,
        [ExcludedFile {
            relative_path: "adrs".into(),
            reason: ExcludedReason::Link
        }]
    );
    assert!(entries(derivation).is_empty());
}

/// An added file whose folder name became a file in the specification cannot be written: the
/// carried entries are not re-applied, instead of failing every preparation.
#[test]
fn an_added_file_below_a_name_that_is_now_a_file_is_not_reapplied() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    fixture.write("adrs/004-x.md", "# ADR 4\n");
    let (record, pending) = fixture.collected(&record, entries(fixture.derive(&record)));
    std::fs::remove_dir_all(fixture.spec("adrs")).unwrap();
    std::fs::write(fixture.spec("adrs"), "# ADRs in one file\n").unwrap();

    let preparation = fixture.prepare(Some(record), Some(&pending));
    assert_eq!(
        preparation.notes,
        [WorkspaceNote::NotReapplied {
            proposal_id: pending.proposal_id,
            blocking: vec!["adrs/004-x.md".into()],
            skipped: Vec::new(),
        }]
    );
    assert_eq!(fixture.read("adrs"), "# ADRs in one file\n");
    assert_eq!(preparation.record.settled, SettledState::Synced);
}

/// A copy file whose stamp changed is read again: only touched, it is still continued and its
/// new stamp recorded; the same size with other bytes is found and discarded.
#[test]
fn a_changed_stamp_is_checked_by_its_bytes() {
    let fixture = Fixture::new();
    let record = fixture.prepare(None, None).record;
    let stamp = |record: &WorkspaceRecord| {
        record
            .copy
            .iter()
            .find(|file| file.relative_path == "design.md")
            .unwrap()
            .stamp
            .clone()
    };
    std::fs::OpenOptions::new()
        .write(true)
        .open(fixture.workspace("design.md"))
        .unwrap()
        .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))
        .unwrap();
    let continued = fixture.prepare(Some(record.clone()), None);
    assert!(continued.notes.is_empty());
    assert!(continued.trash.is_none());
    assert_ne!(stamp(&continued.record), stamp(&record));

    fixture.write("design.md", "# Dezign\n");
    let preparation = fixture.prepare(Some(continued.record), None);
    assert_eq!(discarded(&preparation.notes), ["design.md"]);
    assert_eq!(fixture.read("design.md"), "# Design\n");
}
