//! Source file capabilities. Descendants are opened relative to held directory descriptors.
//!
//! This module is the filesystem boundary for specification paths (SPEC-008 design §4.1): a
//! [`SpecPath`] becomes operating-system names only here, and operating-system relative paths
//! become [`SpecPath`]s only here.
pub(crate) mod identity;
use crate::platform::{self, NameCase, OpenRefusal};
use crate::spec_path::SpecPath;
use crate::{cancellation::Cancellation, domain::*};
use sha2::{Digest, Sha256};
use std::fs::{File, Metadata};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub(crate) const TEXT_LIMIT: u64 = 2 * 1024 * 1024;
pub(crate) const ASSET_LIMIT: u64 = 20 * 1024 * 1024;
pub(crate) const INVENTORY_LIMIT: usize = 2_000;
pub(crate) const INVENTORY_BYTES: u64 = 200 * 1024 * 1024;

/// A regular inventory entry with identity retained independently from its path.
pub(crate) struct InventoryFile {
    pub relative: SpecPath,
    pub metadata: Metadata,
}
/// Stable bytes and the filesystem identity verified by the same bounded read.
pub(crate) struct VerifiedFile {
    pub bytes: Vec<u8>,
    pub identity: String,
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
/// The text of an absolute operating-system path, in its native spelling. Specification-relative
/// paths are [`SpecPath`]s and never pass through here.
pub(crate) fn path_string(path: &Path) -> Result<String, WorkbenchError> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        WorkbenchError::InvalidEncoding("A filesystem path is not valid Unicode.".into())
    })
}
/// The operating-system path of `relative` below the absolute directory `base`.
pub(crate) fn os_path(base: &Path, relative: &SpecPath) -> PathBuf {
    let mut path = base.to_path_buf();
    path.extend(relative.names());
    path
}
/// The specification path of an operating-system relative path (for example the remainder of
/// `strip_prefix`). Every component must be a Unicode name; `.`, `..`, roots and an empty path
/// are refused.
pub(crate) fn spec_path(relative: &Path) -> Result<SpecPath, WorkbenchError> {
    let mut result: Option<SpecPath> = None;
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(WorkbenchError::InvalidInput(
                "Use a nonempty relative path without . or .. components.".into(),
            ));
        };
        let name = name
            .to_str()
            .ok_or_else(|| WorkbenchError::InvalidEncoding("A file name is not Unicode.".into()))?;
        result = Some(match result {
            None => SpecPath::name(name)?,
            Some(path) => path.join(name)?,
        });
    }
    result.ok_or_else(|| WorkbenchError::InvalidInput("The relative path is empty.".into()))
}
/// The specification path of `path` below the absolute directory `base`, compared component by
/// component. Fails when `path` is `base` itself or outside it.
pub(crate) fn spec_path_below(base: &Path, path: &Path) -> Result<SpecPath, WorkbenchError> {
    let relative = path.strip_prefix(base).map_err(|_| {
        WorkbenchError::InvalidInput("The path is outside its expected folder.".into())
    })?;
    spec_path(relative)
}
/// Canonicalizes an existing directory in the platform's one spelling (no verbatim prefix on
/// Windows) and reads its identity from the same open.
pub(crate) fn canonical_directory(path: &Path) -> Result<(PathBuf, String), WorkbenchError> {
    let path = platform::canonicalize(path).map_err(source_error)?;
    let file = open_root(&path, None)?;
    Ok((path, identity(&file)?))
}
/// How the held directory compares names, for matching a typed or linked path against entries.
pub(crate) fn name_case(directory: &File) -> Result<NameCase, WorkbenchError> {
    Ok(platform::name_case(directory)?)
}
pub(crate) fn open_root(path: &Path, expected: Option<&str>) -> Result<File, WorkbenchError> {
    let expected = expected
        .map(identity::RecordedIdentity::require_stable)
        .transpose()?;
    let file = platform::open_directory(path).map_err(source_error)?;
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
    platform::open_child(parent, name.as_ref(), directory)
}
/// Removes one named entry of a held directory: a file, or an empty directory when `directory`.
/// Never recursive; a non-empty directory or a changed entry type fails.
pub(crate) fn remove_entry(
    parent: &File,
    name: &str,
    directory: bool,
) -> Result<(), WorkbenchError> {
    platform::remove_child(parent, name.as_ref(), directory)?;
    Ok(())
}
/// Opens `relative` below the held `root`, one name at a time without following links. Every
/// intermediate entry must be a directory; the final one must be when `directory`.
pub(crate) fn open_relative(
    root: &File,
    relative: &SpecPath,
    directory: bool,
) -> Result<File, WorkbenchError> {
    let mut current = root.try_clone()?;
    let depth = relative.depth();
    for (index, name) in relative.names().enumerate() {
        current =
            open_child(&current, name, directory || index + 1 < depth).map_err(source_error)?;
    }
    Ok(current)
}
pub(crate) fn names_with_cancellation(
    directory: &File,
    cancellation: &Cancellation,
) -> Result<Vec<String>, WorkbenchError> {
    let mut entries = platform::read_directory(directory)?;
    let mut result = Vec::new();
    loop {
        cancellation.check()?;
        let Some(name) = entries.next_name()? else {
            break;
        };
        let name = name.into_string().map_err(|_| {
            WorkbenchError::InvalidEncoding("A directory entry is not Unicode.".into())
        })?;
        if name != "." && name != ".." {
            result.push(name)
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
        None,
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
    prefix: Option<&SpecPath>,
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
            Err(e) if platform::open_refusal(&e) == Some(OpenRefusal::Link) => continue,
            Err(e) => return Err(source_error(e)),
        };
        let metadata = child.metadata()?;
        let relative = match prefix {
            None => SpecPath::name(&name),
            Some(prefix) => prefix.join(&name),
        }
        .map_err(|_| {
            WorkbenchError::InvalidInput(format!(
                "The entry {name:?} has a name that cannot be a specification path on every platform."
            ))
        })?;
        if metadata.is_dir() {
            walk(
                &child,
                Some(&relative),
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
        modified_at: platform::modified_time(&dir.metadata()?).seconds,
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
            Err(e)
                if matches!(
                    platform::open_refusal(&e),
                    Some(OpenRefusal::Link | OpenRefusal::NotFound)
                ) =>
            {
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
            result.modified_at = result
                .modified_at
                .max(platform::modified_time(&metadata).seconds);
            result.has_markdown |= matches!(kind(&name), DocumentKind::Markdown);
        }
    }
    Ok(result)
}
pub(crate) fn read_verified_with_cancellation(
    root: &File,
    relative: &SpecPath,
    limit: u64,
    cancellation: &Cancellation,
) -> Result<Vec<u8>, WorkbenchError> {
    Ok(read_verified_file_with_cancellation(root, relative, limit, cancellation)?.bytes)
}

pub(crate) fn read_verified_file_with_cancellation(
    root: &File,
    relative: &SpecPath,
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
        || platform::modified_time(&after) != platform::modified_time(&current)
        || before.len() != after.len()
        || platform::modified_time(&before) != platform::modified_time(&after)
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
