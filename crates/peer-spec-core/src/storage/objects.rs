//! Content-addressed object files (layout 1) and the fence that keeps installs and the
//! garbage-collection sweep from racing (design §2.5).
//!
//! Objects are immutable files at `objects/<first two hex digits>/<digest>`. They are shared by
//! every part of the core without the writer: installs stage into `objects/.stage-*` and publish
//! with a hard link that never replaces an existing object.
use crate::{Cancellation, WorkbenchError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};
use std::time::SystemTime;

use super::OBJECTS_DIRECTORY;

/// Prefix of the private staging files that installs publish from.
const STAGE_PREFIX: &str = ".stage-";
/// The layout record is part of the store, never an object.
pub(super) const OBJECT_LAYOUT_FILE: &str = "LAYOUT";

/// The data directory's object files and the sweep fence.
///
/// Ownership: one instance per opened store, shared by the [`super::Store`] writer and the
/// lock-free core paths through an `Arc`. Invariant: an object that an install has just verified
/// or published carries a modification time no older than that install, and the sweep only
/// unlinks an object whose modification time it re-reads under the exclusive fence. Installs take
/// the fence shared and the sweep takes it exclusively for one object at a time, so an install
/// either refreshes an object before the sweep inspects it or publishes a new file after the
/// sweep removed it. The fence is never held across a database transaction or the writer.
pub(crate) struct ObjectStore {
    directory: PathBuf,
    sweep: RwLock<()>,
    checkpoints: Mutex<()>,
}

/// One entry seen while streaming the object directory. Unknown entries are reported so that
/// measurement counts them, but they are never removed.
pub(crate) enum ObjectEntry {
    Object {
        digest: String,
        bytes: u64,
        modified: SystemTime,
    },
    Stage {
        path: PathBuf,
        bytes: u64,
        modified: SystemTime,
    },
    Other {
        bytes: u64,
    },
}

