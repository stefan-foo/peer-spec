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

/// Replaces the access of an open file.
pub(crate) fn set_file_access_mode(file: &File, mode: AccessMode) -> io::Result<()> {
    file.set_permissions(std::fs::Permissions::from_mode(mode.0))
}

/// Makes a file just moved into `_parent` take the access `_parent` passes on. Unix permission
/// bits are not inherited from directories and move with the file, so nothing changes.
pub(crate) fn inherit_access(_parent: &File, _name: &OsStr) -> io::Result<()> {
    Ok(())
}
