//! Unix permission bits behind [`AccessMode`].
use crate::platform::AccessMode;
use std::fs::{DirBuilder, File, Metadata, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

/// The access a file created by this open receives.
pub(crate) fn create_with(options: &mut OpenOptions, mode: AccessMode) -> &mut OpenOptions {
    options.mode(mode.0)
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

/// Whether anyone other than the owner has any access to the entry.
pub(crate) fn grants_group_or_other(metadata: &Metadata) -> bool {
    metadata.permissions().mode() & 0o077 != 0
}

/// Replaces the access of the entry at `path`, following links.
pub(crate) fn set_access_mode(path: &Path, mode: AccessMode) -> io::Result<()> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode.0))
}

/// Replaces the access of an open file.
pub(crate) fn set_file_access_mode(file: &File, mode: AccessMode) -> io::Result<()> {
    file.set_permissions(std::fs::Permissions::from_mode(mode.0))
}
