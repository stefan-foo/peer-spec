//! A historical creation turn's `new-specification` folder (SPEC-026 D2): where its agent writes the
//! files of a specification it proposes, at `new-specification/<root>/<folder>/…`.
//!
//! Layout: `<data dir>/agent-workspaces/<context id>/new-specification/`, beside the context's
//! other workspaces. Before a historical creation turn [`restore`] restores the discussion's
//! Pending creation proposal's files, or nothing, so its contents always follow from durable
//! state: a crash, a provider switch or storage maintenance (which may remove the folder of a
//! context without a workspace record between turns) loses nothing a later turn needs. After a
//! Request edit turn [`read`] derives the creation from it. Scratch is never read.
//!
//! Dependency direction: depends on `files` (descriptor-relative walks and verified reads),
//! `workspace` (the context's folder) and `review::creation` (Pending evidence and its objects).
use super::workspace::{ExcludedFile, ExcludedReason};
use crate::files::{self, WalkExclusion};
use crate::review::creation::CreationProposal;
use crate::spec_path::SpecPath;
use crate::{Cancellation, DocumentKind, WorkbenchError};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The folder's name inside the context's workspace folder.
const FOLDER: &str = "new-specification";

/// `<data dir>/agent-workspaces/<context id>/new-specification`.
pub(super) fn path(data_directory: &Path, context_id: &str) -> Result<PathBuf, WorkbenchError> {
    Ok(super::workspace::context_directory(data_directory, context_id)?.join(FOLDER))
}

/// Makes the context's folder hold exactly `pending`'s files at `<root>/<folder>/<path>`, or
/// nothing without one, and returns its canonical path. Runs on the run's thread before the
/// provider starts; whatever the folder held is removed without following links.
///
/// Errors: a Pending object that is missing or differs from its evidence (`RecoveryRequired`);
/// filesystem errors.
pub(super) fn restore(
    data_directory: &Path,
    context_id: &str,
    pending: Option<&CreationProposal>,
) -> Result<PathBuf, WorkbenchError> {
    let folder = path(data_directory, context_id)?;
    files::remove_owned_tree(&folder)?;
    std::fs::create_dir_all(&folder)?;
    if let Some(pending) = pending {
        let base = SpecPath::parse(&format!(
            "{}/{}",
            pending.summary.root, pending.summary.folder
        ))?;
        for file in &pending.files {
            let relative = SpecPath::parse(&format!("{}/{}", base.as_str(), file.relative_path))?;
            let bytes = crate::review::creation::object(data_directory, &file.digest)?;
            if bytes.len() != file.size {
                return Err(WorkbenchError::RecoveryRequired(
                    "Pending creation object size differs from evidence.".into(),
                ));
            }
            let target = files::os_path(&folder, &relative);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&target, &bytes)?;
        }
    }
    Ok(crate::platform::canonicalize(&folder)?)
}

/// The specification a turn left in the folder: one `<root>/<folder>` and its text files by
/// path relative to that folder.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct FolderCreation {
    pub root: String,
    pub folder: String,
    /// `(relative path, source)`, in path order.
    pub files: Vec<(String, String)>,
}

impl FolderCreation {
    /// The proposed title: the first level-1 heading of `requirements.md`, else of the first
    /// Markdown file in path order, else the folder name.
    pub(super) fn title(&self) -> String {
        let heading = |source: &str| {
            source
                .lines()
                .find_map(|line| line.strip_prefix("# "))
                .map(str::trim)
                .filter(|title| !title.is_empty())
                .map(str::to_owned)
        };
        self.files
            .iter()
            .filter(|(path, _)| path == "requirements.md")
            .chain(
                self.files
                    .iter()
                    .filter(|(path, _)| matches!(files::kind(path), DocumentKind::Markdown)),
            )
            .find_map(|(_, source)| heading(source))
            .unwrap_or_else(|| self.folder.clone())
    }
}

/// What [`read`] found.
#[derive(Debug, Default)]
pub(super) struct Found {
    /// The creation to publish; `None` when the folder holds none or exactly the Pending one.
    pub creation: Option<FolderCreation>,
    /// Entries left out, named in the run's details.
    pub excluded: Vec<ExcludedFile>,
}

