//! Crash-consistent, owner-only replacement for small, core-owned personal settings files.

use crate::WorkbenchError;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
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
    let staged_path = directory.join(format!(".{filename}.{}.tmp", uuid::Uuid::new_v4()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&staged_path)?;
    let mut staged = StagedFile::new(staged_path);

    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(staged.path(), directory.join(filename))?;
    staged.disarm();
    File::open(directory)?.sync_all()?;
    Ok(())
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
    use std::os::unix::fs::PermissionsExt;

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
        std::fs::set_permissions(
            directory.join("settings.json"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();

        write_personal_settings(&directory, "settings.json", b"new").unwrap();

        let target = directory.join("settings.json");
        assert_eq!(std::fs::read(target).unwrap(), b"new");
        assert_eq!(
            std::fs::metadata(directory.join("settings.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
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
}
