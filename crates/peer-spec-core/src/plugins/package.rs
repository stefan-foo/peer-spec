//! Extension packages: one `.zip` with `plugin.toml` at its root (SPEC-022 design, "Package and
//! manifest").
//!
//! A package is read into memory once (it is at most [`PACKAGE_LIMIT`] bytes), checksummed and
//! checked entry by entry before anything is written: the limits, the entry-name rule of
//! [`require_entry_name`], no symbolic links, only stored or deflated entries, and a manifest
//! whose viewer entries exist. [`Package::extract`] writes the checked entries into a new folder;
//! moving that folder into place is the caller's step ([`super`]). Depends on `zip`, the manifest
//! and the error type.
use super::manifest::{self, MANIFEST_LIMIT, MANIFEST_NAME, Manifest};
use crate::WorkbenchError;
use crate::platform::{self, AccessMode};
use std::collections::HashSet;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use zip::read::ZipFile;
use zip::{CompressionMethod, ZipArchive};

/// The largest package file, in bytes.
pub(crate) const PACKAGE_LIMIT: u64 = 32 * 1024 * 1024;
/// The most entries (files and folders) one package may hold.
pub(crate) const ENTRY_LIMIT: usize = 2_000;
/// The largest total of the entries' uncompressed sizes, in bytes.
pub(crate) const UNCOMPRESSED_LIMIT: u64 = 64 * 1024 * 1024;

/// A checked package held in memory: its bytes, their checksum and its manifest.
///
/// Invariant: every entry passed the checks of [`Package::read`], and each viewer entry of
/// `manifest` names a file entry.
pub(crate) struct Package {
    bytes: Vec<u8>,
    /// The SHA-256 of the package file, in lowercase hex.
    pub checksum: String,
    pub manifest: Manifest,
    entries: Vec<Entry>,
}

/// One checked entry: its normalized name and whether it is a folder.
struct Entry {
    index: usize,
    name: String,
    directory: bool,
}

impl Package {
    /// Reads and checks the package file at `path` without writing anything.
    ///
    /// Errors: [`WorkbenchError::Limit`] for a file, entry count or uncompressed size over its
    /// limit, [`WorkbenchError::InvalidInput`] for anything else the package rules refuse, and
    /// the I/O error of reading the file.
    pub(crate) fn read(path: &Path) -> Result<Self, WorkbenchError> {
        let file = std::fs::File::open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(WorkbenchError::InvalidInput(
                "Choose an extension package file (.zip).".into(),
            ));
        }
        if metadata.len() > PACKAGE_LIMIT {
            return Err(package_too_large());
        }
        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        file.take(PACKAGE_LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > PACKAGE_LIMIT {
            return Err(package_too_large());
        }
        Self::from_bytes(bytes)
    }

    /// Checks package `bytes`; see [`Self::read`].
    pub(crate) fn from_bytes(bytes: Vec<u8>) -> Result<Self, WorkbenchError> {
        let checksum = crate::files::digest(&bytes);
        let mut archive = ZipArchive::new(Cursor::new(bytes.as_slice())).map_err(not_a_package)?;
        if archive.len() > ENTRY_LIMIT {
            return Err(WorkbenchError::Limit(format!(
                "The package has more than {ENTRY_LIMIT} entries."
            )));
        }
        let mut entries = Vec::with_capacity(archive.len());
        let mut seen = HashSet::new();
        let mut uncompressed: u64 = 0;
        for index in 0..archive.len() {
            let raw = archive.by_index_raw(index).map_err(not_a_package)?;
            let entry = check_entry(&raw, index)?;
            if !seen.insert(entry.name.to_lowercase()) {
                return Err(WorkbenchError::InvalidInput(format!(
                    "The package has two entries named {}.",
                    entry.name
                )));
            }
            uncompressed = uncompressed.saturating_add(raw.size());
            if uncompressed > UNCOMPRESSED_LIMIT {
                return Err(uncompressed_too_large());
            }
            entries.push(entry);
        }
        let manifest = read_manifest(&mut archive, &entries)?;
        drop(archive);
        Ok(Self {
            bytes,
            checksum,
            manifest,
            entries,
        })
    }

