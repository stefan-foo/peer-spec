//! Objects and the replica folder: the published manifest's bytes are fetched into the object
//! store, then the folder is made to match the manifest exactly.
//!
//! The folder is app-owned (`<data>/replicas/<session>/<folder>`): each changed file is written
//! to a temporary sibling and renamed over its target, files no longer in the manifest are
//! deleted, and every path comes from a checked [`SpecPath`] below the registered folder, so
//! nothing outside it is touched.
use super::binding::{self, ReplicaState};
use super::sink::{Sink, failure};
use crate::collaboration::protocol::scalar::{Sha256Digest, WireUuid};
use crate::collaboration::share::ReplicaFailure;
use crate::execution::recover_lock;
use crate::platform::{self, AccessMode};
use crate::spec_path::SpecPath;
use crate::{ChangeKind, WorkbenchError, files};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Folder of all replicas inside the data directory.
const REPLICAS_DIRECTORY: &str = "replicas";

/// The replica project root of `session`.
pub(super) fn replica_root(data_directory: &Path, session: WireUuid) -> PathBuf {
    data_directory
        .join(REPLICAS_DIRECTORY)
        .join(session.to_string())
}

/// The manifest of the published files: relative path → (digest, size).
pub(super) type Manifest = BTreeMap<String, (String, u64)>;

