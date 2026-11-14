//! Source file capabilities. Descendants are opened relative to held directory descriptors.
//!
//! This module is the filesystem boundary for specification paths (SPEC-008 design §4.1): a
//! [`SpecPath`] becomes operating-system names only here, and operating-system relative paths
//! become [`SpecPath`]s only here.
pub(crate) mod identity;
#[cfg(test)]
mod inventory_tests;
use crate::platform::{self, NameCase, OpenRefusal};
use crate::spec_path::SpecPath;
use crate::{cancellation::Cancellation, domain::*};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{File, Metadata};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

pub(crate) const TEXT_LIMIT: u64 = 2 * 1024 * 1024;

/// Source that can be shown as a bounded textual diff. Other regular file bytes remain valid
/// checkpoint content and are reviewed and restored as a whole file.
pub(crate) fn review_text(bytes: &[u8]) -> Option<&str> {
    if bytes.len() as u64 > TEXT_LIMIT || bytes.contains(&0) {
        return None;
    }
    std::str::from_utf8(bytes).ok()
}
pub(crate) const ASSET_LIMIT: u64 = 20 * 1024 * 1024;
pub(crate) const INVENTORY_LIMIT: usize = 2_000;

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
/// The digest, identity and length of bytes streamed from one stable source file. Contents are
/// held only by the caller's destination, never by this result.
pub(crate) struct StreamedFile {
    pub digest: String,
    pub identity: String,
    pub size: u64,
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

/// Opens the folder `relative` below the held `root`, creating each missing folder one name at
/// a time (shared access) without following links. `None` is the root itself.
pub(crate) fn create_folders(
    root: &File,
    relative: Option<&SpecPath>,
) -> Result<File, WorkbenchError> {
    let mut current = root.try_clone()?;
    for name in relative.into_iter().flat_map(SpecPath::names) {
        current = match open_child(&current, name, true) {
            Ok(folder) => folder,
            Err(error) if platform::open_refusal(&error) == Some(OpenRefusal::NotFound) => {
                platform::create_child_directory(
                    &current,
                    name.as_ref(),
                    platform::AccessMode::SHARED_DIRECTORY,
                )?;
                open_child(&current, name, true)?
            }
            Err(error) => return Err(error.into()),
        };
    }
    Ok(current)
}

/// Name prefix of the stage file [`replace_file`] writes before it renames it over the target.
const REPLACE_STAGE_PREFIX: &str = ".peer-spec-stage-";
/// Writes `bytes` as the file `name` of the held directory `parent`, replacing a file of that name:
/// the bytes go to a fresh stage file in the same directory, are flushed to disk, and the stage is
/// renamed over the target, so a reader sees the old or the new file, never a partial one. A failed
/// rename removes the stage again.
///
/// Errors: file-system failures (`Io`); `parent` keeps its old file unchanged when one occurs.
pub(crate) fn replace_file(parent: &File, name: &str, bytes: &[u8]) -> Result<(), WorkbenchError> {
    let stage = format!("{REPLACE_STAGE_PREFIX}{}.tmp", uuid::Uuid::new_v4());
    let mut staged =
        platform::create_new_child_file(parent, stage.as_ref(), platform::AccessMode::SHARED_FILE)?;
    let written = staged.write_all(bytes).and_then(|()| staged.sync_all());
    drop(staged);
    if let Err(error) = written
        .and_then(|()| platform::rename_replace(parent, stage.as_ref(), parent, name.as_ref()))
    {
        // The stage is ours; the write's or rename's error is the one to report.
        let _removed = remove_entry(parent, &stage, false);
        return Err(error.into());
    }
    Ok(())
}
/// The entries of one directory, with unaddressable names retained as typed warnings.
pub(crate) struct DirectoryListing {
    /// Sorted, unambiguous Unicode names, without `.` and `..`.
    pub names: Vec<String>,
    pub warnings: Vec<EntryWarning>,
}

/// Why a listed entry cannot be addressed safely. Inventory and discovery render these into
/// their existing warning channel; complete-capture callers fail closed instead.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum EntryWarning {
    /// A Latin-1 name on Unix or an unpaired surrogate on Windows; the label is lossy.
    InvalidEncoding(String),
    /// Multiple stored names in a case-sensitive directory have the same folded spelling.
    CaseCollision(String),
}

