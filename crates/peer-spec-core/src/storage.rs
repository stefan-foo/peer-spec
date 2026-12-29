//! Durable catalog records and immutable captured objects. No SQLite value escapes into a view.
//!
//! Owns the data directory (`data_directory`), the baseline store gate and creation (ADR-002), the
//! object store layout and the SQLite build assertion. Domain modules contribute their table
//! definitions; only this module decides when they are created.
pub(crate) mod data_directory;
mod objects;
mod settings;
mod sqlite_build;

pub(crate) use data_directory::DataDirectory;
use objects::OBJECT_LAYOUT_FILE;
#[cfg(test)]
use objects::install_object;
pub(crate) use objects::{ObjectEntry, ObjectStore, contains_object, object_path, read_object};
pub(crate) use settings::{
    create_personal_file, remove_placeholder_directory, write_personal_settings,
};

use crate::domain::*;
use crate::files;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use std::collections::HashSet;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// The baseline schema (ADR-002). Builds before the baseline wrote 0–10; a store with any lower
/// version is refused, never migrated. The baseline definitions (`SCHEMA` and the domain modules'
/// `SCHEMA` fragments) are frozen at this version: later changes are upgrade steps in [`UPGRADES`].
const BASELINE_VERSION: i64 = 11;
/// The schema version native builds recorded for the session Stop/Continue deadline between
/// adopting the baseline and joining the shared upgrade sequence, which adds that deadline at 18
/// and project trust at 12. [`inspect`] refuses such a store as pre-baseline.
const NATIVE_SESSION_STOP_VERSION: i64 = 12;
/// One schema upgrade step, run inside the caller's open transaction. Step `i` takes a store from
/// `BASELINE_VERSION + i` to `BASELINE_VERSION + i + 1` and must preserve every existing row.
struct Upgrade {
    apply: fn(&Connection) -> Result<(), WorkbenchError>,
    /// The step rebuilds tables (SQLite's create, copy, drop and rename procedure), so
    /// [`upgrade`] switches foreign keys off around its transaction and checks them and the
    /// database's integrity before committing.
    rebuilds_tables: bool,
}
/// Upgrade steps in schema order; a new schema version appends one step.
const UPGRADES: &[Upgrade] = &[
    Upgrade {
        apply: upgrade_to_12,
        rebuilds_tables: false,
    },
    Upgrade {
        apply: upgrade_to_13,
        rebuilds_tables: false,
    },
    Upgrade {
        apply: crate::agent::scheduling::upgrade_to_14,
        rebuilds_tables: false,
    },
    Upgrade {
        apply: upgrade_to_15,
        rebuilds_tables: true,
    },
    Upgrade {
        apply: upgrade_to_16,
        rebuilds_tables: false,
    },
    Upgrade {
        apply: crate::collaboration::persistence::upgrade_to_17,
        rebuilds_tables: false,
    },
    Upgrade {
        apply: crate::agent::scheduling::upgrade_to_18,
        rebuilds_tables: false,
    },
    Upgrade {
        apply: crate::collaboration::persistence::upgrade_to_19,
        rebuilds_tables: true,
    },
    // Adds referencing columns with a non-NULL default, which needs foreign keys off.
    Upgrade {
        apply: crate::people::upgrade_to_20,
        rebuilds_tables: true,
    },
    Upgrade {
        apply: crate::collaboration::hosting::upgrade_to_21,
        rebuilds_tables: false,
    },
    // The guest replica's tables (SPEC-009 WP-C); follows schema 21 of the host share domain.
    Upgrade {
        apply: crate::collaboration::replica::upgrade_to_22,
        rebuilds_tables: false,
    },
    // The tagged proposal origin (SPEC-009 WP-E): `proposals` is rebuilt with a nullable run.
    Upgrade {
        apply: crate::review::upgrade_to_23,
        rebuilds_tables: true,
    },
    // The host's repository identity and the guest's linked checkout (SPEC-009 D16, WP-G).
    Upgrade {
        apply: crate::collaboration::replica::upgrade_to_24,
        rebuilds_tables: false,
    },
    // The tagged creation proposal origin (SPEC-009 design): `creation_proposals` is rebuilt with
    // a nullable run, as `proposals` was at schema 23.
    Upgrade {
        apply: crate::review::creation::upgrade_to_25,
        rebuilds_tables: true,
    },
    // The project whose trust a guest's linked checkout goes through (SPEC-009 D16, D39).
    Upgrade {
        apply: crate::collaboration::replica::upgrade_to_26,
        rebuilds_tables: false,
    },
    // The specification's own "Auto-accept edits", independent of its options (SPEC-015).
    Upgrade {
        apply: crate::agent::scheduling::upgrade_to_27,
        rebuilds_tables: false,
    },
    // The agent workspace (SPEC-016 DD-09): `proposals` is rebuilt with the revert origin, the
    // workspace table is created and every agent context is closed.
    Upgrade {
        apply: crate::agent::workspace::upgrade_to_28,
        rebuilds_tables: true,
    },
    // The agent a message was sent to (SPEC-018 T6): nullable columns of `messages`, backfilled
    // from run evidence; a referencing column with a NULL default needs no rebuild.
    Upgrade {
        apply: crate::conversations::upgrade_to_29,
        rebuilds_tables: false,
    },
    // Who can read a discussion (SPEC-018 T7): `visibility` columns of `conversations` and
    // `drafts`, every existing row visible to everyone; added columns need no rebuild.
    Upgrade {
        apply: crate::conversations::upgrade_to_30,
        rebuilds_tables: false,
    },
    // Requests to another person's agent (SPEC-018 T9): the owners' outcomes, the device's
    // policy row and a nullable per-person override; no table is rebuilt.
    Upgrade {
        apply: crate::conversations::upgrade_to_31,
        rebuilds_tables: false,
    },
    // The requests your agent could not start without asking, so they are not retried
    // automatically; a new table only. A schema 31 build refuses the upgraded store.
    Upgrade {
        apply: crate::conversations::upgrade_to_32,
        rebuilds_tables: false,
    },
    // The changes auto-accept held for review and why (SPEC-020 D9), and the message an agent
    // answer replies to (D11); a new table and a nullable column; the agent request outcomes are
    // rebuilt to allow an approved request whose run did not finish (D6). A schema 32 build
    // refuses the upgraded store.
    Upgrade {
        apply: upgrade_to_33,
        rebuilds_tables: true,
    },
    // The run failures the person dismissed, so they no longer need the person; a new table
    // only. A schema 33 build refuses the upgraded store.
    Upgrade {
        apply: crate::agent::upgrade_to_34,
        rebuilds_tables: false,
    },
    // The replies an agent answer suggests to its owner (SPEC-026 D15): a nullable column, kept
    // local. A schema 34 build refuses the upgraded store.
    Upgrade {
        apply: crate::conversations::upgrade_to_35,
        rebuilds_tables: false,
    },
    // What each agent context has received (SPEC-026 D4, D7): one nullable record replacing the
    // repository instructions digest, which it carries over. A schema 35 build refuses the
    // upgraded store.
    Upgrade {
        apply: crate::agent::upgrade_to_36,
        rebuilds_tables: false,
    },
    // Composer attachments: the attachment records, their draft revision, message and follow-up
    // links and the triggers that remove them with their holders; new tables and triggers only.
    // A schema 36 build refuses the upgraded store.
    Upgrade {
        apply: crate::attachments::upgrade_to_37,
        rebuilds_tables: false,
    },
    // The reported cost ledger: what each run's provider session reported it cost, kept apart
    // from runs and discussions so totals survive their deletion; a new table, filled from the
    // session costs the runs' context observations already hold. A schema 37 build refuses the
    // upgraded store.
    Upgrade {
        apply: crate::agent::cost::upgrade_to_38,
        rebuilds_tables: false,
    },
    // Asks beside the discussion's turn: a new table of the runs that are such asks, an `ask`
    // column of the run reservations (no existing one is) and their unique indexes, so an ask is
    // reserved apart from the discussion's turn; no table is rebuilt. A schema 38 build refuses
    // the upgraded store.
    Upgrade {
        apply: crate::agent::upgrade_to_39,
        rebuilds_tables: false,
    },
    // Composer choices name their recipient: discussion and draft rows stored before the
    // recipient replaced the composer mode are rewritten in place (`comment` → Chat, `agent` and
    // `ask` → your own agent); no table is rebuilt, so the columns' DEFAULT keeps the old shape
    // and every insert writes its choices. A schema 39 build refuses the upgraded store.
    Upgrade {
        apply: crate::conversations::upgrade_to_40,
        rebuilds_tables: false,
    },
    // Automatic fixes of a validator's problems (SPEC-031 D44): a new table of the runs a fix
    // followed and its attempt; no table is rebuilt. A schema 40 build refuses the upgraded
    // store.
    Upgrade {
        apply: crate::agent::upgrade_to_41,
        rebuilds_tables: false,
    },
    // Design drafts and sent design requests (SPEC-024 design §8): their places, the screen and
    // role of each picture, the look-again state of their runs and the trigger that removes a
    // message's picture rows with it; new tables and a trigger only. A schema 41 build refuses
    // the upgraded store.
    Upgrade {
        apply: crate::design::requests::upgrade_to_42,
        rebuilds_tables: false,
    },
    // Own changes and local history (SPEC-024 §22, §26): the own change operations and local
    // history tables, and `source_reservations` rebuilt so a reservation names a proposal
    // application or an own change; every reservation is copied unchanged. A schema 42 build
    // refuses the upgraded store.
    Upgrade {
        apply: crate::own_changes::upgrade_to_43,
        rebuilds_tables: true,
    },
    // The project's design system (SPEC-024 D56, design §23): a nullable `design_system` column
    // of `projects` naming the chosen specification; every project starts without one. A schema
    // 43 build refuses the upgraded store.
    Upgrade {
        apply: upgrade_to_44,
        rebuilds_tables: false,
    },
    // Reply to an excerpt and side chats (SPEC-033): the excerpt replies of draft revisions,
    // follow-ups and messages, the links of side chats and of their unposted drafts, and the
    // triggers that remove them with their holders; new tables, an index and triggers only. A
    // schema 44 build refuses the upgraded store.
    Upgrade {
        apply: upgrade_to_45,
        rebuilds_tables: false,
    },
    // Points and place close-ups (SPEC-034 D8): `design_places` rebuilt so a place may be a
    // `Point` (every row copied unchanged) and a nullable `place` column of `design_pictures`,
    // which no existing picture has. A schema 45 build refuses the upgraded store.
    Upgrade {
        apply: crate::design::requests::upgrade_to_46,
        rebuilds_tables: true,
    },
    // Agent access (SPEC-035 D4, D6): stored automatic edit approval becomes the discussion's
    // access, and the per-specification approval, conflict handling and agent reconciliation are
    // dropped; columns and a table are dropped, none is rebuilt. A schema 46 build refuses the
    // upgraded store.
    Upgrade {
        apply: upgrade_to_47,
        rebuilds_tables: false,
    },
    // The look-again pass is removed (SPEC-035 D6, D7): `design_checks` and the `look_again`
    // columns of design drafts and requests are dropped; the other values of their rows are kept
    // and none is rebuilt. The pictures agents look at through PeerSpec's tools get their new
    // table (`agent_looks`). A schema 47 build refuses the upgraded store.
    Upgrade {
        apply: upgrade_to_48,
        rebuilds_tables: false,
    },
    // Requests of other people kept as follow-ups: a nullable `requested_by` column of
    // `discussion_follow_ups` and of `messages` naming whose request the owner's agent takes;
    // every existing row reads as the owner's own. None is rebuilt. A schema 48 build refuses
    // the upgraded store.
    Upgrade {
        apply: crate::agent::upgrade_to_49,
        rebuilds_tables: false,
    },
    // The mode and the specification changes are separate choices: a stored choice's one access
    // level becomes its own mode and specification changes in discussions, drafts and design
    // drafts; values are rewritten in place and no table is rebuilt. A schema 49 build refuses
    // the upgraded store.
    Upgrade {
        apply: crate::conversations::upgrade_to_50,
        rebuilds_tables: false,
    },
    // Viewer asks: the discussions an extension viewer started on a document, so its next
    // request continues the same discussion after a restart; a new table and index only. A
    // schema 50 build refuses the upgraded store.
    Upgrade {
        apply: crate::plugins::asks::upgrade_to_51,
        rebuilds_tables: false,
    },
    // Private viewer context follows drafts, follow-ups and messages without changing authored text.
    // A schema 51 build refuses the upgraded store.
    Upgrade {
        apply: crate::plugins::ask_context::upgrade_to_52,
        rebuilds_tables: false,
    },
    // Viewer snapshots add immutable object references to private JSON context. Earlier
    // builds do not retain them during sweeping and must refuse the upgraded store.
    Upgrade {
        apply: upgrade_to_53,
        rebuilds_tables: false,
    },
    // Git-backed turn history and direct editing replace the write-policy choice. Older builds
    // cannot read the new source storage. Historical captures and proposals remain immutable.
    Upgrade {
        apply: upgrade_to_54,
        rebuilds_tables: false,
    },
    // Forks: where a forked discussion and each of its copied messages came from, and the trigger
    // that removes a copy's row with it; new tables, an index and a trigger only. A schema 54
    // build refuses the upgraded store.
    Upgrade {
        apply: upgrade_to_55,
        rebuilds_tables: false,
    },
    // The second agent of a discussion: its choice, its runs, the main agent's answers to it, and
    // its part in a message and a reservation. A schema 55 build refuses the upgraded store.
    Upgrade {
        apply: crate::agent::companion::upgrade_to_56,
        rebuilds_tables: false,
    },
    // The setting that allows a second agent; a new table only. A schema 56 build refuses the
    // upgraded store.
    Upgrade {
        apply: crate::agent::companion::upgrade_to_57,
        rebuilds_tables: false,
    },
];