impl ObjectStore {
    pub(super) fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            sweep: RwLock::new(()),
            checkpoints: Mutex::new(()),
        }
    }

    /// The data directory that owns `objects/`.
    pub(crate) fn directory(&self) -> &Path {
        &self.directory
    }

    /// Installs content-addressed bytes, or verifies and refreshes an existing object so that the
    /// sweep's grace period protects it from this moment.
    pub(crate) fn install(&self, digest: &str, bytes: &[u8]) -> Result<(), WorkbenchError> {
        // A poisoned fence protects no data; the file system state is revalidated by each step.
        let _shared = self
            .sweep
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        install_object(&self.directory, digest, bytes)
    }

    /// Retains agent checkpoint bytes in Git under the same sweep fence as local history.
    pub(crate) fn install_checkpoint(
        &self,
        digest: &str,
        bytes: &[u8],
        cancellation: &Cancellation,
    ) -> Result<(), WorkbenchError> {
        let _shared = self
            .sweep
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _serial = self
            .checkpoints
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        crate::repository::checkpoints::Checkpoints::open(&self.directory, cancellation)?
            .retain(digest, bytes)
    }

    /// Initializes the Git store before an editing turn, even when its source folder is empty.
    pub(crate) fn prepare_checkpoints(
        &self,
        cancellation: &Cancellation,
    ) -> Result<(), WorkbenchError> {
        let _serial = self
            .checkpoints
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        crate::repository::checkpoints::Checkpoints::open(&self.directory, cancellation)?;
        Ok(())
    }

    /// Streams `objects/` without following links. The layout record is skipped; shard
    /// directories are expected at depth one and objects at depth two.
    pub(crate) fn visit(
        &self,
        cancellation: &Cancellation,
        mut visit: impl FnMut(ObjectEntry) -> Result<(), WorkbenchError>,
    ) -> Result<(), WorkbenchError> {
        if self
            .directory
            .join(crate::repository::checkpoints::DIRECTORY)
            .join("HEAD")
            .is_file()
        {
            let checkpoints =
                crate::repository::checkpoints::Checkpoints::open(&self.directory, cancellation)?;
            let mut accounted = 0;
            for (digest, (_, bytes)) in checkpoints.content()? {
                cancellation.check()?;
                let Some(modified) = checkpoints.modified(&digest)? else {
                    continue;
                };
                accounted += bytes;
                visit(ObjectEntry::Object {
                    modified,
                    digest,
                    bytes,
                })?;
            }
            visit(ObjectEntry::Other {
                bytes: crate::repository::checkpoints::usage(&self.directory, cancellation)?
                    .saturating_sub(accounted),
            })?;
        }
        let objects = self.directory.join(OBJECTS_DIRECTORY);
        let entries = match std::fs::read_dir(&objects) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            cancellation.check()?;
            let entry = entry?;
            let name = entry.file_name();
            let metadata = match std::fs::symlink_metadata(entry.path()) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            let name = name.to_str();
            if name == Some(OBJECT_LAYOUT_FILE) {
                continue;
            }
            if name.is_some_and(|name| name.starts_with(STAGE_PREFIX)) && metadata.is_file() {
                visit(ObjectEntry::Stage {
                    path: entry.path(),
                    bytes: metadata.len(),
                    modified: metadata.modified()?,
                })?;
                continue;
            }
            let shard = name.filter(|name| name.len() == 2 && is_hex(name));
            let (Some(shard), true) = (shard, metadata.is_dir()) else {
                visit(ObjectEntry::Other {
                    bytes: if metadata.is_file() {
                        metadata.len()
                    } else {
                        0
                    },
                })?;
                continue;
            };
            for object in std::fs::read_dir(entry.path())? {
                cancellation.check()?;
                let object = object?;
                let metadata = match std::fs::symlink_metadata(object.path()) {
                    Ok(metadata) => metadata,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(error.into()),
                };
                let name = object.file_name();
                match name.to_str() {
                    Some(digest)
                        if metadata.is_file()
                            && digest.len() == 64
                            && is_hex(digest)
                            && digest.starts_with(shard) =>
                    {
                        visit(ObjectEntry::Object {
                            digest: digest.to_owned(),
                            bytes: metadata.len(),
                            modified: metadata.modified()?,
                        })?
                    }
                    _ => visit(ObjectEntry::Other {
                        bytes: if metadata.is_file() {
                            metadata.len()
                        } else {
                            0
                        },
                    })?,
                }
            }
        }
        Ok(())
    }

    /// Removes one object if it is still a regular file last modified before `cutoff`. Returns
    /// the removed length, or `None` when the object is gone, recent or not a regular file.
    /// Runs outside any transaction; holds the exclusive fence only for this one object.
    pub(crate) fn remove_unreferenced(
        &self,
        digest: &str,
        cutoff: SystemTime,
    ) -> Result<Option<u64>, WorkbenchError> {
        let path = object_path(&self.directory, digest)?;
        let _exclusive = self
            .sweep
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut removed = remove_if_older(&path, cutoff)?;
        if crate::repository::checkpoints::exists(&self.directory, digest)? {
            let checkpoints = crate::repository::checkpoints::Checkpoints::open(
                &self.directory,
                &Cancellation::new(),
            )?;
            if checkpoints
                .modified(digest)?
                .is_some_and(|modified| modified < cutoff)
            {
                checkpoints.remove(digest)?;
                removed = Some(removed.unwrap_or(0));
            }
        }
        Ok(removed)
    }

    /// Reclaims unreachable Git objects after reference cleanup, excluding concurrent installs.
    pub(crate) fn prune_checkpoints(
        &self,
        cancellation: &Cancellation,
    ) -> Result<(), WorkbenchError> {
        if !self
            .directory
            .join(crate::repository::checkpoints::DIRECTORY)
            .join("HEAD")
            .is_file()
        {
            return Ok(());
        }
        let _exclusive = self
            .sweep
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _serial = self
            .checkpoints
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        crate::repository::checkpoints::Checkpoints::open(&self.directory, cancellation)?.prune()
    }

    /// Removes an abandoned staging file older than `cutoff`. Stage names are unique per install,
    /// so a live install never shares one; the fence still orders this with installs.
    pub(crate) fn remove_stale_stage(
        &self,
        path: &Path,
        cutoff: SystemTime,
    ) -> Result<Option<u64>, WorkbenchError> {
        let objects = self.directory.join(OBJECTS_DIRECTORY);
        let is_stage = path.parent() == Some(objects.as_path())
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(STAGE_PREFIX));
        if !is_stage {
            return Err(WorkbenchError::RecoveryRequired(
                "An object cleanup path is outside the staging area.".into(),
            ));
        }
        let _exclusive = self
            .sweep
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        remove_if_older(path, cutoff)
    }
}