impl EntryWarning {
    /// Names the skipped entry relative to its walked folder, preserving the warning format.
    pub(crate) fn message(&self, location: Option<&str>) -> String {
        match self {
            Self::InvalidEncoding(name) => format!(
                "{}: the entry name is not valid Unicode, so the entry was skipped.",
                entry_label(location, name)
            ),
            Self::CaseCollision(name) => format!(
                "{}: the entry name collides with another name differing only in case, so the entry was skipped.",
                entry_label(location, name)
            ),
        }
    }
}

/// Lists a directory, excluding non-Unicode names and case collisions with per-entry warnings.
pub(crate) fn listing_with_cancellation(
    directory: &File,
    cancellation: &Cancellation,
) -> Result<DirectoryListing, WorkbenchError> {
    let mut entries = platform::read_directory(directory)?;
    let mut listing = DirectoryListing {
        names: Vec::new(),
        warnings: Vec::new(),
    };
    loop {
        cancellation.check()?;
        let Some(name) = entries.next_name()? else {
            break;
        };
        match name.into_string() {
            Ok(name) => {
                if name != "." && name != ".." {
                    listing.names.push(name)
                }
            }
            Err(name) => listing.warnings.push(EntryWarning::InvalidEncoding(
                name.to_string_lossy().into_owned(),
            )),
        }
        if listing.names.len() + listing.warnings.len() > 10_000 {
            return Err(WorkbenchError::Limit(
                "A directory contains more than 10,000 entries. Choose a narrower root.".into(),
            ));
        }
    }
    listing.names.sort();
    listing.exclude_case_collisions(name_case(directory)?);
    Ok(listing)
}

