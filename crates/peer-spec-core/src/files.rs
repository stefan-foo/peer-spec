//! macOS/POSIX file capabilities. Descendants are opened relative to held directory descriptors.
pub(crate) mod identity;
use crate::{cancellation::Cancellation, domain::*};
use sha2::{Digest, Sha256};
use std::ffi::{CStr, CString};
use std::fs::{File, Metadata, OpenOptions};
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};

pub(crate) const TEXT_LIMIT: u64 = 2 * 1024 * 1024;
pub(crate) const ASSET_LIMIT: u64 = 20 * 1024 * 1024;
pub(crate) const INVENTORY_LIMIT: usize = 2_000;
pub(crate) const INVENTORY_BYTES: u64 = 200 * 1024 * 1024;

/// A regular inventory entry with identity retained independently from its path.
pub(crate) struct InventoryFile {
    pub relative: String,
    pub metadata: Metadata,
}
/// Stable bytes and the filesystem identity verified by the same bounded read.
pub(crate) struct VerifiedFile {
    pub bytes: Vec<u8>,
    pub identity: String,
}
/// A directory stream owns its duplicated POSIX descriptor until it closes.
struct DirectoryStream(*mut libc::DIR);
impl Drop for DirectoryStream {
    fn drop(&mut self) {
        unsafe {
            libc::closedir(self.0);
        }
    }
}

pub(crate) fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
pub(crate) fn identity(file: &File) -> Result<String, WorkbenchError> {
    identity::read(file)
}
pub(crate) fn path_string(path: &Path) -> Result<String, WorkbenchError> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        WorkbenchError::InvalidEncoding("A filesystem path is not valid Unicode.".into())
    })
}
pub(crate) fn relative_path(value: &str) -> Result<PathBuf, WorkbenchError> {
    let path = Path::new(value);
    if value.is_empty()
        || path
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        || value.contains('\0')
    {
        return Err(WorkbenchError::InvalidInput(
            "Use a nonempty relative path without . or .. components.".into(),
        ));
    }
    Ok(path.to_owned())
}
pub(crate) fn canonical_directory(path: &Path) -> Result<(PathBuf, String), WorkbenchError> {
    let path = std::fs::canonicalize(path).map_err(source_error)?;
    let file = open_root(&path, None)?;
    Ok((path, identity(&file)?))
}
pub(crate) fn open_root(path: &Path, expected: Option<&str>) -> Result<File, WorkbenchError> {
    let expected = expected
        .map(identity::RecordedIdentity::require_stable)
        .transpose()?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(source_error)?;
    let actual_identity = identity(&file)?;
    if expected.is_some_and(|id| actual_identity != id.to_string()) {
        return Err(WorkbenchError::Conflict(
            "The registered folder was replaced. Locate it again before continuing.".into(),
        ));
    }
    Ok(file)
}

