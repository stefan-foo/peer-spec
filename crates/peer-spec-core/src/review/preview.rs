//! Current target previews preserve immutable agent evidence and bind acceptance to reviewed bytes.
//! Previews read source and object files only: callers pass the database inputs (the previous
//! operation and detail records) read beforehand, so no lock or connection is held here.
use super::{persistence, relocation, types::*};
use crate::platform;
use crate::spec_path::SpecPath;
use crate::{Cancellation, WorkbenchError, files, storage::ObjectStore};
use std::{fs::File, path::Path};

/// A transient application plan contains only affected files and their recalculated replacements.
pub(super) struct PreparedPreview {
    pub proposal: Proposal,
    pub digest: String,
    pub changed_paths: Vec<String>,
    pub previous_operation_id: Option<String>,
    pub remaining: Vec<Entry>,
    pub accepted_block_count: u64,
    pub automatic_run_id: Option<String>,
}

pub(super) fn prepare(
    previous: Option<SourceOperation>,
    objects: &ObjectStore,
    proposal: &Proposal,
    root_path: &str,
) -> Result<PreparedPreview, WorkbenchError> {
    prepare_checked(previous, objects, proposal, root_path).map_err(|failure| failure.error)
}
/// Typed preparation failure never treats file authority or resource bounds as a model-retry trigger.
pub(super) struct PreviewFailure {
    pub error: WorkbenchError,
    pub reconciliation_eligible: bool,
}
impl From<WorkbenchError> for PreviewFailure {
    fn from(error: WorkbenchError) -> Self {
        Self {
            error,
            reconciliation_eligible: false,
        }
    }
}
impl From<serde_json::Error> for PreviewFailure {
    fn from(error: serde_json::Error) -> Self {
        WorkbenchError::from(error).into()
    }
}
/// `previous` is the proposal's latest source operation, read by the caller.
pub(super) fn prepare_checked(
    previous: Option<SourceOperation>,
    objects: &ObjectStore,
    proposal: &Proposal,
    root_path: &str,
) -> Result<PreparedPreview, PreviewFailure> {
    let directory = objects.directory();
    let remaining = previous
        .as_ref()
        .filter(|op| op.status == SourceOperationStatus::Applied)
        .and_then(|op| op.remaining.as_ref())
        .unwrap_or(&proposal.entries);
    let root = files::open_root(Path::new(root_path), Some(&proposal.root_identity))?;
    let mut application = proposal.clone();
    application.inventory.clear();
    application.entries.clear();
    let mut changed_paths = Vec::new();
    for replacement in remaining {
        let relative = SpecPath::parse(&replacement.relative_path)?;
        match replacement.kind {
            EntryKind::Modified => {}
            EntryKind::Added => {
                // The bytes to install are retained; the target's absence is checked with every
                // other target by `target_inventory` below.
                persistence::object(directory, replacement.after()?)?;
                application.entries.push(replacement.clone());
                continue;
            }
            EntryKind::Deleted => {
                application
                    .inventory
                    .push(unchanged_deleted_target(&root, proposal, replacement)?);
                application.entries.push(replacement.clone());
                continue;
            }
        }
        let (before_digest, after_digest) = replacement.modified_digests()?;
        let current = files::read_verified_file_with_cancellation(
            &root,
            &relative,
            files::TEXT_LIMIT,
            &Cancellation::new(),
        )?;
        let digest = files::digest(&current.bytes);
        let base = persistence::object(directory, before_digest)?;
        let proposed = persistence::object(directory, after_digest)?;
        let decode = |bytes| {
            String::from_utf8(bytes).map_err(|_| {
                WorkbenchError::Conflict(format!(
                    "{} is not valid UTF-8.",
                    replacement.relative_path
                ))
            })
        };
        let current_source = decode(current.bytes)?;
        let after = relocation::merge_checked(&decode(base)?, &decode(proposed)?, &current_source)
            .map_err(|error| PreviewFailure {
                error: WorkbenchError::Conflict(format!(
                    "{}: {}",
                    replacement.relative_path, error.message
                )),
                reconciliation_eligible: error.eligible,
            })?;
        if digest != before_digest {
            changed_paths.push(replacement.relative_path.clone());
        }
        let after_digest = files::digest(after.as_bytes());
        objects.install(&digest, current_source.as_bytes())?;
        objects.install(&after_digest, after.as_bytes())?;
        application.inventory.push(SourceEntry {
            relative_path: replacement.relative_path.clone(),
            digest: digest.clone(),
            identity: current.identity,
            size: current_source.len(),
        });
        application.entries.push(Entry::modified(
            replacement.relative_path.clone(),
            digest,
            after_digest,
        ));
    }
    if target_inventory(&root, &application)? != application.inventory {
        return Err(WorkbenchError::Conflict(
            "An affected file changed while preparing the review. Refresh the suggestion.".into(),
        )
        .into());
    }
    let digest = acceptance_digest(
        &proposal.summary.group_digest,
        previous.as_ref().map(|op| op.id.as_str()),
        &application,
    );
    Ok(PreparedPreview {
        proposal: application,
        digest,
        changed_paths,
        previous_operation_id: previous.as_ref().map(|op| op.id.clone()),
        accepted_block_count: previous.as_ref().map_or(0, |op| op.accepted_block_count),
        remaining: Vec::new(),
        automatic_run_id: None,
    })
}