impl DirectoryListing {
    /// A case-sensitive directory can hold ambiguous folded names. Exclude every member of
    /// each collision, using the same comparison key as specification path matching.
    fn exclude_case_collisions(&mut self, case: NameCase) {
        if case == NameCase::Insensitive {
            return;
        }
        let keys: Vec<String> = self
            .names
            .iter()
            .map(|name| crate::spec_path::folded_name(name))
            .collect();
        let mut counts = HashMap::new();
        for key in &keys {
            *counts.entry(key.as_str()).or_insert(0usize) += 1;
        }
        let names = std::mem::take(&mut self.names);
        for (name, key) in names.into_iter().zip(&keys) {
            if counts[key.as_str()] > 1 {
                self.warnings.push(EntryWarning::CaseCollision(name));
            } else {
                self.names.push(name);
            }
        }
    }
}
/// The unambiguous Unicode names of a directory; any skipped name is a typed error. Callers that
/// can skip such entries use [`listing_with_cancellation`].
pub(crate) fn names_with_cancellation(
    directory: &File,
    cancellation: &Cancellation,
) -> Result<Vec<String>, WorkbenchError> {
    let listing = listing_with_cancellation(directory, cancellation)?;
    if let Some(warning) = listing.warnings.first() {
        return Err(match warning {
            EntryWarning::InvalidEncoding(_) => {
                WorkbenchError::InvalidEncoding(warning.message(None))
            }
            EntryWarning::CaseCollision(_) => WorkbenchError::Conflict(warning.message(None)),
        });
    }
    Ok(listing.names)
}
fn entry_label(location: Option<&str>, name: &str) -> String {
    match location {
        Some(location) => format!("{location}/{name}"),
        None => name.to_owned(),
    }
}
/// Names the inventory and every walk skip, besides operating-system metadata and the prefixes
/// of [`SKIPPED_PREFIXES`].
const SKIPPED_NAMES: &[&str] = &[
    ".git",
    ".build",
    ".peer-spec",
    "node_modules",
    "DerivedData",
];
/// Prefixes of the core's own temporary entries.
const SKIPPED_PREFIXES: &[&str] = &[".peer-spec-create-", ".peer-spec-apply-"];
pub(crate) fn skipped(name: &str) -> bool {
    SKIPPED_NAMES.contains(&name)
        || platform::is_os_metadata(name)
        || SKIPPED_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
}
/// [`skipped`] for a name a request spells, compared without regard to ASCII case, since on a
/// case-insensitive volume `.GIT` opens `.git` (the design protocol, SPEC-024 D18).
pub(crate) fn skipped_ignoring_case(name: &str) -> bool {
    let lowercase = name.to_ascii_lowercase();
    skipped(name)
        || platform::is_os_metadata(&lowercase)
        || SKIPPED_NAMES
            .iter()
            .any(|skipped| name.eq_ignore_ascii_case(skipped))
        || SKIPPED_PREFIXES
            .iter()
            .any(|prefix| lowercase.starts_with(prefix))
}
/// Whether `path` names a design asset: a stylesheet (`.css`), a script (`.js`) or an SVG image
/// (`.svg`) that designs load, such as a design system's `tokens.css`, `components.js` and
/// `logo.svg`. Not a document kind (the
/// navigator and the reader do not show it), but text that a design's token edit writes (SPEC-024
/// design §25) and that agents may change through proposals.
pub(crate) fn is_design_asset(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["css", "js", "svg"]
                .iter()
                .any(|asset| extension.eq_ignore_ascii_case(asset))
        })
}
/// Whether `path` is text that proposals, own changes and local history may change: a text
/// document kind ([`DocumentKind::is_text`]) or a design asset ([`is_design_asset`]).
pub(crate) fn is_editable_text(path: &str) -> bool {
    kind(path).is_text() || is_design_asset(path)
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
        Some("html" | "htm") => DocumentKind::Design,
        Some("canvas") => DocumentKind::Canvas,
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
/// Metadata-only specification inventory and warnings naming skipped entries (REQ-048.6,
/// REQ-048.7). Traversal bounds and cancellation still fail the whole walk; content size does not.
pub(crate) struct Inventory {
    pub files: Vec<InventoryFile>,
    pub warnings: Vec<String>,
}
impl Inventory {
    /// The files of an inventory that skipped nothing. A caller that describes the result as
    /// the complete specification (agent capture) fails closed: any skipped entry is an `Io`
    /// error naming every skipped entry, as an unreadable entry failed the walk before T1.13.
    pub(crate) fn into_complete(self) -> Result<Vec<InventoryFile>, WorkbenchError> {
        if self.warnings.is_empty() {
            Ok(self.files)
        } else {
            Err(WorkbenchError::Io(format!(
                "The specification cannot be captured completely: {}",
                self.warnings.join("; ")
            )))
        }
    }
}
pub(crate) fn inventory_with_cancellation(
    root: &File,
    cancellation: &Cancellation,
) -> Result<Inventory, WorkbenchError> {
    let mut inventory = Inventory {
        files: Vec::new(),
        warnings: Vec::new(),
    };
    let mut entries = 0;
    walk(root, None, 0, &mut entries, &mut inventory, cancellation)?;
    inventory.files.sort_by(|a, b| a.relative.cmp(&b.relative));
    Ok(inventory)
}
/// Lists one folder of a bounded walk. The walked root (`location` is `None`) must be
/// readable; a folder below it that cannot be listed is one skipped entry: its warning is
/// pushed and the result is `None`. Limits and cancellation still fail the whole walk.
fn walked_listing(
    dir: &File,
    location: Option<&str>,
    warnings: &mut Vec<String>,
    cancellation: &Cancellation,
) -> Result<Option<DirectoryListing>, WorkbenchError> {
    match listing_with_cancellation(dir, cancellation) {
        Ok(listing) => Ok(Some(listing)),
        Err(WorkbenchError::Limit(message)) => Err(WorkbenchError::Limit(message)),
        Err(WorkbenchError::Cancelled(message)) => Err(WorkbenchError::Cancelled(message)),
        Err(error) => match location {
            Some(location) => {
                warnings.push(format!("{location}: {error}"));
                Ok(None)
            }
            None => Err(error),
        },
    }
}
fn walk(
    dir: &File,
    prefix: Option<&SpecPath>,
    depth: usize,
    entries: &mut usize,
    output: &mut Inventory,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    if depth > 20 {
        return Err(WorkbenchError::Limit(
            "The specification exceeds 20 directory levels.".into(),
        ));
    }
    let location = prefix.map(SpecPath::as_str);
    let Some(listing) = walked_listing(dir, location, &mut output.warnings, cancellation)? else {
        return Ok(());
    };
    for warning in &listing.warnings {
        *entries += 1;
        if *entries > 10_000 {
            return Err(WorkbenchError::Limit(
                "The specification exceeds 10,000 directory entries.".into(),
            ));
        }
        output.warnings.push(warning.message(location));
    }
    for name in listing.names {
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
        let relative = match prefix {
            None => SpecPath::name(&name),
            Some(prefix) => prefix.join(&name),
        };
        let Ok(relative) = relative else {
            output.warnings.push(format!(
                "{}: the entry name cannot be a specification path on every platform, so the entry was skipped.",
                entry_label(location, &name)
            ));
            continue;
        };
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
            Err(e) => {
                output.warnings.push(format!("{relative}: {e}"));
                continue;
            }
        };
        let metadata = match child.metadata() {
            Ok(metadata) => metadata,
            Err(e) => {
                output.warnings.push(format!("{relative}: {e}"));
                continue;
            }
        };
        if metadata.is_dir() {
            walk(
                &child,
                Some(&relative),
                depth + 1,
                entries,
                output,
                cancellation,
            )?
        } else if metadata.is_file() {
            output.files.push(InventoryFile { relative, metadata });
        }
    }
    Ok(())
}

