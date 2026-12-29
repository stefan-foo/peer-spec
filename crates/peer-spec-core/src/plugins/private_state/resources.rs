//! User-selected originals. These are immutable, device-only bytes, distinct from the
//! shared object store. A reference in one document never grants access to another copy.

use super::{
    SAVES, ViewerPrivateTarget, changed, is_digest, plugin_directory, publish, regular_file_size,
    require_capacity,
};
use crate::platform::{self, OpenRefusal};
use crate::{Workbench, WorkbenchError, files};
use std::fs::File;
use std::io::Read;

impl ViewerPrivateTarget<'_> {
    /// Per-original payload limit. The desktop host checks this before copying an IPC body.
    pub const MAX_RESOURCE_BYTES: usize = 32 * 1024 * 1024;

    /// Refuse empty and oversized originals before allocating space or entering the writer.
    pub fn check_resource_size(size: usize) -> Result<(), WorkbenchError> {
        if size == 0 {
            return Err(WorkbenchError::InvalidInput(
                "Choose a nonempty original file.".into(),
            ));
        }
        if size > Self::MAX_RESOURCE_BYTES {
            return Err(WorkbenchError::Limit(
                "An original file must fit in 32 MiB.".into(),
            ));
        }
        Ok(())
    }
}

impl Workbench {
    /// Reads one verified original for the displayed revision. Empty bytes mean there is
    /// no local copy. A corrupt or inaccessible file is always an error.
    pub fn read_plugin_resource(
        &self,
        target: ViewerPrivateTarget<'_>,
        digest: &str,
    ) -> Result<Vec<u8>, WorkbenchError> {
        let (generation, name) = self.resource_claim(target, digest)?;
        let directory = plugin_directory(self.core.directory(), target.plugin_id, false)?;
        let bytes = match directory {
            Some(directory) => read_original(&directory, &name, digest)?,
            None => None,
        };
        let _current = self.current_private_document(target, generation)?;
        Ok(bytes.unwrap_or_default())
    }

    /// Attaches a matching local original once. Reattaching the same bytes succeeds even
    /// at quota. Never repairs, replaces or follows an existing entry.
    pub fn save_plugin_resource(
        &self,
        target: ViewerPrivateTarget<'_>,
        digest: &str,
        bytes: &[u8],
    ) -> Result<(), WorkbenchError> {
        ViewerPrivateTarget::check_resource_size(bytes.len())?;
        let _save = crate::execution::recover_lock(&SAVES);
        let (generation, name) = self.resource_claim(target, digest)?;
        if files::digest(bytes) != digest {
            return Err(WorkbenchError::InvalidInput(
                "The selected file does not match this document's original.".into(),
            ));
        }
        let directory = {
            let _current = self.current_private_state_scope(target.specification_id, generation)?;
            plugin_directory(self.core.directory(), target.plugin_id, true)?.ok_or_else(changed)?
        };
        if let Some(existing) = read_original(&directory, &name, digest)? {
            if existing != bytes {
                return Err(damaged());
            }
            let _current = self.current_private_document(target, generation)?;
            return Ok(());
        }
        require_capacity(&directory, &name, bytes.len() as u64)?;
        publish(&directory, &name, bytes, false, || {
            self.current_private_document(target, generation)
        })
    }

    /// Resolve the private filename only from the host's canonical document and the
    /// complete quoted digest in its current source. An escaped quote is not a delimiter.
    fn resource_claim(
        &self,
        target: ViewerPrivateTarget<'_>,
        digest: &str,
    ) -> Result<(u64, String), WorkbenchError> {
        if !is_digest(digest) {
            return Err(WorkbenchError::InvalidInput(
                "An original needs a lowercase SHA-256 digest.".into(),
            ));
        }
        let (generation, record, source) = self.private_state_claim(target)?;
        let quoted = format!("\"{digest}\"");
        let referenced = source.match_indices(quoted.as_str()).any(|(at, _)| {
            source.as_bytes()[..at]
                .iter()
                .rev()
                .take_while(|&&byte| byte == b'\\')
                .count()
                .is_multiple_of(2)
        });
        if !referenced {
            return Err(WorkbenchError::Unavailable(
                "This document does not reference that original.".into(),
            ));
        }
        let document = record.strip_suffix(".json").ok_or_else(changed)?;
        Ok((generation, format!("{document}-{digest}.resource")))
    }
}

fn damaged() -> WorkbenchError {
    WorkbenchError::InvalidInput("The local copy of this original is damaged.".into())
}

fn read_original(
    directory: &File,
    name: &str,
    digest: &str,
) -> Result<Option<Vec<u8>>, WorkbenchError> {
    let file = match files::open_child(directory, name, false) {
        Ok(file) => file,
        Err(error) if platform::open_refusal(&error) == Some(OpenRefusal::NotFound) => {
            return Ok(None);
        }
        Err(error) => return Err(error.into()),
    };
    let size = regular_file_size(&file)?;
    if size == 0 || size > ViewerPrivateTarget::MAX_RESOURCE_BYTES as u64 {
        return Err(damaged());
    }
    let mut bytes = Vec::with_capacity(size as usize + 1);
    (&file).take(size + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size
        || regular_file_size(&file)? != size
        || files::digest(&bytes) != digest
    {
        return Err(damaged());
    }
    Ok(Some(bytes))
}
