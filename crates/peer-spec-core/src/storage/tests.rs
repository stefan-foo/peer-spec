use super::*;
use crate::{Cancellation, agent::AgentMode};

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
fn direct_edit_upgrade_preserves_modes_drafts_and_immutable_evidence() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE conversations(id TEXT, composer_preferences TEXT);
         CREATE TABLE drafts(id TEXT, composer_preferences TEXT);
         CREATE TABLE design_drafts(id TEXT, preferences TEXT);
         CREATE TABLE agent_contexts(id TEXT, closed_reason TEXT);
         CREATE TABLE editing_specs(worker_context_id TEXT, worker_provider_thread_id TEXT);
         CREATE TABLE agent_captures(manifest TEXT);
         CREATE TABLE proposals(evidence TEXT);
         INSERT INTO agent_contexts VALUES('active',NULL),('closed','StartedFresh');
         INSERT INTO editing_specs VALUES('active','provider-thread');
         INSERT INTO agent_captures VALUES('immutable capture');
         INSERT INTO proposals VALUES('immutable proposal');",
    )
    .unwrap();
    let preferences = r#"{"to":{"kind":"own_agent"},"mode":"ask","commands_allowed":true,"model":null,"specification_changes":"review","draft_body":"keep me"}"#;
    for (table, _column) in [
        ("conversations", "composer_preferences"),
        ("drafts", "composer_preferences"),
        ("design_drafts", "preferences"),
    ] {
        db.execute(
            &format!("INSERT INTO {table} VALUES('one',?1)"),
            [preferences],
        )
        .unwrap();
        db.execute(
            &format!("INSERT INTO {table} VALUES('invalid','invalid JSON')"),
            [],
        )
        .unwrap();
    }
    let transaction = db.transaction().unwrap();
    upgrade_to_54(&transaction).unwrap();
    transaction.commit().unwrap();
    let mut expected: serde_json::Value = serde_json::from_str(preferences).unwrap();
    expected
        .as_object_mut()
        .unwrap()
        .remove("specification_changes");
    for (table, column) in [
        ("conversations", "composer_preferences"),
        ("drafts", "composer_preferences"),
        ("design_drafts", "preferences"),
    ] {
        let value: String = db
            .query_row(
                &format!("SELECT {column} FROM {table} WHERE id='one'"),
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&value).unwrap(),
            expected
        );
        let invalid: String = db
            .query_row(
                &format!("SELECT {column} FROM {table} WHERE id='invalid'"),
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(invalid, "invalid JSON");
    }
    assert_eq!(
        db.query_row(
            "SELECT closed_reason FROM agent_contexts WHERE id='active'",
            [],
            |row| row.get::<_, String>(0)
        )
        .unwrap(),
        "PolicyUpgrade"
    );
    assert_eq!(
        db.query_row(
            "SELECT closed_reason FROM agent_contexts WHERE id='closed'",
            [],
            |row| row.get::<_, String>(0)
        )
        .unwrap(),
        "StartedFresh"
    );
    assert_eq!(
        db.query_row(
            "SELECT worker_context_id,worker_provider_thread_id FROM editing_specs",
            [],
            |row| Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<String>>(1)?
            ))
        )
        .unwrap(),
        (None, None)
    );
    assert_eq!(
        db.query_row("SELECT manifest FROM agent_captures", [], |row| row
            .get::<_, String>(0))
            .unwrap(),
        "immutable capture"
    );
    assert_eq!(
        db.query_row("SELECT evidence FROM proposals", [], |row| row
            .get::<_, String>(0))
            .unwrap(),
        "immutable proposal"
    );
}

