//! POSIX implementation shared by the Unix targets, grouped by concern. Darwin-only calls live
//! in `macos`; each submodule here may delegate an OS-specific detail to `platform::os`.
mod access;
mod fs;
mod lock;
mod metadata;
mod process;

#[cfg(test)]
pub(crate) mod fixtures;

pub(crate) use access::{
    access_mode, create_directory_with, create_with, grants_group_or_other, is_executable,
    set_access_mode, set_file_access_mode,
};
pub(crate) use fs::{
    create_child_directory, create_new_child_file, guard_open, open_child, open_directory,
    open_refusal, read_directory, remove_child, symlink,
};
pub(crate) use lock::try_lock;
pub(crate) use metadata::{file_index, link_count, modified_time, status_changed_time};
pub(crate) use process::{
    exit_signal, kill_process_group, own_process_group, unblock_child_exit_signal,
};