/// Reads the creation from `folder` (D2, REQ-149.4): files at `<root>/<folder>/…`, where `<root>`
/// is one of `roots` (the longest that matches; multi-segment roots allowed). When files lie in
/// more than one such folder, the Pending creation's is taken if it is among them, else none;
/// every other entry, a file that is not Markdown or configuration text, larger than 2 MiB or not
/// UTF-8, and anything the walk leaves out (links, unreadable entries) is excluded with its
/// reason. A creation equal to `pending` (same root, folder and file bytes) is not proposed
/// again.
pub(super) fn read(
    folder: &Path,
    roots: &[String],
    pending: Option<&CreationProposal>,
    cancellation: &Cancellation,
) -> Result<Found, WorkbenchError> {
    let mut found = Found::default();
    match std::fs::symlink_metadata(folder) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(found),
        other => other?,
    };
    let root = files::open_root(folder, None)?;
    let walk = files::derivation_walk(&root, cancellation)?;
    found.excluded = walk
        .excluded
        .iter()
        .map(|(path, reason)| excluded(path, walk_reason(*reason)))
        .collect();
    let mut groups: BTreeMap<(String, String), Vec<(SpecPath, String)>> = BTreeMap::new();
    for file in &walk.files {
        let path = file.relative.as_str();
        let place = roots
            .iter()
            .filter_map(|root| {
                let rest = path.strip_prefix(root.as_str())?.strip_prefix('/')?;
                let (name, inside) = rest.split_once('/')?;
                Some((root, name, inside))
            })
            .max_by_key(|(root, _, _)| root.len());
        match place {
            Some((root, name, inside)) => groups
                .entry((root.clone(), name.to_owned()))
                .or_default()
                .push((file.relative.clone(), inside.to_owned())),
            None => found
                .excluded
                .push(excluded(path, ExcludedReason::OutsideCreationFolder)),
        }
    }
    let pending_place = pending.map(|p| (p.summary.root.clone(), p.summary.folder.clone()));
    let chosen = match groups.len() {
        0 => None,
        1 => groups.keys().next().cloned(),
        _ => pending_place.filter(|place| groups.contains_key(place)),
    };
    let mut creation = None;
    for (place, entries) in groups {
        if Some(&place) != chosen.as_ref() {
            found.excluded.extend(
                entries.iter().map(|(path, _)| {
                    excluded(path.as_str(), ExcludedReason::OutsideCreationFolder)
                }),
            );
            continue;
        }
        let mut sources = Vec::new();
        for (path, inside) in entries {
            if !matches!(
                files::kind(path.as_str()),
                DocumentKind::Markdown | DocumentKind::SourceText
            ) {
                found
                    .excluded
                    .push(excluded(path.as_str(), ExcludedReason::NotText));
                continue;
            }
            match files::read_verified_with_cancellation(
                &root,
                &path,
                files::TEXT_LIMIT,
                cancellation,
            ) {
                Ok(bytes) => match String::from_utf8(bytes) {
                    Ok(source) if !source.contains('\0') => sources.push((inside, source)),
                    _ => found
                        .excluded
                        .push(excluded(path.as_str(), ExcludedReason::NotText)),
                },
                Err(WorkbenchError::Limit(_)) => found
                    .excluded
                    .push(excluded(path.as_str(), ExcludedReason::TooLarge)),
                Err(error @ WorkbenchError::Cancelled(_)) => return Err(error),
                Err(_) => found
                    .excluded
                    .push(excluded(path.as_str(), ExcludedReason::Unreadable)),
            }
        }
        if !sources.is_empty() {
            creation = Some(FolderCreation {
                root: place.0,
                folder: place.1,
                files: sources,
            });
        }
    }
    found.creation = creation.filter(|creation| !unchanged(creation, pending));
    Ok(found)
}

/// Whether `creation` has `pending`'s root, folder and exact files.
fn unchanged(creation: &FolderCreation, pending: Option<&CreationProposal>) -> bool {
    let Some(pending) = pending else {
        return false;
    };
    let mut proposed: Vec<(&str, String)> = creation
        .files
        .iter()
        .map(|(path, source)| (path.as_str(), files::digest(source.as_bytes())))
        .collect();
    proposed.sort();
    let mut held: Vec<(&str, String)> = pending
        .files
        .iter()
        .map(|file| (file.relative_path.as_str(), file.digest.clone()))
        .collect();
    held.sort();
    pending.summary.root == creation.root
        && pending.summary.folder == creation.folder
        && proposed == held
}

fn walk_reason(reason: WalkExclusion) -> ExcludedReason {
    match reason {
        WalkExclusion::Link => ExcludedReason::Link,
        WalkExclusion::SkippedFolder => ExcludedReason::SkippedFolder,
        WalkExclusion::InvalidPath => ExcludedReason::InvalidPath,
        WalkExclusion::Unreadable => ExcludedReason::Unreadable,
    }
}

fn excluded(path: &str, reason: ExcludedReason) -> ExcludedFile {
    ExcludedFile {
        relative_path: path.to_owned(),
        reason,
    }
}

#[cfg(test)]
#[path = "new_specification_tests.rs"]
mod tests;