#[test]
fn git_checkpoint_installs_are_serialized_and_orphans_are_reclaimed() {
    let scratch = Scratch::new("git-content");
    let store = scratch.open().unwrap();
    let bytes = b"\0checkpoint\xff\r\n";
    let digest = files::digest(bytes);
    let objects = store.objects();
    std::thread::scope(|scope| {
        let one = scope.spawn(|| objects.install_checkpoint(&digest, bytes, &Cancellation::new()));
        let two = scope.spawn(|| objects.install_checkpoint(&digest, bytes, &Cancellation::new()));
        one.join().unwrap().unwrap();
        two.join().unwrap().unwrap();
    });
    assert_eq!(read_object(&scratch.0, &digest).unwrap(), bytes);
    assert!(!object_path(&scratch.0, &digest).unwrap().exists());
    let checkpoints =
        crate::repository::checkpoints::Checkpoints::open(&scratch.0, &Cancellation::new())
            .unwrap();
    let objects = checkpoints.content().unwrap();
    let blob = &objects[&digest].0;
    let old = std::time::SystemTime::now() - Duration::from_secs(48 * 60 * 60);
    crate::platform::set_modified_time(
        &scratch
            .0
            .join(crate::repository::checkpoints::DIRECTORY)
            .join("objects")
            .join(&blob[..2])
            .join(&blob[2..]),
        old,
    )
    .unwrap();
    let before = crate::repository::checkpoints::usage(&scratch.0, &Cancellation::new()).unwrap();
    store
        .objects()
        .remove_unreferenced(
            &digest,
            std::time::SystemTime::now() + Duration::from_secs(1),
        )
        .unwrap();
    store
        .objects()
        .prune_checkpoints(&Cancellation::new())
        .unwrap();
    assert!(!contains_object(&scratch.0, &digest).unwrap());
    assert!(read_object(&scratch.0, &digest).is_err());
    assert!(
        crate::repository::checkpoints::usage(&scratch.0, &Cancellation::new()).unwrap() < before
    );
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

/// Codex's Windows sandbox once left empty directories at the names of missing private files (the
/// rollback journal, the user key); the store opens again and the names are files' again.
#[test]
fn empty_placeholder_directories_at_private_file_names_are_removed_on_open() {
    let scratch = Scratch::new("placeholders");
    drop(scratch.open().unwrap());
    for name in ["workbench.sqlite-journal", "user-key"] {
        std::fs::create_dir(scratch.0.join(name)).unwrap();
    }
    drop(scratch.open().unwrap());
    for name in ["workbench.sqlite-journal", "user-key"] {
        assert!(!scratch.0.join(name).is_dir(), "{name}");
    }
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
fn os_metadata_keeps_a_data_directory_admissible_and_is_preserved() {
    let scratch = Scratch::new("os-metadata");
    for name in [".DS_Store", "Thumbs.db", "Desktop.INI"] {
        std::fs::write(scratch.0.join(name), b"metadata").unwrap();
    }
    assert_eq!(inspect(&scratch.0).unwrap(), StoreGeneration::Empty);
    // A real user file still refuses baseline creation, even beside recognized OS metadata.
    std::fs::write(scratch.0.join("notes.txt"), b"user content").unwrap();
    assert_eq!(inspect(&scratch.0).unwrap(), StoreGeneration::Unrelated);
    std::fs::remove_file(scratch.0.join("notes.txt")).unwrap();
    drop(scratch.open().unwrap());
    assert_eq!(
        inspect(&scratch.0).unwrap(),
        StoreGeneration::Baseline {
            layout_recorded: true
        }
    );
    for name in [".DS_Store", "Thumbs.db", "Desktop.INI"] {
        assert_eq!(std::fs::read(scratch.0.join(name)).unwrap(), b"metadata");
    }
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

/// A schema 11 store as the baseline build left it: baseline tables, `objects/LAYOUT`, and a
/// project, a specification, a bound agent context and records that name bare Codex models (a
/// run, a discussion's composer choice, the legacy settings row and the worker override).
fn populated_baseline(scratch: &Scratch) {
    let db = database(&scratch.0);
    db.execute_batch("PRAGMA journal_mode=WAL;").unwrap();
    create_baseline(&db).unwrap();
    db.execute_batch(
        "INSERT INTO projects(id,identity,path,label,roots,ordinal,catalog_generation)
             VALUES('p1','identity-p1','/work/one','One','[\"specs\"]',0,4);
         INSERT INTO specifications(id,identity,project_id,path,title,relative_path,available)
             VALUES('s1','identity-s1','p1','/work/one/specs/A','A','specs/A',1);
         INSERT INTO agent_continuity(context_id,provider_thread_id,boundary,sent_messages)
             VALUES('c1','thread-1','{}','[\"m1\"]');
         INSERT INTO conversations(id,specification_id,title,scope,composer_preferences)
             VALUES('d1','s1','D','global',
                 '{\"mode\":\"ask\",\"model\":{\"model\":\"saved\",\"reasoning_effort\":\"low\"}}');
         INSERT INTO agent_runs(id,conversation_id,snapshot)
             VALUES('r1','d1','{\"run_id\":\"r1\",\"requested_model\":\"gpt-a\",\"effective_model\":null}');
         INSERT INTO agent_settings(id,configuration)
             VALUES(1,'{\"executable_path\":\"/codex\",\"model\":\"gpt-a\",\"reasoning_effort\":\"high\"}');
         UPDATE editing_defaults SET options=json_set(options,'$.worker_model','gpt-w','$.worker_reasoning','low');",
    )
    .unwrap();
    drop(db);
    std::fs::create_dir_all(scratch.0.join("objects")).unwrap();
    std::fs::write(scratch.0.join("objects/LAYOUT"), b"1").unwrap();
}

#[test]
fn a_populated_schema_11_store_upgrades_to_current_preserving_data_with_projects_trusted() {
    let scratch = Scratch::new("upgrade");
    populated_baseline(&scratch);
    assert_eq!(
        database(&scratch.0)
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        BASELINE_VERSION
    );
    let store = scratch.open().unwrap();
    // A schema 11 build refuses this store as newer (`version > SCHEMA_VERSION` in `inspect`).
    assert_eq!(
        store
            .connection
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        SCHEMA_VERSION
    );
    // D42: the discussion keeps no follow-ups yet; its follow-up tables exist and are empty.
    assert_eq!(
        store
            .connection
            .query_row("SELECT COUNT(*) FROM discussion_follow_ups", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    // SCN-260: existing projects are trusted and keep their records.
    let catalog = store.catalog().unwrap();
    let project = &catalog.projects[0];
    assert_eq!(
        (
            project.id.as_str(),
            project.label.as_str(),
            project.path.as_str()
        ),
        ("p1", "One", "/work/one")
    );
    assert_eq!(project.catalog_generation, 4);
    assert_eq!(project.trust, ProjectTrust::Trusted);
    assert_eq!(project.specifications[0].id, "s1");
    // SCN-258: an existing context keeps its binding and records the initial policy version.
    let context = store
        .connection
        .query_row(
            "SELECT provider_thread_id,sent_messages,policy_version FROM agent_continuity WHERE context_id='c1'",
            [],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(context, ("thread-1".into(), "[\"m1\"]".into(), 1));
    // D22: the bound context carries its provider, and stored bare models are Codex models.
    let codex = |model: &str| serde_json::json!({"provider": "codex", "model_id": model});
    let read = |sql: &str| -> serde_json::Value {
        serde_json::from_str(
            &store
                .connection
                .query_row(sql, [], |r| r.get::<_, String>(0))
                .unwrap(),
        )
        .unwrap()
    };
    let provider: String = store
        .connection
        .query_row(
            "SELECT provider FROM agent_continuity WHERE context_id='c1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(provider, "codex");
    let run = read("SELECT snapshot FROM agent_runs WHERE id='r1'");
    assert_eq!(run["requested_model"], codex("gpt-a"));
    assert_eq!(run["effective_model"], serde_json::Value::Null);
    assert_eq!(
        read("SELECT configuration FROM agent_settings")["model"],
        codex("gpt-a")
    );
    assert_eq!(
        read("SELECT composer_preferences FROM conversations WHERE id='d1'")["model"]["model"],
        codex("saved")
    );
    assert_eq!(
        read("SELECT options FROM editing_defaults")["worker_model"],
        codex("gpt-w")
    );
    drop(store);
    drop(scratch.open().unwrap());
}

#[test]
fn a_failed_upgrade_leaves_the_schema_11_store_unmodified() {
    let scratch = Scratch::new("upgrade-failure");
    populated_baseline(&scratch);
    // A conflicting column makes the step's last statement fail after the trust column was added.
    database(&scratch.0)
        .execute_batch("ALTER TABLE agent_continuity ADD COLUMN policy_version INTEGER;")
        .unwrap();
    assert!(scratch.open().is_err());
    let db = database(&scratch.0);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        BASELINE_VERSION
    );
    let trust_column: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('projects') WHERE name='trust')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        !trust_column,
        "the trust column rolled back with the failed step"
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

/// A populated schema 13 store, before the inbox indexes exist. Reuses the frozen baseline and
/// its prior upgrades, rather than synthesizing schema 13 by downgrading a newer store.
fn populated_schema_13(scratch: &Scratch) {
    populated_baseline(scratch);
    let db = database(&scratch.0);
    let tx = db.unchecked_transaction().unwrap();
    upgrade_to_12(&tx).unwrap();
    upgrade_to_13(&tx).unwrap();
    tx.execute_batch("INSERT INTO editing_jobs(id,specification_id,conversation_id,mode,generation,ordinal,state,input,digest,reconciliation_run_id)
        VALUES('r1','s1','d1','SingleWorker',2,3,'Queued','{\"immutable\":true}','digest','reconciliation');
        INSERT INTO discussion_follow_ups(id,conversation_id,body,mode) VALUES('f1','d1','Preserve this','Ask');
        PRAGMA user_version=13;").unwrap();
    tx.commit().unwrap();
}

#[test]
fn schema_13_inbox_index_upgrade_preserves_jobs_runs_and_follow_ups() {
    let scratch = Scratch::new("inbox-index-upgrade");
    populated_schema_13(&scratch);
    let before = database(&scratch.0)
        .query_row("SELECT snapshot FROM agent_runs WHERE id='r1'", [], |row| {
            row.get::<_, String>(0)
        })
        .unwrap();
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(
        db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        SCHEMA_VERSION
    );
    assert_eq!(
        db.query_row("SELECT snapshot FROM agent_runs WHERE id='r1'", [], |row| {
            row.get::<_, String>(0)
        })
        .unwrap(),
        before
    );
    // Schema 47 drops the reconciliation column and its index (SPEC-035 D6).
    let job = db
        .query_row(
            "SELECT state,input,digest,ordinal FROM editing_jobs WHERE id='r1'",
            [],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        job,
        (
            "Queued".into(),
            "{\"immutable\":true}".into(),
            "digest".into(),
            3
        )
    );
    assert_eq!(
        db.query_row(
            "SELECT body FROM discussion_follow_ups WHERE id='f1'",
            [],
            |row| row.get::<_, String>(0)
        )
        .unwrap(),
        "Preserve this"
    );
    assert_eq!(db.query_row("SELECT COUNT(*) FROM sqlite_schema WHERE type='index' AND name IN('editing_jobs_conversation_state','editing_jobs_reconciliation_run')",[],|row|row.get::<_,i64>(0)).unwrap(),1);
    assert_eq!(
        db.pragma_query_value(None, "quick_check", |row| row.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
}

#[test]
fn failed_schema_13_inbox_index_upgrade_rolls_back_the_first_index_and_version() {
    let scratch = Scratch::new("inbox-index-rollback");
    populated_schema_13(&scratch);
    database(&scratch.0)
        .execute_batch("CREATE INDEX editing_jobs_reconciliation_run ON editing_jobs(mode);")
        .unwrap();
    assert!(scratch.open().is_err());
    let db = database(&scratch.0);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        13
    );
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE name='editing_jobs_conversation_state'",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    assert_eq!(
        db.query_row(
            "SELECT body FROM discussion_follow_ups WHERE id='f1'",
            [],
            |row| row.get::<_, String>(0)
        )
        .unwrap(),
        "Preserve this"
    );
}

/// A populated schema 14 store: the schema 13 store above plus a block discussion, a deleted
/// discussion, an unposted and a posted draft, messages with versions, a submission, a
/// resolution, a run reservation and a discussion ordinal high-water mark above the last row.
fn populated_schema_14(scratch: &Scratch) {
    populated_schema_13(scratch);
    let db = database(&scratch.0);
    let tx = db.unchecked_transaction().unwrap();
    crate::agent::scheduling::upgrade_to_14(&tx).unwrap();
    tx.execute_batch(
        "INSERT INTO conversations(id,specification_id,title,scope,message_version)
             VALUES('d2','s1','Block','inline',1);
         INSERT INTO conversations(id,specification_id,title,scope) VALUES('d3','s1','Gone','global');
         INSERT INTO discussion_deletions(conversation_id,revision_token) VALUES('d3','token');
         UPDATE sqlite_sequence SET seq=10 WHERE name='conversations';
         INSERT INTO drafts(id,specification_id,revision,scope) VALUES('dr1','s1',2,'global');
         INSERT INTO draft_versions(draft_id,revision,title,body) VALUES('dr1',2,'Unposted','Text');
         INSERT INTO drafts(id,specification_id,conversation_id,revision,scope)
             VALUES('dr2','s1','d1',1,'global');
         INSERT INTO draft_versions(draft_id,revision,title,body) VALUES('dr2',1,'D','Posted');
         INSERT INTO messages(id,conversation_id,version,actor) VALUES('m1','d1',1,'local-human');
         INSERT INTO message_versions(message_id,version,body,actor,recorded_at)
             VALUES('m1',1,'Posted','local-human','2026-01-01T00:00:00.000Z');
         INSERT INTO messages(id,conversation_id,version,actor) VALUES('m2','d2',1,'local-human');
         INSERT INTO message_versions(message_id,version,body,actor,recorded_at)
             VALUES('m2',1,'On a block','local-human','2026-01-02T00:00:00.000Z');
         INSERT INTO submissions(id,draft_id,draft_revision,message_id) VALUES('sub1','dr2',1,'m1');
         UPDATE conversations SET message_version=1 WHERE id='d1';
         INSERT INTO resolution_events(conversation_id,version,message_version,resolved,actor)
             VALUES('d1',1,1,1,'local-human');
         UPDATE conversations SET resolution_version=1,resolved=1 WHERE id='d1';
         INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id)
             VALUES('r1','d1','s1','owner');
         PRAGMA user_version=14;",
    )
    .unwrap();
    tx.commit().unwrap();
}

/// Every row of the rebuilt tables, with ordinals and rowids, and the store's other evidence.
/// A stored composer choice as schema 40 holds it (SPEC-020 D1), written apart from
/// `conversations::upgrade_to_40` so stores compare across that step: a schema 39 `mode` becomes
/// the recipient `to` and `request_action` is dropped; anything else is kept. It is plain text (no
/// JSON subtype), so `json_array` embeds it as the stored column would be.
const COMPOSER_PREFERENCES_40: &str = "CASE
    WHEN NOT json_valid(composer_preferences) THEN composer_preferences
    WHEN json_type(composer_preferences,'$.to') IS NOT NULL THEN composer_preferences
    WHEN json_type(composer_preferences,'$.mode') IS NOT 'text' THEN composer_preferences
    WHEN json_extract(composer_preferences,'$.mode')='comment'
        THEN json_set(json_remove(composer_preferences,'$.mode','$.request_action'),
            '$.to',json('{\"kind\":\"chat\"}'))
    WHEN json_extract(composer_preferences,'$.mode') IN ('agent','ask')
        THEN json_set(json_remove(composer_preferences,'$.mode','$.request_action'),
            '$.to',json('{\"kind\":\"own_agent\"}'))
    ELSE composer_preferences END||''";

/// The rows every upgrade keeps. Composer choices compare as schema 40 stores them
/// ([`COMPOSER_PREFERENCES_40`]), and a discussion's change version as advanced once by that
/// rewrite, so a store from before schema 40 still compares equal to its upgraded self.
fn owned_rows(db: &Connection) -> Vec<String> {
    [
        format!(
            "SELECT json_array(rowid,ordinal,id,specification_id,title,{COMPOSER_PREFERENCES_40},
            title_origin,message_version,resolution_version,resolved,scope,read_message_version,
            version+(({COMPOSER_PREFERENCES_40}) IS NOT composer_preferences))
            FROM conversations ORDER BY ordinal"
        ),
        format!(
            "SELECT json_array(rowid,id,specification_id,conversation_id,revision,
            {COMPOSER_PREFERENCES_40},scope) FROM drafts ORDER BY rowid"
        ),
        "SELECT json_array(rowid,run_id,conversation_id,editing_worker,specification_id,owner_id,
            cancel_requested) FROM agent_reservations ORDER BY rowid"
            .into(),
        "SELECT json_array(m.ordinal,m.id,m.conversation_id,v.version,v.body,v.recorded_at)
            FROM messages m JOIN message_versions v ON v.message_id=m.id ORDER BY m.ordinal"
            .into(),
        "SELECT json_array(id,draft_id,draft_revision,message_id) FROM submissions".into(),
        "SELECT json_array(conversation_id,version,resolved) FROM resolution_events".into(),
        "SELECT json_array(conversation_id,revision_token) FROM discussion_deletions".into(),
        "SELECT json_array(id,snapshot) FROM agent_runs".into(),
        "SELECT json_array(id,state,ordinal) FROM editing_jobs".into(),
        "SELECT json_array(id,conversation_id,body) FROM discussion_follow_ups".into(),
        "SELECT json_array(name,seq) FROM sqlite_sequence ORDER BY name".into(),
    ]
    .iter()
    .flat_map(|sql| {
        db.prepare(sql)
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    })
    .collect()
}

/// `(type, name, sql)` of every trigger and index; the rebuilt tables' own entries are
/// recreated by the upgrade, so callers compare those by name only.
fn schema_entries(db: &Connection) -> Vec<(String, String, Option<String>)> {
    db.prepare(
        "SELECT type,name,sql FROM sqlite_schema WHERE type IN ('trigger','index') ORDER BY name",
    )
    .unwrap()
    .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
    .unwrap()
    .collect::<Result<Vec<_>, _>>()
    .unwrap()
}

#[test]
fn schema_14_store_upgrades_owner_columns_preserving_rows_ordinals_and_triggers() {
    let scratch = Scratch::new("owner-upgrade");
    populated_schema_14(&scratch);
    let (rows_before, schema_before) = {
        let db = database(&scratch.0);
        (owned_rows(&db), schema_entries(&db))
    };
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(
        db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        SCHEMA_VERSION
    );
    // Every row, ordinal, rowid and the discussion high-water mark (10) is kept.
    assert_eq!(owned_rows(db), rows_before);
    assert!(rows_before.contains(&"[\"conversations\",10]".to_owned()));
    for (table, project_rows) in [
        ("conversations", 0),
        ("drafts", 0),
        ("agent_reservations", 0),
    ] {
        assert_eq!(
            db.query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE project_id IS NOT NULL"),
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
            project_rows,
            "{table}"
        );
    }
    // Triggers and indexes of other tables are unchanged; the rebuilt tables' own ones are back,
    // with the new partial owner indexes. Schema 47 drops agent reconciliation (SPEC-035 D6);
    // schema 48 drops the look-again checks that schema 42 added and adds the pictures agents
    // looked at (SPEC-035 D7).
    let schema_after = schema_entries(db);
    let dropped = [
        "editing_jobs_reconciliation_run",
        "sqlite_autoindex_agent_reconciliation_requests_1",
        "sqlite_autoindex_agent_reconciliation_requests_2",
    ];
    let rebuilt = [
        "conversation_version",
        "conversations_specification",
        "drafts_specification",
        "drafts_conversation",
        "agent_personal_reservation",
        "agent_reservations_specification",
    ];
    let names = |entries: &[(String, String, Option<String>)]| {
        entries
            .iter()
            .map(|(_, name, _)| name.clone())
            .collect::<HashSet<_>>()
    };
    let mut expected_names = names(&schema_before);
    expected_names.extend(
        [
            "conversations_project",
            "drafts_project",
            "agent_reservations_project",
            "creation_proposals_conversation",
            "creation_proposals_one_pending",
            "sqlite_autoindex_creation_proposals_1",
            "sqlite_autoindex_creation_proposals_2",
            "sqlite_autoindex_known_people_1",
            "sqlite_autoindex_known_hosts_1",
            "known_people_bound",
            "known_hosts_bound",
            "sqlite_autoindex_people_1",
            "sqlite_autoindex_people_2",
            "sqlite_autoindex_shares_1",
            "sqlite_autoindex_shares_2",
            "sqlite_autoindex_share_access_1",
            "sqlite_autoindex_share_members_1",
            "sqlite_autoindex_share_events_1",
            "sqlite_autoindex_share_receipts_1",
            "sqlite_autoindex_replica_bindings_1",
            "sqlite_autoindex_replica_bindings_2",
            "sqlite_autoindex_replica_members_1",
            "sqlite_autoindex_replica_files_1",
            "sqlite_autoindex_replica_outbox_1",
            "replica_outbox_session",
            "sqlite_autoindex_replica_sent_1",
            "proposals_share_session",
            "sqlite_autoindex_replica_checkouts_1",
            "creation_proposals_share_session",
            "proposals_reverted",
            "sqlite_autoindex_agent_workspaces_1",
            "agent_workspaces_specification",
            "sqlite_autoindex_message_agent_outcomes_1",
            "message_agent_outcome_message_deleted",
            "sqlite_autoindex_agent_request_auto_start_failures_1",
            "agent_request_auto_start_failure_message_deleted",
            "sqlite_autoindex_held_proposals_1",
            "messages_replies_to",
            "sqlite_autoindex_agent_run_dismissals_1",
            "sqlite_autoindex_attachments_1",
            "attachments_digest",
            "sqlite_autoindex_draft_attachments_1",
            "draft_attachments_attachment",
            "sqlite_autoindex_message_attachments_1",
            "message_attachments_attachment",
            "sqlite_autoindex_follow_up_attachments_1",
            "follow_up_attachments_attachment",
            "draft_version_attachments_deleted",
            "message_attachments_deleted",
            "follow_up_attachments_deleted",
            "draft_attachment_released",
            "message_attachment_released",
            "follow_up_attachment_released",
            "sqlite_autoindex_reported_costs_1",
            "sqlite_autoindex_reported_costs_2",
            "reported_costs_context",
            "reported_costs_conversation",
            "reported_costs_provider",
            "sqlite_autoindex_agent_asks_1",
            "agent_asks_conversation",
            "agent_ask_reservation",
            "sqlite_autoindex_design_drafts_1",
            "sqlite_autoindex_design_drafts_2",
            "sqlite_autoindex_design_requests_1",
            "sqlite_autoindex_design_places_1",
            "sqlite_autoindex_design_pictures_1",
            "design_pictures_deleted",
            "sqlite_autoindex_own_change_operations_1",
            "sqlite_autoindex_source_reservations_3",
            "local_history_document",
            "sqlite_autoindex_agent_validator_corrections_1",
            "sqlite_autoindex_agent_validator_corrections_2",
            "sqlite_autoindex_agent_validator_corrections_3",
            "sqlite_autoindex_draft_excerpt_replies_1",
            "sqlite_autoindex_follow_up_excerpt_replies_1",
            "sqlite_autoindex_message_excerpt_replies_1",
            "draft_version_excerpt_replies_deleted",
            "message_excerpt_replies_deleted",
            "follow_up_excerpt_replies_deleted",
            "sqlite_autoindex_side_chats_1",
            "side_chats_parent",
            "sqlite_autoindex_draft_side_chats_1",
            "draft_side_chats_deleted",
            "sqlite_autoindex_discussion_forks_1",
            "discussion_forks_source",
            "sqlite_autoindex_forked_messages_1",
            "forked_messages_deleted",
            "sqlite_autoindex_discussion_companions_1",
            "discussion_companion",
            "sqlite_autoindex_companion_runs_1",
            "companion_runs_companion",
            "companion_readings",
            "sqlite_autoindex_exchange_turns_1",
            "sqlite_autoindex_exchange_turns_2",
            "agent_companion_reservation",
            "sqlite_autoindex_agent_looks_1",
            "agent_looks_digest",
            "agent_looks_deleted",
            "sqlite_autoindex_viewer_discussions_1",
            "viewer_discussions_document",
            "sqlite_autoindex_draft_viewer_contexts_1",
            "sqlite_autoindex_follow_up_viewer_contexts_1",
            "sqlite_autoindex_message_viewer_contexts_1",
            "sqlite_autoindex_agent_reply_metadata_1",
            "draft_version_viewer_contexts_deleted",
            "follow_up_viewer_contexts_deleted",
            "message_viewer_contexts_deleted",
        ]
        .map(str::to_owned),
    );
    for name in dropped {
        expected_names.remove(name);
    }
    assert_eq!(names(&schema_after), expected_names);
    for entry in &schema_before {
        if !rebuilt.contains(&entry.1.as_str()) && !dropped.contains(&entry.1.as_str()) {
            assert!(schema_after.contains(entry), "{entry:?} changed");
        }
    }
    // Foreign keys are on again and every reference resolves.
    assert_eq!(
        db.pragma_query_value(None, "foreign_keys", |row| row.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap(),
        0
    );
    // The activity triggers on other tables still reach the rebuilt `conversations`, and its own
    // version trigger fires.
    let version = |db: &Connection| -> i64 {
        db.query_row(
            "SELECT version FROM conversations WHERE id='d1'",
            [],
            |row| row.get(0),
        )
        .unwrap()
    };
    let before = version(db);
    db.execute_batch(
        "INSERT INTO messages(id,conversation_id,version,actor) VALUES('m3','d1',1,'local-human');
         INSERT INTO message_versions(message_id,version,body,actor,recorded_at)
             VALUES('m3',1,'After','local-human','2027-01-01T00:00:00.000Z');
         UPDATE conversations SET message_version=2 WHERE id='d1';",
    )
    .unwrap();
    assert_eq!(version(db), before + 1);
    assert_eq!(
        db.query_row(
            "SELECT last_activity_at FROM specifications WHERE id='s1'",
            [],
            |row| row.get::<_, String>(0)
        )
        .unwrap(),
        "2027-01-01T00:00:00.000Z"
    );
    db.execute(
        "INSERT INTO resolution_events(conversation_id,version,message_version,resolved,actor,recorded_at)
             VALUES('d1',2,2,0,'local-human','2028-01-01T00:00:00.000Z')",
        [],
    )
    .unwrap();
    assert_eq!(
        db.query_row(
            "SELECT last_activity_at FROM specifications WHERE id='s1'",
            [],
            |row| row.get::<_, String>(0)
        )
        .unwrap(),
        "2028-01-01T00:00:00.000Z"
    );
    // A new discussion continues above the kept high-water mark.
    db.execute(
        "INSERT INTO conversations(id,specification_id,title,scope) VALUES('d4','s1','New','global')",
        [],
    )
    .unwrap();
    assert_eq!(
        db.query_row(
            "SELECT ordinal FROM conversations WHERE id='d4'",
            [],
            |row| { row.get::<_, i64>(0) }
        )
        .unwrap(),
        11
    );
    drop(store);
    // SCN-281: the schema 14 build's gate refuses the upgraded store as newer.
    assert_eq!(inspect_for(&scratch.0, 14).unwrap(), StoreGeneration::Newer);
}

#[test]
fn owner_checks_refuse_both_neither_and_an_anchored_project_discussion() {
    let scratch = Scratch::new("owner-checks");
    populated_schema_14(&scratch);
    let store = scratch.open().unwrap();
    let db = &store.connection;
    for (id, specification, project, scope) in [
        ("both", Some("s1"), Some("p1"), "global"),
        ("neither", None, None, "global"),
        ("anchored", None, Some("p1"), "inline"),
    ] {
        assert!(
            db.execute(
                "INSERT INTO conversations(id,specification_id,project_id,title,scope) VALUES(?1,?2,?3,'t',?4)",
                rusqlite::params![id, specification, project, scope],
            )
            .is_err(),
            "{id}"
        );
        assert!(
            db.execute(
                "INSERT INTO drafts(id,specification_id,project_id,revision,scope) VALUES(?1,?2,?3,1,?4)",
                rusqlite::params![id, specification, project, scope],
            )
            .is_err(),
            "{id}"
        );
    }
    db.execute(
        "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES('r2','d2','{}')",
        [],
    )
    .unwrap();
    let reserve = |specification: Option<&str>, project: Option<&str>| {
        db.execute(
            "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,project_id,owner_id)
                 VALUES('r2','d2',?1,?2,'o')",
            rusqlite::params![specification, project],
        )
    };
    assert!(reserve(Some("s1"), Some("p1")).is_err());
    assert!(reserve(None, None).is_err());
    reserve(None, Some("p1")).unwrap();
    db.execute(
        "INSERT INTO conversations(id,project_id,title,scope) VALUES('project','p1','t','global')",
        [],
    )
    .unwrap();
    db.execute(
        "INSERT INTO drafts(id,project_id,conversation_id,revision,scope) VALUES('project','p1','project',1,'global')",
        [],
    )
    .unwrap();
}

#[test]
fn a_failed_owner_rebuild_leaves_the_schema_14_store_unmodified() {
    let scratch = Scratch::new("owner-rollback");
    populated_schema_14(&scratch);
    // The drafts replacement cannot be created after `conversations` was already rebuilt.
    database(&scratch.0)
        .execute_batch("CREATE TABLE drafts_v15(blocking INTEGER);")
        .unwrap();
    let (rows_before, schema_before) = {
        let db = database(&scratch.0);
        (owned_rows(&db), schema_entries(&db))
    };
    assert!(scratch.open().is_err());
    let db = database(&scratch.0);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        14
    );
    assert_eq!(owned_rows(&db), rows_before);
    assert_eq!(schema_entries(&db), schema_before);
    let project_column: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('conversations') WHERE name='project_id')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!project_column, "the conversations rebuild rolled back");
}

#[test]
fn schema_15_creation_operations_upgrade_to_manifests_preserving_all_states() {
    let scratch = Scratch::new("creation-upgrade");
    populated_schema_14(&scratch);
    let db = database(&scratch.0);
    db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
        .unwrap();
    upgrade_to_15(&db).unwrap();
    db.execute_batch("PRAGMA user_version=15; COMMIT; PRAGMA foreign_keys=ON;")
        .unwrap();
    let digest = files::digest(b"# Old README\n");
    for (index, state) in ["preparing", "complete", "failed", "abandoned"]
        .iter()
        .enumerate()
    {
        db.execute("INSERT INTO creation_operations(id,project_id,target,stage,state,parents,title,readme_digest) VALUES(?1,'p1',?2,?3,?4,'[]','Old',?5)", rusqlite::params![format!("old-{index}"),format!("specs/Old-{index}"),format!("specs/.peer-spec-create-old-{index}"),state,digest]).unwrap();
    }
    drop(db);
    let store = scratch.open().unwrap();
    let rows: Vec<(String, String)> = store
        .connection
        .prepare("SELECT state,manifest FROM creation_operations ORDER BY rowid")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(rows.len(), 4);
    for (state, manifest) in rows {
        assert!(["preparing", "complete", "failed", "abandoned"].contains(&state.as_str()));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&manifest).unwrap(),
            serde_json::json!([{"relative_path":"README.md","digest":digest}])
        );
    }
    assert_eq!(inspect_for(&scratch.0, 15).unwrap(), StoreGeneration::Newer);
    assert!(
        !store
            .connection
            .prepare("SELECT readme_digest FROM creation_operations")
            .is_ok()
    );
}

