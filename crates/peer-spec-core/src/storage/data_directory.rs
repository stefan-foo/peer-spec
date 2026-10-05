//! Resolution, refusal and exclusive ownership of the application data directory (REQ-051.1–051.4).
//!
//! This module decides where local data lives and whether this process may use it. It depends only
//! on the filesystem and the owner-only settings writer; `Store` consumes a held [`DataDirectory`]
//! and never touches a directory this module has not locked.

use super::settings::write_personal_settings;
use crate::domain::{DataDirectoryHolder, StoreRefusal, WorkbenchError};
use crate::platform::{self, AccessMode, FilesystemKind, OpenGuard};
use std::ffi::{CString, OsStr, OsString};
use std::fs::{DirBuilder, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Environment override consulted after an explicit `--data-directory` value.
pub(crate) const ENVIRONMENT_VARIABLE: &str = "PEERSPEC_HOME";
/// Default directory name under the OS home directory.
const DEFAULT_DIRECTORY_NAME: &str = ".peerspec";
/// Held with an exclusive lock for the life of the owning store.
pub(crate) const LOCK_FILE: &str = "workbench.lock";
/// Informational holder record written after the lock is acquired.
pub(crate) const HOLDER_FILE: &str = "workbench.holder";
/// Known cloud-provider synchronization roots, relative to the home directory (design §2.1).
const CLOUD_PROVIDER_ROOTS: [&str; 2] = ["Library/CloudStorage", "Library/Mobile Documents"];

/// A data directory this process holds exclusively.
///
/// Ownership: the open lock file carries an exclusive `flock`; dropping this value closes it and
/// releases the directory. `Store` keeps it for the store's whole lifetime, so the database is never
/// open without the lock. Locks are per open file, so a second acquisition in the same process is
/// refused exactly like one from another process.
pub(crate) struct DataDirectory {
    path: PathBuf,
    _lock: File,
}

impl DataDirectory {
    /// Refuses unsupported locations, creates the directory owner-only, takes its lock and records
    /// the holder. Nothing inside the directory is read or written before the lock is held, except
    /// the lock file itself and, when the lock is busy, the holder record.
    pub(crate) fn acquire(path: &Path, interface: &str) -> Result<Self, WorkbenchError> {
        Self::acquire_with_home(path, interface, std::env::home_dir().as_deref())
    }

    /// [`Self::acquire`] with an explicit home directory for the cloud-root check.
    pub(crate) fn acquire_with_home(
        path: &Path,
        interface: &str,
        home: Option<&Path>,
    ) -> Result<Self, WorkbenchError> {
        require_absolute(path)?;
        refuse_location(path, home)?;
        create_owner_only(path)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        platform::create_with(&mut options, AccessMode::OWNER_READ_WRITE);
        let lock = platform::guard_open(&mut options, OpenGuard::NoFollow)
            .open(path.join(LOCK_FILE))
            .map_err(|error| not_writable(path, &error))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(WorkbenchError::StoreRefused(StoreRefusal::InUse {
                    path: display(path),
                    holder: read_holder(path),
                }));
            }
            Err(TryLockError::Error(error)) => return Err(not_writable(path, &error)),
        }
        let holder = DataDirectoryHolder {
            interface: interface.into(),
            process_id: std::process::id(),
            started_at: utc_timestamp(SystemTime::now())?,
        };
        write_personal_settings(path, HOLDER_FILE, &serde_json::to_vec_pretty(&holder)?).map_err(
            |error| {
                WorkbenchError::StoreRefused(StoreRefusal::NotWritable {
                    path: display(path),
                    reason: error.to_string(),
                })
            },
        )?;
        Ok(Self {
            path: path.to_owned(),
            _lock: lock,
        })
    }

    /// The directory as resolved, not canonicalized, so derived paths keep the caller's spelling.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Renames this held directory, without replacing anything, to
    /// `<name>-archived-<UTC yyyymmdd-hhmmss>` beside it and returns the archive path.
    ///
    /// The lock stays held through the rename because the open lock file moves with the directory.
    /// A failed rename leaves the directory untouched and reports why. Nothing is deleted.
    pub(crate) fn archive(&self, now: SystemTime) -> Result<PathBuf, WorkbenchError> {
        let (Some(parent), Some(name)) = (self.path.parent(), self.path.file_name()) else {
            return Err(WorkbenchError::InvalidInput(format!(
                "The data directory {} has no parent directory to archive it in.",
                display(&self.path)
            )));
        };
        let archived_name = archive_name(name, now)?;
        let archived = parent.join(&archived_name);
        let parent_directory = File::open(parent)?;
        let from = CString::new(name.as_encoded_bytes()).map_err(|_| {
            WorkbenchError::InvalidInput("The data directory name contains a NUL byte.".into())
        })?;
        let to = CString::new(archived_name.as_encoded_bytes()).map_err(|_| {
            WorkbenchError::InvalidInput("The archive name contains a NUL byte.".into())
        })?;
        // Both names are single components resolved against the same open parent directory,
        // which outlives the call; the rename refuses to replace an existing entry.
        if let Err(error) =
            platform::rename_no_replace(&parent_directory, &from, &parent_directory, &to)
        {
            return Err(WorkbenchError::Io(format!(
                "The data directory {} could not be archived as {}: {error}. It was left unchanged.",
                display(&self.path),
                display(&archived),
            )));
        }
        parent_directory.sync_all()?;
        Ok(archived)
    }
}

