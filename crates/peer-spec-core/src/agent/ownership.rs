//! Per-run OS leases distinguish live workers from abandoned durable reservations across instances.
use crate::WorkbenchError;
use crate::platform::{self, AccessMode, LockMode, OpenGuard};
use std::fs::{File, OpenOptions};
use std::path::Path;

/// An exclusively held file descriptor owns a run through capture and terminal publication.
/// Closing releases the OS lease; lease paths are never unlinked or reused for different identities.
pub(crate) struct RunLease {
    _file: File,
    pub token: String,
}
impl RunLease {
    pub fn acquire(directory: &Path, run_id: &str) -> Result<Option<Self>, WorkbenchError> {
        crate::conversations::valid_id(run_id)?;
        let leases = directory.join("agent-leases");
        std::fs::create_dir_all(&leases)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        platform::create_with(&mut options, AccessMode::OWNER_READ_WRITE);
        let file = platform::guard_open(&mut options, OpenGuard::NoFollow)
            .open(leases.join(format!("{run_id}.lock")))?;
        if !file.metadata()?.is_file() {
            return Err(WorkbenchError::RecoveryRequired(
                "The agent ownership lease is not a regular file.".into(),
            ));
        }
        // The file stays owned for this guard's lifetime and is closed (not inherited across
        // exec) on drop, which releases the lease.
        if !platform::try_lock(&file, LockMode::Exclusive)? {
            return Ok(None);
        }
        Ok(Some(Self {
            _file: file,
            token: uuid::Uuid::new_v4().to_string(),
        }))
    }
}