#[test]
fn a_failed_creation_upgrade_rolls_back_every_change() {
    let scratch = Scratch::new("creation-rollback");
    populated_schema_14(&scratch);
    let db = database(&scratch.0);
    db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
        .unwrap();
    upgrade_to_15(&db).unwrap();
    db.execute_batch("PRAGMA user_version=15; COMMIT; PRAGMA foreign_keys=ON;")
        .unwrap();
    db.execute_batch("CREATE TABLE creation_proposals(blocking INTEGER);")
        .unwrap();
    let schema_before = schema_entries(&db);
    assert!(upgrade(&db).is_err());
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        15
    );
    assert_eq!(schema_entries(&db), schema_before);
}

/// An actual populated prior-version database, built by applying only its known upgrades.
fn populated_schema_16(scratch: &Scratch) {
    populated_schema_14(scratch);
    let db = database(&scratch.0);
    db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
        .unwrap();
    upgrade_to_15(&db).unwrap();
    upgrade_to_16(&db).unwrap();
    db.execute_batch("PRAGMA user_version=16; COMMIT; PRAGMA foreign_keys=ON;")
        .unwrap();
}

#[test]
fn schema_16_collaboration_upgrade_preserves_populated_data_and_16_build_refuses_17() {
    let scratch = Scratch::new("collaboration-upgrade");
    populated_schema_16(&scratch);
    let before = owned_rows(&database(&scratch.0));
    let store = scratch.open().unwrap();
    assert_eq!(owned_rows(&store.connection), before);
    assert_eq!(
        store
            .connection
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        SCHEMA_VERSION
    );
    let capability = crate::collaboration::persistence::read_capability(&store.connection).unwrap();
    assert!(!capability.enabled);
    assert_eq!(capability.generation, 0);
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 16).unwrap(), StoreGeneration::Newer);
    assert!(
        crate::collaboration::persistence::read_capability(&scratch.open().unwrap().connection)
            .is_ok()
    );
}

#[test]
fn failed_schema_16_collaboration_upgrade_rolls_back_tables_data_and_version() {
    let scratch = Scratch::new("collaboration-rollback");
    populated_schema_16(&scratch);
    let db = database(&scratch.0);
    // Failure occurs after the capability and people tables were created.
    db.execute_batch("CREATE TABLE known_hosts(blocking INTEGER);")
        .unwrap();
    let schema = schema_entries(&db);
    let rows = owned_rows(&db);
    drop(db);
    assert!(scratch.open().is_err());
    let db = database(&scratch.0);
    assert_eq!(schema_entries(&db), schema);
    assert_eq!(owned_rows(&db), rows);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        16
    );
}

/// A native build between the common baseline and the shared upgrade sequence wrote schema 12
/// for the session Stop/Continue deadline only. It is refused unmodified with Start fresh.
#[test]
fn native_schema_twelve_is_refused_without_changing_its_database() {
    let scratch = Scratch::new("native-twelve");
    {
        let db = database(&scratch.0);
        create_baseline(&db).unwrap();
        db.execute_batch(
            "ALTER TABLE editing_jobs ADD COLUMN session_stop_until REAL; PRAGMA user_version=12;",
        )
        .unwrap();
    }
    std::fs::create_dir_all(scratch.0.join(OBJECTS_DIRECTORY)).unwrap();
    std::fs::write(
        scratch.0.join(OBJECTS_DIRECTORY).join(OBJECT_LAYOUT_FILE),
        "1",
    )
    .unwrap();
    let before = std::fs::read(scratch.0.join(DATABASE_FILE)).unwrap();
    assert_eq!(inspect(&scratch.0).unwrap(), StoreGeneration::PreBaseline);
    assert!(matches!(
        scratch.open(),
        Err(WorkbenchError::StoreRefused(
            StoreRefusal::NeedsFreshStart { .. }
        ))
    ));
    assert_eq!(
        std::fs::read(scratch.0.join(DATABASE_FILE)).unwrap(),
        before
    );
}

/// Schema 18 adds the nullable session-stop deadline to the editing jobs of an upgraded store.
#[test]
fn a_baseline_store_upgrades_with_the_session_stop_deadline() {
    let scratch = Scratch::new("session-stop-deadline");
    populated_baseline(&scratch);
    let store = scratch.open().unwrap();
    let present: bool = store
        .connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('editing_jobs') WHERE name='session_stop_until')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(present);
}

/// A populated store at schema 19: the schema 16 data upgraded by the 17–19 steps.
fn populated_schema_19(scratch: &Scratch) {
    populated_schema_16(scratch);
    let db = database(&scratch.0);
    db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
        .unwrap();
    for step in &UPGRADES[(16 - BASELINE_VERSION) as usize..(19 - BASELINE_VERSION) as usize] {
        (step.apply)(&db).unwrap();
    }
    db.execute_batch("PRAGMA user_version=19; COMMIT; PRAGMA foreign_keys=ON;")
        .unwrap();
}

/// Schema 20 (SPEC-009 authorship): every existing message and version becomes the own
/// person's and committed; nothing else changes, and a schema 19 build refuses the store.
#[test]
fn schema_19_messages_upgrade_to_the_own_person_and_committed() {
    let scratch = Scratch::new("people-upgrade");
    populated_schema_19(&scratch);
    let before = owned_rows(&database(&scratch.0));
    let store = scratch.open().unwrap();
    assert_eq!(owned_rows(&store.connection), before);
    let people: Vec<(String, Option<String>, String, bool)> = store
        .connection
        .prepare("SELECT id,pin,label,is_self FROM people")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(people, [("self".into(), None, String::new(), true)]);
    let authorship: Vec<(String, String, String)> = store
        .connection
        .prepare(
            "SELECT m.id||'/'||v.version,v.person_id||'/'||m.person_id,m.sync FROM messages m
             JOIN message_versions v ON v.message_id=m.id ORDER BY m.ordinal,v.version",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        authorship,
        [
            ("m1/1".into(), "self/self".into(), "committed".into()),
            ("m2/1".into(), "self/self".into(), "committed".into())
        ]
    );
    // The new columns are checked: an unknown person or sync state is refused.
    assert!(
        store
            .connection
            .execute("UPDATE messages SET person_id='nobody' WHERE id='m1'", [])
            .is_err()
    );
    assert!(
        store
            .connection
            .execute("UPDATE messages SET sync='lost' WHERE id='m1'", [])
            .is_err()
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 19).unwrap(), StoreGeneration::Newer);
}

#[test]
fn a_failed_schema_20_upgrade_leaves_the_schema_19_store_unmodified() {
    let scratch = Scratch::new("people-rollback");
    populated_schema_19(&scratch);
    let db = database(&scratch.0);
    // The step fails at its last statement, after `people` and both person columns were added.
    db.execute_batch("ALTER TABLE messages ADD COLUMN sync TEXT;")
        .unwrap();
    let schema = schema_entries(&db);
    let rows = owned_rows(&db);
    drop(db);
    assert!(scratch.open().is_err());
    let db = database(&scratch.0);
    assert_eq!(schema_entries(&db), schema);
    assert_eq!(owned_rows(&db), rows);
    let added: i64 = db
        .query_row(
            "SELECT (SELECT COUNT(*) FROM sqlite_schema WHERE name='people')
                + (SELECT COUNT(*) FROM pragma_table_info('messages') WHERE name='person_id')
                + (SELECT COUNT(*) FROM pragma_table_info('message_versions') WHERE name='person_id')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(added, 0);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        19
    );
}

/// A populated store at schema 20: the schema 19 data upgraded by the authorship step.
fn populated_schema_20(scratch: &Scratch) {
    populated_schema_19(scratch);
    let db = database(&scratch.0);
    db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
        .unwrap();
    (UPGRADES[(19 - BASELINE_VERSION) as usize].apply)(&db).unwrap();
    db.execute_batch("PRAGMA user_version=20; COMMIT; PRAGMA foreign_keys=ON;")
        .unwrap();
}

/// Schema 21 (SPEC-009 host share domain) adds only the share tables: every existing row is
/// kept, the new tables start empty and check their values, and a schema 20 build refuses it.
#[test]
fn schema_20_store_upgrades_to_the_share_tables_preserving_data() {
    let scratch = Scratch::new("share-upgrade");
    populated_schema_20(&scratch);
    let before = owned_rows(&database(&scratch.0));
    let store = scratch.open().unwrap();
    assert_eq!(owned_rows(&store.connection), before);
    for table in [
        "shares",
        "share_access",
        "share_members",
        "share_events",
        "share_receipts",
    ] {
        let rows: i64 = store
            .connection
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 0, "{table}");
    }
    assert!(
        store
            .connection
            .execute(
                "INSERT INTO share_members VALUES('short',?1,?1)",
                ["a".repeat(64)],
            )
            .is_err()
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 20).unwrap(), StoreGeneration::Newer);
}

#[test]
fn a_failed_schema_21_upgrade_leaves_the_schema_20_store_unmodified() {
    let scratch = Scratch::new("share-rollback");
    populated_schema_20(&scratch);
    let db = database(&scratch.0);
    // The step fails at its last table, after the others were created.
    db.execute_batch("CREATE TABLE share_receipts(x);").unwrap();
    let schema = schema_entries(&db);
    let rows = owned_rows(&db);
    drop(db);
    assert!(scratch.open().is_err());
    let db = database(&scratch.0);
    assert_eq!(schema_entries(&db), schema);
    assert_eq!(owned_rows(&db), rows);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        20
    );
}

/// A populated store at schema 22 holding local-run proposals with their source operation,
/// journal step, conflict evidence and result receipt: the schema 20 data upgraded by the share
/// and replica steps.
fn populated_schema_22(scratch: &Scratch) {
    populated_schema_20(scratch);
    let db = database(&scratch.0);
    db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
        .unwrap();
    for step in &UPGRADES[(20 - BASELINE_VERSION) as usize..(22 - BASELINE_VERSION) as usize] {
        (step.apply)(&db).unwrap();
    }
    db.execute_batch(
        "INSERT INTO proposals(id,conversation_id,specification_id,run_id,predecessor_id,evidence,
             status,digest_version)
             VALUES('p1','d1','s1','r1',NULL,'{\"evidence\":\"first\"}','\"Accepted\"',2);
         INSERT INTO proposals(id,conversation_id,specification_id,run_id,predecessor_id,evidence,
             status,digest_version)
             VALUES('p2','d1','s1','r1','p1','{\"evidence\":\"second\"}','\"Pending\"',2);
         UPDATE sqlite_sequence SET seq=40 WHERE name='proposals';
         INSERT INTO source_operations(id,proposal_id,specification_id,journal)
             VALUES('o1','p1','s1','{\"status\":\"Applied\"}');
         INSERT INTO operation_steps(operation_id,sequence,kind,relative_path,observed)
             VALUES('o1',1,'Reserved','README.md','{}');
         INSERT INTO proposal_conflicts(proposal_id,inventory) VALUES('p2','[]');
         INSERT INTO agent_result_receipts(run_id,digest,proposal_id) VALUES('r1','digest','p1');
         PRAGMA user_version=22; COMMIT; PRAGMA foreign_keys=ON;",
    )
    .unwrap();
}

/// The proposals and the records that reference them, with ordinals and rowids.
fn proposal_rows(db: &Connection) -> Vec<String> {
    [
        "SELECT json_array(rowid,ordinal,id,conversation_id,specification_id,run_id,
            predecessor_id,evidence,status,digest_version) FROM proposals ORDER BY ordinal",
        "SELECT json_array(rowid,id,proposal_id,specification_id,journal) FROM source_operations",
        "SELECT json_array(operation_id,sequence,kind,relative_path,observed) FROM operation_steps",
        "SELECT json_array(proposal_id,inventory) FROM proposal_conflicts",
        "SELECT json_array(run_id,digest,proposal_id) FROM agent_result_receipts",
        "SELECT json_array(name,seq) FROM sqlite_sequence WHERE name='proposals'",
    ]
    .iter()
    .flat_map(|sql| {
        db.prepare(sql)
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    })
    .collect()
}

/// Schema 23 (SPEC-009 WP-E) tags every proposal's origin: existing proposals become local runs
/// with every column, ordinal, reference and the sequence kept; the store refuses a local run
/// without its run and a peer publication without its submitter or with a run, and a schema 22
/// build refuses the store.
#[test]
fn schema_22_proposals_upgrade_to_local_run_origins_preserving_rows_and_references() {
    let scratch = Scratch::new("origin-upgrade");
    populated_schema_22(&scratch);
    let (owned, proposals) = {
        let db = database(&scratch.0);
        (owned_rows(&db), proposal_rows(&db))
    };
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), owned);
    assert_eq!(proposal_rows(db), proposals);
    let origins: Vec<(String, String)> = db
        .prepare("SELECT id,origin FROM proposals ORDER BY ordinal")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        origins,
        [
            ("p1".into(), "local_run".into()),
            ("p2".into(), "local_run".into())
        ]
    );
    let violations: i64 = db
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(violations, 0);
    for index in ["proposals_conversation", "proposals_share_session"] {
        let present: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND name=?1)",
                [index],
                |r| r.get(0),
            )
            .unwrap();
        assert!(present, "{index}");
    }
    db.execute(
        "INSERT INTO people(id,pin,label,is_self) VALUES('ana',?1,'Ana',0)",
        ["a".repeat(64)],
    )
    .unwrap();
    let insert = |id: &str, origin: &str, run: Option<&str>, person: Option<&str>| {
        db.execute(
            "INSERT INTO proposals(id,conversation_id,specification_id,origin,run_id,person_id,
                 agent_provider,agent_model,share_session,share_operation,evidence,status,
                 digest_version)
             VALUES(?1,'d1','s1',?2,?3,?4,?5,?5,?6,?6,'{}','\"Pending\"',2)",
            rusqlite::params![
                id,
                origin,
                run,
                person,
                person.map(|_| "codex"),
                person.map(|_| uuid::Uuid::nil().to_string())
            ],
        )
    };
    assert!(insert("x1", "local_run", None, None).is_err());
    assert!(insert("x2", "peer_publication", None, None).is_err());
    assert!(insert("x3", "peer_publication", Some("r1"), Some("ana")).is_err());
    assert!(insert("x4", "peer_publication", None, Some("self")).is_err());
    insert("x5", "peer_publication", None, Some("ana")).unwrap();
    insert("x6", "local_run", Some("r1"), None).unwrap();
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 22).unwrap(), StoreGeneration::Newer);
}