/// Only missing source entries are reconcilable. Missing application storage remains an I/O failure.
fn source_error(error: std::io::Error) -> WorkbenchError {
    if error.kind() == std::io::ErrorKind::NotFound {
        WorkbenchError::NotFound(error.to_string())
    } else {
        error.into()
    }
}
pub(crate) fn open_child(
    parent: &File,
    name: &str,
    directory: bool,
) -> Result<File, std::io::Error> {
    let name = CString::new(name)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid file name"))?;
    let flags = libc::O_RDONLY
        | libc::O_NOFOLLOW
        | libc::O_CLOEXEC
        | libc::O_NONBLOCK
        | if directory { libc::O_DIRECTORY } else { 0 };
    // SAFETY: parent stays open, name is NUL terminated, and a successful fresh descriptor is owned once.
    let fd = unsafe { libc::openat(parent.as_raw_fd(), name.as_ptr(), flags) };
    if fd < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(unsafe { File::from_raw_fd(fd) })
    }
}
/// Removes one named entry of a held directory: a file, or an empty directory when `directory`.
/// Never recursive; a non-empty directory or a changed entry type fails.
pub(crate) fn remove_entry(
    parent: &File,
    name: &str,
    directory: bool,
) -> Result<(), WorkbenchError> {
    let name = CString::new(name)
        .map_err(|_| WorkbenchError::InvalidInput("Invalid file name.".into()))?;
    // SAFETY: the held parent descriptor anchors this single NUL-terminated name; unlinkat with
    // AT_REMOVEDIR removes only an empty directory.
    if unsafe {
        libc::unlinkat(
            parent.as_raw_fd(),
            name.as_ptr(),
            if directory { libc::AT_REMOVEDIR } else { 0 },
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
pub(crate) fn open_relative(
    root: &File,
    relative: &Path,
    directory: bool,
) -> Result<File, WorkbenchError> {
    let mut current = root.try_clone()?;
    let components: Vec<_> = relative.components().collect();
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(name) = component else {
            return Err(WorkbenchError::InvalidInput(
                "Invalid relative path.".into(),
            ));
        };
        let name = name
            .to_str()
            .ok_or_else(|| WorkbenchError::InvalidEncoding("A file name is not Unicode.".into()))?;
        current = open_child(&current, name, directory || index + 1 < components.len())
            .map_err(source_error)?;
    }
    Ok(current)
}
pub(crate) fn names_with_cancellation(
    directory: &File,
    cancellation: &Cancellation,
) -> Result<Vec<String>, WorkbenchError> {
    // SAFETY: fdopendir takes ownership only on success. The stream guard closes that duplicate.
    let fd = unsafe { libc::dup(directory.as_raw_fd()) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let pointer = unsafe { libc::fdopendir(fd) };
    if pointer.is_null() {
        unsafe { libc::close(fd) };
        return Err(std::io::Error::last_os_error().into());
    }
    let stream = DirectoryStream(pointer);
    unsafe {
        libc::rewinddir(stream.0);
    }
    let mut result = Vec::new();
    loop {
        cancellation.check()?;
        #[cfg(target_os = "macos")]
        unsafe {
            *libc::__error() = 0;
        }
        #[cfg(target_os = "linux")]
        unsafe {
            *libc::__errno_location() = 0;
        }
        // SAFETY: stream remains live; readdir's entry is copied before the next call.
        let entry = unsafe { libc::readdir(stream.0) };
        if entry.is_null() {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() != Some(0) {
                return Err(error.into());
            }
            break;
        }
        let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) }
            .to_str()
            .map_err(|_| {
                WorkbenchError::InvalidEncoding("A directory entry is not Unicode.".into())
            })?;
        if name != "." && name != ".." {
            result.push(name.to_owned())
        }
        if result.len() > 10_000 {
            return Err(WorkbenchError::Limit(
                "A directory contains more than 10,000 entries. Choose a narrower root.".into(),
            ));
        }
    }
    result.sort();
    Ok(result)
}
pub(crate) fn skipped(name: &str) -> bool {
    matches!(
        name,
        ".git" | ".build" | ".peer-spec" | "node_modules" | "DerivedData" | ".DS_Store"
    ) || name.starts_with(".peer-spec-create-")
        || name.starts_with(".peer-spec-apply-")
}
pub(crate) fn kind(path: &str) -> DocumentKind {
    let path = Path::new(path);
    // A leading-dot filename has no extension, but `.config` is supported source text.
    if path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(".config"))
    {
        return DocumentKind::SourceText;
    }

    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("md" | "markdown") => DocumentKind::Markdown,
        Some("png" | "jpg" | "jpeg" | "gif" | "webp") => DocumentKind::Image,
        Some("config" | "json" | "yaml" | "yml") => DocumentKind::SourceText,
        _ => DocumentKind::Unsupported,
    }
}
pub(crate) fn mime(path: &str) -> Option<&'static str> {
    match Path::new(path)
        .extension()?
        .to_str()?
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}
pub(crate) fn inventory_with_cancellation(
    root: &File,
    cancellation: &Cancellation,
) -> Result<Vec<InventoryFile>, WorkbenchError> {
    let mut files = Vec::new();
    let mut entries = 0;
    let mut bytes = 0;
    walk(
        root,
        "",
        0,
        &mut entries,
        &mut bytes,
        &mut files,
        cancellation,
    )?;
    files.sort_by(|a, b| a.relative.cmp(&b.relative));
    Ok(files)
}
fn walk(
    dir: &File,
    prefix: &str,
    depth: usize,
    entries: &mut usize,
    bytes: &mut u64,
    output: &mut Vec<InventoryFile>,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    if depth > 20 {
        return Err(WorkbenchError::Limit(
            "The specification exceeds 20 directory levels.".into(),
        ));
    }
    for name in names_with_cancellation(dir, cancellation)? {
        cancellation.check()?;
        *entries += 1;
        if *entries > 10_000 {
            return Err(WorkbenchError::Limit(
                "The specification exceeds 10,000 directory entries.".into(),
            ));
        }
        if skipped(&name) {
            continue;
        }
        let child = match open_child(dir, &name, false) {
            Ok(f) => f,
            Err(e) if e.raw_os_error() == Some(libc::ELOOP) => continue,
            Err(e) => return Err(source_error(e)),
        };
        let metadata = child.metadata()?;
        let relative = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if metadata.is_dir() {
            walk(
                &child,
                &relative,
                depth + 1,
                entries,
                bytes,
                output,
                cancellation,
            )?
        } else if metadata.is_file() {
            *bytes = bytes
                .checked_add(metadata.len())
                .ok_or_else(|| WorkbenchError::Limit("Inventory size overflow.".into()))?;
            if output.len() >= INVENTORY_LIMIT || *bytes > INVENTORY_BYTES {
                return Err(WorkbenchError::Limit(
                    "The specification exceeds 2,000 files or 200 MiB.".into(),
                ));
            }
            output.push(InventoryFile { relative, metadata });
        }
    }
    Ok(())
}
/// Metadata gathered by the existing bounded discovery walk; no source bytes are loaded.
pub(crate) struct CandidateMetadata {
    pub has_markdown: bool,
    pub modified_at: i64,
}
pub(crate) fn inspect_candidate_with_cancellation(
    dir: &File,
    depth: usize,
    examined: &mut usize,
    cancellation: &Cancellation,
) -> Result<CandidateMetadata, WorkbenchError> {
    if depth > 20 {
        return Err(WorkbenchError::Limit(
            "A candidate exceeds 20 directory levels.".into(),
        ));
    }
    let mut result = CandidateMetadata {
        has_markdown: false,
        modified_at: dir.metadata()?.mtime(),
    };
    for name in names_with_cancellation(dir, cancellation)? {
        cancellation.check()?;
        *examined += 1;
        if *examined > 10_000 {
            return Err(WorkbenchError::Limit(
                "Discovery examined 10,000 entries. Choose a narrower root.".into(),
            ));
        }
        if skipped(&name) {
            continue;
        }
        let child = match open_child(dir, &name, false) {
            Ok(f) => f,
            Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP) | Some(libc::ENOENT)) => {
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let metadata = child.metadata()?;
        if metadata.is_dir() {
            let child =
                inspect_candidate_with_cancellation(&child, depth + 1, examined, cancellation)?;
            result.has_markdown |= child.has_markdown;
            result.modified_at = result.modified_at.max(child.modified_at);
        } else if metadata.is_file() {
            result.modified_at = result.modified_at.max(metadata.mtime());
            result.has_markdown |= matches!(kind(&name), DocumentKind::Markdown);
        }
    }
    Ok(result)
}
pub(crate) fn read_verified_with_cancellation(
    root: &File,
    relative: &Path,
    limit: u64,
    cancellation: &Cancellation,
) -> Result<Vec<u8>, WorkbenchError> {
    Ok(read_verified_file_with_cancellation(root, relative, limit, cancellation)?.bytes)
}

