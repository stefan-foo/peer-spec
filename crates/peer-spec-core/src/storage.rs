//! Durable catalog records and immutable captured objects. No SQLite value escapes into a view.
//!
//! Owns the data directory (`data_directory`), the baseline store gate and creation (ADR-002), the
//! object store layout and the SQLite build assertion. Domain modules contribute their table
//! definitions; only this module decides when they are created.
pub(crate) mod data_directory;
mod settings;
mod sqlite_build;

pub(crate) use data_directory::DataDirectory;
pub(crate) use settings::write_personal_settings;

use crate::domain::*;
use crate::files;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The baseline schema (ADR-002). Builds before the baseline wrote 0–10; a store with any lower
/// version is refused, never migrated.
const SCHEMA_VERSION: i64 = 11;
/// Object store layout: `objects/<first two hex digits>/<digest>`.
const OBJECT_LAYOUT: u32 = 1;
const DATABASE_FILE: &str = "workbench.sqlite";
pub(crate) const OBJECTS_DIRECTORY: &str = "objects";
const OBJECT_LAYOUT_FILE: &str = "LAYOUT";
/// Explicit wait for the writer lock instead of relying on the library default (C-15).
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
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
CREATE TABLE creation_operations (
    id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id),
    target TEXT NOT NULL, stage TEXT NOT NULL, stage_identity TEXT,
    state TEXT NOT NULL, parents TEXT NOT NULL,
    title TEXT, readme_digest TEXT
);";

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
    /// A baseline store. `layout_recorded` is false only when creation stopped after the database
    /// committed and before `objects/LAYOUT` was written, with no objects installed yet.
    Baseline { layout_recorded: bool },
    /// Anything else: a store from before the baseline, or unknown contents.
    PreBaseline,
    /// A store or object layout written by a newer core.
    Newer,
}