/// Retires mutable review-first preferences and provider sessions rooted in private copies.
/// Runs in the store upgrade transaction and preserves source, proposals, history and modes.
fn upgrade_to_54(connection: &Connection) -> Result<(), WorkbenchError> {
    for (table, column) in [
        ("conversations", "composer_preferences"),
        ("drafts", "composer_preferences"),
        ("design_drafts", "preferences"),
    ] {
        connection.execute(
            &format!("UPDATE {table} SET {column}=json_remove({column},'$.specification_changes')
                WHERE CASE WHEN json_valid({column}) THEN json_type({column},'$.specification_changes') IS NOT NULL ELSE 0 END"),
            [],
        )?;
    }
    connection.execute_batch(
        "UPDATE agent_contexts SET closed_reason='PolicyUpgrade' WHERE closed_reason IS NULL;
         UPDATE editing_specs SET worker_context_id=NULL, worker_provider_thread_id=NULL;",
    )?;
    Ok(())
}
/// The schema this build writes. A store above it is refused as newer, unmodified.
pub(crate) const SCHEMA_VERSION: i64 = BASELINE_VERSION + UPGRADES.len() as i64;
/// Object store layout: `objects/<first two hex digits>/<digest>`.
const OBJECT_LAYOUT: u32 = 1;
const DATABASE_FILE: &str = "workbench.sqlite";
/// The data-directory files that hold the store's records (the database and its SQLite side
/// files), the personal provider settings, the collaboration user key and phone-access admission
/// state. Agent commands are
/// denied reading them (SPEC-008 T1.23); a file that does not exist yet is still named.
pub(crate) const PRIVATE_STORE_FILES: &[&str] = &[
    DATABASE_FILE,
    "workbench.sqlite-wal",
    "workbench.sqlite-shm",
    "workbench.sqlite-journal",
    "settings.toml",
    crate::collaboration::identity::USER_KEY_FILE,
    "phone-access.json",
];
pub(crate) const OBJECTS_DIRECTORY: &str = "objects";
/// Explicit wait for the writer lock instead of relying on the library default (C-15).
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
/// Bytes a checkpointed write-ahead log may keep on disk (REQ-052.4).
const JOURNAL_SIZE_LIMIT: i64 = 4 * 1024 * 1024;
const SCHEMA: &str = "
CREATE TABLE projects (
    id TEXT PRIMARY KEY, identity TEXT NOT NULL UNIQUE, path TEXT NOT NULL,
    label TEXT NOT NULL, roots TEXT NOT NULL, ordinal INTEGER NOT NULL,
    opened INTEGER NOT NULL DEFAULT 1 CHECK (opened IN (0,1)),
    catalog_generation INTEGER NOT NULL DEFAULT 0
        CHECK (typeof(catalog_generation)='integer' AND catalog_generation>=0)
);
CREATE TABLE specifications (
    id TEXT PRIMARY KEY, identity TEXT NOT NULL UNIQUE,
    project_id TEXT REFERENCES projects(id), path TEXT NOT NULL,
    title TEXT NOT NULL, title_is_manual INTEGER NOT NULL DEFAULT 0 CHECK(title_is_manual IN (0,1)), relative_path TEXT NOT NULL, available INTEGER NOT NULL, modified_at INTEGER, last_activity_at TEXT
);
CREATE INDEX specifications_project ON specifications(project_id);
CREATE INDEX specifications_path ON specifications(path);
CREATE TABLE captured_assets (
    id TEXT PRIMARY KEY, digest TEXT NOT NULL, mime_type TEXT NOT NULL
);
CREATE INDEX captured_assets_digest ON captured_assets(digest);
-- One specification creation. target and stage are project-relative; parents is the previewed
-- plan [(relative path, identity or null when it was absent)]. Filesystem progress is journaled
-- in operation_steps. Only a 'preparing' creation fences its project.
CREATE TABLE creation_operations (
    id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id),
    target TEXT NOT NULL, stage TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('preparing','complete','failed','abandoned')),
    parents TEXT NOT NULL, title TEXT NOT NULL, readme_digest TEXT NOT NULL, diagnostic TEXT
);
CREATE INDEX creation_operations_project ON creation_operations(project_id,state);";