/// Resolves the data directory in REQ-051.1 order: the explicit `--data-directory` value, then the
/// `PEERSPEC_HOME` value, then `.peerspec` in the home directory. An empty or relative override is
/// invalid input rather than a reason to fall back.
pub(crate) fn resolve(
    explicit: Option<&str>,
    environment: Option<&OsStr>,
    home: Option<&Path>,
) -> Result<PathBuf, WorkbenchError> {
    let path = match (explicit, environment, home) {
        (Some(""), _, _) => {
            return Err(WorkbenchError::InvalidInput(
                "--data-directory needs a directory path.".into(),
            ));
        }
        (Some(explicit), _, _) => PathBuf::from(explicit),
        (None, Some(value), _) if value.is_empty() => {
            return Err(WorkbenchError::InvalidInput(format!(
                "{ENVIRONMENT_VARIABLE} is set but empty. Set it to a directory path or unset it."
            )));
        }
        (None, Some(value), _) => PathBuf::from(value),
        (None, None, Some(home)) => home.join(DEFAULT_DIRECTORY_NAME),
        (None, None, None) => {
            return Err(WorkbenchError::Unavailable(format!(
                "The home directory could not be determined. Set {ENVIRONMENT_VARIABLE} or pass --data-directory."
            )));
        }
    };
    require_absolute(&path)?;
    Ok(path)
}

/// Resolves from this process's environment and OS home directory.
pub(crate) fn resolve_for_process(explicit: Option<&str>) -> Result<PathBuf, WorkbenchError> {
    resolve(
        explicit,
        std::env::var_os(ENVIRONMENT_VARIABLE).as_deref(),
        std::env::home_dir().as_deref(),
    )
}

/// Whether `path` is inside a known cloud-provider root of `home`. Both must already be canonical.
pub(crate) fn is_in_cloud_provider_root(path: &Path, home: &Path) -> bool {
    CLOUD_PROVIDER_ROOTS
        .iter()
        .any(|root| path.starts_with(home.join(root)))
}

/// Formats seconds since the Unix epoch as UTC `(year, month, day, hour, minute, second)`.
pub(crate) fn utc_fields(seconds: u64) -> (u64, u64, u64, u64, u64, u64) {
    let days = seconds / 86_400;
    let time = seconds % 86_400;
    // Proleptic Gregorian conversion of a nonnegative day count (H. Hinnant, civil_from_days).
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (year, month, day, time / 3_600, time % 3_600 / 60, time % 60)
}

fn seconds_since_epoch(now: SystemTime) -> Result<u64, WorkbenchError> {
    now.duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(|_| WorkbenchError::InvalidInput("The system clock precedes 1970.".into()))
}

fn utc_timestamp(now: SystemTime) -> Result<String, WorkbenchError> {
    let (year, month, day, hour, minute, second) = utc_fields(seconds_since_epoch(now)?);
    Ok(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z"
    ))
}