/// A `Deleted` entry's target as review saw it: its current bytes and identity must be those the
/// proposal recorded. A changed target is a conflict under every policy and never relocated, so
/// it is not eligible for reconciliation either (SPEC-016 REQ-104.1).
fn unchanged_deleted_target(
    root: &File,
    proposal: &Proposal,
    entry: &Entry,
) -> Result<SourceEntry, WorkbenchError> {
    let recorded = proposal
        .inventory
        .iter()
        .find(|source| source.relative_path == entry.relative_path)
        .ok_or_else(|| {
            WorkbenchError::RecoveryRequired(format!(
                "{} has no recorded target to delete.",
                entry.relative_path
            ))
        })?;
    let current = files::read_verified_file_with_cancellation(
        root,
        &SpecPath::parse(&entry.relative_path)?,
        files::TEXT_LIMIT,
        &Cancellation::new(),
    )?;
    let digest = files::digest(&current.bytes);
    if digest != entry.before()? || current.identity != recorded.identity {
        return Err(WorkbenchError::Conflict(format!(
            "{} changed after it was proposed for deletion.",
            entry.relative_path
        )));
    }
    Ok(SourceEntry {
        relative_path: entry.relative_path.clone(),
        digest,
        identity: current.identity,
        size: current.bytes.len(),
    })
}

/// `digest-v2` binding a reviewed preview: the group digest, the previous operation, the current
/// entries of the `Modified` and `Deleted` targets, the entries with their kinds, and the paths
/// of the `Added` targets, whose absence the preview observed (SPEC-016 A2).
fn acceptance_digest(group_digest: &str, previous: Option<&str>, application: &Proposal) -> String {
    let mut encoder = crate::digest::DigestEncoder::new("acceptance-preview");
    encoder.text(group_digest).optional_text(previous);
    super::encode_inventory(&mut encoder, &application.inventory);
    super::encode_entries(&mut encoder, &application.entries);
    let absent: Vec<&str> = application
        .entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::Added)
        .map(|entry| entry.relative_path.as_str())
        .collect();
    encoder.list(&absent, |encoder, path| {
        encoder.text(path);
    });
    encoder.finish()
}