// Activity is independent of file time and does not include reading or unposted draft saves.
const ACTIVITY_TRIGGERS: &str = "
CREATE TRIGGER specification_message_activity AFTER INSERT ON message_versions BEGIN
    UPDATE specifications SET last_activity_at=MAX(COALESCE(last_activity_at,NEW.recorded_at),NEW.recorded_at)
    WHERE id=(SELECT c.specification_id FROM conversations c JOIN messages m ON m.conversation_id=c.id WHERE m.id=NEW.message_id);
END;
CREATE TRIGGER specification_resolution_activity AFTER INSERT ON resolution_events BEGIN
    UPDATE specifications SET last_activity_at=MAX(COALESCE(last_activity_at,NEW.recorded_at),NEW.recorded_at)
    WHERE id=(SELECT specification_id FROM conversations WHERE id=NEW.conversation_id);
END;";

/// What a held data directory contains, judged without modifying it (design §2.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StoreGeneration {
    /// Nothing but the lock, holder record and an uninitialized database: create the baseline.
    Empty,
    /// A store at the baseline or a later schema this build knows; [`Store::open`] upgrades it to
    /// [`SCHEMA_VERSION`]. `layout_recorded` is false only when creation stopped after the database
    /// committed and before `objects/LAYOUT` was written, with no objects installed yet.
    Baseline { layout_recorded: bool },
    /// A store from before the baseline: a PeerSpec database with an older schema.
    PreBaseline,
    /// Not a PeerSpec data directory: other files and no PeerSpec database (or only the
    /// uninitialized one an interrupted creation leaves). It is never offered for archiving.
    Unrelated,
    /// A store or object layout written by a newer core.
    Newer,
}

