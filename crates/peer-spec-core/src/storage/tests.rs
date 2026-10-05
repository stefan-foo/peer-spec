use super::*;

/// A disposable data directory removed on drop.
struct Scratch(PathBuf);
impl Scratch {
    fn new(label: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("peer-storage-{label}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn open(&self) -> Result<Store, WorkbenchError> {
        Store::open(DataDirectory::acquire(&self.0, "test")?)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn database(directory: &Path) -> Connection {
    Connection::open(directory.join(DATABASE_FILE)).unwrap()
}

#[test]
fn empty_directory_becomes_a_checked_baseline_with_layout_one() {
    let scratch = Scratch::new("baseline");
    drop(scratch.open().unwrap());
    let db = database(&scratch.0);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        SCHEMA_VERSION
    );
    assert_eq!(
        db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    for index in [
        "drafts_specification",
        "drafts_conversation",
        "source_operations_specification",
        "captured_assets_digest",
        "editing_jobs_order",
    ] {
        assert!(
            db.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND name=?1)",
                [index],
                |r| r.get::<_, bool>(0)
            )
            .unwrap(),
            "{index}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(scratch.0.join("objects/LAYOUT")).unwrap(),
        "1"
    );
    assert_eq!(
        inspect(&scratch.0).unwrap(),
        StoreGeneration::Baseline {
            layout_recorded: true
        }
    );
    drop(scratch.open().unwrap());
}

#[test]
fn interrupted_creation_before_the_layout_record_is_completed() {
    let scratch = Scratch::new("layout-resume");
    drop(scratch.open().unwrap());
    std::fs::remove_file(scratch.0.join("objects/LAYOUT")).unwrap();
    assert_eq!(
        inspect(&scratch.0).unwrap(),
        StoreGeneration::Baseline {
            layout_recorded: false
        }
    );
    drop(scratch.open().unwrap());
    assert_eq!(
        std::fs::read_to_string(scratch.0.join("objects/LAYOUT")).unwrap(),
        "1"
    );
}

#[test]
fn older_unknown_and_newer_contents_are_classified_without_writes() {
    let unknown = Scratch::new("unknown");
    std::fs::write(unknown.0.join("notes.txt"), b"user file").unwrap();
    assert_eq!(inspect(&unknown.0).unwrap(), StoreGeneration::Unrelated);
    // An interrupted creation's empty database among other files does not make it a store.
    drop(database(&unknown.0));
    assert_eq!(inspect(&unknown.0).unwrap(), StoreGeneration::Unrelated);

    let unversioned = Scratch::new("unversioned");
    database(&unversioned.0)
        .execute_batch("CREATE TABLE projects(id TEXT);")
        .unwrap();
    assert_eq!(
        inspect(&unversioned.0).unwrap(),
        StoreGeneration::PreBaseline
    );

    let uninitialized = Scratch::new("uninitialized");
    drop(database(&uninitialized.0));
    assert_eq!(inspect(&uninitialized.0).unwrap(), StoreGeneration::Empty);

    let browsed = Scratch::new("browsed");
    std::fs::write(browsed.0.join(".DS_Store"), b"finder").unwrap();
    assert_eq!(inspect(&browsed.0).unwrap(), StoreGeneration::Empty);

    for version in [7, 9, 10] {
        let older = Scratch::new("older");
        database(&older.0)
            .execute_batch(&format!(
                "CREATE TABLE editing_jobs(id TEXT); PRAGMA user_version={version};"
            ))
            .unwrap();
        assert_eq!(inspect(&older.0).unwrap(), StoreGeneration::PreBaseline);
    }

    let newer = Scratch::new("newer");
    database(&newer.0)
        .execute_batch(&format!(
            "CREATE TABLE future(id TEXT); PRAGMA user_version={};",
            SCHEMA_VERSION + 1
        ))
        .unwrap();
    assert_eq!(inspect(&newer.0).unwrap(), StoreGeneration::Newer);
}

#[test]
fn a_newer_object_layout_is_refused_unmodified() {
    let scratch = Scratch::new("layout-two");
    drop(scratch.open().unwrap());
    std::fs::write(scratch.0.join("objects/LAYOUT"), b"2").unwrap();
    assert!(matches!(
        scratch.open(),
        Err(WorkbenchError::StoreRefused(
            StoreRefusal::CreatedByNewerVersion { .. }
        ))
    ));
    assert_eq!(
        std::fs::read_to_string(scratch.0.join("objects/LAYOUT")).unwrap(),
        "2"
    );
}

#[test]
fn objects_round_trip_through_their_shard_directory() {
    let scratch = Scratch::new("objects");
    let store = scratch.open().unwrap();
    let bytes = b"retained source";
    let digest = files::digest(bytes);
    store.objects().install(&digest, bytes).unwrap();
    let path = scratch.0.join("objects").join(&digest[..2]).join(&digest);
    assert_eq!(object_path(&scratch.0, &digest).unwrap(), path);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(
        crate::discussions::retained_source(&store.directory, &digest).unwrap(),
        bytes
    );
    assert!(
        std::fs::read_dir(scratch.0.join("objects"))
            .unwrap()
            .all(|entry| !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".stage-"))
    );
    assert!(matches!(
        object_path(&scratch.0, "../escape"),
        Err(WorkbenchError::RecoveryRequired(_))
    ));
}

#[test]
fn concurrent_installs_of_one_digest_both_succeed() {
    let scratch = Scratch::new("concurrent-objects");
    let store = scratch.open().unwrap();
    let bytes = b"same content from two writers".to_vec();
    let digest = files::digest(&bytes);
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let installs: Vec<_> = (0..2)
        .map(|_| {
            let (barrier, directory, digest, bytes) = (
                barrier.clone(),
                store.directory.clone(),
                digest.clone(),
                bytes.clone(),
            );
            std::thread::spawn(move || {
                barrier.wait();
                install_object(&directory, &digest, &bytes)
            })
        })
        .collect();
    for install in installs {
        install.join().unwrap().unwrap();
    }
    assert_eq!(
        std::fs::read(object_path(&scratch.0, &digest).unwrap()).unwrap(),
        bytes
    );
}

#[test]
fn writer_transactions_begin_immediately() {
    let scratch = Scratch::new("immediate");
    let store = scratch.open().unwrap();
    let transaction = store.connection.unchecked_transaction().unwrap();
    let other = database(&scratch.0);
    other.busy_timeout(Duration::ZERO).unwrap();
    // An immediate transaction holds the reserved lock before its first write.
    assert!(other.execute_batch("BEGIN IMMEDIATE; ROLLBACK;").is_err());
    transaction.rollback().unwrap();
    other.execute_batch("BEGIN IMMEDIATE; ROLLBACK;").unwrap();
}

#[test]
fn baseline_upgrade_preserves_records_and_reopens_without_reapplying() {
    let scratch = Scratch::new("baseline-upgrade");
    drop(scratch.open().unwrap());
    {
        let db = database(&scratch.0);
        db.execute_batch("INSERT INTO projects(id,identity,path,label,roots,ordinal) VALUES('kept','fixture','/fixture','Retained project','[]',1); ALTER TABLE editing_jobs DROP COLUMN session_stop_until; PRAGMA user_version=11;").unwrap();
    }
    for _ in 0..2 {
        let store = scratch.open().unwrap();
        assert_eq!(
            store
                .connection
                .query_row("SELECT label FROM projects WHERE id='kept'", [], |r| r
                    .get::<_, String>(
                    0
                ))
                .unwrap(),
            "Retained project"
        );
        assert_eq!(
            store
                .connection
                .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            SCHEMA_VERSION
        );
        assert_eq!(store.connection.query_row("SELECT COUNT(*) FROM pragma_table_info('editing_jobs') WHERE name='session_stop_until'", [], |r|r.get::<_, i64>(0)).unwrap(), 1);
    }
}

#[test]
fn baseline_upgrade_failure_does_not_advance_schema_or_change_records() {
    let scratch = Scratch::new("baseline-upgrade-failure");
    drop(scratch.open().unwrap());
    {
        let db = database(&scratch.0);
        db.execute_batch("INSERT INTO projects(id,identity,path,label,roots,ordinal) VALUES('kept','fixture','/fixture','Retained project','[]',1); ALTER TABLE editing_jobs RENAME TO missing_editing_jobs; PRAGMA user_version=11;").unwrap();
    }
    assert!(scratch.open().is_err());
    let db = database(&scratch.0);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        11
    );
    assert_eq!(
        db.query_row("SELECT label FROM projects WHERE id='kept'", [], |r| r
            .get::<_, String>(
            0
        ))
        .unwrap(),
        "Retained project"
    );
}

