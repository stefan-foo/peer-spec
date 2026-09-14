//! One-time legacy identity verification and scoped evidence bindings; runtime never compares dev:ino.
//! The plan observes only retained locators before its database-only transaction and never changes source.
use crate::{
    WorkbenchError, anchors::SourceAnchor, creation::CreationOwnerRole, discussions, files,
    files::identity::RecordedIdentity, storage::Store,
};
use rusqlite::{OptionalExtension, params};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::Path;

const SCHEMA: &str = "
CREATE TABLE source_identity_bindings (
    specification_id TEXT NOT NULL REFERENCES specifications(id),
    original_identity TEXT NOT NULL, stable_identity TEXT NOT NULL,
    PRIMARY KEY(specification_id,original_identity)
);
CREATE TABLE creation_identity_bindings (
    operation_id TEXT NOT NULL REFERENCES creation_operations(id),
    owner_role TEXT NOT NULL CHECK(owner_role IN ('parent','stage')),
    relative_path TEXT NOT NULL, original_identity TEXT NOT NULL, stable_identity TEXT NOT NULL,
    PRIMARY KEY(operation_id,owner_role,relative_path,original_identity)
);";

/// A retained locator and its unchanged pre-migration authority; absence of verification remains explicit.
struct FolderRecord {
    id: String,
    identity: String,
    path: String,
    project_id: Option<String>,
}

/// Only proven identities receive an upgrade; every other record retains its original evidence.
struct FolderMigration {
    record: FolderRecord,
    verified_identity: Option<String>,
}

/// One immutable source identity verified inside its owning specification.
struct SourceBinding {
    specification_id: String,
    original: String,
    stable: String,
}

/// A creation owner is scoped to its exact journal role and recorded locator, not just an object number.
struct CreationBinding {
    operation_id: String,
    role: CreationOwnerRole,
    relative_path: String,
    original: String,
    stable: String,
}

/// Recorded publication inputs remain immutable while each owner receives independent verification.
struct CreationRecord {
    id: String,
    project_id: String,
    target: String,
    stage: String,
    stage_identity: String,
    parents: String,
}