/// Classifies a held directory for the version gate. The database is opened read-only without
/// changing its journal mode; nothing is created or written.
pub(crate) fn inspect(directory: &Path) -> Result<StoreGeneration, WorkbenchError> {
    inspect_for(directory, SCHEMA_VERSION)
}

/// [`inspect`] as a build that writes `schema_version` judges the directory; tests use it to show
/// how an earlier build's gate sees an upgraded store.
fn inspect_for(directory: &Path, schema_version: i64) -> Result<StoreGeneration, WorkbenchError> {
    let DirectoryContents {
        database_present,
        only_creation_entries,
    } = DirectoryContents::read(directory)?;
    if !database_present {
        return Ok(if only_creation_entries {
            StoreGeneration::Empty
        } else {
            StoreGeneration::Unrelated
        });
    }
    let inspection = Connection::open_with_flags(
        directory.join(DATABASE_FILE),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let version: i64 = inspection.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version > schema_version {
        return Ok(StoreGeneration::Newer);
    }
    if version < BASELINE_VERSION {
        let defined: i64 =
            inspection.query_row("SELECT COUNT(*) FROM sqlite_schema", [], |r| r.get(0))?;
        // An uninitialized database is what an interrupted baseline creation leaves behind; among
        // other files it does not make the directory a store.
        return Ok(
            match (version == 0 && defined == 0, only_creation_entries) {
                (true, true) => StoreGeneration::Empty,
                (true, false) => StoreGeneration::Unrelated,
                (false, _) => StoreGeneration::PreBaseline,
            },
        );
    }
    if version == NATIVE_SESSION_STOP_VERSION {
        // A native session-stop store lacks project trust (this sequence's 12) and the later
        // steps; it is refused unmodified, as a native 11 below, not upgraded from the wrong step.
        let native_session_stop: bool = inspection.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('editing_jobs') WHERE name='session_stop_until') AND NOT EXISTS(SELECT 1 FROM pragma_table_info('projects') WHERE name='trust')",
            [],
            |row| row.get(0),
        )?;
        if native_session_stop {
            return Ok(StoreGeneration::PreBaseline);
        }
    }
    let objects = directory.join(OBJECTS_DIRECTORY);
    let layout = match std::fs::read_to_string(objects.join(OBJECT_LAYOUT_FILE)) {
        Ok(layout) => Some(layout.trim().parse::<u32>()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    if version == BASELINE_VERSION {
        // Native stores written before the common baseline also record 11, but lack the
        // baseline's run-version column and submission receipts. Never upgrade one just because
        // the number matches; a recorded current layout instead indicates a damaged baseline.
        let common_baseline: bool = inspection.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('agent_runs') WHERE name='version') AND EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='submission_receipts')",
            [],
            |row| row.get(0),
        )?;
        if !common_baseline {
            return match layout {
                None => Ok(StoreGeneration::PreBaseline),
                Some(Ok(layout)) if layout > OBJECT_LAYOUT => Ok(StoreGeneration::Newer),
                Some(_) => Err(WorkbenchError::RecoveryRequired(
                    "The common baseline store is missing required schema records.".into(),
                )),
            };
        }
    }
    match layout {
        Some(Ok(OBJECT_LAYOUT)) => Ok(StoreGeneration::Baseline {
            layout_recorded: true,
        }),
        Some(Ok(layout)) if layout > OBJECT_LAYOUT => Ok(StoreGeneration::Newer),
        Some(_) => Err(WorkbenchError::RecoveryRequired(
            "The local object store records an unrecognized layout.".into(),
        )),
        None => {
            let installed = match std::fs::read_dir(&objects) {
                Ok(mut entries) => entries.next().is_some(),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
                Err(error) => return Err(error.into()),
            };
            if installed {
                return Err(WorkbenchError::RecoveryRequired(
                    "The local object store has objects but no layout record.".into(),
                ));
            }
            Ok(StoreGeneration::Baseline {
                layout_recorded: false,
            })
        }
    }
}

/// What a directory's entry names say, before any file is opened.
pub(crate) struct DirectoryContents {
    /// The directory has a PeerSpec database file.
    pub database_present: bool,
    /// Every other entry is one a baseline creation may leave ([`is_creation_entry`]).
    pub only_creation_entries: bool,
}

