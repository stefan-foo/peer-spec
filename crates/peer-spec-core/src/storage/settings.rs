//! Crash-consistent, owner-only publication of small, core-owned personal files in the data
//! directory: settings that are replaced, and files such as the collaboration user key that are
//! created once and never replaced.

use crate::WorkbenchError;
use crate::platform::{self, AccessMode, FileCreation};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Replaces one settings file only after its complete new contents reach stable storage.
///
/// Callers provide a fixed basename and validate and serialize their own formats. The file is
/// created readable and writable only by its owner (REQ-051.4). The staged file is a sibling so `rename`
/// remains atomic on the data-root filesystem. A failed write or rename removes only the unique
/// staged file. Drop cannot report cleanup failures, so it deliberately preserves the original
/// write error instead of masking it; a later startup may safely ignore a leftover staged file.
pub(crate) fn write_personal_settings(
    directory: &Path,
    filename: &str,
    bytes: &[u8],
) -> Result<(), WorkbenchError> {
    publish(directory, filename, bytes, true).map(|_| ())
}

/// Creates one personal file with `bytes` unless an entry named `filename` already exists, with
/// the staging and owner-only access of [`write_personal_settings`]. Returns `false`, leaving the
/// existing entry untouched, when another writer published first, so a reader never sees a
/// partial file and two creators never replace each other's contents.
pub(crate) fn create_personal_file(
    directory: &Path,
    filename: &str,
    bytes: &[u8],
) -> Result<bool, WorkbenchError> {
    publish(directory, filename, bytes, false)
}

/// Removes an empty directory found where the personal or store file `filename` belongs, so the
/// file can be created again; returns whether one was removed. Codex's Windows sandbox protects a
/// denied location that does not exist yet by creating it as a directory
/// (`agent::providers::codex::policy::process_policy`), which left such placeholders in data
/// directories. A file, a link or a missing entry is left alone.
///
/// Errors: a directory with contents is never removed and refuses with
/// [`WorkbenchError::RecoveryRequired`]; other I/O failures are returned as they are.
pub(crate) fn remove_placeholder_directory(
    directory: &Path,
    filename: &str,
) -> Result<bool, WorkbenchError> {
    let path = directory.join(filename);
    match std::fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    }
    match std::fs::remove_dir(&path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::DirectoryNotEmpty => {
            Err(WorkbenchError::RecoveryRequired(format!(
                "The data directory holds a folder named {filename} where Peer Spec keeps a file. Move the folder out of {} and try again.",
                directory.display()
            )))
        }
        Err(error) => Err(error.into()),
    }
}

/// Stages `bytes` beside `filename` and renames the stage over it (`replace`) or only into an
/// absent name. Returns whether the stage was published.
fn publish(
    directory: &Path,
    filename: &str,
    bytes: &[u8],
    replace: bool,
) -> Result<bool, WorkbenchError> {
    let parent = platform::open_directory(directory)?;
    let staged_path = directory.join(format!(".{filename}.{}.tmp", uuid::Uuid::new_v4()));
    let mut file = platform::create_file(
        &staged_path,
        FileCreation::New,
        AccessMode::OWNER_READ_WRITE,
    )?;
    let mut staged = StagedFile::new(staged_path);

    file.write_all(bytes)?;
    file.sync_all()?;
    let staged_name = staged.path().file_name().ok_or_else(|| {
        WorkbenchError::InvalidInput("The staged settings path has no filename.".into())
    })?;
    let renamed = if replace {
        platform::rename_replace(&parent, staged_name, &parent, filename.as_ref())
    } else {
        platform::rename_no_replace(&parent, staged_name, &parent, filename.as_ref())
    };
    match renamed {
        Ok(()) => {}
        Err(error) if !replace && error.kind() == std::io::ErrorKind::AlreadyExists => {
            return Ok(false);
        }
        Err(error) if platform::is_sharing_violation(&error) => {
            return Err(WorkbenchError::Conflict(format!(
                "The settings file {filename} is held open by another program after bounded retries. Close it and retry."
            )));
        }
        Err(error) => return Err(error.into()),
    }
    staged.disarm();
    platform::sync_directory_path(directory)?;
    Ok(true)
}

/// Owns a successfully created staged file until it is atomically published.
struct StagedFile {
    path: PathBuf,
    armed: bool,
}

impl StagedFile {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fixtures;

