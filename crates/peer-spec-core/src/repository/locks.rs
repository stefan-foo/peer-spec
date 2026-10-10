//! Leftover Git lock files: found after an interrupted Git command (R-10) and at startup (D26),
//! reported with guidance and never deleted. A lock file may also belong to a Git program that is
//! still running elsewhere, so only the user can decide to remove it.
//!
//! The Git folders are located by reading `.git` and `commondir` as Git writes them, without
//! running Git, so detection works while Git itself refuses to run and starts no process.
//!
//! Dependency direction: used by the Git runner (`process`); depends on `platform` for canonical
//! paths, so reported lock files use the one spelling the core uses for paths.
use crate::platform;
use std::io;
use std::path::{Path, PathBuf};

/// Lock files Git takes in each worktree's administrative folder.
const WORKTREE_LOCKS: &[&str] = &["index.lock", "HEAD.lock"];
/// Entries visited under `refs/` before the walk stops; a larger ref tree is reported as
/// incompletely checked rather than walked without bound.
const REF_ENTRY_LIMIT: usize = 100_000;

/// The lock files present in the repository of the worktree at `worktree_root`: `index.lock`
/// and `HEAD.lock` of the main and every linked worktree, `packed-refs.lock`, and every
/// `*.lock` under `refs/`. Links are not followed. A worktree root without `.git` has none.
///
/// Errors: an unreadable `.git` file or Git folder, or a ref tree above [`REF_ENTRY_LIMIT`]
/// entries (`ErrorKind::Other`), so a caller never reports "no locks" for an unchecked folder.
pub(super) fn leftover(worktree_root: &Path) -> io::Result<Vec<PathBuf>> {
    let Some(git_directory) = git_directory(worktree_root)? else {
        return Ok(Vec::new());
    };
    let common = common_directory(&git_directory)?;
    let mut administrative = vec![git_directory, common.clone()];
    match std::fs::read_dir(common.join("worktrees")) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry?;
                if entry.file_type()?.is_dir() {
                    administrative.push(entry.path());
                }
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    administrative.sort();
    administrative.dedup();
    let mut locks = Vec::new();
    for folder in &administrative {
        for name in WORKTREE_LOCKS {
            push_if_file(&mut locks, folder.join(name))?;
        }
    }
    push_if_file(&mut locks, common.join("packed-refs.lock"))?;
    ref_locks(&common.join("refs"), &mut locks)?;
    locks.sort();
    locks.dedup();
    Ok(locks)
}

/// The sentence that reports `locks` with recovery guidance, or `None` when there are none.
pub(super) fn report(locks: &[PathBuf]) -> Option<String> {
    if locks.is_empty() {
        return None;
    }
    let names = locks
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!(
        "Git left lock files that block further Git commands: {names}. If no other Git program is using this repository, delete them, then refresh."
    ))
}

/// The worktree's Git folder: `.git` itself, or the folder a `.git` file names
/// (`gitdir: <path>`, relative to the worktree root when not absolute).
fn git_directory(worktree_root: &Path) -> io::Result<Option<PathBuf>> {
    let dot_git = worktree_root.join(".git");
    let metadata = match std::fs::symlink_metadata(&dot_git) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if metadata.is_dir() {
        return platform::canonicalize(&dot_git).map(Some);
    }
    let text = std::fs::read_to_string(&dot_git)?;
    let target = text
        .lines()
        .find_map(|line| line.strip_prefix("gitdir:"))
        .map(str::trim)
        .filter(|target| !target.is_empty())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} does not name a Git folder.", dot_git.display()),
            )
        })?;
    platform::canonicalize(&worktree_root.join(target)).map(Some)
}

/// The repository's common folder: the one `commondir` names (relative to `git_directory`), or
/// `git_directory` itself for the main worktree.
fn common_directory(git_directory: &Path) -> io::Result<PathBuf> {
    match std::fs::read_to_string(git_directory.join("commondir")) {
        Ok(text) => platform::canonicalize(&git_directory.join(text.trim())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(git_directory.to_path_buf()),
        Err(error) => Err(error),
    }
}

fn push_if_file(locks: &mut Vec<PathBuf>, path: PathBuf) -> io::Result<()> {
    match std::fs::symlink_metadata(&path) {
        Ok(metadata) if !metadata.is_dir() => locks.push(path),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(())
}

/// Adds every `*.lock` entry under `refs`, walking real folders only.
fn ref_locks(refs: &Path, locks: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut pending = vec![refs.to_path_buf()];
    let mut visited = 0usize;
    while let Some(folder) = pending.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            visited += 1;
            if visited > REF_ENTRY_LIMIT {
                return Err(io::Error::other(format!(
                    "{} has more than {REF_ENTRY_LIMIT} entries.",
                    refs.display()
                )));
            }
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push(entry.path());
            } else if entry.file_name().to_string_lossy().ends_with(".lock") {
                locks.push(entry.path());
            }
        }
    }
    Ok(())
}