impl DirectoryContents {
    pub(crate) fn read(directory: &Path) -> std::io::Result<Self> {
        let mut contents = Self {
            database_present: false,
            only_creation_entries: true,
        };
        for entry in std::fs::read_dir(directory)? {
            let name = entry?.file_name();
            match name.to_str() {
                Some(DATABASE_FILE) => contents.database_present = true,
                Some(name) if is_creation_entry(name) => {}
                _ => contents.only_creation_entries = false,
            }
        }
        Ok(contents)
    }

    /// Other files without a PeerSpec database: a folder this application does not own.
    pub(crate) fn is_unrelated(&self) -> bool {
        !self.database_present && !self.only_creation_entries
    }
}

/// Entries that may exist before a baseline store is complete: the ownership records, a staged
/// holder record, the database's own files and OS metadata, which browsing the folder creates.
fn is_creation_entry(name: &str) -> bool {
    matches!(
        name,
        data_directory::LOCK_FILE
            | data_directory::HOLDER_FILE
            | "workbench.sqlite-wal"
            | "workbench.sqlite-shm"
            | "workbench.sqlite-journal"
    ) || crate::platform::is_os_metadata(name)
        || (name.starts_with(".workbench.holder.") && name.ends_with(".tmp"))
}

/// Creates every baseline table, trigger and index in one immediate transaction, then requires
/// `PRAGMA quick_check` to report `ok`.
fn create_baseline(connection: &Connection) -> Result<(), WorkbenchError> {
    let transaction = connection.unchecked_transaction()?;
    transaction.execute_batch(SCHEMA)?;
    transaction.execute_batch(crate::journal::SCHEMA)?;
    transaction.execute_batch(crate::conversations::SCHEMA)?;
    transaction.execute_batch(crate::discussions::SCHEMA)?;
    crate::agent::install_schema(&transaction)?;
    transaction.execute_batch(crate::review::SCHEMA)?;
    transaction.execute_batch(crate::conversations::deletion::SCHEMA)?;
    transaction.execute_batch(ACTIVITY_TRIGGERS)?;
    transaction.execute_batch(crate::agent::scheduling::SCHEMA)?;
    transaction.pragma_update(None, "user_version", BASELINE_VERSION)?;
    transaction.commit()?;
    let mut query = connection.prepare("PRAGMA quick_check")?;
    let findings = query
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    if findings != ["ok"] {
        return Err(WorkbenchError::RecoveryRequired(format!(
            "The new local store failed its integrity check: {}",
            findings.join("; ")
        )));
    }
    Ok(())
}

/// Builds the historical schema used by the interrupted README-creation fixture.
/// Starting from the frozen baseline keeps later tables out of the old store.
#[cfg(test)]
pub(crate) fn create_schema_15_fixture(connection: &Connection) {
    create_baseline(connection).unwrap();
    connection
        .execute_batch("PRAGMA foreign_keys=OFF;")
        .unwrap();
    let transaction = connection.unchecked_transaction().unwrap();
    for step in &UPGRADES[..(15 - BASELINE_VERSION) as usize] {
        (step.apply)(&transaction).unwrap();
    }
    transaction.pragma_update(None, "user_version", 15).unwrap();
    transaction.commit().unwrap();
    connection.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
}

/// Brings a store from its recorded schema to [`SCHEMA_VERSION`] in one immediate transaction:
/// every pending step runs, then `user_version` is set, so a failure leaves the store at its
/// earlier version, unmodified. A store already current is not written.
///
/// When a pending step rebuilds tables, foreign keys are switched off before the transaction
/// begins (SQLite ignores the switch inside one) and on again after it commits or rolls back;
/// before the commit `PRAGMA foreign_key_check` must find nothing and `PRAGMA quick_check` must
/// report `ok`, otherwise the upgrade rolls back with `RecoveryRequired`.
fn upgrade(connection: &Connection) -> Result<(), WorkbenchError> {
    let version: i64 = connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version == SCHEMA_VERSION {
        return Ok(());
    }
    let pending = usize::try_from(version - BASELINE_VERSION)
        .ok()
        .and_then(|first| UPGRADES.get(first..))
        .ok_or_else(|| {
            WorkbenchError::RecoveryRequired(format!(
                "The local store records schema {version}, which this build cannot upgrade."
            ))
        })?;
    if !pending.iter().any(|step| step.rebuilds_tables) {
        return apply_upgrades(connection, pending, false);
    }
    connection.pragma_update(None, "foreign_keys", "OFF")?;
    let upgraded = apply_upgrades(connection, pending, true);
    // Restored whether the transaction committed or rolled back; the upgrade's own error wins.
    let restored = connection.pragma_update(None, "foreign_keys", "ON");
    upgraded?;
    Ok(restored?)
}

/// Runs `pending` and records [`SCHEMA_VERSION`] in one transaction. With `verify` (a table
/// rebuild), the foreign key and integrity checks run before the commit.
fn apply_upgrades(
    connection: &Connection,
    pending: &[Upgrade],
    verify: bool,
) -> Result<(), WorkbenchError> {
    let transaction = connection.unchecked_transaction()?;
    for step in pending {
        (step.apply)(&transaction)?;
    }
    if verify {
        let violations: i64 =
            transaction.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
                row.get(0)
            })?;
        if violations != 0 {
            return Err(WorkbenchError::RecoveryRequired(format!(
                "The local store upgrade found {violations} broken references. Nothing was changed."
            )));
        }
        let findings = transaction
            .prepare("PRAGMA quick_check")?
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        if findings != ["ok"] {
            return Err(WorkbenchError::RecoveryRequired(format!(
                "The upgraded local store failed its integrity check: {}. Nothing was changed.",
                findings.join("; ")
            )));
        }
    }
    transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    transaction.commit()?;
    Ok(())
}

/// Schema 32 → 33 (SPEC-020): the held-for-review record (`review`), the replied-to message of
/// agent answers and the unfinished request outcome (`conversations`) and the repository
/// instructions each agent context holds (`agent`), one step because no released store has
/// schema 33.
fn upgrade_to_33(connection: &Connection) -> Result<(), WorkbenchError> {
    crate::review::upgrade_to_33(connection)?;
    crate::conversations::upgrade_to_33(connection)?;
    crate::conversations::agent_requests::upgrade_to_33(connection)?;
    crate::agent::upgrade_to_33(connection)
}

