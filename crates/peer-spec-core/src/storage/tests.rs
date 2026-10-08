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
    let codex = |model: &str| serde_json::json!({"provider": "Codex", "model_id": model});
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
        14
    );
    assert_eq!(
        db.query_row("SELECT snapshot FROM agent_runs WHERE id='r1'", [], |row| {
            row.get::<_, String>(0)
        })
        .unwrap(),
        before
    );
    let job = db.query_row("SELECT state,input,digest,reconciliation_run_id,ordinal FROM editing_jobs WHERE id='r1'",[],|row|
        Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?,row.get::<_,String>(3)?,row.get::<_,i64>(4)?))).unwrap();
    assert_eq!(
        job,
        (
            "Queued".into(),
            "{\"immutable\":true}".into(),
            "digest".into(),
            "reconciliation".into(),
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
    assert_eq!(db.query_row("SELECT COUNT(*) FROM sqlite_schema WHERE type='index' AND name IN('editing_jobs_conversation_state','editing_jobs_reconciliation_run')",[],|row|row.get::<_,i64>(0)).unwrap(),2);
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
