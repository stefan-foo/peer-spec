//! Volume facts from `statfs`: whether a filesystem is local to this computer.
use crate::platform::FilesystemKind;
use std::ffi::CString;
use std::io;
use std::path::Path;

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