/// Why the derivation walk left an entry out (SPEC-016 REQ-101.2). The walk reports these instead
/// of skipping silently, so a workspace's owner can name every entry that was not collected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WalkExclusion {
    /// A symbolic link or other refused reparse point, or a file with more than one hard link.
    Link,
    /// A name the source rules always skip (`.git`, `.peer-spec`, OS metadata, build folders).
    SkippedFolder,
    /// A name that is not Unicode, collides by case, or cannot be a specification path.
    InvalidPath,
    /// An entry that could not be opened or listed, or that is neither a file nor a folder.
    Unreadable,
}

/// One regular single-link file the derivation walk found, with its volume file index.
pub(crate) struct WalkedFile {
    pub relative: SpecPath,
    pub metadata: Metadata,
    pub index: platform::FileIndex,
}

/// Every regular file and folder below a walked root, and every entry left out with its reason.
/// `excluded` paths are `/`-joined labels; a lossy label names an entry whose name is not Unicode.
pub(crate) struct DerivationWalk {
    pub files: Vec<WalkedFile>,
    /// Folders that were entered, parents before children.
    pub folders: Vec<SpecPath>,
    pub excluded: Vec<(String, WalkExclusion)>,
}

/// Visits every entry under `root` like [`inventory_with_cancellation`], but reports what the
/// inventory walk skips instead of dropping it, and never fails for one entry (SPEC-016
/// REQ-101.2). Opens are descriptor-relative and never follow links; a file with a link count
/// other than one is reported as [`WalkExclusion::Link`]. Resource limits (20 folder levels,
/// 10,000 entries) and cancellation still fail the whole walk.
pub(crate) fn derivation_walk(
    root: &File,
    cancellation: &Cancellation,
) -> Result<DerivationWalk, WorkbenchError> {
    let mut walk = DerivationWalk {
        files: Vec::new(),
        folders: Vec::new(),
        excluded: Vec::new(),
    };
    let mut entries = 0;
    derivation_folder(root, None, 0, &mut entries, &mut walk, cancellation)?;
    walk.files.sort_by(|a, b| a.relative.cmp(&b.relative));
    Ok(walk)
}

