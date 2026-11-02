//! POSIX implementation shared by the Unix targets, grouped by concern. Darwin-only calls live
//! in `macos`; each submodule here may delegate an OS-specific detail to `platform::os`.
mod access;
mod fs;
mod metadata;
mod paths;
mod process;

#[cfg(test)]
pub(crate) mod fixtures;

pub(crate) use access::{
    access_mode, allow_owner_removal, create_directory_with, create_file, grants_group_or_other,
    inherit_access, is_executable, set_access_mode, set_file_access_mode,
};
pub(in crate::platform) use fs::c_name;
#[cfg(test)]
pub(crate) use fs::symlink;
pub(crate) use fs::{
    create_child_directory, create_new_child_file, open_child, open_child_metadata, open_directory,
    open_directory_following, open_guarded, open_refusal, read_directory, remove_child,
    set_modified_time, sync_directory, sync_directory_path,
};
pub(crate) use metadata::{file_index, link_count, modified_time, path_stat};
pub(crate) use paths::{canonicalize, filesystem_roots, reported_path, user_folders};
pub(crate) use process::{
    ProcessTree, contain_application_processes, exit_signal, git_install_locations,
    launch_outside_application_job, operating_system_release, unblock_child_exit_signal,
};