impl PreparedPreview {
    /// Restricts application to one validated block, retaining the full remaining exact result.
    /// A selection naming one half of a rename is refused: a rename is one block.
    pub(super) fn select(
        &mut self,
        objects: &ObjectStore,
        selection: Option<(&str, &str)>,
    ) -> Result<(), WorkbenchError> {
        let directory = objects.directory();
        let entries = &self.proposal.entries;
        let pairs = super::blocks::rename_pairs(entries);
        let mut application = Vec::new();
        let mut remaining = Vec::new();
        let mut selected = false;
        for (index, replacement) in entries.iter().enumerate() {
            if replacement.kind != EntryKind::Modified {
                let group = super::blocks::whole_file_group(&pairs, index);
                let members: Vec<&Entry> = group.iter().map(|&member| &entries[member]).collect();
                // A rename pair is one block, counted at its first entry.
                let counted = u64::from(group[0] == index);
                match selection {
                    None => {}
                    Some((path, id))
                        if members.iter().any(|member| member.relative_path == path) =>
                    {
                        if id != super::blocks::whole_file_block_id(&members) {
                            let half = members.len() == 2
                                && members.iter().any(|member| {
                                    super::blocks::whole_file_block_id(&[member]) == id
                                });
                            return Err(WorkbenchError::Conflict(if half {
                                "A rename is accepted as one block.".into()
                            } else {
                                "This block changed after review. Refresh the suggestion.".into()
                            }));
                        }
                        selected = true;
                    }
                    Some(_) => {
                        remaining.push(replacement.clone());
                        continue;
                    }
                }
                application.push(replacement.clone());
                self.accepted_block_count += counted;
                continue;
            }
            let (before_digest, after_digest) = replacement.modified_digests()?;
            let before = String::from_utf8(persistence::object(directory, before_digest)?)
                .map_err(|_| WorkbenchError::RecoveryRequired("Invalid preview UTF-8.".into()))?;
            let after = String::from_utf8(persistence::object(directory, after_digest)?)
                .map_err(|_| WorkbenchError::RecoveryRequired("Invalid preview UTF-8.".into()))?;
            let blocks = super::blocks::compute(&before, &after)?;
            if let Some((path, id)) = selection {
                if path != replacement.relative_path {
                    remaining.push(replacement.clone());
                    continue;
                }
                let block = blocks.iter().find(|block| block.id == id).ok_or_else(|| {
                    WorkbenchError::Conflict(
                        "This block changed after review. Refresh the suggestion.".into(),
                    )
                })?;
                let mut applied = before.clone();
                applied.replace_range(
                    block.before_start as usize..block.before_end as usize,
                    &block.after_source,
                );
                let digest = files::digest(applied.as_bytes());
                objects.install(&digest, applied.as_bytes())?;
                application.push(Entry::modified(
                    path.into(),
                    before_digest.to_owned(),
                    digest.clone(),
                ));
                if digest != after_digest {
                    remaining.push(Entry::modified(
                        path.into(),
                        digest,
                        after_digest.to_owned(),
                    ));
                }
                selected = true;
                self.accepted_block_count += 1;
            } else {
                application.push(replacement.clone());
                self.accepted_block_count += blocks.len() as u64;
            }
        }
        if selection.is_some() && !selected {
            return Err(WorkbenchError::Conflict(
                "This block is no longer pending.".into(),
            ));
        }
        self.proposal.inventory.retain(|entry| {
            application
                .iter()
                .any(|r| r.relative_path == entry.relative_path)
        });
        self.proposal.entries = application;
        self.remaining = remaining;
        Ok(())
    }
}