/// Counts one visited entry against the walk's 10,000-entry bound.
fn count_derivation_entry(entries: &mut usize) -> Result<(), WorkbenchError> {
    *entries += 1;
    if *entries > 10_000 {
        return Err(WorkbenchError::Limit(
            "The workspace exceeds 10,000 directory entries.".into(),
        ));
    }
    Ok(())
}

fn derivation_folder(
    dir: &File,
    prefix: Option<&SpecPath>,
    depth: usize,
    entries: &mut usize,
    output: &mut DerivationWalk,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    if depth > 20 {
        return Err(WorkbenchError::Limit(
            "The workspace exceeds 20 directory levels.".into(),
        ));
    }
    let location = prefix.map(SpecPath::as_str);
    let listing = match listing_with_cancellation(dir, cancellation) {
        Ok(listing) => listing,
        Err(error @ (WorkbenchError::Limit(_) | WorkbenchError::Cancelled(_))) => {
            return Err(error);
        }
        Err(error) => match location {
            Some(location) => {
                output
                    .excluded
                    .push((location.to_owned(), WalkExclusion::Unreadable));
                return Ok(());
            }
            None => return Err(error),
        },
    };
    for warning in &listing.warnings {
        count_derivation_entry(entries)?;
        let (EntryWarning::InvalidEncoding(name) | EntryWarning::CaseCollision(name)) = warning;
        output
            .excluded
            .push((entry_label(location, name), WalkExclusion::InvalidPath));
    }
    for name in listing.names {
        cancellation.check()?;
        count_derivation_entry(entries)?;
        let label = entry_label(location, &name);
        if skipped(&name) {
            output.excluded.push((label, WalkExclusion::SkippedFolder));
            continue;
        }
        let relative = match prefix {
            None => SpecPath::name(&name),
            Some(prefix) => prefix.join(&name),
        };
        let Ok(relative) = relative else {
            output.excluded.push((label, WalkExclusion::InvalidPath));
            continue;
        };
        let child = match open_child(dir, &name, false) {
            Ok(file) => file,
            Err(error) => {
                match platform::open_refusal(&error) {
                    // Removed between listing and opening: there is nothing left to report.
                    Some(OpenRefusal::NotFound) => {}
                    Some(OpenRefusal::Link) => output.excluded.push((label, WalkExclusion::Link)),
                    _ => output.excluded.push((label, WalkExclusion::Unreadable)),
                }
                continue;
            }
        };
        let Ok(metadata) = child.metadata() else {
            output.excluded.push((label, WalkExclusion::Unreadable));
            continue;
        };
        if metadata.is_dir() {
            output.folders.push(relative.clone());
            derivation_folder(
                &child,
                Some(&relative),
                depth + 1,
                entries,
                output,
                cancellation,
            )?;
        } else if !metadata.is_file() {
            output.excluded.push((label, WalkExclusion::Unreadable));
        } else {
            match (platform::link_count(&child), platform::file_index(&child)) {
                (Ok(1), Ok(index)) => output.files.push(WalkedFile {
                    relative,
                    metadata,
                    index,
                }),
                (Ok(count), _) if count != 1 => output.excluded.push((label, WalkExclusion::Link)),
                _ => output.excluded.push((label, WalkExclusion::Unreadable)),
            }
        }
    }
    Ok(())
}

