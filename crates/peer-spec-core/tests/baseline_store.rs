//! Baseline store gate and Start fresh through the public workbench entry points (ADR-002).
use peer_spec_core::{StoreRefusal, Workbench, WorkbenchError};
use rusqlite::Connection;
use std::collections::BTreeMap;
#[cfg(unix)] // Permission-bit fixtures; Windows tests skip those steps.
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// A disposable parent folder; the data directory and its archives live inside it.
struct Fixture {
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("peer-spec-baseline-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        Self { root }
    }
    fn data(&self) -> PathBuf {
        self.root.join("data")
    }
    /// Writes an unbaselined store as an earlier build left it, in rollback-journal mode.
    fn fabricate(&self, version: i64) {
        std::fs::create_dir_all(self.data()).unwrap();
        let db = Connection::open(self.data().join("workbench.sqlite")).unwrap();
        db.execute_batch(&format!(
            "CREATE TABLE editing_jobs(id TEXT PRIMARY KEY, state TEXT NOT NULL);
             INSERT INTO editing_jobs VALUES('job-1','Queued');
             PRAGMA user_version={version};"
        ))
        .unwrap();
    }
    fn open(&self) -> Result<Workbench, WorkbenchError> {
        Workbench::new(self.data().to_str().unwrap())
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        #[cfg(unix)]
        let _ = std::fs::set_permissions(&self.root, std::fs::Permissions::from_mode(0o700));
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Every file below `directory` except the ownership records that opening always takes.
fn contents(directory: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "workbench.lock" || name == "workbench.holder" {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            for (child, bytes) in contents(&path) {
                found.insert(format!("{name}/{child}"), bytes);
            }
        } else {
            found.insert(name, std::fs::read(path).unwrap());
        }
    }
    found
}

/// The number of entries in `root`, without the sibling `*.start-fresh.lock` files that Windows
/// openers take beside a data directory (SPEC-008 design §4.6).
fn entries(root: &Path) -> usize {
    std::fs::read_dir(root)
        .unwrap()
        .filter(|entry| {
            !entry
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".start-fresh.lock")
        })
        .count()
}

fn user_version(directory: &Path) -> i64 {
    Connection::open(directory.join("workbench.sqlite"))
        .unwrap()
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap()
}

/// Reads the version written by this build without exposing its internal schema constant.
fn current_schema_version() -> i64 {
    let fixture = Fixture::new();
    drop(fixture.open().unwrap());
    user_version(&fixture.data())
}

#[test]
fn earlier_development_stores_are_refused_byte_for_byte_unmodified() {
    for version in [0, 6, 9, 10] {
        let fixture = Fixture::new();
        fixture.fabricate(version);
        let before = contents(&fixture.data());
        let Err(WorkbenchError::StoreRefused(refusal)) = fixture.open() else {
            panic!("schema {version} must be refused");
        };
        assert_eq!(
            refusal,
            StoreRefusal::NeedsFreshStart {
                path: fixture.data().to_string_lossy().into_owned()
            }
        );
        assert!(refusal.to_string().contains("Start fresh"));
        assert_eq!(contents(&fixture.data()), before, "schema {version}");
    }
}

#[test]
fn newer_stores_are_refused_unmodified_without_deletion_advice() {
    let fixture = Fixture::new();
    // How this build sees a store written by a future build.
    fixture.fabricate(current_schema_version() + 1);
    let before = contents(&fixture.data());
    let Err(error) = fixture.open() else {
        panic!("a newer store must be refused");
    };
    assert!(matches!(
        &error,
        WorkbenchError::StoreRefused(StoreRefusal::CreatedByNewerVersion { .. })
    ));
    assert!(!error.to_string().to_lowercase().contains("delet"));
    assert_eq!(contents(&fixture.data()), before);
    assert!(matches!(
        Workbench::start_fresh(Some(fixture.data().to_str().unwrap()), "test"),
        Err(WorkbenchError::StoreRefused(
            StoreRefusal::CreatedByNewerVersion { .. }
        ))
    ));
    assert_eq!(contents(&fixture.data()), before);
}