pub(crate) fn read_verified_file_with_cancellation(
    root: &File,
    relative: &Path,
    limit: u64,
    cancellation: &Cancellation,
) -> Result<VerifiedFile, WorkbenchError> {
    cancellation.check()?;
    let file = open_relative(root, relative, false)?;
    let before = file.metadata()?;
    let before_identity = identity(&file)?;
    if !before.is_file() {
        return Err(WorkbenchError::InvalidInput(
            "Only ordinary files can be read.".into(),
        ));
    }
    if before.len() > limit {
        return Err(WorkbenchError::Limit(format!(
            "This file exceeds the {} MiB limit.",
            limit / 1024 / 1024
        )));
    }
    let mut bytes = Vec::with_capacity(before.len() as usize);
    let mut reader = (&file).take(limit + 1);
    let mut chunk = [0; 64 * 1024];
    loop {
        cancellation.check()?;
        let read = reader.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..read]);
    }
    let after = file.metadata()?;
    let current_file = open_relative(root, relative, false)?;
    let current = current_file.metadata()?;
    let current_identity = identity(&current_file)?;
    if bytes.len() as u64 > limit
        || before_identity != current_identity
        || after.len() != current.len()
        || after.mtime() != current.mtime()
        || after.mtime_nsec() != current.mtime_nsec()
        || before.len() != after.len()
        || before.mtime() != after.mtime()
        || before.mtime_nsec() != after.mtime_nsec()
        || after.len() != bytes.len() as u64
    {
        return Err(WorkbenchError::Conflict(
            "The source changed while it was being read. Refresh to read a stable version.".into(),
        ));
    }
    Ok(VerifiedFile {
        bytes,
        identity: current_identity,
    })
}