/// Removes a folder tree the core owns (a run folder, scratch, an agent workspace or its trash)
/// without following links. A missing folder is already removed; a link or file in its place is
/// refused. When removal is refused because another program took the owner's write or search
/// permission away inside the tree, the owner's access to every folder in it is restored
/// ([`platform::allow_owner_removal`]) and removal is tried once more. A file another program
/// holds open without delete sharing still fails it (Windows).
pub(crate) fn remove_owned_tree(path: &Path) -> Result<(), WorkbenchError> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
        Ok(metadata) if !metadata.is_dir() => {
            return Err(WorkbenchError::RecoveryRequired(
                "A folder Peer Spec owns was replaced by a link or another file type. Removal was refused.".into(),
            ));
        }
        Ok(_) => {}
    }
    // Rust's remove_dir_all does not follow symbolic links (nor, on Windows, junctions).
    match std::fs::remove_dir_all(path) {
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            allow_owner_removal_below(path)?;
            Ok(std::fs::remove_dir_all(path)?)
        }
        result => Ok(result?),
    }
}

/// Restores the owner's access to `root` and every folder below it, parents first, so their
/// entries can be listed and removed. Links are never followed.
fn allow_owner_removal_below(root: &Path) -> std::io::Result<()> {
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        platform::allow_owner_removal(&folder)?;
        for entry in std::fs::read_dir(&folder)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                folders.push(entry.path());
            }
        }
    }
    Ok(())
}

/// The inventory entry named by `relative`, found by walking only that path: every folder on
/// the way is listed for the exact name, and nothing else is visited. `None` when the path is
/// excluded, a link, missing, or not a regular file. Whole-inventory limits do not apply.
pub(crate) fn inventory_entry(
    root: &File,
    relative: &SpecPath,
    cancellation: &Cancellation,
) -> Result<Option<InventoryFile>, WorkbenchError> {
    // A file lies at most 21 names deep, as in the full walk.
    let depth = relative.depth();
    if depth > 21 || relative.names().any(skipped) {
        return Ok(None);
    }
    let mut current = root.try_clone()?;
    for (index, name) in relative.names().enumerate() {
        cancellation.check()?;
        let listing = listing_with_cancellation(&current, cancellation)?;
        if !listing.names.iter().any(|entry| entry == name) {
            return Ok(None);
        }
        current = match open_child(&current, name, index + 1 < depth) {
            Ok(file) => file,
            Err(e)
                if matches!(
                    platform::open_refusal(&e),
                    Some(OpenRefusal::Link | OpenRefusal::NotFound | OpenRefusal::NotADirectory)
                ) =>
            {
                return Ok(None);
            }
            Err(e) => return Err(source_error(e)),
        };
    }
    let metadata = current.metadata()?;
    Ok(metadata.is_file().then(|| InventoryFile {
        relative: relative.clone(),
        metadata,
    }))
}
/// Metadata gathered by the existing bounded discovery walk; no source bytes are loaded.
pub(crate) struct CandidateMetadata {
    /// Whether the folder holds at least one regular file of any type, at any depth the walk
    /// reaches. Excluded entries ([`skipped`]: OS metadata files, dependency and tool folders,
    /// links) never count, so a folder of only those is not a specification.
    pub has_files: bool,
    pub modified_at: i64,
    /// Entries that were skipped, named relative to the inspected folder.
    pub warnings: Vec<String>,
}
pub(crate) fn inspect_candidate_with_cancellation(
    dir: &File,
    depth: usize,
    examined: &mut usize,
    cancellation: &Cancellation,
) -> Result<CandidateMetadata, WorkbenchError> {
    let mut result = CandidateMetadata {
        has_files: false,
        modified_at: i64::MIN,
        warnings: Vec::new(),
    };
    inspect_folder(dir, None, depth, examined, &mut result, cancellation)?;
    Ok(result)
}
/// One folder of [`inspect_candidate_with_cancellation`]; `location` names it relative to the
/// inspected folder and is `None` for that folder itself.
fn inspect_folder(
    dir: &File,
    location: Option<&str>,
    depth: usize,
    examined: &mut usize,
    result: &mut CandidateMetadata,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    if depth > 20 {
        return Err(WorkbenchError::Limit(
            "A candidate exceeds 20 directory levels.".into(),
        ));
    }
    result.modified_at = result
        .modified_at
        .max(platform::modified_time(&dir.metadata()?).seconds);
    let Some(listing) = walked_listing(dir, location, &mut result.warnings, cancellation)? else {
        return Ok(());
    };
    for warning in &listing.warnings {
        *examined += 1;
        if *examined > 10_000 {
            return Err(WorkbenchError::Limit(
                "Discovery examined 10,000 entries. Choose a narrower root.".into(),
            ));
        }
        result.warnings.push(warning.message(location));
    }
    for name in listing.names {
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
        let label = entry_label(location, &name);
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
            Err(e) => {
                result.warnings.push(format!("{label}: {e}"));
                continue;
            }
        };
        let metadata = match child.metadata() {
            Ok(metadata) => metadata,
            Err(e) => {
                result.warnings.push(format!("{label}: {e}"));
                continue;
            }
        };
        if metadata.is_dir() {
            inspect_folder(
                &child,
                Some(&label),
                depth + 1,
                examined,
                result,
                cancellation,
            )?;
        } else if metadata.is_file() {
            result.modified_at = result
                .modified_at
                .max(platform::modified_time(&metadata).seconds);
            result.has_files = true;
        }
    }
    Ok(())
}
pub(crate) fn read_verified_with_cancellation(
    root: &File,
    relative: &SpecPath,
    limit: u64,
    cancellation: &Cancellation,
) -> Result<Vec<u8>, WorkbenchError> {
    Ok(read_verified_file_with_cancellation(root, relative, limit, cancellation)?.bytes)
}