/// Schema 11 → 12 (SPEC-008 D18). Project trust (D39): existing projects are trusted, so their
/// work continues unchanged; the column default is the refusing state and every write names the
/// trust explicitly. The policy version and provider of agent contexts (D20, D22) and stored
/// models as provider-carrying `ModelRef` values (D22) come from the agent module.
///
/// The Windows journal step kinds of SPEC-008 T1.10 and their optional `original_name` need no
/// DDL (`operation_steps.kind` is unconstrained text and `observed` is JSON); this version is
/// what registers them, because older builds refuse a schema 12 store before reading a step.
fn upgrade_to_12(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "ALTER TABLE projects ADD COLUMN trust TEXT NOT NULL DEFAULT 'Untrusted'
             CHECK (trust IN ('Trusted','Untrusted'));
         UPDATE projects SET trust='Trusted';",
    )?;
    crate::agent::upgrade_to_12(connection)
}

/// Schema 43 → 44 (SPEC-024 D56): the specification a project uses as its design system, a
/// project setting beside its trust. No existing row changes; every project has none until the
/// person chooses "Use as design system".
fn upgrade_to_44(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "ALTER TABLE projects ADD COLUMN design_system TEXT REFERENCES specifications(id);",
    )?;
    Ok(())
}

/// Schema 44 → 45 (SPEC-033): the excerpt replies ([`crate::conversations::excerpt_replies`])
/// and the side chats' links ([`crate::conversations::side_chats`]), one step for every table of
/// the specification. No existing row changes.
fn upgrade_to_45(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(crate::conversations::excerpt_replies::SCHEMA)?;
    connection.execute_batch(crate::conversations::side_chats::SCHEMA)?;
    Ok(())
}

/// Schema 54 → 55: the origins of forked discussions ([`crate::conversations::forks`]). No existing
/// row changes.
fn upgrade_to_55(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(crate::conversations::forks::SCHEMA)?;
    Ok(())
}

/// Schema 47 → 48 (SPEC-035 D6, D7): the look-again state goes, the agents' looks come.
fn upgrade_to_48(connection: &Connection) -> Result<(), WorkbenchError> {
    crate::design::requests::upgrade_to_48(connection)?;
    connection.execute_batch(crate::design::look::SCHEMA)?;
    Ok(())
}

/// Schema 46 → 47 (SPEC-035 D4): the discussions' access first, from the approval columns the
/// scheduling step then drops.
fn upgrade_to_47(connection: &Connection) -> Result<(), WorkbenchError> {
    crate::conversations::upgrade_to_47(connection)?;
    crate::agent::scheduling::upgrade_to_47(connection)
}

/// Schema 12 → 13 (SPEC-008 D42): a discussion's follow-ups, their change versions and queue
/// receipts, from the agent module. No existing row changes. Builds before schema 13 refuse an
/// upgraded store as newer.
fn upgrade_to_13(connection: &Connection) -> Result<(), WorkbenchError> {
    crate::agent::upgrade_to_13(connection)
}

/// Schema 14 → 15 (SPEC-014 DD-01, DD-02): a discussion, its drafts and its run reservations are
/// owned by a specification or a project. `conversations`, `drafts` and `agent_reservations` are
/// rebuilt ([`rebuild_table`]) with a nullable `specification_id`, a new `project_id` and a check
/// that exactly one is set; every row keeps its values and its ordinal or rowid, and
/// `conversations` keeps its `AUTOINCREMENT` high-water mark. Builds before schema 15 refuse an
/// upgraded store as newer.
fn upgrade_to_15(connection: &Connection) -> Result<(), WorkbenchError> {
    crate::conversations::upgrade_to_15(connection)?;
    crate::agent::upgrade_to_15(connection)
}

/// Creation evidence and multi-file operation manifests. Runs in the upgrade transaction;
/// old README operations retain their exact object digest and journal steps.
fn upgrade_to_16(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(crate::review::creation::SCHEMA)?;
    connection.execute_batch(
        "ALTER TABLE agent_result_receipts ADD COLUMN creation_proposal_id TEXT REFERENCES creation_proposals(id);
         ALTER TABLE creation_operations ADD COLUMN manifest TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(manifest));
         ALTER TABLE creation_operations ADD COLUMN creation_proposal_id TEXT REFERENCES creation_proposals(id);
         ALTER TABLE creation_operations ADD COLUMN specification_id TEXT REFERENCES specifications(id);
         UPDATE creation_operations SET manifest=json_array(json_object('relative_path','README.md','digest',readme_digest));
         ALTER TABLE creation_operations DROP COLUMN readme_digest;",
    )?;
    Ok(())
}

/// Replaces `table` with `replacement`, which the caller created and filled inside the open
/// upgrade transaction, keeping the `sqlite_sequence` high-water mark of `table`. The caller then
/// recreates the table's own indexes and triggers, which `DROP TABLE` removed.
///
/// Triggers of other tables whose bodies name `table` (the activity triggers on `message_versions`
/// and `resolution_events` read `conversations`) must survive. The rename therefore runs with
/// `PRAGMA legacy_alter_table=ON`: SQLite then renames only the table, and neither rewrites nor
/// re-parses other schema entries, so those triggers and the foreign keys of other tables keep
/// naming `table` and now resolve to the replacement. (With the default setting the rename
/// re-parses every trigger and fails on those naming the dropped table.) The previous setting is
/// restored afterwards. Foreign keys are off for the whole upgrade ([`upgrade`]).
pub(crate) fn rebuild_table(
    connection: &Connection,
    table: &str,
    replacement: &str,
) -> Result<(), WorkbenchError> {
    let sequence: Option<i64> = connection
        .query_row(
            "SELECT seq FROM sqlite_sequence WHERE name=?1",
            [table],
            |row| row.get(0),
        )
        .optional()?;
    connection.execute_batch(&format!("DROP TABLE {table};"))?;
    let legacy: bool = connection.pragma_query_value(None, "legacy_alter_table", |r| r.get(0))?;
    connection.pragma_update(None, "legacy_alter_table", true)?;
    let renamed =
        connection.execute_batch(&format!("ALTER TABLE {replacement} RENAME TO {table};"));
    connection.pragma_update(None, "legacy_alter_table", legacy)?;
    renamed?;
    connection.execute("DELETE FROM sqlite_sequence WHERE name=?1", [table])?;
    if let Some(sequence) = sequence {
        connection.execute(
            "INSERT INTO sqlite_sequence(name,seq) VALUES(?1,?2)",
            rusqlite::params![table, sequence],
        )?;
    }
    Ok(())
}