#[test]
fn a_failed_schema_23_upgrade_leaves_the_schema_22_proposals_unmodified() {
    let scratch = Scratch::new("origin-rollback");
    populated_schema_22(&scratch);
    let db = database(&scratch.0);
    // The step fails at its last statement, after the table was rebuilt.
    db.execute_batch("CREATE INDEX proposals_share_session ON messages(id);")
        .unwrap();
    let schema = schema_entries(&db);
    let rows = (owned_rows(&db), proposal_rows(&db));
    drop(db);
    assert!(scratch.open().is_err());
    let db = database(&scratch.0);
    assert_eq!(schema_entries(&db), schema);
    assert_eq!((owned_rows(&db), proposal_rows(&db)), rows);
    let origin: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('proposals') WHERE name='origin'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(origin, 0);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        22
    );
}

/// Schema 24 (SPEC-009 D16, WP-G) adds the host's repository identity to replica bindings and
/// the linked-checkout table: an existing binding keeps its row with no identity, the new
/// constraints hold, and a schema 23 build refuses the store.
#[test]
fn a_schema_23_replica_binding_upgrades_with_code_context() {
    let scratch = Scratch::new("replica-code-context");
    populated_schema_22(&scratch);
    {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        (UPGRADES[(22 - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        db.execute_batch(
            "INSERT INTO replica_bindings(specification_id,project_id,session,link_target,
                 host_label,role,state)
                 VALUES('s1','p1','00000000-0000-0000-0000-000000000001','{}','Ana','viewer',
                 'paused');
             PRAGMA user_version=23; COMMIT; PRAGMA foreign_keys=ON;",
        )
        .unwrap();
    }
    let store = scratch.open().unwrap();
    let db = &store.connection;
    let (label, identity): (String, Option<String>) = db
        .query_row(
            "SELECT host_label,host_repository FROM replica_bindings WHERE specification_id='s1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((label.as_str(), identity), ("Ana", None));
    assert!(
        db.execute(
            "UPDATE replica_bindings SET host_repository='NOT-A-COMMIT' WHERE specification_id='s1'",
            [],
        )
        .is_err()
    );
    db.execute(
        "UPDATE replica_bindings SET host_repository=?1 WHERE specification_id='s1'",
        ["a".repeat(40)],
    )
    .unwrap();
    db.execute(
        "INSERT INTO replica_checkouts(specification_id,path,identity) VALUES('s1','/work/two','i')",
        [],
    )
    .unwrap();
    assert!(
        db.execute(
            "INSERT INTO replica_checkouts(specification_id,path,identity) VALUES('s1','/x','i')",
            [],
        )
        .is_err()
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 23).unwrap(), StoreGeneration::Newer);
}

/// A populated store at schema 24 holding a created and a pending creation proposal with their
/// creation operation and result receipt: the schema 22 data upgraded by the origin and code
/// context steps.
fn populated_schema_24(scratch: &Scratch) {
    populated_schema_22(scratch);
    let db = database(&scratch.0);
    db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
        .unwrap();
    for step in &UPGRADES[(22 - BASELINE_VERSION) as usize..(24 - BASELINE_VERSION) as usize] {
        (step.apply)(&db).unwrap();
    }
    db.execute_batch(
        "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES('r2','d1','{\"run_id\":\"r2\"}');
         INSERT INTO creation_proposals(id,conversation_id,project_id,run_id,predecessor_id,
             evidence,status,specification_id,decided_at,digest_version)
             VALUES('c1','d1','p1','r1',NULL,'{\"evidence\":\"first\"}','Created','s1',
                 '2026-01-01T00:00:00.000Z',2);
         INSERT INTO creation_proposals(id,conversation_id,project_id,run_id,predecessor_id,
             evidence,status,digest_version)
             VALUES('c2','d1','p1','r2','c1','{\"evidence\":\"second\"}','Pending',2);
         UPDATE sqlite_sequence SET seq=30 WHERE name='creation_proposals';
         INSERT INTO creation_operations(id,project_id,target,stage,state,parents,title,
             creation_proposal_id,specification_id)
             VALUES('co1','p1','specs/A','specs/.peer-spec-create-a','complete','[]','A','c1','s1');
         INSERT INTO agent_result_receipts(run_id,digest,creation_proposal_id)
             VALUES('r2','digest','c2');
         PRAGMA user_version=24; COMMIT; PRAGMA foreign_keys=ON;",
    )
    .unwrap();
}

/// The creation proposals and the records that reference them, with ordinals and rowids.
fn creation_proposal_rows(db: &Connection) -> Vec<String> {
    [
        "SELECT json_array(rowid,ordinal,id,conversation_id,project_id,run_id,predecessor_id,
            evidence,status,specification_id,decided_at,digest_version)
         FROM creation_proposals ORDER BY ordinal",
        "SELECT json_array(rowid,id,creation_proposal_id,specification_id,state)
         FROM creation_operations",
        "SELECT json_array(run_id,digest,proposal_id,creation_proposal_id)
         FROM agent_result_receipts",
        "SELECT json_array(name,seq) FROM sqlite_sequence WHERE name='creation_proposals'",
    ]
    .iter()
    .flat_map(|sql| {
        db.prepare(sql)
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    })
    .collect()
}

/// Schema 25 tags every creation proposal's origin as schema 23 did for change proposals:
/// existing ones become local runs with every column, ordinal, reference and the sequence kept;
/// the store refuses a local run without its run and a peer publication without its submitter or
/// with a run, and a schema 24 build refuses the store.
#[test]
fn schema_24_creation_proposals_upgrade_to_local_run_origins_preserving_rows_and_references() {
    let scratch = Scratch::new("creation-origin-upgrade");
    populated_schema_24(&scratch);
    let (owned, creations) = {
        let db = database(&scratch.0);
        (owned_rows(&db), creation_proposal_rows(&db))
    };
    assert_eq!(creations.len(), 6, "{creations:?}");
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), owned);
    assert_eq!(creation_proposal_rows(db), creations);
    let origins: Vec<(String, String)> = db
        .prepare("SELECT id,origin FROM creation_proposals ORDER BY ordinal")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        origins,
        [
            ("c1".into(), "local_run".into()),
            ("c2".into(), "local_run".into())
        ]
    );
    let violations: i64 = db
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(violations, 0);
    for index in [
        "creation_proposals_conversation",
        "creation_proposals_one_pending",
        "creation_proposals_share_session",
    ] {
        let present: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND name=?1)",
                [index],
                |r| r.get(0),
            )
            .unwrap();
        assert!(present, "{index}");
    }
    db.execute(
        "INSERT INTO people(id,pin,label,is_self) VALUES('ana',?1,'Ana',0)",
        ["a".repeat(64)],
    )
    .unwrap();
    let insert = |id: &str, origin: &str, run: Option<&str>, person: Option<&str>| {
        db.execute(
            "INSERT INTO creation_proposals(id,conversation_id,project_id,origin,run_id,person_id,
                 agent_provider,agent_model,share_session,share_operation,evidence,status,
                 digest_version)
             VALUES(?1,'d2','p1',?2,?3,?4,?5,?5,?6,?6,'{}','Rejected',2)",
            rusqlite::params![
                id,
                origin,
                run,
                person,
                person.map(|_| "codex"),
                person.map(|_| uuid::Uuid::nil().to_string())
            ],
        )
    };
    assert!(insert("x1", "local_run", None, None).is_err());
    assert!(insert("x2", "peer_publication", None, None).is_err());
    assert!(insert("x3", "peer_publication", Some("r1"), Some("ana")).is_err());
    assert!(insert("x4", "peer_publication", None, Some("self")).is_err());
    // A run still proposes at most one creation version.
    assert!(insert("x5", "local_run", Some("r1"), None).is_err());
    insert("x6", "peer_publication", None, Some("ana")).unwrap();
    insert("x7", "peer_publication", None, Some("ana")).unwrap();
    // Still one Pending version per discussion.
    db.execute(
        "UPDATE creation_proposals SET status='Pending' WHERE id='x6'",
        [],
    )
    .unwrap();
    assert!(
        db.execute(
            "UPDATE creation_proposals SET status='Pending' WHERE id='x7'",
            [],
        )
        .is_err()
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 24).unwrap(), StoreGeneration::Newer);
}

#[test]
fn a_failed_schema_25_upgrade_leaves_the_schema_24_creation_proposals_unmodified() {
    let scratch = Scratch::new("creation-origin-rollback");
    populated_schema_24(&scratch);
    let db = database(&scratch.0);
    // The step fails at its last statement, after the table was rebuilt.
    db.execute_batch("CREATE INDEX creation_proposals_share_session ON messages(id);")
        .unwrap();
    let schema = schema_entries(&db);
    let rows = (owned_rows(&db), creation_proposal_rows(&db));
    drop(db);
    assert!(scratch.open().is_err());
    let db = database(&scratch.0);
    assert_eq!(schema_entries(&db), schema);
    assert_eq!((owned_rows(&db), creation_proposal_rows(&db)), rows);
    let origin: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('creation_proposals') WHERE name='origin'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(origin, 0);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        24
    );
}

/// Schema 26 names the project a linked checkout goes through: a checkout linked before keeps
/// its row with no project (refused by the trust gate until linked again), a project must be a
/// registered one, and a schema 25 build refuses the store.
#[test]
fn a_schema_25_linked_checkout_upgrades_with_no_trusted_project() {
    let scratch = Scratch::new("replica-checkout-trust");
    populated_schema_24(&scratch);
    {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        (UPGRADES[(24 - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        db.execute_batch(
            "INSERT INTO replica_bindings(specification_id,project_id,session,link_target,
                 host_label,role,state)
                 VALUES('s1','p1','00000000-0000-0000-0000-000000000001','{}','Ana','viewer',
                 'paused');
             INSERT INTO replica_checkouts(specification_id,path,identity)
                 VALUES('s1','/work/two','i');
             PRAGMA user_version=25; COMMIT; PRAGMA foreign_keys=ON;",
        )
        .unwrap();
    }
    let store = scratch.open().unwrap();
    let db = &store.connection;
    let row: (String, String, Option<String>) = db
        .query_row(
            "SELECT path,identity,project_id FROM replica_checkouts WHERE specification_id='s1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(row, ("/work/two".into(), "i".into(), None));
    assert!(
        db.execute(
            "UPDATE replica_checkouts SET project_id='unknown' WHERE specification_id='s1'",
            [],
        )
        .is_err()
    );
    db.execute(
        "UPDATE replica_checkouts SET project_id='p1' WHERE specification_id='s1'",
        [],
    )
    .unwrap();
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 25).unwrap(), StoreGeneration::Newer);
}

/// Builds the preceding schema from its real upgrades, preserving the frozen baseline fixture.
/// Applies the upgrades from schema `from` through `version` only, recording `version`, so a
/// step's own effect is checked before a later step changes it.
fn upgraded_through(scratch: &Scratch, from: i64, version: i64) -> Connection {
    let db = database(&scratch.0);
    db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
        .unwrap();
    for step in &UPGRADES[(from - BASELINE_VERSION) as usize..(version - BASELINE_VERSION) as usize]
    {
        (step.apply)(&db).unwrap();
    }
    db.execute_batch(&format!(
        "PRAGMA user_version={version}; COMMIT; PRAGMA foreign_keys=ON;"
    ))
    .unwrap();
    db
}

fn populated_schema_26(scratch: &Scratch) {
    populated_schema_24(scratch);
    let db = database(&scratch.0);
    db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
        .unwrap();
    for step in &UPGRADES[(24 - BASELINE_VERSION) as usize..(26 - BASELINE_VERSION) as usize] {
        (step.apply)(&db).unwrap();
    }
    db.execute_batch("PRAGMA user_version=26; COMMIT; PRAGMA foreign_keys=ON;")
        .unwrap();
}

#[test]
fn specification_auto_accept_schema_26_upgrade_preserves_options_and_follows_default() {
    let scratch = Scratch::new("spec-approval-upgrade");
    populated_schema_26(&scratch);
    let legacy = r#"{"default_mode":"ParallelSessions","conflict_policy":"CleanMerge","fresh_context":true,"worker_model":null,"worker_reasoning":null}"#;
    let (before, schema) = {
        let db = database(&scratch.0);
        db.execute(
            "UPDATE editing_specs SET options=?1 WHERE specification_id='s1'",
            [legacy],
        )
        .unwrap();
        (owned_rows(&db), schema_entries(&db))
    };
    let store = upgraded_through(&scratch, 26, 27);
    assert_eq!(owned_rows(&store), before);
    // Every existing index and trigger is kept unchanged.
    let after = schema_entries(&store);
    assert!(schema.iter().all(|entry| after.contains(entry)));
    let saved: String = store
        .query_row(
            "SELECT options FROM editing_specs WHERE specification_id='s1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(saved, legacy);
    let options: crate::agent::scheduling::EditingOptions = serde_json::from_str(&saved).unwrap();
    assert!(options.fresh_context);
    let own: Option<bool> = store
        .query_row(
            "SELECT automatically_apply_edits FROM editing_specs WHERE specification_id='s1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(own, None);
    assert!(
        store
            .execute(
                "UPDATE editing_specs SET automatically_apply_edits=2 WHERE specification_id='s1'",
                [],
            )
            .is_err()
    );
    assert_eq!(
        store
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        27
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 26).unwrap(), StoreGeneration::Newer);
}

#[test]
fn specification_auto_accept_upgrade_rolls_back_column_data_and_version_on_failure() {
    let scratch = Scratch::new("spec-approval-rollback");
    populated_schema_26(&scratch);
    let db = database(&scratch.0);
    let rows = owned_rows(&db);
    fn fail_after_column(_: &Connection) -> Result<(), WorkbenchError> {
        Err(WorkbenchError::InvalidInput(
            "injected upgrade failure".into(),
        ))
    }
    let steps = [
        Upgrade {
            apply: crate::agent::scheduling::upgrade_to_27,
            rebuilds_tables: false,
        },
        Upgrade {
            apply: fail_after_column,
            rebuilds_tables: false,
        },
    ];
    assert!(apply_upgrades(&db, &steps, false).is_err());
    assert_eq!(owned_rows(&db), rows);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        26
    );
    let added: i64 = db.query_row(
        "SELECT COUNT(*) FROM pragma_table_info('editing_specs') WHERE name='automatically_apply_edits'", [], |r| r.get(0),
    ).unwrap();
    assert_eq!(added, 0);
}

#[test]
fn specification_auto_accept_upgrade_moves_alignment_json_approval_without_losing_options() {
    for approval in [None, Some(false), Some(true)] {
        let scratch = Scratch::new("spec-approval-json");
        populated_schema_26(&scratch);
        let options = crate::agent::scheduling::EditingOptions::default();
        let mut earlier = serde_json::to_value(&options).unwrap();
        earlier["automatically_apply_edits"] = serde_json::json!(approval);
        {
            let db = database(&scratch.0);
            db.execute(
                "UPDATE editing_specs SET options=?1 WHERE specification_id='s1'",
                [serde_json::to_string(&earlier).unwrap()],
            )
            .unwrap();
            db.execute_batch("UPDATE editing_defaults SET options=json_set(options,'$.automatically_apply_edits',NULL);").unwrap();
        }
        let store = upgraded_through(&scratch, 26, 27);
        let (saved, own): (String, Option<bool>) = store.query_row(
            "SELECT options,automatically_apply_edits FROM editing_specs WHERE specification_id='s1'", [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).unwrap();
        assert_eq!(own, approval);
        assert_eq!(
            serde_json::from_str::<crate::agent::scheduling::EditingOptions>(&saved).unwrap(),
            options
        );
        let defaults: String = store
            .query_row("SELECT options FROM editing_defaults WHERE id=1", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(
            serde_json::from_str::<crate::agent::scheduling::EditingOptions>(&defaults).is_ok()
        );
    }
}

#[test]
fn specification_auto_accept_upgrade_refuses_invalid_json_approval_unmodified() {
    for invalid in [
        serde_json::json!("yes"),
        serde_json::json!(1),
        serde_json::json!({}),
    ] {
        let scratch = Scratch::new("spec-approval-invalid");
        populated_schema_26(&scratch);
        let mut options =
            serde_json::to_value(crate::agent::scheduling::EditingOptions::default()).unwrap();
        options["automatically_apply_edits"] = invalid;
        let db = database(&scratch.0);
        let saved = serde_json::to_string(&options).unwrap();
        db.execute(
            "UPDATE editing_specs SET options=?1 WHERE specification_id='s1'",
            [&saved],
        )
        .unwrap();
        drop(db);
        assert!(matches!(
            scratch.open(),
            Err(WorkbenchError::InvalidInput(_))
        ));
        let db = database(&scratch.0);
        assert_eq!(
            db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            26
        );
        let kept: String = db
            .query_row(
                "SELECT options FROM editing_specs WHERE specification_id='s1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, saved);
    }
}

/// The run of the schema 27 fixture that crashed while `Running` (run identities are UUIDs).
const CRASHED_RUN: &str = "00000000-0000-4000-8000-000000000003";

/// A populated store at schema 27: the schema 26 data (local-run proposals `p1`, accepted with
/// its operation and receipt, and `p2`, pending with conflict evidence; the queued job `r1` and
/// its reservation; the waiting follow-up `f1`) plus a peer publication `p3`, a block-accepted
/// `p2` (an applied operation with remaining work), the job `r4` waiting for review, a held
/// follow-up, open agent contexts of `d1` and `d2`, the specification's worker context and the
/// crashed run [`CRASHED_RUN`], still recorded `Running` with its reservation.
fn populated_schema_27(scratch: &Scratch) {
    populated_schema_26(scratch);
    let running = serde_json::to_string(&crate::agent::AgentRun {
        run_id: CRASHED_RUN.into(),
        conversation_id: "d2".into(),
        specification_id: Some("s1".into()),
        project_id: None,
        captured_message_version: 1,
        context_id: "c2".into(),
        excluded_files: Vec::new(),
        discarded_files: Vec::new(),
        workspace_notes: Vec::new(),
        trailer_issue: None,
        context_refused: false,
        correction: None,
        status: crate::agent::AgentRunStatus::Running,
        requested_model: crate::agent::ModelRef::codex("gpt-a"),
        requested_reasoning_effort: "high".into(),
        effective_model: None,
        effective_reasoning_effort: None,
        provisional_text: String::new(),
        provisional_html: None,
        provisional_step: None,
        failure_kind: None,
        capacity_retry: None,
        retry_attempt: 0,
        error: None,
        question_request: None,
        capture: crate::agent::AgentCaptureState::Ready {
            digest: "d".repeat(64),
        },
    })
    .unwrap();
    let (a, b) = ("a".repeat(64), "b".repeat(64));
    let nil = uuid::Uuid::nil().to_string();
    let db = database(&scratch.0);
    db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
        .unwrap();
    (UPGRADES[(26 - BASELINE_VERSION) as usize].apply)(&db).unwrap();
    db.execute(
        "INSERT INTO people(id,pin,label,is_self) VALUES('ana',?1,'Ana',0)",
        [&a],
    )
    .unwrap();
    db.execute(
        "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,'d2',?2)",
        rusqlite::params![CRASHED_RUN, running],
    )
    .unwrap();
    db.execute_batch(&format!(
        "INSERT INTO proposals(id,conversation_id,specification_id,origin,person_id,
             agent_provider,agent_model,share_session,share_operation,evidence,status,
             digest_version)
             VALUES('p3','d1','s1','peer_publication','ana','codex','gpt-5','{nil}','{nil}',
                 '{{\"evidence\":\"peer\"}}','\"Pending\"',2);
         INSERT INTO source_operations(id,proposal_id,specification_id,journal)
             VALUES('o2','p2','s1','{{\"status\":\"Applied\",\"remaining\":[{{\"relative_path\":\"README.md\",\"before_digest\":\"{a}\",\"after_digest\":\"{b}\"}}]}}');
         INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES('r4','d1','{{\"run_id\":\"r4\"}}');
         INSERT INTO editing_jobs(id,specification_id,conversation_id,mode,generation,ordinal,
             state,input,digest)
             VALUES('r4','s1','d1','ParallelSessions',2,4,'WaitingForReview','{{}}','digest');
         INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id)
             VALUES('{CRASHED_RUN}','d2','s1','owner');
         INSERT INTO agent_contexts(conversation_id,context_id,provider_thread_id)
             VALUES('d1','c1','thread-1');
         INSERT INTO agent_contexts(conversation_id,context_id) VALUES('d2','c2');
         UPDATE editing_specs SET worker_context_id='w1',worker_provider_thread_id='thread-w'
             WHERE specification_id='s1';
         INSERT INTO discussion_follow_ups(id,conversation_id,body,mode,hold_reason)
             VALUES('f2','d1','Held','Agent','TurnStopped');
         PRAGMA user_version=27; COMMIT; PRAGMA foreign_keys=ON;"
    ))
    .unwrap();
}

/// The proposals' origin columns, in creation order.
fn proposal_origins(db: &Connection) -> Vec<String> {
    db.prepare(
        "SELECT json_array(id,origin,run_id,person_id,agent_provider,agent_model,share_session,
             share_operation) FROM proposals ORDER BY ordinal",
    )
    .unwrap()
    .query_map([], |row| row.get::<_, String>(0))
    .unwrap()
    .collect::<Result<Vec<_>, _>>()
    .unwrap()
}

/// Schema 28 (SPEC-016 DD-09) rebuilds `proposals` for the revert origin: every local, peer and
/// block-accepted proposal keeps its row, ordinal, origin columns, evidence and status; their
/// operations, steps, conflicts and receipts are unchanged; no proposal reverts another; the
/// workspace table starts empty; and a schema 27 build refuses the store as newer.
#[test]
fn schema_27_upgrade_preserves_proposals_operations_and_receipts() {
    let scratch = Scratch::new("entries-upgrade");
    populated_schema_27(&scratch);
    let (owned, proposals, origins) = {
        let db = database(&scratch.0);
        (owned_rows(&db), proposal_rows(&db), proposal_origins(&db))
    };
    assert_eq!(origins.len(), 3);
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        SCHEMA_VERSION
    );
    assert_eq!(owned_rows(db), owned);
    assert_eq!(proposal_rows(db), proposals);
    assert_eq!(proposal_origins(db), origins);
    let reverting: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM proposals WHERE reverted_proposal_id IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(reverting, 0);
    let workspaces: i64 = db
        .query_row("SELECT COUNT(*) FROM agent_workspaces", [], |r| r.get(0))
        .unwrap();
    assert_eq!(workspaces, 0);
    for index in [
        "proposals_conversation",
        "proposals_share_session",
        "proposals_reverted",
        "agent_workspaces_specification",
    ] {
        let present: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND name=?1)",
                [index],
                |r| r.get(0),
            )
            .unwrap();
        assert!(present, "{index}");
    }
    let violations: i64 = db
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(violations, 0);
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 27).unwrap(), StoreGeneration::Newer);
}