fn is_hex(value: &str) -> bool {
    value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn remove_if_older(path: &Path, cutoff: SystemTime) -> Result<Option<u64>, WorkbenchError> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_file() || metadata.modified()? >= cutoff {
        return Ok(None);
    }
    match std::fs::remove_file(path) {
        Ok(()) => Ok(Some(metadata.len())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// The only mapping from a content digest to its object file (layout 1). Installs, reads and any
/// object enumeration derive paths here.
pub(crate) fn object_path(directory: &Path, digest: &str) -> Result<PathBuf, WorkbenchError> {
    if digest.len() != 64 || !is_hex(digest) {
        return Err(WorkbenchError::RecoveryRequired(
            "An object reference has an invalid digest.".into(),
        ));
    }
    Ok(directory
        .join(OBJECTS_DIRECTORY)
        .join(&digest[..2])
        .join(digest))
}

/// Whether immutable source content is retained by local history or Git checkpoints.
pub(crate) fn contains_object(directory: &Path, digest: &str) -> Result<bool, WorkbenchError> {
    Ok(object_path(directory, digest)?.is_file()
        || crate::repository::checkpoints::exists(directory, digest)?)
}

/// Reads retained source bytes from their owning store, preserving the original digest
/// contract across the switch to Git-backed agent history. Missing or corrupt content fails.
pub(crate) fn read_object(directory: &Path, digest: &str) -> Result<Vec<u8>, WorkbenchError> {
    use std::io::Read;
    let path = object_path(directory, digest)?;
    let bytes = match std::fs::File::open(path) {
        Ok(file) => {
            let mut bytes = Vec::new();
            file.take(crate::files::ASSET_LIMIT + 1)
                .read_to_end(&mut bytes)?;
            bytes
        }
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                && crate::repository::checkpoints::exists(directory, digest)? =>
        {
            crate::repository::checkpoints::Checkpoints::open(directory, &Cancellation::new())?
                .read(digest)?
        }
        Err(error) => return Err(error.into()),
    };
    if bytes.len() as u64 > crate::files::ASSET_LIMIT || crate::files::digest(&bytes) != digest {
        return Err(WorkbenchError::RecoveryRequired(
            "Retained source bytes failed verification.".into(),
        ));
    }
    Ok(bytes)
}

/// Installs content-addressed bytes at their layout-1 path. Staging is a unique sibling under
/// `objects/.stage-*`; publication is a hard link that never replaces an existing object, so
/// concurrent installs of one digest both succeed and an existing object is only verified. A
/// verified existing object has its modification time refreshed so the sweep's grace period
/// starts again. Callers outside tests go through [`ObjectStore::install`] for the sweep fence.
pub(super) fn install_object(
    directory: &Path,
    digest: &str,
    bytes: &[u8],
) -> Result<(), WorkbenchError> {
    let target = object_path(directory, digest)?;
    if target.exists() {
        return refresh_existing(&target, bytes);
    }
    let objects = directory.join(OBJECTS_DIRECTORY);
    let shard = target.parent().ok_or_else(|| {
        WorkbenchError::RecoveryRequired("An object path has no shard directory.".into())
    })?;
    std::fs::create_dir_all(shard)?;
    let stage = objects.join(format!("{STAGE_PREFIX}{}", uuid::Uuid::new_v4()));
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
            std::fs::remove_file(&stage)?;
            return refresh_existing(&target, bytes);
        }
        Err(e) => return Err(e.into()),
    }
    std::fs::remove_file(stage)?;
    crate::platform::sync_directory_path(shard)?;
    crate::platform::sync_directory_path(&objects)?;
    Ok(())
}

/// Verifies an existing object's bytes and marks it as just retained.
fn refresh_existing(target: &Path, bytes: &[u8]) -> Result<(), WorkbenchError> {
    if std::fs::read(target)? != bytes {
        return Err(WorkbenchError::RecoveryRequired(
            "A retained content object failed verification.".into(),
        ));
    }
    crate::platform::set_modified_time(target, SystemTime::now())?;
    Ok(())
}
