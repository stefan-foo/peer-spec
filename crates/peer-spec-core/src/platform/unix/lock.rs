//! Advisory `flock` leases held through an open file.
use crate::platform::LockMode;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;

/// Tries to take an advisory `flock` on an open file without waiting.
///
/// Returns `Ok(false)` when another open file holds a conflicting lock. The lock belongs to this
/// open file and is released when it closes; descriptors opened with [`OpenGuard::NoFollow`] are
/// not inherited by child processes, so a provider never keeps a lease alive.
pub(crate) fn try_lock(file: &File, mode: LockMode) -> io::Result<bool> {
    let operation = match mode {
        LockMode::Exclusive => libc::LOCK_EX,
        LockMode::Shared => libc::LOCK_SH,
    };
    // SAFETY: file owns a live descriptor. flock changes only its advisory lock; the descriptor
    // remains owned by the caller for the lock's lifetime.
    if unsafe { libc::flock(file.as_raw_fd(), operation | libc::LOCK_NB) } != 0 {
        let error = io::Error::last_os_error();
        if error.kind() == io::ErrorKind::WouldBlock {
            return Ok(false);
        }
        return Err(error);
    }
    Ok(true)
}