/// The current manifest. Callers that need it for several steps load it once and pass it on.
pub(super) fn manifest(sink: &Sink) -> Result<Manifest, WorkbenchError> {
    let reads = sink.core.reads()?;
    let mut query = reads.prepare(
        "SELECT relative_path,digest,size FROM replica_files WHERE session=?1 ORDER BY relative_path",
    )?;
    let rows = query.query_map([sink.target.session.to_string()], |row| {
        Ok((
            row.get::<_, String>(0)?,
            (row.get::<_, String>(1)?, row.get::<_, i64>(2)? as u64),
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn stored(sink: &Sink, digest: &str) -> Result<bool, WorkbenchError> {
    Ok(crate::storage::object_path(sink.core.directory(), digest)?.is_file())
}

/// Manifest digests not yet in the object store.
pub(super) fn missing(sink: &Sink) -> Result<Vec<Sha256Digest>, WorkbenchError> {
    let mut missing = Vec::new();
    for (digest, _) in manifest(sink)?.into_values() {
        if !stored(sink, &digest)? {
            missing.push(Sha256Digest::parse(&digest).map_err(|_| {
                WorkbenchError::RecoveryRequired("A replica manifest digest is invalid.".into())
            })?);
        }
    }
    missing.sort_unstable();
    missing.dedup();
    Ok(missing)
}

/// Whether `manifest` lists `digest`.
pub(super) fn is_listed(manifest: &Manifest, digest: &Sha256Digest) -> bool {
    let digest = digest.to_string();
    manifest.values().any(|(listed, _)| *listed == digest)
}

/// Installs one fetched object of `manifest` after checking its digest and size.
pub(super) fn store(
    sink: &Sink,
    manifest: &Manifest,
    digest: &Sha256Digest,
    bytes: &[u8],
) -> Result<(), ReplicaFailure> {
    let digest = digest.to_string();
    if files::digest(bytes) != digest {
        return Err(ReplicaFailure::Invalid);
    }
    let mut referenced = manifest.values().filter(|(listed, _)| *listed == digest);
    match referenced.next() {
        Some((_, size)) if *size == bytes.len() as u64 => {}
        _ => return Err(ReplicaFailure::Invalid),
    }
    sink.core
        .objects()
        .install(&digest, bytes)
        .map_err(|_| ReplicaFailure::Storage)
}

/// Makes the folder match the manifest when every object is stored; otherwise does nothing.
/// The manifest is read under the materializing lock: one read before it could be older than
/// the one another thread just wrote, and would put the folder back.
pub(super) fn if_complete(sink: &Sink) -> Result<(), ReplicaFailure> {
    let _serialized = recover_lock(&sink.materializing);
    let manifest = &manifest(sink).map_err(failure)?;
    for (digest, _) in manifest.values() {
        if !stored(sink, digest).map_err(failure)? {
            return Ok(());
        }
    }
    let binding = {
        let reads = sink.core.reads().map_err(failure)?;
        binding::by_session(&reads, sink.target.session)
            .map_err(failure)?
            .ok_or(ReplicaFailure::Storage)?
    };
    let changed = write_folder(sink, &binding.specification_id, manifest).map_err(failure)?;
    let joined = binding.state == ReplicaState::Joining;
    if !changed.is_empty() || joined {
        let mut state = sink.core.writer().map_err(failure)?;
        if joined {
            binding::set_state(
                &state.store.connection,
                sink.target.session,
                ReplicaState::Active,
            )
            .map_err(failure)?;
        }
        if !changed.is_empty() {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs() as i64);
            state
                .store
                .connection
                .execute(
                    "UPDATE specifications SET modified_at=?2 WHERE id=?1",
                    rusqlite::params![binding.specification_id, now],
                )
                .map_err(|error| failure(error.into()))?;
            state.publish_catalog().map_err(failure)?;
        }
    }
    for (relative_path, revision) in changed {
        if let Some(revision) = revision {
            sink.core.changes().publish(ChangeKind::DocumentChanged {
                specification_id: binding.specification_id.clone(),
                relative_path,
                revision,
            });
        }
    }
    sink.announce();
    Ok(())
}

/// Writes changed files and deletes unlisted ones; returns each changed path with its new
/// revision (`None` when deleted).
fn write_folder(
    sink: &Sink,
    specification_id: &str,
    manifest: &Manifest,
) -> Result<Vec<(String, Option<String>)>, WorkbenchError> {
    let row = crate::specification(&sink.core.catalog(), specification_id)?;
    let expected = crate::storage::spec_identity(&*sink.core.reads()?, specification_id)?;
    // Refuses a folder that is no longer the registered one. Every write is relative to this
    // handle, one name at a time, so a host's path cannot leave the folder (a Windows drive
    // component such as `C:` would replace a joined path) or follow a link.
    let held = files::open_root(Path::new(&row.path), Some(&expected))?;
    let root = PathBuf::from(&row.path);
    let mut changed = Vec::new();
    for (relative_path, (digest, _)) in manifest {
        let path = SpecPath::parse(relative_path)?;
        let current = match files::open_relative(&held, &path, false) {
            Ok(mut file) => {
                let mut bytes = Vec::new();
                file.read_to_end(&mut bytes)?;
                Some(files::digest(&bytes))
            }
            Err(WorkbenchError::NotFound(_)) => None,
            Err(error) => return Err(error),
        };
        if current.as_deref() == Some(digest.as_str()) {
            continue;
        }
        let bytes = std::fs::read(crate::storage::object_path(sink.core.directory(), digest)?)?;
        if files::digest(&bytes) != *digest {
            return Err(WorkbenchError::RecoveryRequired(
                "A stored replica object failed verification.".into(),
            ));
        }
        let parent = files::create_folders(&held, path.parent().as_ref())?;
        let stage = format!(".peerspec-replica-{}.tmp", uuid::Uuid::new_v4());
        let mut staged =
            platform::create_new_child_file(&parent, stage.as_ref(), AccessMode::SHARED_FILE)?;
        staged.write_all(&bytes)?;
        drop(staged);
        if let Err(error) =
            platform::rename_replace(&parent, stage.as_ref(), &parent, path.file_name().as_ref())
        {
            // The stage is ours; the rename's error is the one to report.
            let _removed = files::remove_entry(&parent, &stage, false);
            return Err(error.into());
        }
        changed.push((relative_path.clone(), Some(digest.clone())));
    }
    remove_unlisted(&root, &root, manifest, &mut changed)?;
    Ok(changed)
}

/// Deletes regular files below `directory` that the manifest does not list, and folders left
/// empty. Links are removed as entries, never followed.
fn remove_unlisted(
    root: &Path,
    directory: &Path,
    manifest: &BTreeMap<String, (String, u64)>,
    changed: &mut Vec<(String, Option<String>)>,
) -> Result<(), WorkbenchError> {
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            remove_unlisted(root, &path, manifest, changed)?;
            if std::fs::read_dir(&path)?.next().is_none() {
                std::fs::remove_dir(&path)?;
            }
            continue;
        }
        let listed = files::spec_path_below(root, &path)
            .ok()
            .is_some_and(|relative| manifest.contains_key(relative.as_str()));
        if !listed {
            std::fs::remove_file(&path)?;
            if let Ok(relative) = files::spec_path_below(root, &path) {
                changed.push((relative.into_string(), None));
            }
        }
    }
    Ok(())
}
