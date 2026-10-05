//! Volume facts: whether a filesystem is local to this computer (`statfs`) and how a directory
//! compares names (`fpathconf`).
use crate::platform::{FilesystemKind, NameCase};
use std::ffi::CString;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::path::Path;

/// How the open directory compares names (`_PC_CASE_SENSITIVE`): APFS and HFS+ volumes are
/// case-insensitive unless formatted case-sensitive. A filesystem that does not answer the
/// query (`EINVAL`, or no value) is treated as case-sensitive, so only exact names match.
pub(crate) fn name_case(directory: &File) -> io::Result<NameCase> {
    super::clear_errno();
    // SAFETY: `directory` owns a live descriptor for the duration of the call.
    match unsafe { libc::fpathconf(directory.as_raw_fd(), libc::_PC_CASE_SENSITIVE) } {
        -1 => {
            let error = io::Error::last_os_error();
            match error.raw_os_error() {
                Some(0 | libc::EINVAL) => Ok(NameCase::Sensitive),
                _ => Err(error),
            }
        }
        0 => Ok(NameCase::Insensitive),
        _ => Ok(NameCase::Sensitive),
    }
}

/// Whether the filesystem holding `path` is local to this computer (`statfs` `MNT_LOCAL`).
pub(crate) fn filesystem_kind(path: &Path) -> io::Result<FilesystemKind> {
    Ok(if is_local_mount(mount_flags(path)?) {
        FilesystemKind::Local
    } else {
        FilesystemKind::Network
    })
}

/// Whether the existing directory `_path` lies in a folder a cloud-file provider synchronizes, by
/// signals other than its location. macOS has none the core reads: its cloud roots are known by
/// their home-relative locations, which the data-directory rules check (SPEC-007 design §2.1).
pub(crate) fn is_cloud_synced(_path: &Path) -> io::Result<bool> {
    Ok(false)
}

/// Whether `statfs` flags describe a filesystem local to this computer.
fn is_local_mount(flags: u32) -> bool {
    flags & libc::MNT_LOCAL as u32 != 0
}

fn mount_flags(path: &Path) -> io::Result<u32> {
    let path = CString::new(path.as_os_str().as_encoded_bytes())
        .map_err(|_| io::Error::other("the path contains a NUL byte"))?;
    let mut status = std::mem::MaybeUninit::<libc::statfs>::zeroed();
    // SAFETY: `path` is NUL-terminated and `status` is writable storage for one `statfs` record.
    if unsafe { libc::statfs(path.as_ptr(), status.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a successful statfs call initialized the record.
    Ok(unsafe { status.assume_init() }.f_flags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mounts_flagged_local_are_accepted() {
        let local = libc::MNT_LOCAL as u32;
        assert!(is_local_mount(local));
        assert!(is_local_mount(local | 0x1));
        assert!(!is_local_mount(0));
        assert!(!is_local_mount(!local));
    }
}
