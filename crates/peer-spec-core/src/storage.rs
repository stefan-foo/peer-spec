//! Durable catalog records and immutable captured objects. No SQLite value escapes into a view.
use crate::domain::*;
use crate::files;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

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
            if version > 14 {
                return Err(WorkbenchError::Storage(
                    "This database needs a newer version of Peer Spec.".into(),
                ));
            }
        }
        let connection = Connection::open(&database)?;
        let version: i64 = connection.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > 14 {
            return Err(WorkbenchError::Storage(
                "This database needs a newer version of Peer Spec.".into(),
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
                CREATE TABLE projects (
                    id TEXT PRIMARY KEY, identity TEXT NOT NULL UNIQUE, path TEXT NOT NULL,
                    label TEXT NOT NULL, roots TEXT NOT NULL, ordinal INTEGER NOT NULL
                );
                CREATE TABLE specifications (
                    id TEXT PRIMARY KEY, identity TEXT NOT NULL UNIQUE,
                    project_id TEXT REFERENCES projects(id), path TEXT NOT NULL,
                    title TEXT NOT NULL, relative_path TEXT NOT NULL, available INTEGER NOT NULL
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
                );
                PRAGMA user_version=2; COMMIT;",
            )?;
        }
        if (1..14).contains(&version) {
            backup_before_migration(&connection, directory, version)?;
        }
        if version == 1 {
            let transaction = connection.unchecked_transaction()?;
            transaction.execute_batch(
                "ALTER TABLE creation_operations ADD COLUMN title TEXT;
                ALTER TABLE creation_operations ADD COLUMN readme_digest TEXT;
                PRAGMA user_version=2;",
            )?;
            transaction.commit()?;
        }
        if version < 3 {
            let transaction = connection.unchecked_transaction()?;
            transaction.execute_batch(crate::conversations::SCHEMA)?;
            transaction.pragma_update(None, "user_version", 3)?;
            transaction.commit()?;
        }
        if version < 4 {
            let transaction = connection.unchecked_transaction()?;
            transaction.execute_batch(crate::discussions::SCHEMA)?;
            transaction.pragma_update(None, "user_version", 4)?;
            transaction.commit()?;
        }
        if version < 5 {
            let transaction = connection.unchecked_transaction()?;
            transaction.execute_batch(
                "ALTER TABLE projects ADD COLUMN opened INTEGER NOT NULL DEFAULT 1
                    CHECK (opened IN (0,1));
                ALTER TABLE projects ADD COLUMN catalog_generation INTEGER NOT NULL DEFAULT 0
                    CHECK (typeof(catalog_generation)='integer' AND catalog_generation>=0);
                PRAGMA user_version=5;",
            )?;
            transaction.commit()?;
        }
        std::fs::create_dir_all(directory.join("objects"))?;
        let store = Self {
            connection,
            directory: directory.to_owned(),
        };
        if version < 6 {
            crate::identity_migration::upgrade(&store)?;
        }
        if version < 7 {
            crate::discussions::upgrade_scope(&store)?;
        }
        if version < 8 {
            crate::agent::upgrade(&store)?;
        }
        if version < 9 {
            crate::agent::upgrade_questions(&store)?;
        }
        if version < 10 {
            crate::review::upgrade(&store)?;
        }
        if version < 11 {
            crate::agent::upgrade_admissions(&store)?;
        }
        if version < 12 {
            crate::conversations::deletion::upgrade(&store)?;
        }
        if version < 13 {
            crate::conversations::upgrade_empty_drafts(&store)?;
        }
        if version < 14 {
            crate::agent::upgrade_continuity(&store)?;
        }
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
            "SELECT id,project_id,title,path,relative_path,available FROM specifications",
        )?;
        let rows = query.query_map([], |r| {
            Ok(SpecificationRow {
                id: r.get(0)?,
                project_id: r.get(1)?,
                title: r.get(2)?,
                path: r.get(3)?,
                relative_path: r.get(4)?,
                available: r.get(5)?,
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

/// Preserve a consistent pre-migration database and immutable objects before changing a supported schema.
/// A failed migration retains this backup and rolls back the original schema transaction.
fn backup_before_migration(
    connection: &Connection,
    directory: &Path,
    version: i64,
) -> Result<(), WorkbenchError> {
    let backups = directory.join("migration-backups");
    std::fs::create_dir_all(&backups)?;
    let backup = backups.join(format!("v{version}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&backup)?;
    let database = backup.join("workbench.sqlite");
    connection.execute("VACUUM INTO ?1", [files::path_string(&database)?])?;
    std::fs::File::open(&database)?.sync_all()?;
    let objects = backup.join("objects");
    std::fs::create_dir(&objects)?;
    let original_objects = directory.join("objects");
    if original_objects.try_exists()? {
        for entry in std::fs::read_dir(original_objects)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                return Err(WorkbenchError::Storage(
                    "A non-regular content object prevents a safe migration backup.".into(),
                ));
            }
            // Objects are immutable; a hard link preserves them independently of later reference cleanup.
            std::fs::hard_link(entry.path(), objects.join(entry.file_name()))?;
            std::fs::File::open(entry.path())?.sync_all()?;
        }
    }
    std::fs::File::open(&objects)?.sync_all()?;
    std::fs::File::open(&backup)?.sync_all()?;
    std::fs::File::open(&backups)?.sync_all()?;
    Ok(())
}