/// One serialized writer, owned by the workbench; each connection configures durability explicitly.
///
/// The store owns its [`DataDirectory`], so the exclusive lock lives exactly as long as the
/// database connection, including while worker threads still share the state.
pub(crate) struct Store {
    pub connection: Connection,
    pub directory: PathBuf,
    objects: Arc<ObjectStore>,
    _ownership: DataDirectory,
}
impl Store {
    /// Opens or creates the baseline store in a held directory.
    ///
    /// Verifies the SQLite build, then applies the version gate before anything is written: a
    /// pre-baseline store returns `NeedsFreshStart` and a newer one `CreatedByNewerVersion`, both
    /// unmodified. An empty directory receives the baseline schema in one immediate transaction,
    /// which must pass `PRAGMA quick_check`, and then `objects/LAYOUT`. A baseline or later store
    /// below [`SCHEMA_VERSION`] (including a new baseline) is then upgraded in one transaction.
    /// First, an empty directory at the name of one of [`PRIVATE_STORE_FILES`] is removed
    /// ([`remove_placeholder_directory`]); one with contents refuses the open.
    pub fn open(ownership: DataDirectory) -> Result<Self, WorkbenchError> {
        sqlite_build::verify()?;
        let directory = ownership.path().to_owned();
        // An empty directory a provider sandbox left at a private file's name would make SQLite
        // fail on its side file, or the directory look unrelated, before anything else runs.
        for name in PRIVATE_STORE_FILES {
            remove_placeholder_directory(&directory, name)?;
        }
        let generation = inspect(&directory)?;
        match generation {
            StoreGeneration::PreBaseline => {
                return Err(WorkbenchError::StoreRefused(
                    StoreRefusal::NeedsFreshStart {
                        path: directory.to_string_lossy().into_owned(),
                    },
                ));
            }
            StoreGeneration::Newer => {
                return Err(WorkbenchError::StoreRefused(
                    StoreRefusal::CreatedByNewerVersion {
                        path: directory.to_string_lossy().into_owned(),
                    },
                ));
            }
            StoreGeneration::Unrelated => {
                return Err(WorkbenchError::StoreRefused(
                    StoreRefusal::NotADataDirectory {
                        path: directory.to_string_lossy().into_owned(),
                    },
                ));
            }
            StoreGeneration::Empty | StoreGeneration::Baseline { .. } => {}
        }
        let mut connection = Connection::open(directory.join(DATABASE_FILE))?;
        connection.busy_timeout(BUSY_TIMEOUT)?;
        // Every transaction on the writer takes the write lock when it begins (C-15).
        connection.set_transaction_behavior(TransactionBehavior::Immediate);
        connection.pragma_update(None, "foreign_keys", "ON")?;
        connection.pragma_update(None, "trusted_schema", "OFF")?;
        connection.pragma_update(None, "synchronous", "FULL")?;
        if generation == StoreGeneration::Empty {
            connection.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
        }
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "journal_size_limit", JOURNAL_SIZE_LIMIT)?;
        if generation == StoreGeneration::Empty {
            create_baseline(&connection)?;
        }
        upgrade(&connection)?;
        if matches!(
            generation,
            StoreGeneration::Empty
                | StoreGeneration::Baseline {
                    layout_recorded: false
                }
        ) {
            let objects = directory.join(OBJECTS_DIRECTORY);
            std::fs::create_dir_all(&objects)?;
            write_personal_settings(
                &objects,
                OBJECT_LAYOUT_FILE,
                OBJECT_LAYOUT.to_string().as_bytes(),
            )?;
        }
        // Recovery of runs, operations and queues runs in `Workbench::from_store`, each record
        // isolated, so that one bad record never refuses the store (design §4.3).
        Ok(Self {
            connection,
            objects: Arc::new(ObjectStore::new(directory.clone())),
            directory,
            _ownership: ownership,
        })
    }
    pub fn catalog(&self) -> Result<CatalogSnapshot, WorkbenchError> {
        let mut catalog = self.retained_catalog()?;
        let mut query = self
            .connection
            .prepare("SELECT id FROM projects WHERE opened=1")?;
        let opened = query
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<HashSet<_>, _>>()?;
        catalog
            .projects
            .retain(|project| opened.contains(&project.id));
        Ok(catalog)
    }
    /// Retained identities and children remain available to recovery independently of tree visibility.
    pub fn retained_catalog(&self) -> Result<CatalogSnapshot, WorkbenchError> {
        let mut catalog = CatalogSnapshot::default();
        let mut query = self.connection.prepare(
            "SELECT id,label,path,roots,catalog_generation,identity,trust,design_system FROM projects ORDER BY ordinal,id",
        )?;
        let rows = query.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                catalog_generation(r, 4)?,
                r.get::<_, String>(5)?,
                project_trust(r, 6)?,
                r.get::<_, Option<String>>(7)?,
            ))
        })?;
        for row in rows {
            let (id, label, path, roots, catalog_generation, identity, trust, design_system) = row?;
            let warnings = match files::identity::RecordedIdentity::require_stable(&identity) {
                Ok(_) => Vec::new(),
                Err(error) => vec![error.to_string()],
            };
            catalog.projects.push(ProjectRow {
                id,
                label,
                path,
                roots: serde_json::from_str(&roots)?,
                specifications: Vec::new(),
                warnings,
                catalog_generation,
                trust,
                design_system,
            });
        }
        let mut query = self.connection.prepare(
            "SELECT id,project_id,title,path,relative_path,available,modified_at,last_activity_at FROM specifications",
        )?;
        let rows = query.query_map([], |r| {
            Ok(SpecificationRow {
                id: r.get(0)?,
                project_id: r.get(1)?,
                title: r.get(2)?,
                path: r.get(3)?,
                relative_path: r.get(4)?,
                available: r.get(5)?,
                modified_at: r.get(6)?,
                last_activity_at: r.get(7)?,
            })
        })?;
        for row in rows {
            let row = row?;
            if let Some(id) = &row.project_id {
                let project = catalog
                    .projects
                    .iter_mut()
                    .find(|p| &p.id == id)
                    .ok_or_else(|| {
                        WorkbenchError::Storage(
                            "A specification references a missing project.".into(),
                        )
                    })?;
                project.specifications.push(row);
            } else {
                catalog.standalone_specs.push(row);
            }
        }
        for project in &mut catalog.projects {
            crate::catalog::sort_specs(&mut project.specifications);
        }
        crate::catalog::sort_specs(&mut catalog.standalone_specs);
        Ok(catalog)
    }
    pub fn project_identity(&self, id: &str) -> Result<String, WorkbenchError> {
        project_identity(&self.connection, id)
    }
    pub fn spec_identity(&self, id: &str) -> Result<String, WorkbenchError> {
        spec_identity(&self.connection, id)
    }
    pub fn spec_by_identity(&self, identity: &str) -> Result<Option<String>, WorkbenchError> {
        Ok(self
            .connection
            .query_row(
                "SELECT id FROM specifications WHERE identity=?",
                [identity],
                |r| r.get(0),
            )
            .optional()?)
    }
    /// Explicit Open must not detach a retained child or expose a removed project implicitly.
    pub fn require_open_specification_project(&self, identity: &str) -> Result<(), WorkbenchError> {
        let removed: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM specifications s JOIN projects p ON p.id=s.project_id
                WHERE s.identity=?1 AND p.opened=0)",
            [identity],
            |r| r.get(0),
        )?;
        if removed {
            return Err(WorkbenchError::Unavailable(
                "This specification belongs to a removed project. Reopen its project with Add project to restore it and its history.".into(),
            ));
        }
        Ok(())
    }
    /// The object store shared with lock-free core paths.
    pub fn objects(&self) -> &Arc<ObjectStore> {
        &self.objects
    }
    /// Truncates the write-ahead log after a full checkpoint (REQ-052.4). A reader that still
    /// holds an older snapshot makes the checkpoint partial; that is reported, not an error.
    pub fn checkpoint_wal(&self) -> Result<WalCheckpoint, WorkbenchError> {
        let (busy, log, checkpointed) =
            self.connection
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                })?;
        Ok(WalCheckpoint {
            complete: busy == 0 && log == checkpointed,
        })
    }
    /// Returns every free page to the file system. The baseline creates the database with
    /// `auto_vacuum=INCREMENTAL`, so this is a short write that maintenance runs on its own.
    pub fn reclaim_free_pages(&self) -> Result<(), WorkbenchError> {
        self.connection
            .execute_batch("PRAGMA incremental_vacuum;")?;
        Ok(())
    }
}

