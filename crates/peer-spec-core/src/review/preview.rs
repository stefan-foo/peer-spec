//! Current target previews preserve immutable agent evidence and bind acceptance to reviewed bytes.
//! Previews read source and object files only: callers pass the database inputs (the previous
//! operation and detail records) read beforehand, so no lock or connection is held here.
use super::{persistence, relocation, types::*};
use crate::{Cancellation, WorkbenchError, files, storage::ObjectStore};
use std::os::unix::fs::MetadataExt;
use std::{fs::File, path::Path};

/// A transient application plan contains only affected files and their recalculated replacements.
pub(super) struct PreparedPreview {
    pub proposal: Proposal,
    pub digest: String,
    pub changed_paths: Vec<String>,
    pub previous_operation_id: Option<String>,
    pub remaining: Vec<Replacement>,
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
        .unwrap_or(&proposal.replacements);
    let root = files::open_root(Path::new(root_path), Some(&proposal.root_identity))?;
    let mut application = proposal.clone();
    application.inventory.clear();
    application.replacements.clear();
    let mut changed_paths = Vec::new();
    for replacement in remaining {
        let relative = files::relative_path(&replacement.relative_path)?;
        let current = files::read_verified_file_with_cancellation(
            &root,
            &relative,
            files::TEXT_LIMIT,
            &Cancellation::new(),
        )?;
        let digest = files::digest(&current.bytes);
        let base = persistence::object(directory, &replacement.before_digest)?;
        let proposed = persistence::object(directory, &replacement.after_digest)?;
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
        if digest != replacement.before_digest {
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
        application.replacements.push(Replacement {
            relative_path: replacement.relative_path.clone(),
            before_digest: digest,
            after_digest,
        });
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

/// `digest-v2` binding a reviewed preview: the group digest, the previous operation, and the
/// affected files' current entries and recalculated replacements.
fn acceptance_digest(group_digest: &str, previous: Option<&str>, application: &Proposal) -> String {
    let mut encoder = crate::digest::DigestEncoder::new("acceptance-preview");
    encoder.text(group_digest).optional_text(previous);
    super::encode_inventory(&mut encoder, &application.inventory);
    super::encode_replacements(&mut encoder, &application.replacements);
    encoder.finish()
}

impl PreparedPreview {
    /// Restricts application to one validated block, retaining the full remaining exact result.
    pub(super) fn select(
        &mut self,
        objects: &ObjectStore,
        selection: Option<(&str, &str)>,
    ) -> Result<(), WorkbenchError> {
        let directory = objects.directory();
        let mut application = Vec::new();
        let mut remaining = Vec::new();
        let mut selected = false;
        for replacement in &self.proposal.replacements {
            let before =
                String::from_utf8(persistence::object(directory, &replacement.before_digest)?)
                    .map_err(|_| {
                        WorkbenchError::RecoveryRequired("Invalid preview UTF-8.".into())
                    })?;
            let after =
                String::from_utf8(persistence::object(directory, &replacement.after_digest)?)
                    .map_err(|_| {
                        WorkbenchError::RecoveryRequired("Invalid preview UTF-8.".into())
                    })?;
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
                application.push(Replacement {
                    relative_path: path.into(),
                    before_digest: replacement.before_digest.clone(),
                    after_digest: digest.clone(),
                });
                if digest != replacement.after_digest {
                    remaining.push(Replacement {
                        relative_path: path.into(),
                        before_digest: digest,
                        after_digest: replacement.after_digest.clone(),
                    });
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
        self.proposal.replacements = application;
        self.remaining = remaining;
        Ok(())
    }
}

/// Rechecks only affected regular files; unrelated documents never enter application validation.
pub(super) fn target_inventory(
    root: &File,
    proposal: &Proposal,
) -> Result<Vec<SourceEntry>, WorkbenchError> {
    proposal
        .replacements
        .iter()
        .map(|replacement| {
            let relative = files::relative_path(&replacement.relative_path)?;
            if files::open_relative(root, &relative, false)?
                .metadata()?
                .nlink()
                != 1
            {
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
        .collect()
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
            if let Some(previous) = previous {
                if previous.status == SourceOperationStatus::Applied {
                    if let Some(remaining) = previous.remaining {
                        pending.replacements = remaining;
                    }
                }
            }
            let mut detail = persistence::detail(directory, pending, records)?;
            detail.acceptance_diagnostic = Some(format!("Cannot apply this suggestion: {error}"));
            Ok(detail)
        }
    }
}
