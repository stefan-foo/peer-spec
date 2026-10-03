//! Per-run OS leases distinguish live workers from abandoned durable reservations across instances.
use crate::WorkbenchError;
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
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
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(leases.join(format!("{run_id}.lock")))?;
        if !file.metadata()?.is_file() {
            return Err(WorkbenchError::RecoveryRequired(
                "The agent ownership lease is not a regular file.".into(),
            ));
        }
        // SAFETY: file owns a live descriptor. flock changes only its advisory lock; the descriptor
        // remains owned for this guard's lifetime and is closed (not inherited across exec) on drop.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::WouldBlock {
                return Ok(None);
            }
            return Err(error.into());
        }
        Ok(Some(Self {
            _file: file,
            token: uuid::Uuid::new_v4().to_string(),
        }))
    }
}