/// SCN-320, D14: every agent context is closed with the recorded reason `PolicyUpgrade` and kept
/// with its provider thread and continuity as evidence; the worker context is released.
#[test]
fn schema_27_upgrade_closes_every_agent_context() {
    let scratch = Scratch::new("entries-contexts");
    populated_schema_27(&scratch);
    let store = scratch.open().unwrap();
    let db = &store.connection;
    let contexts: Vec<(String, String, Option<String>, Option<String>)> = db
        .prepare(
            "SELECT conversation_id,context_id,provider_thread_id,closed_reason
             FROM agent_contexts ORDER BY conversation_id",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let closed = Some("PolicyUpgrade".to_owned());
    assert_eq!(
        contexts,
        [
            (
                "d1".into(),
                "c1".into(),
                Some("thread-1".into()),
                closed.clone()
            ),
            ("d2".into(), "c2".into(), None, closed)
        ]
    );
    let worker: (Option<String>, Option<String>) = db
        .query_row(
            "SELECT worker_context_id,worker_provider_thread_id FROM editing_specs
             WHERE specification_id='s1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(worker, (None, None));
    let continuity: String = db
        .query_row(
            "SELECT provider_thread_id FROM agent_continuity WHERE context_id='c1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(continuity, "thread-1");
    assert!(
        db.execute(
            "UPDATE agent_contexts SET closed_reason='Unknown' WHERE conversation_id='d1'",
            [],
        )
        .is_err()
    );
}

/// Queued jobs stay queued and jobs waiting for review keep waiting, with their proposals.
#[test]
fn schema_27_upgrade_keeps_queued_and_waiting_jobs() {
    let scratch = Scratch::new("entries-jobs");
    populated_schema_27(&scratch);
    let store = scratch.open().unwrap();
    let jobs: Vec<(String, String, i64)> = store
        .connection
        .prepare("SELECT id,state,ordinal FROM editing_jobs ORDER BY ordinal")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        jobs,
        [
            ("r1".into(), "Queued".into(), 3),
            ("r4".into(), "WaitingForReview".into(), 4)
        ]
    );
}

/// D20 as amended 2026-10-13: follow-ups gain no column; a waiting follow-up still waits to be
/// sent after the turn and a held one keeps its reason.
#[test]
fn schema_27_upgrade_keeps_waiting_follow_ups_as_after_turn() {
    let scratch = Scratch::new("entries-follow-ups");
    populated_schema_27(&scratch);
    let columns = |db: &Connection| -> Vec<String> {
        db.prepare("SELECT name FROM pragma_table_info('discussion_follow_ups') ORDER BY cid")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let mut before = columns(&database(&scratch.0));
    let store = scratch.open().unwrap();
    // Schema 49 adds the requester of a follow-up kept for another person's request.
    before.push("requested_by".to_owned());
    assert_eq!(columns(&store.connection), before);
    let follow_ups: Vec<(String, Option<String>)> = store
        .connection
        .prepare("SELECT id,hold_reason FROM discussion_follow_ups ORDER BY ordinal")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        follow_ups,
        [
            ("f1".into(), None),
            ("f2".into(), Some("TurnStopped".into()))
        ]
    );
}

/// A failure after the proposals rebuild rolls the whole step back: the table, its indexes, the
/// contexts and the version are as before, and no workspace table exists.
#[test]
fn a_failed_schema_27_upgrade_leaves_the_store_unmodified() {
    let scratch = Scratch::new("entries-rollback");
    populated_schema_27(&scratch);
    let db = database(&scratch.0);
    // The step fails at the workspace table, after `proposals` was rebuilt.
    db.execute_batch("CREATE INDEX agent_workspaces_specification ON messages(id);")
        .unwrap();
    let schema = schema_entries(&db);
    let rows = (owned_rows(&db), proposal_rows(&db), proposal_origins(&db));
    let contexts: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('agent_contexts')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    drop(db);
    assert!(scratch.open().is_err());
    let db = database(&scratch.0);
    assert_eq!(schema_entries(&db), schema);
    assert_eq!(
        (owned_rows(&db), proposal_rows(&db), proposal_origins(&db)),
        rows
    );
    let table = |name: &str| -> i64 {
        db.query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE type='table' AND name=?1",
            [name],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(table("agent_workspaces"), 0);
    assert_eq!(table("proposals_v28"), 0);
    let reverted: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('proposals') WHERE name='reverted_proposal_id'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(reverted, 0);
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('agent_contexts')",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        contexts
    );
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        27
    );
}

/// The upgrade runs at store open, before run recovery: the crashed `Running` row is then
/// interrupted by the usual recovery under its closed context, and its reservation is released.
#[test]
fn recovery_after_the_upgrade_interrupts_a_crashed_running_row() {
    let scratch = Scratch::new("entries-recovery");
    populated_schema_27(&scratch);
    let store = scratch.open().unwrap();
    let recovery = crate::agent::recover(&store).unwrap();
    assert!(recovery.failures.is_empty());
    assert_eq!(recovery.interrupted, [CRASHED_RUN]);
    let run: crate::agent::AgentRun = serde_json::from_str(
        &store
            .connection
            .query_row(
                "SELECT snapshot FROM agent_runs WHERE id=?1",
                [CRASHED_RUN],
                |r| r.get::<_, String>(0),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(run.status, crate::agent::AgentRunStatus::Interrupted);
    assert_eq!(run.context_id, "c2");
    let reserved: bool = store
        .connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE run_id=?1)",
            [CRASHED_RUN],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!reserved);
    let closed: Option<String> = store
        .connection
        .query_row(
            "SELECT closed_reason FROM agent_contexts WHERE conversation_id='d2'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(closed.as_deref(), Some("PolicyUpgrade"));
}

/// A populated store at schema 28: the schema 27 data upgraded once, plus the immutable evidence
/// of three turns: `m1` captured an answer turn (`r4`), `m2` was admitted for a worker request
/// (the crashed run) and `m3`, a later own message of `d1`, is not named by any run.
fn populated_schema_28(scratch: &Scratch) {
    populated_schema_27(scratch);
    let db = database(&scratch.0);
    db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
        .unwrap();
    (UPGRADES[(27 - BASELINE_VERSION) as usize].apply)(&db).unwrap();
    db.execute_batch(&format!(
        "INSERT INTO agent_captures(run_id,manifest,digest) VALUES('r4',
             '{{\"action\":{{\"intent\":\"Answer\",\"trigger_message_id\":\"m1\",\"trigger_message_version\":1}}}}','d');
         INSERT INTO agent_admissions(run_id,input,digest) VALUES('{CRASHED_RUN}',
             '{{\"manifest\":{{\"action\":{{\"intent\":\"PrepareWorkerRequest\",\"trigger_message_id\":\"m2\",\"trigger_message_version\":1}}}}}}','d');
         INSERT INTO messages(id,conversation_id,version,actor) VALUES('m3','d1',1,'local-human');
         INSERT INTO message_versions(message_id,version,body,actor,recorded_at)
             VALUES('m3',1,'Later','local-human','2026-01-03T00:00:00.000Z');
         PRAGMA user_version=28; COMMIT; PRAGMA foreign_keys=ON;"
    ))
    .unwrap();
}

/// Schema 29 (SPEC-018 T6) adds the addressed agent of a message: every message and version is
/// kept, the own message that triggered an answer turn is marked as sent to the own agent with
/// Ask, a worker request and an unnamed message stay unmarked, and a schema 28 build refuses the
/// upgraded store as newer.
#[test]
fn schema_28_upgrade_keeps_messages_and_marks_those_sent_to_the_agent() {
    let scratch = Scratch::new("addressed-upgrade");
    populated_schema_28(&scratch);
    let owned = owned_rows(&database(&scratch.0));
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        SCHEMA_VERSION
    );
    assert_eq!(owned_rows(db), owned);
    let addressed: Vec<(String, Option<String>, Option<String>)> = db
        .prepare("SELECT id,addressed_action,addressed_agent_owner FROM messages ORDER BY ordinal")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        addressed,
        [
            ("m1".into(), Some("ask".into()), Some("self".into())),
            ("m2".into(), None, None),
            ("m3".into(), None, None),
        ]
    );
    // Both columns are set or neither.
    assert!(
        db.execute(
            "UPDATE messages SET addressed_action='ask' WHERE id='m3'",
            []
        )
        .is_err()
    );
    let violations: i64 = db
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(violations, 0);
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 28).unwrap(), StoreGeneration::Newer);
}

/// Schema 30 (SPEC-018 T7) adds who can read a discussion: every discussion and draft is kept
/// and stays visible to everyone, a value other than `everyone` or `only_me` is refused, and a
/// schema 29 build refuses the upgraded store as newer.
#[test]
fn schema_29_upgrade_keeps_discussions_visible_to_everyone() {
    let scratch = Scratch::new("visibility-upgrade");
    populated_schema_28(&scratch);
    let owned = owned_rows(&database(&scratch.0));
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), owned);
    let visibilities: Vec<String> = db
        .prepare("SELECT visibility FROM conversations UNION ALL SELECT visibility FROM drafts")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(!visibilities.is_empty());
    assert!(
        visibilities
            .iter()
            .all(|visibility| visibility == "everyone")
    );
    assert!(
        db.execute("UPDATE conversations SET visibility='peers'", [])
            .is_err()
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 29).unwrap(), StoreGeneration::Newer);
}

/// Schema 31 (SPEC-018 T9) adds the owners' outcomes of messages, the device's "Let others talk
/// to my agent" (one row, "Ask me each time") and a per-person override: every existing row is
/// kept, nothing is decided, nobody has an override, the own person may never have one, and a
/// schema 30 build refuses the upgraded store as newer.
#[test]
fn schema_30_upgrade_keeps_rows_and_asks_each_time() {
    let scratch = Scratch::new("agent-talk-upgrade");
    populated_schema_28(&scratch);
    let owned = owned_rows(&database(&scratch.0));
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), owned);
    let policy: String = db
        .query_row("SELECT policy FROM agent_talk_settings", [], |r| r.get(0))
        .unwrap();
    assert_eq!(policy, "ask_each_time");
    let outcomes: i64 = db
        .query_row("SELECT COUNT(*) FROM message_agent_outcomes", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(outcomes, 0);
    let overrides: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM people WHERE agent_talk IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(overrides, 0);
    assert!(
        db.execute(
            "UPDATE people SET agent_talk='without_asking' WHERE id='self'",
            []
        )
        .is_err()
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 30).unwrap(), StoreGeneration::Newer);
}

