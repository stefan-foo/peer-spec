//! Current target previews preserve immutable agent evidence and bind acceptance to reviewed bytes.
use super::{persistence, relocation, types::*};
use crate::{Cancellation, WorkbenchError, files, storage::Store};
use std::os::unix::fs::MetadataExt;
use std::{fs::File, path::Path};

/// A transient application plan contains only affected files and their recalculated replacements.
pub(super) struct PreparedPreview {
    pub proposal: Proposal,
    pub digest: String,
    pub changed_paths: Vec<String>,
}

pub(super) fn prepare(
    store: &Store,
    proposal: &Proposal,
    root_path: &str,
) -> Result<PreparedPreview, WorkbenchError> {
    let root = files::open_root(Path::new(root_path), Some(&proposal.root_identity))?;
    let mut application = proposal.clone();
    application.inventory.clear();
    application.replacements.clear();
    let mut changed_paths = Vec::new();
    for replacement in &proposal.replacements {
        let relative = files::relative_path(&replacement.relative_path)?;
        let current = files::read_verified_file_with_cancellation(
            &root,
            &relative,
            files::TEXT_LIMIT,
            &Cancellation::new(),
        )?;
        let digest = files::digest(&current.bytes);
        let base = persistence::object(store, &replacement.before_digest)?;
        let proposed = persistence::object(store, &replacement.after_digest)?;
        let decode = |bytes| {
            String::from_utf8(bytes).map_err(|_| {
                WorkbenchError::Conflict(format!(
                    "{} is not valid UTF-8.",
                    replacement.relative_path
                ))
            })
        };
        let current_source = decode(current.bytes)?;
        let after = relocation::merge(&decode(base)?, &decode(proposed)?, &current_source)
            .map_err(|error| {
                WorkbenchError::Conflict(format!("{}: {error}", replacement.relative_path))
            })?;
        if digest != replacement.before_digest {
            changed_paths.push(replacement.relative_path.clone());
        }
        let after_digest = files::digest(after.as_bytes());
        store.install_object(&digest, current_source.as_bytes())?;
        store.install_object(&after_digest, after.as_bytes())?;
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
        ));
    }
    let digest = files::digest(&serde_json::to_vec(&(
        &proposal.summary.group_digest,
        &application.inventory,
        &application.replacements,
    ))?);
    Ok(PreparedPreview {
        proposal: application,
        digest,
        changed_paths,
    })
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

pub(super) fn detail(
    store: &Store,
    proposal: Proposal,
    root_path: &str,
) -> Result<ProposalDetail, WorkbenchError> {
    if !matches!(
        proposal.summary.status,
        ProposalStatus::Pending | ProposalStatus::Conflicted
    ) || proposal.summary.operation_status.is_some()
    {
        return persistence::detail(store, proposal);
    }
    match prepare(store, &proposal, root_path) {
        Ok(preview) => {
            let mut detail = persistence::detail(store, preview.proposal)?;
            detail.acceptance_digest = Some(preview.digest);
            detail.changed_paths = preview.changed_paths;
            Ok(detail)
        }
        Err(error) => {
            let mut detail = persistence::detail(store, proposal)?;
            detail.acceptance_diagnostic = Some(format!("Cannot apply this suggestion: {error}"));
            Ok(detail)
        }
    }
}