#[test]
fn start_fresh_archives_the_earlier_store_beside_it_and_creates_a_baseline() {
    let fixture = Fixture::new();
    fixture.fabricate(10);
    let before = contents(&fixture.data());
    let fresh =
        Workbench::start_fresh(Some(fixture.data().to_str().unwrap()), "Peer Spec").unwrap();
    let archived = fresh.archived_directory.clone();
    assert_eq!(archived.parent().unwrap(), fixture.root);
    let name = archived.file_name().unwrap().to_string_lossy().into_owned();
    let stamp = name.strip_prefix("data-archived-").unwrap();
    assert_eq!(stamp.len(), "yyyymmdd-hhmmss".len());
    assert_eq!(stamp.as_bytes()[8], b'-');
    assert_eq!(contents(&archived), before);
    assert_eq!(fresh.workbench.data_directory(), fixture.data());
    assert_eq!(user_version(&fixture.data()), current_schema_version());
    assert_eq!(
        std::fs::read_to_string(fixture.data().join("objects/LAYOUT")).unwrap(),
        "1"
    );
    drop(fresh);
    drop(fixture.open().unwrap());
    assert_eq!(contents(&archived), before);
}

#[test]
fn a_folder_of_other_files_is_refused_and_never_archived() {
    let fixture = Fixture::new();
    std::fs::create_dir_all(fixture.data()).unwrap();
    std::fs::write(fixture.data().join("notes.txt"), b"user file").unwrap();
    let before = contents(&fixture.data());
    let refused = StoreRefusal::NotADataDirectory {
        path: fixture.data().to_string_lossy().into_owned(),
    };
    assert!(matches!(
        fixture.open(),
        Err(WorkbenchError::StoreRefused(refusal)) if refusal == refused
    ));
    assert!(matches!(
        Workbench::start_fresh(Some(fixture.data().to_str().unwrap()), "test"),
        Err(WorkbenchError::StoreRefused(refusal)) if refusal == refused
    ));
    assert_eq!(contents(&fixture.data()), before);
    assert_eq!(entries(&fixture.root), 1, "nothing archived");
}

#[cfg(unix)] // Unix-only: permission bits of a refused folder of other files are never narrowed.
#[test]
fn a_folder_of_other_files_keeps_its_permission_bits() {
    let fixture = Fixture::new();
    std::fs::create_dir_all(fixture.data()).unwrap();
    std::fs::write(fixture.data().join("notes.txt"), b"user file").unwrap();
    std::fs::set_permissions(fixture.data(), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(fixture.open().is_err());
    assert!(Workbench::start_fresh(Some(fixture.data().to_str().unwrap()), "test").is_err());
    assert_eq!(
        std::fs::metadata(fixture.data())
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o755
    );
}

#[test]
fn start_fresh_is_refused_for_a_current_store() {
    let fixture = Fixture::new();
    drop(fixture.open().unwrap());
    assert!(matches!(
        Workbench::start_fresh(Some(fixture.data().to_str().unwrap()), "test"),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(entries(&fixture.root), 1);
}

#[cfg(unix)] // Unix-only: refuses the rename through the parent's permission bits.
#[test]
fn a_failed_archive_rename_leaves_the_original_untouched() {
    let fixture = Fixture::new();
    fixture.fabricate(10);
    let before = contents(&fixture.data());
    // The data directory stays writable; its parent refuses the rename.
    std::fs::set_permissions(&fixture.root, std::fs::Permissions::from_mode(0o500)).unwrap();
    let result = Workbench::start_fresh(Some(fixture.data().to_str().unwrap()), "test");
    std::fs::set_permissions(&fixture.root, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(matches!(result, Err(WorkbenchError::Io(_))));
    assert_eq!(contents(&fixture.data()), before);
    assert_eq!(entries(&fixture.root), 1);
    assert_eq!(user_version(&fixture.data()), 10);
}

#[test]
fn a_held_store_is_not_archived() {
    let fixture = Fixture::new();
    fixture.fabricate(10);
    let first = Workbench::start_fresh(Some(fixture.data().to_str().unwrap()), "First").unwrap();
    assert!(matches!(
        Workbench::start_fresh(Some(fixture.data().to_str().unwrap()), "Second"),
        Err(WorkbenchError::StoreRefused(StoreRefusal::InUse { holder: Some(holder), .. }))
            if holder.interface == "First"
    ));
    assert_eq!(entries(&fixture.root), 2);
    drop(first);
}