/// A populated store at schema 31: the schema 28 data upgraded by the addressed agent,
/// visibility and agent request steps, with one owner's outcome and "Without asking".
fn populated_schema_31(scratch: &Scratch) {
    populated_schema_28(scratch);
    let db = database(&scratch.0);
    db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
        .unwrap();
    for version in 28..31 {
        (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
    }
    db.execute_batch(
        "INSERT INTO message_agent_outcomes(message_id,agent_owner,outcome) VALUES('m3','self','declined');
         UPDATE agent_talk_settings SET policy='without_asking';
         PRAGMA user_version=31; COMMIT; PRAGMA foreign_keys=ON;",
    )
    .unwrap();
}

fn agent_request_rows(db: &Connection) -> (Vec<String>, String) {
    let outcomes = db
        .prepare(
            "SELECT json_array(message_id,agent_owner,outcome) FROM message_agent_outcomes
             ORDER BY message_id",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let policy = db
        .query_row("SELECT policy FROM agent_talk_settings", [], |r| r.get(0))
        .unwrap();
    (outcomes, policy)
}

/// Schema 32 adds the record of requests your agent could not start without asking: every
/// existing row (outcomes and the policy included) is kept, the new table starts empty, a
/// failure goes with its message, and a schema 31 build refuses the upgraded store as newer.
#[test]
fn schema_31_upgrade_keeps_rows_and_records_no_failed_start() {
    let scratch = Scratch::new("auto-start-failure-upgrade");
    populated_schema_31(&scratch);
    let (owned, requests) = {
        let db = database(&scratch.0);
        (owned_rows(&db), agent_request_rows(&db))
    };
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        SCHEMA_VERSION
    );
    assert_eq!(owned_rows(db), owned);
    assert_eq!(agent_request_rows(db), requests);
    let failures = |db: &Connection| -> i64 {
        db.query_row(
            "SELECT COUNT(*) FROM agent_request_auto_start_failures",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(failures(db), 0);
    db.execute(
        "INSERT INTO agent_request_auto_start_failures(message_id,error_code) VALUES('m2','unavailable')",
        [],
    )
    .unwrap();
    db.execute_batch(
        "DELETE FROM message_versions WHERE message_id='m2'; DELETE FROM messages WHERE id='m2';",
    )
    .unwrap();
    assert_eq!(failures(db), 0, "a failure goes with its message");
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 31).unwrap(), StoreGeneration::Newer);
}

/// Schema 33 adds the record of changes auto-accept held for review (SPEC-020 D9), a new, empty
/// table, and the message an agent answer replies to (D11), a nullable column that existing
/// messages leave empty and a person's message never sets, and rebuilds the owners' outcomes so an
/// approved request whose run did not finish can be recorded (D6), every outcome kept, and the
/// repository instructions each agent context holds (decision 3), which no existing context has on
/// record; a schema 32 build refuses the upgraded store.
#[test]
fn schema_33_upgrade_records_no_held_change_and_no_reply() {
    let scratch = Scratch::new("held-proposals-upgrade");
    populated_schema_31(&scratch);
    let (owned, requests) = {
        let db = database(&scratch.0);
        (owned_rows(&db), agent_request_rows(&db))
    };
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), owned);
    assert_eq!(agent_request_rows(db), requests);
    db.execute(
        "UPDATE message_agent_outcomes SET outcome='unfinished' WHERE message_id='m3'",
        [],
    )
    .unwrap();
    assert!(
        db.execute(
            "UPDATE message_agent_outcomes SET outcome='lost' WHERE message_id='m3'",
            [],
        )
        .is_err(),
        "only known outcomes are stored"
    );
    let held: i64 = db
        .query_row("SELECT COUNT(*) FROM held_proposals", [], |r| r.get(0))
        .unwrap();
    assert_eq!(held, 0);
    let replies: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM messages WHERE replies_to IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(replies, 0);
    assert!(
        db.execute("UPDATE messages SET replies_to='m1' WHERE id='m3'", [])
            .is_err(),
        "a person's message never replies"
    );
    let held_instructions: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM agent_continuity WHERE delivered IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(held_instructions, 0);
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 32).unwrap(), StoreGeneration::Newer);
}

/// Schema 34 adds the dismissed run failures, a new, empty table: every existing row is kept and a
/// schema 33 build refuses the upgraded store.
#[test]
fn schema_34_upgrade_keeps_rows_and_dismisses_no_failure() {
    let scratch = Scratch::new("run-dismissals-upgrade");
    populated_schema_31(&scratch);
    let owned = owned_rows(&database(&scratch.0));
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), owned);
    let dismissed: i64 = db
        .query_row("SELECT COUNT(*) FROM agent_run_dismissals", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(dismissed, 0);
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 33).unwrap(), StoreGeneration::Newer);
}

/// Schema 35 adds the replies an agent answer suggests (SPEC-026 D15), a nullable column that
/// existing messages leave empty and a person's message never sets: every existing row is kept and
/// a schema 34 build refuses the upgraded store.
#[test]
fn schema_35_upgrade_keeps_messages_without_suggested_replies() {
    let scratch = Scratch::new("suggested-replies-upgrade");
    populated_schema_31(&scratch);
    let owned = owned_rows(&database(&scratch.0));
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), owned);
    let suggested: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM messages WHERE suggested_replies IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(suggested, 0);
    assert!(
        db.execute(
            "UPDATE messages SET suggested_replies='[\"Yes\"]' WHERE id='m3'",
            []
        )
        .is_err(),
        "a person's message suggests no replies"
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 34).unwrap(), StoreGeneration::Newer);
}

/// Schema 36 replaces the repository instructions digest of each agent context with the record of
/// what it has received (SPEC-026 D4, D7), carrying the digest over; a context without one has
/// nothing on record, and a schema 35 build refuses the upgraded store.
#[test]
fn schema_36_upgrade_carries_the_repository_instructions_into_the_delivered_record() {
    let scratch = Scratch::new("delivered-upgrade");
    populated_schema_31(&scratch);
    {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        for version in 31..35 {
            (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        }
        db.execute_batch(
            "INSERT INTO agent_continuity(context_id,instructions_digest) VALUES('held','sha256:rules');
             INSERT INTO agent_continuity(context_id) VALUES('none');
             PRAGMA user_version=35; COMMIT; PRAGMA foreign_keys=ON;",
        )
        .unwrap();
    }
    let owned = owned_rows(&database(&scratch.0));
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), owned);
    let delivered = |context: &str| -> Option<String> {
        db.query_row(
            "SELECT delivered FROM agent_continuity WHERE context_id=?1",
            [context],
            |r| r.get(0),
        )
        .unwrap()
    };
    let held: serde_json::Value = serde_json::from_str(&delivered("held").unwrap()).unwrap();
    assert_eq!(
        held,
        serde_json::json!({"instructions_digest": null,
            "repository_instructions_digest": "sha256:rules", "paths_digest": null,
            "inline_digest": null, "review_note": false, "web": null})
    );
    assert_eq!(delivered("none"), None);
    assert!(
        db.prepare("SELECT instructions_digest FROM agent_continuity")
            .is_err(),
        "the digest lives in the record only"
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 35).unwrap(), StoreGeneration::Newer);
}

/// Schema 37 adds the attachment records and their draft revision, message and follow-up links,
/// new and empty tables: every existing row is kept, a message's links go with the message and a
/// record with its last link, and a schema 36 build refuses the upgraded store.
#[test]
fn schema_37_upgrade_keeps_rows_and_attaches_nothing() {
    let scratch = Scratch::new("attachments-upgrade");
    populated_schema_31(&scratch);
    let owned = owned_rows(&database(&scratch.0));
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), owned);
    let count = |table: &str| -> i64 {
        db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    };
    for table in [
        "attachments",
        "draft_attachments",
        "message_attachments",
        "follow_up_attachments",
    ] {
        assert_eq!(count(table), 0, "{table}");
    }
    let digest = "a".repeat(64);
    db.execute_batch(&format!(
        "INSERT INTO attachments(id,digest,name,media_type,bytes) VALUES('shared','{digest}','a.txt','text/plain',1);
         INSERT INTO message_attachments(message_id,ordinal,attachment_id) VALUES('m2',0,'shared'),('m3',0,'shared');"
    ))
    .unwrap();
    assert!(
        db.execute(
            "INSERT INTO message_attachments(message_id,ordinal,attachment_id) VALUES('missing',0,'shared')",
            [],
        )
        .is_err(),
        "a link names an existing message"
    );
    db.execute_batch(
        "DELETE FROM message_versions WHERE message_id='m2'; DELETE FROM messages WHERE id='m2';",
    )
    .unwrap();
    assert_eq!((count("message_attachments"), count("attachments")), (1, 1));
    db.execute_batch(
        "DELETE FROM message_versions WHERE message_id='m3'; DELETE FROM messages WHERE id='m3';",
    )
    .unwrap();
    assert_eq!((count("message_attachments"), count("attachments")), (0, 0));
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 36).unwrap(), StoreGeneration::Newer);
}

/// Schema 38 adds the reported cost ledger, filled from the session costs the runs' stored context
/// observations hold, in run order: a later run of the same session adds only its growth, and an
/// unreadable stored cost is not counted. Every existing row is kept, and a schema 37 build
/// refuses the upgraded store.
#[test]
fn schema_38_upgrade_records_the_stored_session_costs_once() {
    let scratch = Scratch::new("cost-ledger-upgrade");
    populated_schema_31(&scratch);
    {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        for version in 31..37 {
            (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        }
        let run = |id: &str, amount: &str| {
            format!(
                r#"{{"run_id":"{id}","context_id":"c1","context_usage":{{"model":{{"provider":"opencode","model_id":"m"}},"observed_at":"2026-10-23T10:00:00Z","session_cost":{{"amount":"{amount}","currency":"USD"}}}}}}"#
            )
        };
        for (id, amount) in [("ra", "0.5"), ("rb", "0.75"), ("rc", "x")] {
            db.execute(
                "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,'d1',?2)",
                rusqlite::params![id, run(id, amount)],
            )
            .unwrap();
        }
        db.execute_batch("PRAGMA user_version=37; COMMIT; PRAGMA foreign_keys=ON;")
            .unwrap();
    }
    let owned = owned_rows(&database(&scratch.0));
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), owned);
    let rows = db
        .prepare(
            "SELECT run_id,provider,context_id,conversation_id,baseline,amount FROM reported_costs ORDER BY sequence",
        )
        .unwrap()
        .query_map([], |r| {
            Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?])
        })
        .unwrap()
        .collect::<Result<Vec<[String; 6]>, _>>()
        .unwrap();
    assert_eq!(
        rows,
        [
            ["ra", "opencode", "c1", "d1", "0", "0.5"],
            ["rb", "opencode", "c1", "d1", "0.5", "0.75"],
        ]
        .map(|row| row.map(str::to_owned))
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 37).unwrap(), StoreGeneration::Newer);
}

/// Schema 39 reserves asks beside the discussion's turn apart from it: every existing reservation
/// is no ask and keeps its row, a discussion holds at most one ask reservation, and an ask
/// reservation stands beside the discussion's personal one. Every existing row is kept, no run is
/// an ask, and a schema 38 build refuses the upgraded store.
#[test]
fn schema_39_upgrade_reserves_asks_apart_from_the_discussions_turn() {
    let scratch = Scratch::new("ask-reservation-upgrade");
    populated_schema_31(&scratch);
    {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        for version in 31..38 {
            (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        }
        for run in ["ask-1", "ask-2"] {
            db.execute(
                "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,'d1','{}')",
                [run],
            )
            .unwrap();
        }
        db.execute_batch("PRAGMA user_version=38; COMMIT; PRAGMA foreign_keys=ON;")
            .unwrap();
    }
    let owned = owned_rows(&database(&scratch.0));
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), owned);
    let (reservations, asks): (i64, i64) = db
        .query_row(
            "SELECT COUNT(*),COALESCE(SUM(ask),0) FROM agent_reservations
             WHERE conversation_id='d1' AND editing_worker=0",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (reservations, asks),
        (1, 0),
        "the discussion's existing personal reservation is no ask"
    );
    let asks: i64 = db
        .query_row("SELECT COUNT(*) FROM agent_asks", [], |row| row.get(0))
        .unwrap();
    assert_eq!(asks, 0);
    let reserve = |run: &str| {
        db.execute(
            "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,project_id,owner_id,ask)
             SELECT ?1,id,specification_id,project_id,'self',1 FROM conversations WHERE id='d1'",
            [run],
        )
    };
    reserve("ask-1").expect("an ask is reserved beside the discussion's turn");
    assert!(
        reserve("ask-2").is_err(),
        "a discussion holds one ask reservation"
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 38).unwrap(), StoreGeneration::Newer);
}

/// Schema 56 adds the second agent: no existing message or reservation is its, every existing row
/// is kept, its reservation stands beside the discussion's own, and a schema 55 build refuses the
/// upgraded store.
#[test]
fn schema_56_upgrade_adds_the_second_agent_and_keeps_every_row() {
    let scratch = Scratch::new("companion-upgrade");
    populated_schema_31(&scratch);
    let db = upgraded_through(&scratch, 31, 55);
    db.execute(
        "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES('second','d1','{}')",
        [],
    )
    .unwrap();
    let rows = |db: &Connection| {
        let text = |sql: &str| -> Vec<String> {
            db.prepare(sql)
                .unwrap()
                .query_map([], |row| row.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };
        (
            owned_rows(db),
            text(
                "SELECT id||version||actor||COALESCE(replies_to,'') FROM messages ORDER BY ordinal",
            ),
            text(
                "SELECT run_id||conversation_id||owner_id FROM agent_reservations ORDER BY run_id",
            ),
        )
    };
    let before = rows(&db);
    drop(db);
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(rows(db), before);
    let count = |sql: &str| -> i64 { db.query_row(sql, [], |row| row.get(0)).unwrap() };
    assert_eq!(
        count("SELECT COUNT(*) FROM messages WHERE companion_id IS NOT NULL"),
        0
    );
    assert_eq!(
        count("SELECT COUNT(*) FROM agent_reservations WHERE companion_id IS NOT NULL"),
        0
    );
    assert_eq!(
        count(
            "SELECT COUNT(*) FROM agent_reservations WHERE conversation_id='d1' AND editing_worker=0"
        ),
        1
    );
    db.execute(
        "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,project_id,owner_id,companion_id)
         SELECT 'second',id,specification_id,project_id,'self','guest' FROM conversations WHERE id='d1'",
        [],
    )
    .expect("the second agent's run stands beside the discussion's turn");
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 55).unwrap(), StoreGeneration::Newer);
}

/// Schema 57 adds the setting that allows a second agent: allowed at first, every second agent is
/// kept, and a schema 56 build refuses the upgraded store.
#[test]
fn schema_57_upgrade_allows_a_second_agent_and_keeps_every_one() {
    let scratch = Scratch::new("second-agent-setting-upgrade");
    populated_schema_31(&scratch);
    let db = upgraded_through(&scratch, 31, 56);
    db.execute(
        "INSERT INTO discussion_companions(id,conversation_id,model,reasoning_effort,context_id,exchange)
         VALUES('guest','d1','{}','high','context','token')",
        [],
    )
    .unwrap();
    let before = owned_rows(&db);
    drop(db);
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), before);
    let kept: (String, i64) = db
        .query_row(
            "SELECT d.id,s.enabled FROM discussion_companions d, second_agent_settings s",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(kept, ("guest".into(), 1));
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 56).unwrap(), StoreGeneration::Newer);
}

#[test]
fn a_failed_schema_32_upgrade_leaves_the_schema_31_store_unmodified() {
    let scratch = Scratch::new("auto-start-failure-rollback");
    populated_schema_31(&scratch);
    let db = database(&scratch.0);
    // The step fails at its trigger, after its table was created.
    db.execute_batch(
        "CREATE TRIGGER agent_request_auto_start_failure_message_deleted AFTER INSERT ON projects
         BEGIN SELECT 1; END;",
    )
    .unwrap();
    let schema = schema_entries(&db);
    let rows = (owned_rows(&db), agent_request_rows(&db));
    drop(db);
    assert!(scratch.open().is_err());
    let db = database(&scratch.0);
    assert_eq!(schema_entries(&db), schema);
    assert_eq!((owned_rows(&db), agent_request_rows(&db)), rows);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        31
    );
}