    /// Writes every entry below the existing, empty folder `destination`, creating each file
    /// new and syncing it. This computer's program gets [`AccessMode::SHARED_EXECUTABLE`]
    /// (`0755` on Unix); other files keep the mode they were created with. Reading more than an
    /// entry declares, or more than [`UNCOMPRESSED_LIMIT`] in total, fails. The caller owns
    /// `destination` and removes it on failure.
    pub(crate) fn extract(&self, destination: &Path) -> Result<(), WorkbenchError> {
        let program = self.manifest.current_program();
        let mut archive =
            ZipArchive::new(Cursor::new(self.bytes.as_slice())).map_err(not_a_package)?;
        let mut written: u64 = 0;
        for entry in &self.entries {
            let target = entry
                .name
                .split('/')
                .fold(destination.to_path_buf(), |path, name| path.join(name));
            if entry.directory {
                std::fs::create_dir_all(&target)?;
                continue;
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut source = archive.by_index(entry.index).map_err(not_a_package)?;
            let declared = source.size();
            let mut file = std::fs::File::create_new(&target)?;
            let copied = std::io::copy(&mut (&mut source).take(declared + 1), &mut file).map_err(
                |error| {
                    WorkbenchError::InvalidInput(format!(
                        "The package entry {} cannot be read: {error}",
                        entry.name
                    ))
                },
            )?;
            if copied > declared {
                return Err(WorkbenchError::InvalidInput(format!(
                    "The package entry {} is larger than it declares.",
                    entry.name
                )));
            }
            written = written.saturating_add(copied);
            if written > UNCOMPRESSED_LIMIT {
                return Err(uncompressed_too_large());
            }
            if Some(entry.name.as_str()) == program {
                platform::set_file_access_mode(&file, AccessMode::SHARED_EXECUTABLE)?;
            }
            file.flush()?;
            file.sync_all()?;
        }
        Ok(())
    }
}

/// Checks one entry on its own: a UTF-8 name that passes [`require_entry_name`], no symbolic
/// link, no encryption, and a stored or deflated file.
fn check_entry(entry: &ZipFile<'_, Cursor<&[u8]>>, index: usize) -> Result<Entry, WorkbenchError> {
    let raw = std::str::from_utf8(entry.name_raw()).map_err(|_| {
        WorkbenchError::InvalidInput("The package has an entry whose name is not UTF-8.".into())
    })?;
    if entry.is_symlink() {
        return Err(WorkbenchError::InvalidInput(format!(
            "The package entry {raw} is a symbolic link; packages may hold only files and folders."
        )));
    }
    if entry.encrypted() {
        return Err(WorkbenchError::InvalidInput(format!(
            "The package entry {raw} is encrypted."
        )));
    }
    let directory = entry.is_dir();
    if !directory
        && !matches!(
            entry.compression(),
            CompressionMethod::Stored | CompressionMethod::Deflated
        )
    {
        return Err(WorkbenchError::InvalidInput(format!(
            "The package entry {raw} uses an unsupported compression method; use stored or deflated entries."
        )));
    }
    let name = raw.strip_suffix('/').unwrap_or(raw);
    require_entry_name(name)?;
    Ok(Entry {
        index,
        name: name.to_owned(),
        directory,
    })
}

/// Reads and parses the root `plugin.toml` of the checked `entries` and checks that each viewer
/// entry names a file entry.
fn read_manifest(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    entries: &[Entry],
) -> Result<Manifest, WorkbenchError> {
    let manifest_entry = entries
        .iter()
        .find(|entry| !entry.directory && entry.name == MANIFEST_NAME)
        .ok_or_else(|| {
            WorkbenchError::InvalidInput("The package has no plugin.toml at its root.".into())
        })?;
    let mut bytes = Vec::new();
    archive
        .by_index(manifest_entry.index)
        .map_err(not_a_package)?
        .take(MANIFEST_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| {
            WorkbenchError::InvalidInput(format!("plugin.toml cannot be read: {error}"))
        })?;
    // The size comes first: a cut inside a character at the limit is not a text problem.
    if bytes.len() as u64 > MANIFEST_LIMIT {
        return Err(WorkbenchError::Limit(format!(
            "plugin.toml is larger than {} KiB.",
            MANIFEST_LIMIT / 1024
        )));
    }
    let text = String::from_utf8(bytes).map_err(|_| {
        WorkbenchError::InvalidInput("plugin.toml cannot be read as UTF-8 text.".into())
    })?;
    let manifest = manifest::parse(&text)?;
    let is_file = |name: &str| {
        entries
            .iter()
            .any(|entry| !entry.directory && entry.name == name)
    };
    for viewer in &manifest.viewers {
        if let Some(import) = &viewer.importer
            && !is_file(&import.entry)
        {
            return Err(WorkbenchError::InvalidInput(format!(
                "The import entry {} is not in the package.",
                import.entry
            )));
        }
        if !is_file(&viewer.entry) {
            return Err(WorkbenchError::InvalidInput(format!(
                "The viewer entry {} is not in the package.",
                viewer.entry
            )));
        }
    }
    // A package without a program for this computer installs; the extension is then listed with
    // that problem and never used (SPEC-031 §1).
    if let Some(program) = manifest.current_program()
        && !is_file(program)
    {
        return Err(WorkbenchError::InvalidInput(format!(
            "The program {program} for this computer is not in the package."
        )));
    }
    Ok(manifest)
}

/// Checks a package-relative name: nonempty `/`-separated names, none empty, `.` or `..`, no
/// absolute path, drive prefix (`:`), backslash or NUL, and nothing Windows cannot create as a
/// file name (a device name such as `con` or `aux.js`, a character from `<>"|?*` or a control
/// character, a trailing dot or space), so a package installs the same on every system.
pub(crate) fn require_entry_name(name: &str) -> Result<(), WorkbenchError> {
    let refused = || {
        WorkbenchError::InvalidInput(format!(
            "The package entry {name} is refused: entries must be relative paths without `..`, drive prefixes, backslashes or names Windows reserves."
        ))
    };
    if name.is_empty() || name.starts_with('/') || name.contains(['\\', ':', '\0']) {
        return Err(refused());
    }
    if name.split('/').any(|part| {
        part.is_empty()
            || part == "."
            || part == ".."
            || part.ends_with(['.', ' '])
            || part
                .chars()
                .any(|c| c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
            || is_windows_device(part)
    }) {
        return Err(refused());
    }
    Ok(())
}

/// Whether `part` names a Windows device (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`,
/// `LPT1`–`LPT9`), with or without an extension, in any letter case.
fn is_windows_device(part: &str) -> bool {
    let stem = part
        .split('.')
        .next()
        .unwrap_or(part)
        .trim_end()
        .to_ascii_uppercase();
    match stem.as_bytes() {
        b"CON" | b"PRN" | b"AUX" | b"NUL" => true,
        [b'C', b'O', b'M', digit] | [b'L', b'P', b'T', digit] => matches!(digit, b'1'..=b'9'),
        _ => false,
    }
}

fn not_a_package(error: zip::result::ZipError) -> WorkbenchError {
    WorkbenchError::InvalidInput(format!("The file is not a readable zip package: {error}"))
}

fn package_too_large() -> WorkbenchError {
    WorkbenchError::Limit(format!(
        "The package is larger than {} MiB.",
        PACKAGE_LIMIT / 1024 / 1024
    ))
}

fn uncompressed_too_large() -> WorkbenchError {
    WorkbenchError::Limit(format!(
        "The package unpacks to more than {} MiB.",
        UNCOMPRESSED_LIMIT / 1024 / 1024
    ))
}

#[cfg(test)]
#[path = "package_tests.rs"]
pub(crate) mod tests;
