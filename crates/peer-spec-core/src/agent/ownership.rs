//! Per-run OS leases distinguish live workers from abandoned durable reservations across instances.
use crate::WorkbenchError;
use crate::platform::{self, AccessMode, FileCreation};
use std::fs::{File, TryLockError};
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
        let file = platform::create_file(
            &leases.join(format!("{run_id}.lock")),
            FileCreation::Lease,
            AccessMode::OWNER_READ_WRITE,
        )?;
        if !file.metadata()?.is_file() {
            return Err(WorkbenchError::RecoveryRequired(
                "The agent ownership lease is not a regular file.".into(),
            ));
        }
        // The file stays owned for this guard's lifetime and is closed (not inherited by child
        // processes) on drop, which releases the lease.
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
        Ok(Some(Self {
            _file: file,
            token: uuid::Uuid::new_v4().to_string(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_lease_handle_is_not_inheritable() {
        let root = std::env::temp_dir().join(format!("peer-lease-handle-{}", uuid::Uuid::new_v4()));
        let lease = RunLease::acquire(&root, &uuid::Uuid::new_v4().to_string())
            .unwrap()
            .unwrap();
        crate::platform::fixtures::assert_not_inheritable(&lease._file);
        drop(lease);
        std::fs::remove_dir_all(root).unwrap();
    }
}