/// Schema 40 stores every composer choice in the current encoding (SPEC-020 D1): a schema 39
/// `mode` becomes the recipient `to` (`comment` → chat, `agent` and `ask` → your own agent), its
/// `request_action` is dropped and every other member is kept. Rows already current, with an
/// unknown mode or that are not JSON are left as they are, so the unreadable ones stay a typed
/// read error. A schema 39 build refuses the upgraded store.
#[test]
fn schema_40_upgrade_stores_the_composer_recipient_in_place_of_the_mode() {
    let scratch = Scratch::new("composer-recipient-upgrade");
    populated_schema_31(&scratch);
    let rows = [
        (
            "model",
            r#"{"mode":"comment","model":{"model":{"provider":"claude","model_id":"claude-sonnet-5-5"},"reasoning_effort":"high"},"automatically_apply_edits":null}"#,
            Some(
                r#"{"model":{"model":{"provider":"claude","model_id":"claude-sonnet-5-5"},"reasoning_effort":"high"},"to":{"kind":"chat"}}"#,
            ),
        ),
        (
            "ask",
            r#"{"mode":"ask","model":null}"#,
            Some(r#"{"model":null,"to":{"kind":"own_agent"}}"#),
        ),
        (
            "agent",
            r#"{"mode":"agent","model":null,"automatically_apply_edits":true}"#,
            Some(r#"{"model":null,"to":{"kind":"own_agent"},"mode":"ask"}"#),
        ),
        (
            "request",
            r#"{"mode":"comment","model":null,"request_action":"edit"}"#,
            Some(r#"{"model":null,"to":{"kind":"chat"}}"#),
        ),
        ("unknown", r#"{"mode":"later","model":null}"#, None),
        ("invalid", r#"{"mode":"comment""#, None),
        (
            "current",
            r#"{"to":{"kind":"person_agent","person_id":"p2"},"model":null,"automatically_apply_edits":false}"#,
            Some(r#"{"to":{"kind":"person_agent","person_id":"p2"},"model":null,"mode":"ask"}"#),
        ),
    ];
    {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        for version in 31..39 {
            (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        }
        for (id, preferences, _) in rows {
            db.execute(
                "INSERT INTO conversations(id,specification_id,title,scope,composer_preferences)
                 VALUES(?1,'s1','t','global',?2)",
                [format!("c-{id}"), preferences.to_owned()],
            )
            .unwrap();
            db.execute(
                "INSERT INTO drafts(id,specification_id,revision,scope,composer_preferences)
                 VALUES(?1,'s1',1,'global',?2)",
                [format!("u-{id}"), preferences.to_owned()],
            )
            .unwrap();
        }
        // A reply draft inserted without its choices holds the column default.
        db.execute(
            "INSERT INTO drafts(id,specification_id,conversation_id,revision,scope)
             VALUES('r-default','s1','c-current',1,'global')",
            [],
        )
        .unwrap();
        db.execute_batch("PRAGMA user_version=39; COMMIT; PRAGMA foreign_keys=ON;")
            .unwrap();
    }
    let store = scratch.open().unwrap();
    let db = &store.connection;
    let stored = |table: &str, id: String| -> String {
        db.query_row(
            &format!("SELECT composer_preferences FROM {table} WHERE id=?1"),
            [id],
            |row| row.get(0),
        )
        .unwrap()
    };
    for (id, old, upgraded) in rows {
        for (table, row) in [
            ("conversations", format!("c-{id}")),
            ("drafts", format!("u-{id}")),
        ] {
            assert_eq!(stored(table, row), upgraded.unwrap_or(old), "{table} {id}");
        }
    }
    assert_eq!(
        stored("drafts", "r-default".into()),
        r#"{"model":null,"to":{"kind":"chat"}}"#
    );
    let unreadable = |table: &str| -> Vec<String> {
        db.prepare(&format!(
            "SELECT id,composer_preferences FROM {table} ORDER BY id"
        ))
        .unwrap()
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, crate::conversations::ComposerPreferences>(1)
                    .is_ok(),
            ))
        })
        .unwrap()
        .filter_map(|row| {
            let (id, readable) = row.unwrap();
            (!readable).then_some(id)
        })
        .collect()
    };
    assert_eq!(unreadable("conversations"), ["c-invalid", "c-unknown"]);
    assert_eq!(unreadable("drafts"), ["u-invalid", "u-unknown"]);
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 39).unwrap(), StoreGeneration::Newer);
}

/// Schema 41 adds the automatic fixes of a validator's problems (SPEC-031 D44), a new table that
/// starts empty: every existing row is kept and a schema 40 build refuses the upgraded store.
#[test]
fn schema_41_upgrade_keeps_rows_and_records_no_automatic_fix() {
    let scratch = Scratch::new("automatic-fixes-upgrade");
    populated_schema_31(&scratch);
    let owned = owned_rows(&database(&scratch.0));
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), owned);
    let fixes: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM agent_validator_corrections",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(fixes, 0);
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 40).unwrap(), StoreGeneration::Newer);
}

/// Schema 42 adds the design drafts, sent design requests, their places, pictures and checks, new
/// and empty tables: every row of a schema 41 store is kept, a message's picture rows go with the
/// message (and its attachment links with them), the cut actions and place kinds are refused, and
/// a schema 41 build refuses the upgraded store.
#[test]
fn schema_42_upgrade_keeps_rows_and_adds_empty_design_tables() {
    let scratch = Scratch::new("design-requests-upgrade");
    populated_schema_31(&scratch);
    {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        for version in 31..41 {
            (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        }
        db.execute_batch("PRAGMA user_version=41; COMMIT; PRAGMA foreign_keys=ON;")
            .unwrap();
    }
    let owned = owned_rows(&database(&scratch.0));
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), owned);
    let count = |table: &str| -> i64 {
        db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    };
    for table in [
        "design_drafts",
        "design_requests",
        "design_places",
        "design_pictures",
    ] {
        assert_eq!(count(table), 0, "{table}");
    }
    let request = |message: &str, action: &str| {
        db.execute(
            "INSERT INTO design_requests(message_id,relative_path,action,viewport_width,
                viewport_height,blocked,loaded_paths)
             VALUES(?1,'home.html',?2,393,852,'[]','[]')",
            [message, action],
        )
    };
    request("m2", "Polish").unwrap();
    assert!(request("m3", "Match").is_err(), "a cut action is refused");
    let place = |kind: &str| {
        db.execute(
            "INSERT INTO design_places(owner_kind,owner_id,number,kind,specification_id,
                screen_path,source_revision,evidence,evidence_digest,words,details)
             VALUES('Message','m2',1,?1,'s1','home.html','r','{}','d','Tighter','{}')",
            [kind],
        )
    };
    assert!(place("Sketch").is_err(), "a cut place kind is refused");
    place("Element").unwrap();
    let digest = "a".repeat(64);
    db.execute_batch(&format!(
        "INSERT INTO attachments(id,digest,name,media_type,bytes) VALUES('p1','{digest}','screen-1.png','image/png',1);
         INSERT INTO message_attachments(message_id,ordinal,attachment_id) VALUES('m2',0,'p1');
         INSERT INTO design_pictures(message_id,ordinal,role,screen_path,attachment_ordinal)
             VALUES('m2',1,'Request','home.html',0);
         INSERT INTO design_pictures(message_id,ordinal,role,screen_path,no_picture_reason)
             VALUES('m2',2,'Request','other.html','The screen did not load');
         INSERT INTO design_pictures(message_id,ordinal,role,screen_path,attachment_ordinal)
             VALUES('m3',1,'LookAgain','home.html',0);"
    ))
    .unwrap();
    assert!(
        db.execute(
            "INSERT INTO design_pictures(message_id,ordinal,role,screen_path) VALUES('m2',3,'Request','x.html')",
            [],
        )
        .is_err(),
        "a picture row has an attachment or the reason it has none"
    );
    db.execute_batch(
        "DELETE FROM message_versions WHERE message_id='m2'; DELETE FROM messages WHERE id='m2';",
    )
    .unwrap();
    assert_eq!(
        (
            count("design_pictures"),
            count("message_attachments"),
            count("attachments")
        ),
        (1, 0, 0)
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 41).unwrap(), StoreGeneration::Newer);
}

/// Schema 43 adds the own change operations and local history tables and rebuilds
/// `source_reservations` so a reservation names a proposal application or an own change: every
/// reservation of a schema 42 store is kept with its rowid, a reservation names exactly one
/// operation, and a schema 42 build refuses the upgraded store.
#[test]
fn schema_43_upgrade_keeps_reservations_and_adds_own_changes_and_local_history() {
    let scratch = Scratch::new("own-changes-upgrade");
    populated_schema_31(&scratch);
    {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        for version in 31..42 {
            (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        }
        db.execute_batch(
            "INSERT INTO source_operations(id,proposal_id,specification_id,journal)
                 VALUES('op1','p1','s1','{}');
             INSERT INTO source_reservations(rowid,specification_id,operation_id)
                 VALUES(7,'s1','op1');
             PRAGMA user_version=42; COMMIT; PRAGMA foreign_keys=ON;",
        )
        .unwrap();
    }
    let owned = owned_rows(&database(&scratch.0));
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), owned);
    let reservations = db
        .prepare("SELECT rowid,specification_id,operation_id,own_change_operation_id FROM source_reservations")
        .unwrap()
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(reservations, [(7, "s1".into(), Some("op1".into()), None)]);
    for table in ["own_change_operations", "local_history"] {
        assert_eq!(
            db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0,
            "{table}"
        );
    }
    db.execute_batch("PRAGMA foreign_keys=OFF;").unwrap();
    assert!(
        db.execute(
            "INSERT INTO source_reservations(specification_id) VALUES('s2')",
            []
        )
        .is_err(),
        "a reservation names an operation"
    );
    assert!(
        db.execute(
            "INSERT INTO source_reservations(specification_id,operation_id,own_change_operation_id)
             VALUES('s2','op2','own2')",
            [],
        )
        .is_err(),
        "a reservation names one operation"
    );
    db.execute(
        "INSERT INTO source_reservations(specification_id,own_change_operation_id) VALUES('s2','own2')",
        [],
    )
    .unwrap();
    assert!(
        db.execute(
            "INSERT INTO local_history(specification_id,relative_path,recorded_at,local_day,kind,summary)
             VALUES('s1','a.md','t','d','Sketch','x')",
            [],
        )
        .is_err(),
        "an unknown kind is refused"
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 42).unwrap(), StoreGeneration::Newer);
}

/// Schema 44 adds the project's design-system setting: every project keeps its row and has no
/// design system, the column names a specification, and a schema 43 build refuses the upgraded
/// store.
#[test]
fn schema_44_upgrade_keeps_projects_without_a_design_system() {
    let scratch = Scratch::new("design-system-upgrade");
    populated_schema_31(&scratch);
    let project_row = "SELECT json_array(id,identity,path,label,roots,ordinal,opened,
        catalog_generation,trust) FROM projects ORDER BY id";
    let before = {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        for version in 31..43 {
            (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        }
        db.execute_batch("PRAGMA user_version=43; COMMIT; PRAGMA foreign_keys=ON;")
            .unwrap();
        db.query_row(project_row, [], |row| row.get::<_, String>(0))
            .unwrap()
    };
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(
        db.query_row(project_row, [], |row| row.get::<_, String>(0))
            .unwrap(),
        before
    );
    assert_eq!(
        db.query_row("SELECT design_system FROM projects", [], |row| row
            .get::<_, Option<String>>(0))
            .unwrap(),
        None
    );
    db.execute("UPDATE projects SET design_system='s1'", [])
        .unwrap();
    assert!(
        db.execute("UPDATE projects SET design_system='absent'", [])
            .is_err(),
        "the setting names a specification"
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 43).unwrap(), StoreGeneration::Newer);
}

/// Schema 45 (SPEC-033) adds the excerpt replies of draft revisions, follow-ups and messages and
/// the side chats' links: every row of a schema 44 store is kept, the new tables start empty, each
/// holder's rows go with it by trigger, and a schema 44 build refuses the upgraded store.
#[test]
fn schema_45_upgrade_keeps_rows_and_adds_excerpt_replies_and_side_chats() {
    let scratch = Scratch::new("excerpt-replies-upgrade");
    populated_schema_31(&scratch);
    let owned = {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        for version in 31..44 {
            (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        }
        db.execute_batch("PRAGMA user_version=44; COMMIT; PRAGMA foreign_keys=ON;")
            .unwrap();
        owned_rows(&db)
    };
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(owned_rows(db), owned);
    let tables = [
        "draft_excerpt_replies",
        "follow_up_excerpt_replies",
        "message_excerpt_replies",
        "side_chats",
        "draft_side_chats",
    ];
    for table in tables {
        assert_eq!(
            db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0,
            "{table}"
        );
    }
    db.execute_batch(
        "PRAGMA foreign_keys=OFF;
         INSERT INTO discussion_follow_ups(id,conversation_id,body,mode) VALUES('f45','d1','','Ask');
         INSERT INTO draft_excerpt_replies VALUES('dr1',2,0,'m2','Quoted','Note');
         INSERT INTO follow_up_excerpt_replies VALUES('f45',0,'m2','Quoted','');
         INSERT INTO message_excerpt_replies VALUES('m1',0,'m2','Quoted','Note');
         INSERT INTO draft_side_chats VALUES('dr1','d2','m2','Quoted');
         INSERT INTO side_chats(conversation_id,parent_conversation_id,parent_message_id,excerpt)
             VALUES('d1','d2','m2','Quoted');",
    )
    .unwrap();
    assert!(
        db.execute(
            "INSERT INTO message_excerpt_replies VALUES('m1',1,'m2','','')",
            []
        )
        .is_err(),
        "an excerpt is not empty"
    );
    db.execute_batch(
        "DELETE FROM messages WHERE id='m1';
         DELETE FROM discussion_follow_ups WHERE id='f45';
         DELETE FROM draft_versions WHERE draft_id='dr1';
         DELETE FROM drafts WHERE id='dr1';
         PRAGMA foreign_keys=ON;",
    )
    .unwrap();
    for table in &tables[..tables.len() - 2] {
        assert_eq!(
            db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0,
            "{table} rows go with their holder"
        );
    }
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM draft_side_chats", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0,
        "a draft's link goes with the draft"
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 44).unwrap(), StoreGeneration::Newer);
}

/// Schema 46 (SPEC-034 D8): `design_places` is rebuilt with every row kept so a place may be a
/// point, `design_pictures` gains an empty `place` column, and a schema 45 build refuses the store.
#[test]
fn schema_46_upgrade_keeps_design_places_and_admits_points_and_close_ups() {
    let scratch = Scratch::new("design-points-upgrade");
    populated_schema_31(&scratch);
    let place_row = "SELECT json_group_array(json_array(owner_kind,owner_id,number,kind,
        specification_id,screen_path,screen_node,source_revision,evidence,evidence_digest,words,
        details)) FROM design_places";
    let before = {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        for version in 31..45 {
            (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        }
        db.execute_batch(
            "INSERT INTO design_places VALUES('Draft','d',1,'Area','s1','a.html',NULL,'r','{}',
                 'digest','roomier','{}');
             INSERT INTO design_pictures(message_id,ordinal,role,screen_path,attachment_ordinal)
                 VALUES('m1',1,'Request','a.html',1);
             PRAGMA user_version=45; COMMIT; PRAGMA foreign_keys=ON;",
        )
        .unwrap();
        db.query_row(place_row, [], |row| row.get::<_, String>(0))
            .unwrap()
    };
    let store = scratch.open().unwrap();
    let db = &store.connection;
    assert_eq!(
        db.query_row(place_row, [], |row| row.get::<_, String>(0))
            .unwrap(),
        before
    );
    assert_eq!(
        db.query_row("SELECT place FROM design_pictures", [], |row| row
            .get::<_, Option<i64>>(0))
            .unwrap(),
        None
    );
    db.execute(
        "INSERT INTO design_places VALUES('Draft','d',2,'Point','s1','a.html',NULL,'r','{}',
             'digest','','{}')",
        [],
    )
    .unwrap();
    assert!(
        db.execute(
            "INSERT INTO design_places VALUES('Draft','d',3,'Pin','s1','a.html',NULL,'r','{}',
                 'digest','','{}')",
            [],
        )
        .is_err(),
        "an unknown kind is refused"
    );
    assert!(
        db.execute("UPDATE design_pictures SET place=25", [])
            .is_err(),
        "a close-up names place 1 to 24"
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 45).unwrap(), StoreGeneration::Newer);
}

