//! Durable catalog records and immutable captured objects. No SQLite value escapes into a view.
mod settings;

pub(crate) use settings::write_personal_settings;

use crate::domain::*;
use crate::files;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const SCHEMA_VERSION: i64 = 10;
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

/// One serialized writer, owned by the workbench; each connection configures durability explicitly.
pub(crate) struct Store {
    pub connection: Connection,
    pub directory: PathBuf,
}
impl Store {
    pub fn open(directory: &Path) -> Result<Self, WorkbenchError> {
        std::fs::create_dir_all(directory)?;
        let database = directory.join("workbench.sqlite");
        if database.try_exists()? {
            let inspection =
                Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let version: i64 = inspection.pragma_query_value(None, "user_version", |r| r.get(0))?;
            if version != 0
                && version != 7
                && version != 8
                && version != 9
                && version != SCHEMA_VERSION
            {
                return Err(WorkbenchError::Storage(
                    "This local Peer Spec state uses an unsupported database version. Open it with a compatible app build or choose a separate data directory.".into(),
                ));
            }
        }
        let connection = Connection::open(&database)?;
        let version: i64 = connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version != 0 && version != 7 && version != 8 && version != 9 && version != SCHEMA_VERSION
        {
            return Err(WorkbenchError::Storage(
                "This local Peer Spec state uses an unsupported database version. Open it with a compatible app build or choose a separate data directory.".into(),
            ));
        }
        connection.pragma_update(None, "foreign_keys", "ON")?;
        connection.pragma_update(None, "trusted_schema", "OFF")?;
        connection.pragma_update(None, "synchronous", "FULL")?;
        if version == 0 {
            connection.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
        }
        connection.pragma_update(None, "journal_mode", "WAL")?;
        if version == 0 {
            connection.execute_batch(
                "BEGIN IMMEDIATE;
                ",
            )?;
            connection.execute_batch(SCHEMA)?;
            connection.execute_batch(crate::conversations::SCHEMA)?;
            connection.execute_batch(crate::discussions::SCHEMA)?;
            crate::agent::install_schema(&connection)?;
            connection.execute_batch(crate::review::SCHEMA)?;
            connection.execute_batch(crate::conversations::deletion::SCHEMA)?;
            connection.execute_batch(ACTIVITY_TRIGGERS)?;
            connection.execute_batch(crate::agent::scheduling::SCHEMA)?;
            connection.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            connection.execute_batch("COMMIT;")?;
        }
        if version == 7 || version == 8 || version == 9 {
            connection.pragma_update(None, "foreign_keys", "OFF")?;
            let transaction = rusqlite::Transaction::new_unchecked(
                &connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let current: i64 =
                transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
            if current == 7 {
                transaction.execute_batch("CREATE TABLE source_operations_v8 (
                    id TEXT PRIMARY KEY,proposal_id TEXT NOT NULL REFERENCES proposals(id),specification_id TEXT NOT NULL REFERENCES specifications(id),journal TEXT NOT NULL);
                    INSERT INTO source_operations_v8 SELECT * FROM source_operations ORDER BY rowid;
                    DROP TABLE source_operations;
                    ALTER TABLE source_operations_v8 RENAME TO source_operations;
                    CREATE INDEX source_operations_proposal ON source_operations(proposal_id);")?;
            }
            if current == 7 || current == 8 {
                transaction.execute_batch("CREATE TABLE agent_reservations_v9 (
                    run_id TEXT PRIMARY KEY REFERENCES agent_runs(id), conversation_id TEXT NOT NULL REFERENCES conversations(id),
                    editing_worker INTEGER NOT NULL DEFAULT 0 CHECK(editing_worker IN(0,1)), specification_id TEXT NOT NULL REFERENCES specifications(id),
                    owner_id TEXT NOT NULL, cancel_requested INTEGER NOT NULL DEFAULT 0 CHECK(cancel_requested IN(0,1)));
                    INSERT INTO agent_reservations_v9(run_id,conversation_id,specification_id,owner_id,cancel_requested) SELECT run_id,conversation_id,specification_id,owner_id,cancel_requested FROM agent_reservations;
                    DROP TABLE agent_reservations;
                    ALTER TABLE agent_reservations_v9 RENAME TO agent_reservations;
                    CREATE UNIQUE INDEX agent_personal_reservation ON agent_reservations(conversation_id) WHERE editing_worker=0;
                    CREATE INDEX agent_reservations_specification ON agent_reservations(specification_id);")?;
                transaction.execute_batch(crate::agent::scheduling::SCHEMA)?;
            } else if current == 9 {
                // Early schema-9 development builds did not persist fair-dispatch order. Preserve
                // existing values when present; otherwise all specs begin without a previous turn.
                let has_dispatch_order: bool = transaction.query_row(
                    "SELECT EXISTS(SELECT 1 FROM pragma_table_info('editing_specs') WHERE name='last_dispatch_order')",
                    [], |row| row.get(0),
                )?;
                if !has_dispatch_order {
                    transaction.execute_batch("ALTER TABLE editing_specs ADD COLUMN last_dispatch_order INTEGER NOT NULL DEFAULT 0;")?;
                }
            } else if current != SCHEMA_VERSION {
                return Err(WorkbenchError::Storage(
                    "The database schema changed during editing queue migration.".into(),
                ));
            }
            if current == 7 || current == 8 || current == 9 {
                let violations: i64 = transaction.query_row(
                    "SELECT COUNT(*) FROM pragma_foreign_key_check",
                    [],
                    |row| row.get(0),
                )?;
                if violations != 0 {
                    return Err(WorkbenchError::Storage(
                        "Editing queue migration failed its reference check.".into(),
                    ));
                }
                transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            transaction.commit()?;
            connection.pragma_update(None, "foreign_keys", "ON")?;
        }
        crate::conversations::repair_placeholder_titles(&connection)?;
        std::fs::create_dir_all(directory.join("objects"))?;
        let store = Self {
            connection,
            directory: directory.to_owned(),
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
        let target = self.directory.join("objects").join(digest);
        if target.exists() {
            if std::fs::read(&target)? != bytes {
                return Err(WorkbenchError::RecoveryRequired(
                    "A retained content object failed verification.".into(),
                ));
            }
            return Ok(());
        }
        let stage = self
            .directory
            .join("objects")
            .join(format!(".stage-{}", uuid::Uuid::new_v4()));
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
        std::fs::File::open(self.directory.join("objects"))?.sync_all()?;
        Ok(())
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
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(WorkbenchError::RecoveryRequired(
                "An object reference has an invalid digest.".into(),
            ));
        }
        if !matches!(
            mime_type.as_str(),
            "image/png" | "image/jpeg" | "image/gif" | "image/webp"
        ) {
            return Err(WorkbenchError::RecoveryRequired(
                "A captured asset has an invalid media type.".into(),
            ));
        }
        let mut bytes = Vec::new();
        std::fs::File::open(self.directory.join("objects").join(&digest))?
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