/// `<name>-archived-<UTC yyyymmdd-hhmmss>` for the directory name `name`.
pub(crate) fn archive_name(name: &OsStr, now: SystemTime) -> Result<OsString, WorkbenchError> {
    let (year, month, day, hour, minute, second) = utc_fields(seconds_since_epoch(now)?);
    let mut archived = name.to_owned();
    archived.push(format!(
        "-archived-{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}"
    ));
    Ok(archived)
}

fn require_absolute(path: &Path) -> Result<(), WorkbenchError> {
    if !path.is_absolute() {
        return Err(WorkbenchError::InvalidInput(format!(
            "The data directory {} must be an absolute path.",
            display(path)
        )));
    }
    Ok(())
}

/// Refuses cloud roots and network filesystems before anything is created, judging a missing
/// directory by its nearest existing ancestor.
fn refuse_location(path: &Path, home: Option<&Path>) -> Result<(), WorkbenchError> {
    let mut existing = path;
    loop {
        match existing.try_exists() {
            Ok(true) => break,
            Ok(false) => {}
            Err(error) => return Err(not_writable(path, &error)),
        }
        existing = existing.parent().ok_or_else(|| {
            WorkbenchError::StoreRefused(StoreRefusal::NotWritable {
                path: display(path),
                reason: "no existing parent directory".into(),
            })
        })?;
    }
    let remainder = path.strip_prefix(existing).map_err(|_| {
        WorkbenchError::InvalidInput(format!("Invalid data directory {}.", display(path)))
    })?;
    let canonical = std::fs::canonicalize(existing)
        .map_err(|error| not_writable(path, &error))?
        .join(remainder);
    // Without a known home directory there is no known cloud root to compare against.
    if let Some(home) = home {
        // A home that does not exist cannot be canonicalized; its spelling is then the root.
        let home = std::fs::canonicalize(home).unwrap_or_else(|_| home.to_owned());
        if is_in_cloud_provider_root(&canonical, &home) {
            return Err(WorkbenchError::StoreRefused(
                StoreRefusal::CloudProviderRoot {
                    path: display(path),
                },
            ));
        }
    }
    if platform::filesystem_kind(existing).map_err(|error| not_writable(path, &error))?
        != FilesystemKind::Local
    {
        return Err(WorkbenchError::StoreRefused(
            StoreRefusal::NetworkFilesystem {
                path: display(path),
            },
        ));
    }
    Ok(())
}

/// Creates the directory owner-only (mode 0700) and narrows an existing directory to its owner, unless it
/// holds unrelated files: that folder is refused when opened and its permissions stay the owner's.
fn create_owner_only(path: &Path) -> Result<(), WorkbenchError> {
    platform::create_directory_with(
        DirBuilder::new().recursive(true),
        AccessMode::OWNER_ONLY_DIRECTORY,
    )
    .create(path)
    .map_err(|error| not_writable(path, &error))?;
    let metadata = std::fs::metadata(path).map_err(|error| not_writable(path, &error))?;
    if !metadata.is_dir() {
        return Err(WorkbenchError::StoreRefused(StoreRefusal::NotWritable {
            path: display(path),
            reason: "it is not a directory".into(),
        }));
    }
    if platform::grants_group_or_other(&metadata)
        && !super::DirectoryContents::read(path)
            .map_err(|error| not_writable(path, &error))?
            .is_unrelated()
    {
        platform::set_access_mode(path, AccessMode::OWNER_ONLY_DIRECTORY)
            .map_err(|error| not_writable(path, &error))?;
    }
    Ok(())
}

/// Best effort: an unreadable or malformed record is reported as an unknown holder, not hidden.
fn read_holder(path: &Path) -> Option<DataDirectoryHolder> {
    let bytes = std::fs::read(path.join(HOLDER_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn not_writable(path: &Path, error: &std::io::Error) -> WorkbenchError {
    WorkbenchError::StoreRefused(StoreRefusal::NotWritable {
        path: display(path),
        reason: error.to_string(),
    })
}

fn display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
#[path = "data_directory_tests.rs"]
mod tests;
