//! Unix permission bits behind [`AccessMode`].
use crate::platform::{AccessMode, FileCreation};
use std::ffi::OsStr;
use std::fs::{DirBuilder, File, Metadata, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

/// Creates or opens a private file by path, as `creation` describes; a newly created file gets
/// `mode`. An existing file keeps its permission bits.
pub(crate) fn create_file(
    path: &Path,
    creation: FileCreation,
    mode: AccessMode,
) -> io::Result<File> {
    let mut options = OpenOptions::new();
    match creation {
        FileCreation::New => options.write(true).create_new(true),
        FileCreation::Lease => options
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC),
    };
    options.mode(mode.0).open(path)
}

/// The access directories created by this builder receive.
pub(crate) fn create_directory_with(builder: &mut DirBuilder, mode: AccessMode) -> &mut DirBuilder {
    builder.mode(mode.0)
}

/// The access an existing entry grants, to carry over to a replacement.
pub(crate) fn access_mode(metadata: &Metadata) -> AccessMode {
    AccessMode(metadata.permissions().mode() & 0o777)
}

/// Whether anyone may execute the entry.
pub(crate) fn is_executable(metadata: &Metadata) -> bool {
    metadata.permissions().mode() & 0o111 != 0
}

/// Whether anyone other than the owner has any access to the entry at `path`, following links.
pub(crate) fn grants_group_or_other(path: &Path) -> io::Result<bool> {
    Ok(std::fs::metadata(path)?.permissions().mode() & 0o077 != 0)
}

/// Replaces the access of the entry at `path`, following links.
pub(crate) fn set_access_mode(path: &Path, mode: AccessMode) -> io::Result<()> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode.0))
}

/// Lets the owner list, enter and change the directory at `path` again (`0o700`) so that its
/// entries can be removed, without following a final link. Used before removing a core-owned tree
/// in which another program took the owner's write or search permission away.
pub(crate) fn allow_owner_removal(path: &Path) -> io::Result<()> {
    let path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Invalid path"))?;
    // SAFETY: `path` is a NUL-terminated string that outlives the call; AT_FDCWD resolves it as
    // given and AT_SYMLINK_NOFOLLOW keeps a final link from being followed.
    if unsafe {
        libc::fchmodat(
            libc::AT_FDCWD,
            path.as_ptr(),
            0o700,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Replaces the access of an open file.
pub(crate) fn set_file_access_mode(file: &File, mode: AccessMode) -> io::Result<()> {
    file.set_permissions(std::fs::Permissions::from_mode(mode.0))
}

/// Makes a file just moved into `_parent` take the access `_parent` passes on. Unix permission
/// bits are not inherited from directories and move with the file, so nothing changes.
pub(crate) fn inherit_access(_parent: &File, _name: &OsStr) -> io::Result<()> {
    Ok(())
}
