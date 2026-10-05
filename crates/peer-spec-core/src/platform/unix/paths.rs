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