/// The registered filesystem identity of a project, through any connection.
pub(crate) fn project_identity(
    connection: &Connection,
    id: &str,
) -> Result<String, WorkbenchError> {
    connection
        .query_row("SELECT identity FROM projects WHERE id=?", [id], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or_else(|| WorkbenchError::Unavailable("The project is no longer registered.".into()))
}

/// The registered folder identity of a specification, through any connection.
pub(crate) fn spec_identity(connection: &Connection, id: &str) -> Result<String, WorkbenchError> {
    connection
        .query_row(
            "SELECT identity FROM specifications WHERE id=?",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| {
            WorkbenchError::Unavailable("The specification is no longer registered.".into())
        })
}

/// Outcome of [`Store::checkpoint_wal`]: `complete` is false when a reader kept frames in the log.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WalCheckpoint {
    pub complete: bool,
}

/// Opens one read-only connection to an opened baseline store for the read pool. It never writes,
/// never changes the journal mode and sees only committed state.
pub(crate) fn open_reader(directory: &Path) -> Result<Connection, WorkbenchError> {
    let connection = Connection::open_with_flags(
        directory.join(DATABASE_FILE),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    connection.pragma_update(None, "trusted_schema", "OFF")?;
    connection.pragma_update(None, "query_only", "ON")?;
    Ok(connection)
}

/// Last committed activity per specification, read without changing any published snapshot.
pub(crate) fn specification_activity(
    connection: &Connection,
) -> Result<std::collections::HashMap<String, String>, WorkbenchError> {
    let mut query = connection.prepare(
        "SELECT id,last_activity_at FROM specifications WHERE last_activity_at IS NOT NULL",
    )?;
    let rows = query.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Converts SQLite's signed revision into the nonnegative native catalog contract without defaults.
pub(crate) fn catalog_generation(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<u64> {
    let value: i64 = row.get(index)?;
    u64::try_from(value).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(index, value))
}

/// The stored form of a project's trust (`projects.trust`).
pub(crate) fn stored_trust(trust: ProjectTrust) -> &'static str {
    match trust {
        ProjectTrust::Trusted => "Trusted",
        ProjectTrust::Untrusted => "Untrusted",
    }
}

/// Reads `projects.trust`; a value outside the schema's CHECK is a conversion error, not a default.
pub(crate) fn project_trust(
    row: &rusqlite::Row<'_>,
    index: usize,
) -> rusqlite::Result<ProjectTrust> {
    match row.get::<_, String>(index)?.as_str() {
        "Trusted" => Ok(ProjectTrust::Trusted),
        "Untrusted" => Ok(ProjectTrust::Untrusted),
        other => Err(rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            format!("unrecognized project trust {other:?}").into(),
        )),
    }
}

#[cfg(test)]
mod tests;

/// Request-image provenance and optional typed reply hints share this transactional upgrade.
fn upgrade_to_53(connection: &rusqlite::Connection) -> Result<(), crate::WorkbenchError> {
    crate::plugins::snapshots::upgrade_to_53(connection)?;
    crate::agent::reply_metadata::upgrade(connection)
}