/// The pre-common session branch wrote schema 11, but its number is not a baseline contract.
#[test]
fn legacy_session_schema_eleven_is_refused_without_changing_its_database() {
    let legacy = Scratch::new("legacy-session-eleven");
    database(&legacy.0).execute_batch("CREATE TABLE projects(id TEXT); CREATE TABLE agent_runs(id TEXT,snapshot TEXT); CREATE TABLE editing_jobs(id TEXT,session_stop_until REAL); PRAGMA user_version=11;").unwrap();
    let before = std::fs::read(legacy.0.join(DATABASE_FILE)).unwrap();
    assert_eq!(inspect(&legacy.0).unwrap(), StoreGeneration::PreBaseline);
    assert!(matches!(
        legacy.open(),
        Err(WorkbenchError::StoreRefused(
            StoreRefusal::NeedsFreshStart { .. }
        ))
    ));
    assert_eq!(std::fs::read(legacy.0.join(DATABASE_FILE)).unwrap(), before);
    std::fs::create_dir_all(legacy.0.join(OBJECTS_DIRECTORY)).unwrap();
    std::fs::write(
        legacy.0.join(OBJECTS_DIRECTORY).join(OBJECT_LAYOUT_FILE),
        "2",
    )
    .unwrap();
    assert_eq!(inspect(&legacy.0).unwrap(), StoreGeneration::Newer);
    assert!(matches!(
        legacy.open(),
        Err(WorkbenchError::StoreRefused(
            StoreRefusal::CreatedByNewerVersion { .. }
        ))
    ));
    assert_eq!(std::fs::read(legacy.0.join(DATABASE_FILE)).unwrap(), before);
}

/// A recorded common layout with missing baseline records is damage, not an older development store.
#[test]
fn an_incomplete_common_baseline_refuses_upgrade_without_changing_its_database() {
    let scratch = Scratch::new("damaged-baseline-eleven");
    drop(scratch.open().unwrap());
    let db = database(&scratch.0);
    db.execute_batch("DROP TABLE submission_receipts; PRAGMA user_version=11;")
        .unwrap();
    drop(db);
    let before = std::fs::read(scratch.0.join(DATABASE_FILE)).unwrap();
    assert!(matches!(
        scratch.open(),
        Err(WorkbenchError::RecoveryRequired(_))
    ));
    assert_eq!(
        std::fs::read(scratch.0.join(DATABASE_FILE)).unwrap(),
        before
    );
}
