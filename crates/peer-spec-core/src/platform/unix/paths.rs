//! One spelling for absolute paths (SPEC-008 design §6). Unix paths have no alternative
//! spellings to remove: the canonical path is `realpath`, and a path another program printed is
//! used as printed.
use std::io;
use std::path::{Path, PathBuf};

/// The canonical absolute spelling of an existing `path`: links resolved (`realpath`).
pub(crate) fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    std::fs::canonicalize(path)
}

/// An absolute path another program printed, such as a Git worktree path. Nothing is resolved
/// on disk; callers compare an existing entry by identity.
pub(crate) fn reported_path(text: &str) -> PathBuf {
    PathBuf::from(text)
}

/// The roots of every file system: `/`. Full access adds them to an agent's readable folders.
pub(crate) fn filesystem_roots() -> Vec<PathBuf> {
    vec![PathBuf::from("/")]
}

/// The user's folders the containment policy names (SPEC-008 T1.23): the home directory from
/// `HOME`. Unix keeps credentials under the home directory, so it names no application-data
/// folders. A relative `HOME` is unknown.
pub(crate) fn user_folders() -> crate::platform::UserFolders {
    crate::platform::UserFolders {
        home: std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute()),
        roaming_app_data: None,
        local_app_data: None,
    }
}