/// Rechecks only affected files; unrelated documents never enter application validation. Returns
/// the current entries of the `Modified` and `Deleted` targets, in entry order, and fails unless
/// every `Added` target is absent (SCN-317). The one exception is a case-only rename: an `Added`
/// path that opens the target of a `Deleted` entry of the same proposal whose path differs only in
/// letter case, which the `Deleted` step moves aside first (REQ-104.1, REQ-104.3).
pub(super) fn target_inventory(
    root: &File,
    proposal: &Proposal,
) -> Result<Vec<SourceEntry>, WorkbenchError> {
    // A file replaced by a folder of the same name cannot be installed: every step addresses a
    // path as one kind of entry. Derivation leaves such changes out; a proposal from elsewhere
    // is refused here rather than failing on the file in place of the folder.
    for added in proposal
        .entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::Added)
    {
        if let Some(deleted) = proposal.entries.iter().find(|deleted| {
            deleted.kind == EntryKind::Deleted
                && added
                    .relative_path
                    .strip_prefix(deleted.relative_path.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        }) {
            return Err(WorkbenchError::Conflict(format!(
                "{}: the proposal replaces the file {} with a folder of the same name, which cannot be applied.",
                added.relative_path, deleted.relative_path
            )));
        }
    }
    let inventory = proposal
        .entries
        .iter()
        .filter(|entry| entry.kind != EntryKind::Added)
        .map(|replacement| {
            let relative = SpecPath::parse(&replacement.relative_path)?;
            if platform::link_count(&files::open_relative(root, &relative, false)?)? != 1 {
                return Err(WorkbenchError::Conflict(format!(
                    "{} is hard-linked and cannot be replaced by this proposal workflow.",
                    replacement.relative_path
                )));
            }
            let file = files::read_verified_file_with_cancellation(
                root,
                &relative,
                files::TEXT_LIMIT,
                &Cancellation::new(),
            )?;
            Ok(SourceEntry {
                relative_path: replacement.relative_path.clone(),
                digest: files::digest(&file.bytes),
                identity: file.identity,
                size: file.bytes.len(),
            })
        })
        .collect::<Result<Vec<_>, WorkbenchError>>()?;
    for added in proposal
        .entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::Added)
    {
        let relative = SpecPath::parse(&added.relative_path)?;
        let existing = match files::open_relative(root, &relative, false) {
            Err(WorkbenchError::NotFound(_)) => continue,
            Err(error) => return Err(error),
            Ok(file) => files::identity(&file)?,
        };
        let renamed = proposal.entries.iter().any(|deleted| {
            deleted.kind == EntryKind::Deleted
                && SpecPath::parse(&deleted.relative_path)
                    .is_ok_and(|path| path.same_entry(&relative, platform::NameCase::Insensitive))
                && inventory.iter().any(|current| {
                    current.relative_path == deleted.relative_path && current.identity == existing
                })
        });
        if !renamed {
            return Err(WorkbenchError::Conflict(format!(
                "{}: a file now exists at this path.",
                added.relative_path
            )));
        }
    }
    Ok(inventory)
}

/// Previews a retained proposal against current source. `previous` and `records` were read for
/// this proposal before the call.
pub(super) fn detail(
    previous: Option<SourceOperation>,
    records: persistence::DetailRecords,
    objects: &ObjectStore,
    proposal: Proposal,
    root_path: &str,
) -> Result<ProposalDetail, WorkbenchError> {
    let directory = objects.directory();
    if !matches!(
        proposal.summary.status,
        ProposalStatus::Pending | ProposalStatus::Conflicted
    ) || proposal.summary.operation_status.is_some()
    {
        return persistence::detail(directory, proposal, records);
    }
    match prepare(previous.clone(), objects, &proposal, root_path) {
        Ok(preview) => {
            let mut detail = persistence::detail(directory, preview.proposal, records)?;
            detail.acceptance_digest = Some(preview.digest);
            detail.changed_paths = preview.changed_paths;
            Ok(detail)
        }
        Err(error) => {
            let mut pending = proposal;
            if let Some(previous) = previous
                && previous.status == SourceOperationStatus::Applied
                && let Some(remaining) = previous.remaining
            {
                pending.entries = remaining;
            }
            let mut detail = persistence::detail(directory, pending, records)?;
            detail.acceptance_diagnostic = Some(format!("Cannot apply this suggestion: {error}"));
            Ok(detail)
        }
    }
}

#[cfg(test)]
#[path = "preview_tests.rs"]
mod tests;