    fn fixture_directory(label: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("peer-settings-{label}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn replaces_existing_contents_owner_only() {
        let directory = fixture_directory("replace");
        std::fs::write(directory.join("settings.json"), b"old").unwrap();
        platform::set_access_mode(&directory.join("settings.json"), AccessMode::SHARED_FILE)
            .unwrap();

        write_personal_settings(&directory, "settings.json", b"new").unwrap();

        let target = directory.join("settings.json");
        assert_eq!(std::fs::read(target).unwrap(), b"new");
        assert_eq!(
            fixtures::access_mode(&directory.join("settings.json")),
            AccessMode::OWNER_READ_WRITE
        );
        assert!(std::fs::read_dir(&directory).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".settings.json.")
        }));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn creation_publishes_once_owner_only_and_never_replaces() {
        let directory = fixture_directory("create");
        let target = directory.join("user-key");

        assert!(create_personal_file(&directory, "user-key", b"first").unwrap());
        assert!(!create_personal_file(&directory, "user-key", b"second").unwrap());

        assert_eq!(std::fs::read(&target).unwrap(), b"first");
        assert_eq!(fixtures::access_mode(&target), AccessMode::OWNER_READ_WRITE);
        assert_eq!(
            std::fs::read_dir(&directory).unwrap().count(),
            1,
            "the refused stage must be removed"
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    /// An empty directory a provider sandbox left at a personal file's name is removed; a file
    /// or a directory with contents is never touched.
    #[test]
    fn only_an_empty_placeholder_directory_is_removed() {
        let directory = fixture_directory("placeholder");
        assert!(!remove_placeholder_directory(&directory, "user-key").unwrap());
        std::fs::create_dir(directory.join("user-key")).unwrap();
        assert!(remove_placeholder_directory(&directory, "user-key").unwrap());
        assert!(create_personal_file(&directory, "user-key", b"key").unwrap());
        assert!(!remove_placeholder_directory(&directory, "user-key").unwrap());
        assert_eq!(std::fs::read(directory.join("user-key")).unwrap(), b"key");

        std::fs::create_dir(directory.join("settings.toml")).unwrap();
        std::fs::write(directory.join("settings.toml").join("kept"), b"kept").unwrap();
        assert!(matches!(
            remove_placeholder_directory(&directory, "settings.toml"),
            Err(WorkbenchError::RecoveryRequired(_))
        ));
        assert_eq!(
            std::fs::read(directory.join("settings.toml").join("kept")).unwrap(),
            b"kept"
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rename_failure_preserves_the_target_and_removes_the_staged_file() {
        let directory = fixture_directory("rename-failure");
        let target = directory.join("settings.json");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("preserved"), b"old").unwrap();

        assert!(write_personal_settings(&directory, "settings.json", b"new").is_err());

        assert_eq!(std::fs::read(target.join("preserved")).unwrap(), b"old");
        assert!(std::fs::read_dir(&directory).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".settings.json.")
        }));
        std::fs::remove_dir_all(directory).unwrap();
    }

    /// DR-12: a real editor handle blocks Windows replacement through the entire retry budget.
    /// Unix has no mandatory sharing modes and replaces the target while that handle stays open.
    #[test]
    fn a_held_target_returns_a_typed_conflict_after_bounded_retries() {
        let directory = fixture_directory("sharing-conflict");
        let target = directory.join("settings.json");
        std::fs::write(&target, b"old").unwrap();
        let held = fixtures::hold_without_delete_sharing(&target);
        let started = std::time::Instant::now();
        let result = write_personal_settings(&directory, "settings.json", b"new");
        if platform::HOST_OS == platform::HostOs::Windows {
            assert!(
                matches!(result, Err(WorkbenchError::Conflict(_))),
                "{result:?}"
            );
            assert!(started.elapsed() >= std::time::Duration::from_millis(600));
            assert_eq!(std::fs::read(&target).unwrap(), b"old");
        } else {
            result.unwrap();
            assert_eq!(std::fs::read(&target).unwrap(), b"new");
        }
        assert_eq!(
            std::fs::read_dir(&directory).unwrap().count(),
            1,
            "the failed stage must be removed"
        );
        drop(held);
        write_personal_settings(&directory, "settings.json", b"after release").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"after release");
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_transient_sharing_violation_is_retried_before_settings_publication() {
        let directory = fixture_directory("sharing-retry");
        let target = directory.join("settings.json");
        std::fs::write(&target, b"old").unwrap();
        let held = fixtures::hold_without_delete_sharing(&target);
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(70));
            drop(held);
        });
        write_personal_settings(&directory, "settings.json", b"new").unwrap();
        release.join().unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        std::fs::remove_dir_all(directory).unwrap();
    }
}