/// Streams a regular file below the held root into `output`, using a fixed-size buffer and
/// checking cancellation between chunks. Reads at most the initial length plus one byte, so a
/// growing source cannot keep the stream running indefinitely. The same identity, length and
/// modification-time checks as a verified read establish that the source stayed stable.
///
/// Errors leave partial bytes in `output`; a caller writing a stage must discard it rather than
/// publish it. This function neither flushes nor publishes the destination. A sink can be used
/// when only the digest and identity are needed.
pub(crate) fn stream_verified_with_cancellation(
    root: &File,
    relative: &SpecPath,
    output: &mut impl Write,
    cancellation: &Cancellation,
) -> Result<StreamedFile, WorkbenchError> {
    cancellation.check()?;
    let file = open_relative(root, relative, false)?;
    let before = file.metadata()?;
    let before_identity = identity(&file)?;
    if !before.is_file() {
        return Err(WorkbenchError::InvalidInput(
            "Only ordinary files can be read.".into(),
        ));
    }
    let read_limit = before.len().checked_add(1).ok_or_else(|| {
        WorkbenchError::Limit("The file size exceeds the streaming verification range.".into())
    })?;
    let mut reader = (&file).take(read_limit);
    let mut hash = Sha256::new();
    let mut size = 0u64;
    let mut chunk = [0; 64 * 1024];
    loop {
        cancellation.check()?;
        let read = reader.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        output.write_all(&chunk[..read])?;
        hash.update(&chunk[..read]);
        size += read as u64;
    }
    let after = file.metadata()?;
    let current_file = open_relative(root, relative, false)?;
    let current = current_file.metadata()?;
    let current_identity = identity(&current_file)?;
    if before_identity != current_identity
        || after.len() != current.len()
        || platform::modified_time(&after) != platform::modified_time(&current)
        || before.len() != after.len()
        || platform::modified_time(&before) != platform::modified_time(&after)
        || after.len() != size
    {
        return Err(WorkbenchError::Conflict(
            "The source changed while it was being read. Refresh to read a stable version.".into(),
        ));
    }
    Ok(StreamedFile {
        digest: hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        identity: current_identity,
        size,
    })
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
