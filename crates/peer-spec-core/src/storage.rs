//! Durable catalog records and immutable captured objects. No SQLite value escapes into a view.
use crate::domain::*;
use crate::files;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const SCHEMA_VERSION: i64 = 5;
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
    title TEXT NOT NULL, relative_path TEXT NOT NULL, available INTEGER NOT NULL, modified_at INTEGER, last_activity_at TEXT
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
                && version != 1
                && version != 2
                && version != 3
                && version != 4
                && version != SCHEMA_VERSION
            {
                return Err(WorkbenchError::Storage(
                    "This local Peer Spec state predates the current development schema. Delete the data directory to start with fresh local state.".into(),
                ));
            }
        }
        let connection = Connection::open(&database)?;
        let version: i64 = connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version != 0
            && version != 1
            && version != 2
            && version != 3
            && version != 4
            && version != SCHEMA_VERSION
        {
            return Err(WorkbenchError::Storage(
                "This local Peer Spec state predates the current development schema. Delete the data directory to start with fresh local state.".into(),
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
            connection.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            connection.execute_batch("COMMIT;")?;
        }
        if version == 1 {
            let transaction = connection.unchecked_transaction()?;
            transaction.execute_batch(crate::agent::steering::SCHEMA)?;
            transaction.execute_batch("ALTER TABLE agent_question_drafts ADD COLUMN resolved INTEGER NOT NULL DEFAULT 0 CHECK(resolved IN (0,1));")?;
            transaction.pragma_update(None, "user_version", 2)?;
            transaction.commit()?;
        }
        if version == 1 || version == 2 {
            let transaction = connection.unchecked_transaction()?;
            transaction.execute_batch("ALTER TABLE agent_answers ADD COLUMN delivery TEXT NOT NULL DEFAULT 'queued'; ALTER TABLE agent_answers ADD COLUMN message_id TEXT; UPDATE agent_answers SET delivery='uncertain';")?;
            transaction.pragma_update(None, "user_version", 3)?;
            transaction.commit()?;
        }
        if version == 1 || version == 2 || version == 3 {
            let transaction = connection.unchecked_transaction()?;
            transaction.execute_batch(
                "ALTER TABLE conversations ADD COLUMN title_origin TEXT NOT NULL DEFAULT 'user' CHECK(title_origin IN ('fallback','provider','user'));",
            )?;
            transaction.pragma_update(None, "user_version", 4)?;
            transaction.commit()?;
        }
        if (1..=4).contains(&version) {
            let transaction = connection.unchecked_transaction()?;
            transaction.execute_batch("ALTER TABLE specifications ADD COLUMN modified_at INTEGER; ALTER TABLE specifications ADD COLUMN last_activity_at TEXT;")?;
            transaction.execute_batch("UPDATE specifications SET last_activity_at=(SELECT MAX(recorded_at) FROM (
                SELECT v.recorded_at FROM conversations c JOIN messages m ON m.conversation_id=c.id JOIN message_versions v ON v.message_id=m.id WHERE c.specification_id=specifications.id
                UNION ALL SELECT r.recorded_at FROM conversations c JOIN resolution_events r ON r.conversation_id=c.id WHERE c.specification_id=specifications.id));")?;
            transaction.execute_batch(ACTIVITY_TRIGGERS)?;
            transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            transaction.commit()?;
        }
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