fn folder_records(store: &Store, query: &str) -> Result<Vec<FolderRecord>, WorkbenchError> {
    Ok(store
        .connection
        .prepare(query)?
        .query_map([], |row| {
            Ok(FolderRecord {
                id: row.get(0)?,
                identity: row.get(1)?,
                path: row.get(2)?,
                project_id: row.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?)
}

/// Unreadable, malformed, mismatched or unsupported old evidence has no upgrade witness.
/// Its retained record remains unverified; no current path or inode substitutes for a failed check.
fn verified_identity(file: &File, recorded: &str) -> Option<String> {
    RecordedIdentity::parse(recorded)
        .ok()?
        .verify_for_migration(file)
        .ok()?
}

fn verify_folder(record: &FolderRecord, projects: &[FolderMigration]) -> Option<String> {
    let file = if let Some(project_id) = &record.project_id {
        let project = projects
            .iter()
            .find(|project| &project.record.id == project_id)?;
        let identity = project.verified_identity.as_deref()?;
        let root = files::open_root(Path::new(&project.record.path), Some(identity)).ok()?;
        let relative = Path::new(&record.path)
            .strip_prefix(&project.record.path)
            .ok()?;
        files::open_relative(&root, relative, true).ok()?
    } else {
        files::open_root(Path::new(&record.path), None).ok()?
    };
    verified_identity(&file, &record.identity)
}

fn reject_collisions(records: &mut [FolderMigration]) {
    let existing: HashMap<_, _> = records
        .iter()
        .map(|record| (record.record.identity.clone(), record.record.id.clone()))
        .collect();
    let mut candidates: HashMap<String, usize> = HashMap::new();
    for record in records.iter() {
        if let Some(identity) = &record.verified_identity {
            *candidates.entry(identity.clone()).or_default() += 1;
        }
    }
    for record in records {
        let Some(identity) = &record.verified_identity else {
            continue;
        };
        if let Some(owner) = existing.get(identity) {
            if owner != &record.record.id {
                record.verified_identity = None;
            }
        } else if candidates.get(identity).is_some_and(|count| *count > 1) {
            record.verified_identity = None;
        }
    }
}

fn source_bindings(
    store: &Store,
    specifications: &[FolderMigration],
) -> Result<Vec<SourceBinding>, WorkbenchError> {
    let mut query = store.connection.prepare(
        "SELECT d.specification_id,a.source_revision,a.original_evidence
         FROM discussion_anchors a JOIN drafts d ON d.id=a.draft_id",
    )?;
    let mut rows = query.query([])?;
    let mut candidates: HashMap<(String, String), HashSet<String>> = HashMap::new();
    while let Some(row) = rows.next()? {
        let specification_id: String = row.get(0)?;
        let revision: String = row.get(1)?;
        let evidence: String = row.get(2)?;
        let Some(specification) = specifications
            .iter()
            .find(|record| record.record.id == specification_id)
        else {
            return Err(WorkbenchError::Storage(
                "A discussion references a missing specification.".into(),
            ));
        };
        if let Some(binding) = verify_source(store, specification, &revision, &evidence) {
            candidates
                .entry((specification_id, binding.0))
                .or_default()
                .insert(binding.1);
        }
    }
    Ok(candidates
        .into_iter()
        .filter_map(|((specification_id, original), identities)| {
            if identities.len() != 1 {
                return None;
            }
            identities.into_iter().next().map(|stable| SourceBinding {
                specification_id,
                original,
                stable,
            })
        })
        .collect())
}

fn verify_source(
    store: &Store,
    specification: &FolderMigration,
    revision: &str,
    evidence: &str,
) -> Option<(String, String)> {
    let identity = specification.verified_identity.as_deref()?;
    let bytes = discussions::retained_source(store, revision).ok()?;
    let anchor = SourceAnchor::decode(evidence, &bytes).ok()?;
    if !matches!(
        RecordedIdentity::parse(anchor.original_file_identity()).ok()?,
        RecordedIdentity::Legacy { .. }
    ) {
        return None;
    }
    let root = files::open_root(Path::new(&specification.record.path), Some(identity)).ok()?;
    let current = files::open_relative(&root, Path::new(anchor.relative_path()), false).ok()?;
    if !current.metadata().ok()?.is_file() {
        return None;
    }
    let stable = verified_identity(&current, anchor.original_file_identity())?;
    Some((anchor.original_file_identity().into(), stable))
}

fn creation_bindings(
    store: &Store,
    projects: &[FolderMigration],
) -> Result<Vec<CreationBinding>, WorkbenchError> {
    let mut query = store.connection.prepare(
        "SELECT id,project_id,target,stage,stage_identity,parents FROM creation_operations
         WHERE state='ready' AND stage_identity IS NOT NULL AND title IS NOT NULL AND readme_digest IS NOT NULL",
    )?;
    let mut rows = query.query([])?;
    let mut bindings = Vec::new();
    while let Some(row) = rows.next()? {
        let record = CreationRecord {
            id: row.get(0)?,
            project_id: row.get(1)?,
            target: row.get(2)?,
            stage: row.get(3)?,
            stage_identity: row.get(4)?,
            parents: row.get(5)?,
        };
        let Some(project) = projects
            .iter()
            .find(|project| project.record.id == record.project_id)
        else {
            return Err(WorkbenchError::Storage(
                "A creation journal references a missing project.".into(),
            ));
        };
        if let Some(verified) = verify_creation(project, &record) {
            bindings.extend(verified);
        }
    }
    Ok(bindings)
}

fn verify_creation(
    project: &FolderMigration,
    operation: &CreationRecord,
) -> Option<Vec<CreationBinding>> {
    let project_identity = project.verified_identity.as_deref()?;
    let root = files::open_root(Path::new(&project.record.path), Some(project_identity)).ok()?;
    let parents: Vec<(String, String, bool)> = serde_json::from_str(&operation.parents).ok()?;
    let stage = Path::new(&operation.stage)
        .strip_prefix(&project.record.path)
        .ok()?;
    let target = Path::new(&operation.target)
        .strip_prefix(&project.record.path)
        .ok()?;
    if stage.parent() != target.parent() {
        return None;
    }
    crate::creation::require_parent_chain(&parents, stage.parent()?).ok()?;
    let mut bindings = Vec::new();
    for (relative, original, _) in parents {
        let parent = files::open_relative(&root, Path::new(&relative), true).ok()?;
        let stable = verified_identity(&parent, &original)?;
        bindings.push(CreationBinding {
            operation_id: operation.id.clone(),
            role: CreationOwnerRole::Parent,
            relative_path: relative,
            original,
            stable,
        });
    }
    let parent = files::open_relative(&root, stage.parent()?, true).ok()?;
    match files::open_child(&parent, stage.file_name()?.to_str()?, true) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        _ => return None,
    }
    let published = files::open_relative(&root, target, true).ok()?;
    let stable = verified_identity(&published, &operation.stage_identity)?;
    bindings.push(CreationBinding {
        operation_id: operation.id.clone(),
        role: CreationOwnerRole::Stage,
        relative_path: files::path_string(stage).ok()?,
        original: operation.stage_identity.clone(),
        stable,
    });
    Some(bindings)
}

/// Upgrades only verified owners; collision/uncertainty leaves old identities and evidence intact.
pub(crate) fn upgrade(store: &Store) -> Result<(), WorkbenchError> {
    let mut projects: Vec<_> = folder_records(store, "SELECT id,identity,path,NULL FROM projects")?
        .into_iter()
        .map(|record| {
            let verified_identity = verify_folder(&record, &[]);
            FolderMigration {
                record,
                verified_identity,
            }
        })
        .collect();
    reject_collisions(&mut projects);
    let mut specifications: Vec<_> = folder_records(
        store,
        "SELECT id,identity,path,project_id FROM specifications",
    )?
    .into_iter()
    .map(|record| {
        let verified_identity = verify_folder(&record, &projects);
        FolderMigration {
            record,
            verified_identity,
        }
    })
    .collect();
    reject_collisions(&mut specifications);
    let sources = source_bindings(store, &specifications)?;
    let creations = creation_bindings(store, &projects)?;

    let transaction = store.connection.unchecked_transaction()?;
    transaction.execute_batch(SCHEMA)?;
    for project in projects {
        if let Some(stable) = project.verified_identity {
            let changed = transaction.execute(
                "UPDATE projects SET identity=?1 WHERE id=?2 AND identity=?3",
                params![stable, project.record.id, project.record.identity],
            )?;
            require_one(changed)?;
        }
    }
    for specification in specifications {
        let changed = if let Some(stable) = specification.verified_identity {
            transaction.execute(
                "UPDATE specifications SET identity=?1 WHERE id=?2 AND identity=?3",
                params![
                    stable,
                    specification.record.id,
                    specification.record.identity
                ],
            )?
        } else {
            transaction.execute(
                "UPDATE specifications SET available=0 WHERE id=?1 AND identity=?2",
                params![specification.record.id, specification.record.identity],
            )?
        };
        require_one(changed)?;
    }
    for source in sources {
        transaction.execute("INSERT INTO source_identity_bindings(specification_id,original_identity,stable_identity) VALUES(?1,?2,?3)", params![source.specification_id,source.original,source.stable])?;
    }
    for binding in creations {
        transaction.execute("INSERT INTO creation_identity_bindings(operation_id,owner_role,relative_path,original_identity,stable_identity) VALUES(?1,?2,?3,?4,?5)", params![binding.operation_id,binding.role.as_str(),binding.relative_path,binding.original,binding.stable])?;
    }
    transaction.pragma_update(None, "user_version", 6)?;
    transaction.commit()?;
    Ok(())
}

fn require_one(changed: usize) -> Result<(), WorkbenchError> {
    if changed != 1 {
        return Err(WorkbenchError::Conflict("The catalog changed while filesystem identities were being verified. Restart to retry migration.".into()));
    }
    Ok(())
}

impl Store {
    /// Legacy source identity is usable only through an original-specification migration witness.
    pub(crate) fn verified_source_identity(
        &self,
        specification_id: &str,
        original: &str,
    ) -> Result<Option<String>, WorkbenchError> {
        if matches!(
            RecordedIdentity::parse(original)?,
            RecordedIdentity::Stable { .. }
        ) {
            return Ok(Some(original.into()));
        }
        let identity: Option<String> = self.connection.query_row(
            "SELECT stable_identity FROM source_identity_bindings WHERE specification_id=?1 AND original_identity=?2",
            params![specification_id,original], |row| row.get(0),
        ).optional()?;
        if let Some(identity) = &identity {
            RecordedIdentity::require_stable(identity)?;
        }
        Ok(identity)
    }

    /// Each legacy journal owner needs its own verified operation/role/locator binding.
    pub(crate) fn verified_creation_identity(
        &self,
        operation_id: &str,
        role: CreationOwnerRole,
        relative_path: &str,
        original: &str,
    ) -> Result<String, WorkbenchError> {
        if matches!(
            RecordedIdentity::parse(original)?,
            RecordedIdentity::Stable { .. }
        ) {
            return Ok(original.into());
        }
        let identity: Option<String> = self.connection.query_row(
            "SELECT stable_identity FROM creation_identity_bindings WHERE operation_id=?1 AND owner_role=?2 AND relative_path=?3 AND original_identity=?4",
            params![operation_id,role.as_str(),relative_path,original], |row| row.get(0),
        ).optional()?;
        let identity = identity.ok_or_else(|| WorkbenchError::RecoveryRequired(
            "A legacy creation owner could not be verified against its persistent volume identity. The journal and current files are retained for inspection.".into(),
        ))?;
        RecordedIdentity::require_stable(&identity)?;
        Ok(identity)
    }
}