/// Schema 47 (SPEC-035 D4, D6): a stored choice's own automatic edit approval becomes its access
/// (`true` → Edit automatically, `false` → Review changes); without one, its specification's own
/// approval is carried over; a choice that already names an access or is not JSON is kept. The
/// per-specification column, the conflict policy of saved options and agent reconciliation are
/// dropped; jobs keep their rows, and a schema 46 build refuses the upgraded store.
#[test]
fn schema_47_upgrade_carries_edit_approval_into_access_and_drops_reconciliation() {
    let scratch = Scratch::new("access-upgrade");
    populated_schema_31(&scratch);
    let rows = [
        (
            "own-true",
            r#"{"to":{"kind":"own_agent"},"model":null,"automatically_apply_edits":true}"#,
        ),
        (
            "own-false",
            r#"{"to":{"kind":"own_agent"},"model":null,"automatically_apply_edits":false}"#,
        ),
        (
            "own-null",
            r#"{"to":{"kind":"chat"},"model":null,"automatically_apply_edits":null}"#,
        ),
        ("absent", r#"{"to":{"kind":"chat"},"model":null}"#),
        (
            "current",
            r#"{"to":{"kind":"chat"},"model":null,"access":"full_access","automatically_apply_edits":false}"#,
        ),
        ("invalid", r#"{"to":"#),
    ];
    let jobs = {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        for version in 31..46 {
            (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        }
        for (id, preferences) in rows {
            db.execute(
                "INSERT INTO conversations(id,specification_id,title,scope,composer_preferences)
                 VALUES(?1,'s1','t','global',?2)",
                [format!("c-{id}"), preferences.to_owned()],
            )
            .unwrap();
            db.execute(
                "INSERT INTO drafts(id,specification_id,revision,scope,composer_preferences)
                 VALUES(?1,'s1',1,'global',?2)",
                [format!("u-{id}"), preferences.to_owned()],
            )
            .unwrap();
        }
        db.execute_batch(
            "UPDATE editing_specs SET automatically_apply_edits=1,
                 options='{\"default_mode\":\"ParallelSessions\",\"conflict_policy\":\"CleanMerge\",\"fresh_context\":true,\"worker_model\":null,\"worker_reasoning\":null}'
                 WHERE specification_id='s1';
             UPDATE editing_jobs SET reconciliation_run_id='r1',reconciliation_proposal_id='p1';
             INSERT INTO agent_reconciliation_requests VALUES('r1','p1','r1',NULL,NULL);
             PRAGMA user_version=46; COMMIT; PRAGMA foreign_keys=ON;",
        )
        .unwrap();
        db.query_row(
            "SELECT json_group_array(json_array(id,state,input,digest,ordinal)) FROM editing_jobs",
            [],
            |row| row.get::<_, String>(0),
        )
        .unwrap()
    };
    let store = scratch.open().unwrap();
    let db = &store.connection;
    let stored = |table: &str, id: &str| -> String {
        db.query_row(
            &format!("SELECT composer_preferences FROM {table} WHERE id=?1"),
            [id],
            |row| row.get(0),
        )
        .unwrap()
    };
    for (table, prefix) in [("conversations", "c"), ("drafts", "u")] {
        let id = |name: &str| format!("{prefix}-{name}");
        // Schema 50 then makes the access the discussion's own Ask and specification changes.
        for name in ["own-true", "own-false", "own-null", "absent"] {
            let text = stored(table, &id(name));
            assert!(
                !text.contains("automatically_apply_edits"),
                "{table} {name}: {text}"
            );
            let preferences: crate::conversations::ComposerPreferences =
                serde_json::from_str(&text).unwrap();
            assert_eq!(preferences.mode, Some(AgentMode::Ask), "{table} {name}");
            assert!(!preferences.commands_allowed, "{table} {name}");
        }
        // A choice that already named an access keeps its own approval member.
        let current = stored(table, &id("current"));
        assert!(
            current.contains(r#""automatically_apply_edits":false"#),
            "{table}: {current}"
        );
        let current: crate::conversations::ComposerPreferences =
            serde_json::from_str(&current).unwrap();
        assert_eq!(current.mode, Some(AgentMode::FullAccess), "{table}");
        assert_eq!(stored(table, &id("invalid")), rows[5].1, "{table}");
    }
    let options: String = db
        .query_row(
            "SELECT options FROM editing_specs WHERE specification_id='s1'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!options.contains("conflict_policy"), "{options}");
    assert!(
        serde_json::from_str::<crate::agent::scheduling::EditingOptions>(&options)
            .unwrap()
            .fresh_context
    );
    let defaults: String = db
        .query_row(
            "SELECT options FROM editing_defaults WHERE id=1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!defaults.contains("conflict_policy"), "{defaults}");
    assert_eq!(
        db.query_row(
            "SELECT json_group_array(json_array(id,state,input,digest,ordinal)) FROM editing_jobs",
            [],
            |row| row.get::<_, String>(0),
        )
        .unwrap(),
        jobs
    );
    let remaining: i64 = db
        .query_row(
            "SELECT (SELECT COUNT(*) FROM pragma_table_info('editing_specs')
                     WHERE name='automatically_apply_edits')
                  + (SELECT COUNT(*) FROM pragma_table_info('editing_jobs')
                     WHERE name LIKE 'reconciliation%')
                  + (SELECT COUNT(*) FROM sqlite_schema
                     WHERE name IN ('agent_reconciliation_requests','editing_jobs_reconciliation_run'))",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(remaining, 0);
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 46).unwrap(), StoreGeneration::Newer);
}

/// Schema 48 (SPEC-035 D6, D7): the look-again checks and the drafts' and requests' look-again
/// switch are dropped; every other value of a draft, a request, its places and its pictures (a
/// stored look-again picture included) is kept, and a schema 47 build refuses the upgraded store.
#[test]
fn schema_48_upgrade_drops_look_again_and_keeps_design_requests() {
    let scratch = Scratch::new("look-again-upgrade");
    populated_schema_31(&scratch);
    let request_row = "SELECT json_array(message_id,relative_path,canvas_path,action,action_detail,
        viewport_width,viewport_height,size_name,blocked,loaded_paths) FROM design_requests";
    let draft_row = "SELECT json_array(id,specification_id,relative_path,revision,body,preferences,
        visibility,viewport_width,viewport_height,size_name) FROM design_drafts";
    let others = "SELECT json_array(
        (SELECT json_group_array(json_array(owner_kind,owner_id,number,kind,words))
            FROM design_places),
        (SELECT json_group_array(json_array(message_id,ordinal,role,screen_path,attachment_ordinal))
            FROM design_pictures))";
    let before = {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        for version in 31..47 {
            (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        }
        db.execute_batch(
            r#"INSERT INTO design_drafts(id,specification_id,relative_path,revision,body,preferences,
                 visibility,viewport_width,viewport_height,size_name,look_again)
                 VALUES('d','s1','a.html',3,'Note','{}','everyone',393,852,'Phone',1);
             INSERT INTO design_requests(message_id,relative_path,canvas_path,action,action_detail,
                 viewport_width,viewport_height,size_name,blocked,loaded_paths,look_again)
                 VALUES('m1','a.html',NULL,'Polish',NULL,393,852,'Phone','[]','["s/a.css"]',1);
             INSERT INTO design_places VALUES('Message','m1',1,'Point','s1','a.html',NULL,'r','{}',
                 'digest','tighter','{}');
             INSERT INTO design_pictures(message_id,ordinal,role,screen_path,attachment_ordinal)
                 VALUES('m1',1,'Request','a.html',0);
             INSERT INTO design_pictures(message_id,ordinal,role,screen_path,attachment_ordinal)
                 VALUES('m2',1,'LookAgain','a.html',0);
             INSERT INTO design_checks(run_id,message_id,kind,state,posted_message_id)
                 VALUES('r1','m1','Check','Posted','m2');
             PRAGMA user_version=47; COMMIT; PRAGMA foreign_keys=ON;"#,
        )
        .unwrap();
        let read = |sql: &str| {
            db.query_row(sql, [], |row| row.get::<_, String>(0))
                .unwrap()
        };
        (read(request_row), read(draft_row), read(others))
    };
    let store = scratch.open().unwrap();
    let db = &store.connection;
    let read = |sql: &str| {
        db.query_row(sql, [], |row| row.get::<_, String>(0))
            .unwrap()
    };
    assert_eq!((read(request_row), read(draft_row), read(others)), before);
    let remaining: i64 = db
        .query_row(
            "SELECT (SELECT COUNT(*) FROM pragma_table_info('design_drafts') WHERE name='look_again')
                  + (SELECT COUNT(*) FROM pragma_table_info('design_requests') WHERE name='look_again')
                  + (SELECT COUNT(*) FROM sqlite_schema WHERE tbl_name='design_checks')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(remaining, 0);
    // The pictures agents looked at (SPEC-035 D7) have their table, empty after the upgrade.
    let looks: i64 = db
        .query_row("SELECT COUNT(*) FROM agent_looks", [], |row| row.get(0))
        .unwrap();
    assert_eq!(looks, 0);
    // A request is written without the switch now.
    db.execute(
        "INSERT INTO design_requests(message_id,relative_path,action,viewport_width,
             viewport_height,blocked,loaded_paths)
         VALUES('m3','a.html','Describe',393,852,'[]','[]')",
        [],
    )
    .unwrap();
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 47).unwrap(), StoreGeneration::Newer);
}

/// Schema 50: a stored choice's one access level becomes its own mode and specification changes
/// in discussions, drafts and design drafts (review changes → Ask reviewing, edit automatically →
/// Ask applying directly, full access → full access applying directly); a `null` access is removed
/// and the choice follows the defaults; other members, choices without an access and values that
/// are not JSON are kept; a schema 49 build refuses the upgraded store.
#[test]
fn schema_50_upgrade_separates_the_mode_from_the_specification_changes() {
    let scratch = Scratch::new("mode-upgrade");
    populated_schema_31(&scratch);
    let rows = [
        (
            "review",
            r#"{"to":{"kind":"own_agent"},"model":null,"access":"review_changes","commands_allowed":true}"#,
        ),
        (
            "edit",
            r#"{"to":{"kind":"chat"},"model":null,"access":"edit_automatically","commands_allowed":false}"#,
        ),
        (
            "full",
            r#"{"to":{"kind":"own_agent"},"model":null,"access":"full_access","commands_allowed":false}"#,
        ),
        (
            "null",
            r#"{"to":{"kind":"own_agent"},"model":null,"access":null,"commands_allowed":false}"#,
        ),
        ("absent", r#"{"to":{"kind":"chat"},"model":null}"#),
        ("invalid", r#"{"to":"#),
    ];
    {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        for version in 31..49 {
            (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        }
        for (index, (id, preferences)) in rows.iter().enumerate() {
            db.execute(
                "INSERT INTO conversations(id,specification_id,title,scope,composer_preferences)
                 VALUES(?1,'s1','t','global',?2)",
                [format!("c-{id}"), (*preferences).to_owned()],
            )
            .unwrap();
            db.execute(
                "INSERT INTO drafts(id,specification_id,revision,scope,composer_preferences)
                 VALUES(?1,'s1',1,'global',?2)",
                [format!("u-{id}"), (*preferences).to_owned()],
            )
            .unwrap();
            db.execute(
                "INSERT INTO design_drafts(id,specification_id,relative_path,revision,body,
                     preferences,visibility,viewport_width,viewport_height)
                 VALUES(?1,'s1',?2,1,'',?3,'everyone',1280,800)",
                [
                    format!("d-{id}"),
                    format!("design-{index}.html"),
                    (*preferences).to_owned(),
                ],
            )
            .unwrap();
        }
        db.execute_batch("PRAGMA user_version=49; COMMIT; PRAGMA foreign_keys=ON;")
            .unwrap();
    }
    let store = scratch.open().unwrap();
    let db = &store.connection;
    for (table, column, prefix) in [
        ("conversations", "composer_preferences", "c"),
        ("drafts", "composer_preferences", "u"),
        ("design_drafts", "preferences", "d"),
    ] {
        let stored = |name: &str| -> String {
            db.query_row(
                &format!("SELECT {column} FROM {table} WHERE id=?1"),
                [format!("{prefix}-{name}")],
                |row| row.get(0),
            )
            .unwrap()
        };
        for (name, mode, commands_allowed) in [
            ("review", Some(AgentMode::Ask), true),
            ("edit", Some(AgentMode::Ask), false),
            ("full", Some(AgentMode::FullAccess), false),
            ("null", None, false),
        ] {
            let text = stored(name);
            assert!(!text.contains("\"access\""), "{table} {name}: {text}");
            let preferences: crate::conversations::ComposerPreferences =
                serde_json::from_str(&text).unwrap();
            assert_eq!(
                (preferences.mode, preferences.commands_allowed),
                (mode, commands_allowed),
                "{table} {name}"
            );
        }
        assert!(stored("review").contains("own_agent"), "{table}");
        assert_eq!(stored("absent"), rows[4].1, "{table}");
        assert_eq!(stored("invalid"), rows[5].1, "{table}");
    }
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 49).unwrap(), StoreGeneration::Newer);
}

/// Schema 49: follow-ups and messages may name the person whose request they carry. Every
/// existing follow-up and message is kept and reads as the owner's own (no person named), and a
/// schema 48 build refuses the upgraded store.
#[test]
fn schema_49_upgrade_keeps_follow_ups_as_the_owners_own() {
    let scratch = Scratch::new("requested-by-upgrade");
    populated_schema_31(&scratch);
    let follow_ups = "SELECT json_group_array(json_array(id,conversation_id,body,mode,choice,
        hold_reason,version)) FROM discussion_follow_ups";
    let messages = "SELECT json_group_array(json_array(id,conversation_id,version,actor,person_id))
        FROM messages";
    let before = {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        for version in 31..48 {
            (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        }
        db.execute_batch(
            "INSERT INTO discussion_follow_ups(id,conversation_id,body,mode,choice)
                 VALUES('f-request','d1','From Ana: Explain','Ask',NULL);
             PRAGMA user_version=48; COMMIT; PRAGMA foreign_keys=ON;",
        )
        .unwrap();
        let read = |sql: &str| {
            db.query_row(sql, [], |row| row.get::<_, String>(0))
                .unwrap()
        };
        (read(follow_ups), read(messages))
    };
    let store = scratch.open().unwrap();
    let db = &store.connection;
    let read = |sql: &str| {
        db.query_row(sql, [], |row| row.get::<_, String>(0))
            .unwrap()
    };
    assert_eq!((read(follow_ups), read(messages)), before);
    let named: i64 = db
        .query_row(
            "SELECT (SELECT COUNT(*) FROM discussion_follow_ups WHERE requested_by IS NOT NULL)
                  + (SELECT COUNT(*) FROM messages WHERE requested_by IS NOT NULL)",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(named, 0);
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 48).unwrap(), StoreGeneration::Newer);
}

/// The additive upgrade keeps historical authored text and refuses opening it with an older build.
#[test]
fn schema_52_upgrade_keeps_authored_messages_and_adds_empty_viewer_contexts() {
    let scratch = Scratch::new("viewer-context-upgrade");
    populated_schema_31(&scratch);
    let before = {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        for version in 31..51 {
            (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        }
        db.execute_batch("UPDATE message_versions SET body='[sel=L17 view=list] Historical words'; PRAGMA user_version=51; COMMIT; PRAGMA foreign_keys=ON;").unwrap();
        owned_rows(&db)
    };
    let store = scratch.open().unwrap();
    assert_eq!(owned_rows(&store.connection), before);
    for table in [
        "draft_viewer_contexts",
        "follow_up_viewer_contexts",
        "message_viewer_contexts",
    ] {
        let count: i64 = store
            .connection
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0);
    }
    assert_eq!(
        store
            .connection
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap(),
        0
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 51).unwrap(), StoreGeneration::Newer);
}

/// New image provenance and typed hints preserve authored evidence and enforce version gating.
#[test]
fn schema_53_upgrade_preserves_evidence_and_adds_optional_harness_data() {
    let scratch = Scratch::new("request-image-upgrade");
    populated_schema_31(&scratch);
    let before = {
        let db = database(&scratch.0);
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN IMMEDIATE;")
            .unwrap();
        for version in 31..52 {
            (UPGRADES[(version - BASELINE_VERSION) as usize].apply)(&db).unwrap();
        }
        db.execute_batch("PRAGMA user_version=52; COMMIT; PRAGMA foreign_keys=ON;")
            .unwrap();
        owned_rows(&db)
    };
    let store = scratch.open().unwrap();
    assert_eq!(owned_rows(&store.connection), before);
    assert_eq!(
        store
            .connection
            .query_row("SELECT COUNT(*) FROM agent_reply_metadata", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        store
            .connection
            .query_row(
                "SELECT COUNT(*) FROM agent_looks WHERE snapshot_id IS NOT NULL",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert_eq!(
        store
            .connection
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r
                .get::<_, i64>(
                0
            ))
            .unwrap(),
        0
    );
    drop(store);
    assert_eq!(inspect_for(&scratch.0, 52).unwrap(), StoreGeneration::Newer);
}
