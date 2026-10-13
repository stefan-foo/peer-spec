//! Files a creation turn staged in its run's scratch (SPEC-014): the result names each by its
//! relative path and digest, and the core reads it back without following links.
use crate::spec_path::SpecPath;
use crate::{Cancellation, WorkbenchError, files};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// A command-produced scratch result is pinned by digest before it becomes immutable review evidence.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StagedFile {
    relative_path: String,
    digest: String,
}

impl StagedFile {
    /// Appends (relative path, digest) to a `digest-v2` encoding.
    pub(crate) fn encode(&self, encoder: &mut crate::digest::DigestEncoder) {
        encoder.text(&self.relative_path).text(&self.digest);
    }
}

/// Reads only regular no-follow descendants of this run's scratch/proposals directory, and only
/// at the submitted digest.
pub(crate) fn read_staged(
    directory: &Path,
    run_id: &str,
    staged: &StagedFile,
) -> Result<String, WorkbenchError> {
    let relative = SpecPath::parse(&staged.relative_path)?;
    if relative.names().next() != Some("proposals") || relative.depth() < 2 {
        return Err(WorkbenchError::InvalidInput(
            "Staged results must be inside this run's scratch/proposals directory.".into(),
        ));
    }
    let root = files::open_root(
        &directory.join("agent-runs").join(run_id).join("scratch"),
        None,
    )?;
    let bytes = files::read_verified_with_cancellation(
        &root,
        &relative,
        files::TEXT_LIMIT,
        &Cancellation::new(),
    )?;
    if files::digest(&bytes) != staged.digest {
        return Err(WorkbenchError::Conflict(
            "The staged file differs from its submitted SHA-256 digest.".into(),
        ));
    }
    String::from_utf8(bytes).map_err(|_| {
        WorkbenchError::InvalidEncoding("Staged proposals require UTF-8 source.".into())
    })
}