/// Classifies a held directory for the version gate. The database is opened read-only without
/// changing its journal mode; nothing is created or written.
pub(crate) fn inspect(directory: &Path) -> Result<StoreGeneration, WorkbenchError> {
    let mut database_present = false;
    let mut only_creation_entries = true;
    for entry in std::fs::read_dir(directory)? {
        let name = entry?.file_name();
        match name.to_str() {
            Some(DATABASE_FILE) => database_present = true,
            Some(name) if is_creation_entry(name) => {}
            _ => only_creation_entries = false,
        }
    }
    if !database_present {
        return Ok(if only_creation_entries {
            StoreGeneration::Empty
        } else {
            StoreGeneration::PreBaseline
        });
    }
    let inspection = Connection::open_with_flags(
        directory.join(DATABASE_FILE),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let version: i64 = inspection.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version > SCHEMA_VERSION {
        return Ok(StoreGeneration::Newer);
    }
    if version < SCHEMA_VERSION {
        let defined: i64 =
            inspection.query_row("SELECT COUNT(*) FROM sqlite_schema", [], |r| r.get(0))?;
        // An uninitialized database is what an interrupted baseline creation leaves behind.
        return Ok(if version == 0 && defined == 0 && only_creation_entries {
            StoreGeneration::Empty
        } else {
            StoreGeneration::PreBaseline
        });
    }
    let objects = directory.join(OBJECTS_DIRECTORY);
    match std::fs::read_to_string(objects.join(OBJECT_LAYOUT_FILE)) {
        Ok(layout) => match layout.trim().parse::<u32>() {
            Ok(OBJECT_LAYOUT) => Ok(StoreGeneration::Baseline {
                layout_recorded: true,
            }),
            Ok(layout) if layout > OBJECT_LAYOUT => Ok(StoreGeneration::Newer),
            _ => Err(WorkbenchError::RecoveryRequired(
                "The local object store records an unrecognized layout.".into(),
            )),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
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
        Err(error) => Err(error.into()),
    }
}

/// Entries that may exist before a baseline store is complete: the ownership records, a staged
/// holder record, the database's own files and Finder metadata, which browsing the folder creates.
fn is_creation_entry(name: &str) -> bool {
    matches!(
        name,
        data_directory::LOCK_FILE
            | data_directory::HOLDER_FILE
            | ".DS_Store"
            | "workbench.sqlite-wal"
            | "workbench.sqlite-shm"
            | "workbench.sqlite-journal"
    ) || (name.starts_with(".workbench.holder.") && name.ends_with(".tmp"))
}

/// Creates every baseline table, trigger and index in one immediate transaction, then requires
/// `PRAGMA quick_check` to report `ok`.
fn create_baseline(connection: &Connection) -> Result<(), WorkbenchError> {
    let transaction = connection.unchecked_transaction()?;
    transaction.execute_batch(SCHEMA)?;
    transaction.execute_batch(crate::conversations::SCHEMA)?;
    transaction.execute_batch(crate::discussions::SCHEMA)?;
    crate::agent::install_schema(&transaction)?;
    transaction.execute_batch(crate::review::SCHEMA)?;
    transaction.execute_batch(crate::conversations::deletion::SCHEMA)?;
    transaction.execute_batch(ACTIVITY_TRIGGERS)?;
    transaction.execute_batch(crate::agent::scheduling::SCHEMA)?;
    transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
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

/// The only mapping from a content digest to its object file (layout 1). Installs, reads and any
/// object enumeration derive paths here.
pub(crate) fn object_path(directory: &Path, digest: &str) -> Result<PathBuf, WorkbenchError> {
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(WorkbenchError::RecoveryRequired(
            "An object reference has an invalid digest.".into(),
        ));
    }
    Ok(directory
        .join(OBJECTS_DIRECTORY)
        .join(&digest[..2])
        .join(digest))
}

/// Installs content-addressed bytes at their layout-1 path. Staging is a unique sibling under
/// `objects/.stage-*`; publication is a hard link that never replaces an existing object, so
/// concurrent installs of one digest both succeed and an existing object is only verified.
pub(crate) fn install_object(
    directory: &Path,
    digest: &str,
    bytes: &[u8],
) -> Result<(), WorkbenchError> {
    let target = object_path(directory, digest)?;
    if target.exists() {
        if std::fs::read(&target)? != bytes {
            return Err(WorkbenchError::RecoveryRequired(
                "A retained content object failed verification.".into(),
            ));
        }
        return Ok(());
    }
    let objects = directory.join(OBJECTS_DIRECTORY);
    let shard = target.parent().ok_or_else(|| {
        WorkbenchError::RecoveryRequired("An object path has no shard directory.".into())
    })?;
    std::fs::create_dir_all(shard)?;
    let stage = objects.join(format!(".stage-{}", uuid::Uuid::new_v4()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&stage)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    // Hard-link installation is atomic and refuses an existing object name.
    match std::fs::hard_link(&stage, &target) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            if std::fs::read(&target)? != bytes {
                return Err(WorkbenchError::RecoveryRequired(
                    "A retained object changed during installation.".into(),
                ));
            }
        }
        Err(e) => return Err(e.into()),
    }
    std::fs::remove_file(stage)?;
    std::fs::File::open(shard)?.sync_all()?;
    std::fs::File::open(objects)?.sync_all()?;
    Ok(())
}

/// One serialized writer, owned by the workbench; each connection configures durability explicitly.
///
/// The store owns its [`DataDirectory`], so the exclusive lock lives exactly as long as the
/// database connection, including while worker threads still share the state.
pub(crate) struct Store {
    pub connection: Connection,
    pub directory: PathBuf,
    _ownership: DataDirectory,
}
impl Store {
    /// Opens or creates the baseline store in a held directory.
    ///
    /// Verifies the SQLite build, then applies the version gate before anything is written: an
    /// older store returns `NeedsFreshStart` and a newer one `CreatedByNewerVersion`, both
    /// unmodified. An empty directory receives the baseline schema in one immediate transaction,
    /// which must pass `PRAGMA quick_check`, and then `objects/LAYOUT`.
    pub fn open(ownership: DataDirectory) -> Result<Self, WorkbenchError> {
        sqlite_build::verify()?;
        let directory = ownership.path().to_owned();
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
        if generation == StoreGeneration::Empty {
            create_baseline(&connection)?;
        }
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
        crate::conversations::repair_placeholder_titles(&connection)?;
        let store = Self {
            connection,
            directory,
            _ownership: ownership,
        };
        crate::agent::recover(&store)?;
        Ok(store)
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
            "SELECT id,label,path,roots,catalog_generation,identity FROM projects ORDER BY ordinal,id",
        )?;
        let rows = query.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                catalog_generation(r, 4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        for row in rows {
            let (id, label, path, roots, catalog_generation, identity) = row?;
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
    pub fn refresh_activity(&self, catalog: &mut CatalogSnapshot) -> Result<(), WorkbenchError> {
        let mut query = self.connection.prepare(
            "SELECT id,last_activity_at FROM specifications WHERE last_activity_at IS NOT NULL",
        )?;
        let rows = query.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let activity = rows.collect::<Result<std::collections::HashMap<_, _>, _>>()?;
        for row in catalog
            .projects
            .iter_mut()
            .flat_map(|p| &mut p.specifications)
            .chain(&mut catalog.standalone_specs)
        {
            row.last_activity_at = activity.get(&row.id).cloned();
        }
        Ok(())
    }

    pub fn project_identity(&self, id: &str) -> Result<String, WorkbenchError> {
        self.connection
            .query_row("SELECT identity FROM projects WHERE id=?", [id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(|| {
                WorkbenchError::Unavailable("The project is no longer registered.".into())
            })
    }
    pub fn spec_identity(&self, id: &str) -> Result<String, WorkbenchError> {
        self.connection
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
    pub fn retain_asset(&self, bytes: &[u8], mime: &str) -> Result<String, WorkbenchError> {
        let digest = files::digest(bytes);
        self.install_object(&digest, bytes)?;
        let id = format!("{digest}-{}", mime.replace('/', "-"));
        self.connection.execute(
            "INSERT OR IGNORE INTO captured_assets(id,digest,mime_type) VALUES(?1,?2,?3)",
            params![id, digest, mime],
        )?;
        Ok(id)
    }
    pub fn install_object(&self, digest: &str, bytes: &[u8]) -> Result<(), WorkbenchError> {
        install_object(&self.directory, digest, bytes)
    }
    pub fn asset(&self, id: &str) -> Result<AssetData, WorkbenchError> {
        let record = self
            .connection
            .query_row(
                "SELECT digest,mime_type FROM captured_assets WHERE id=?",
                [id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?;
        let (digest, mime_type) = record.ok_or_else(|| {
            WorkbenchError::Unavailable(
                "This image is not part of the captured reader resources.".into(),
            )
        })?;
        let path = object_path(&self.directory, &digest)?;
        if !matches!(
            mime_type.as_str(),
            "image/png" | "image/jpeg" | "image/gif" | "image/webp"
        ) {
            return Err(WorkbenchError::RecoveryRequired(
                "A captured asset has an invalid media type.".into(),
            ));
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(files::ASSET_LIMIT + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > files::ASSET_LIMIT {
            return Err(WorkbenchError::RecoveryRequired(
                "A captured image exceeds its permitted size.".into(),
            ));
        }
        if files::digest(&bytes) != digest {
            return Err(WorkbenchError::RecoveryRequired(
                "The captured image failed verification.".into(),
            ));
        }
        Ok(AssetData {
            bytes,
            mime_type,
            revision: digest,
        })
    }
}

/// Converts SQLite's signed revision into the nonnegative native catalog contract without defaults.
pub(crate) fn catalog_generation(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<u64> {
    let value: i64 = row.get(index)?;
    u64::try_from(value).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(index, value))
}

#[cfg(test)]
mod tests;
