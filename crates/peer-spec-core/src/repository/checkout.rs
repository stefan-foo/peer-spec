//! A checkout's code context for collaboration (SPEC-009 D16): the repository identity (its root
//! commit), the branch, HEAD and uncommitted changes outside and inside the specification roots,
//! the repository's worktrees and remotes, and what a switch to another commit would do with the
//! uncommitted specification files.
//!
//! Passive inspection only ([`GitAccess::Inspection`]): no optional locks, no network, no hooks,
//! each command bounded by Git's inspection time limit and by the caller's cancellation. Callers
//! run it off the execution lanes.
use super::policy::GitAccess;
use super::process::{Git, RepositoryGit};
use super::{Cancellation, WorkbenchError, enclosing_root, files};
use std::path::{Path, PathBuf};

/// One checkout's code context, read from the repository enclosing a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckoutState {
    /// The canonical repository root (the worktree's top folder).
    pub root: PathBuf,
    /// The checked-out branch; `None` when HEAD is detached.
    pub branch: Option<String>,
    /// The full HEAD commit; `None` before the first commit.
    pub head: Option<String>,
    /// Uncommitted changes, untracked files included, outside every specification root.
    pub outside_spec_changes: bool,
}

/// Git bound for passive inspection to the repository enclosing a folder, for several reads in a
/// row: binding Git to a repository reads its configuration first, so the reads share one binding.
pub(crate) struct RepositoryReader<'a> {
    repository: RepositoryGit<'a>,
    /// The canonical repository root.
    root: &'a Path,
}

/// Runs `read` with Git bound for passive inspection to the repository enclosing `path`; `None`
/// outside a Git repository.
pub(crate) fn inspect_repository<T>(
    data_directory: &Path,
    path: &Path,
    cancellation: &Cancellation,
    read: impl FnOnce(&RepositoryReader<'_>) -> Result<T, WorkbenchError>,
) -> Result<Option<T>, WorkbenchError> {
    let (directory, _) = files::canonical_directory(path)?;
    let Some(root) = enclosing_root(&directory)? else {
        return Ok(None);
    };
    let git = Git::open(data_directory)?;
    let repository = git.at(&root, GitAccess::Inspection, cancellation)?;
    read(&RepositoryReader {
        repository,
        root: &root,
    })
    .map(Some)
}

/// Reads the code context of the repository enclosing `path`; `None` outside a Git repository.
/// Changes inside `specification_roots` (absolute folders; those outside the repository are
/// ignored) never count as outside changes.
pub(crate) fn checkout_state(
    data_directory: &Path,
    path: &Path,
    specification_roots: &[PathBuf],
    cancellation: &Cancellation,
) -> Result<Option<CheckoutState>, WorkbenchError> {
    inspect_repository(data_directory, path, cancellation, |reader| {
        let repository = &reader.repository;
        let branch = repository.optional_text(
            &["symbolic-ref", "--quiet", "--short", "HEAD"],
            cancellation,
        )?;
        let head = repository
            .optional_text(&["rev-parse", "--verify", "--quiet", "HEAD"], cancellation)?;
        let (_, outside) = reader.partition_changes(specification_roots, cancellation)?;
        Ok(CheckoutState {
            root: reader.root.to_path_buf(),
            branch,
            head,
            outside_spec_changes: !outside.is_empty(),
        })
    })
}

/// The worktrees of the repository enclosing `path` as Git lists them (bare and prunable ones
/// left out) and whether it has a configured remote; `None` outside a Git repository. Passive
/// inspection: two Git commands, no network.
pub(crate) fn repository_layout(
    data_directory: &Path,
    path: &Path,
    cancellation: &Cancellation,
) -> Result<Option<RepositoryLayout>, WorkbenchError> {
    inspect_repository(data_directory, path, cancellation, |reader| {
        let listed = reader.repository.run(
            &[
                "worktree".into(),
                "list".into(),
                "--porcelain".into(),
                "-z".into(),
            ],
            cancellation,
        )?;
        let worktrees = super::parse_worktrees(&listed)?
            .into_iter()
            .filter(|worktree| !worktree.bare && !worktree.prunable)
            .collect();
        Ok(RepositoryLayout {
            worktrees,
            has_remote: !super::remotes(&reader.repository, cancellation)?.is_empty(),
        })
    })
}

/// A repository's worktrees and remotes, read by [`repository_layout`].
#[derive(Debug, Clone)]
pub(crate) struct RepositoryLayout {
    pub worktrees: Vec<super::RepositoryWorktree>,
    pub has_remote: bool,
}

/// What switching (or fast-forwarding) a checkout to another commit would do with its
/// uncommitted work, read before Git runs so the refusal can say why and what to do instead.
/// Git itself never loses that work: it carries an uncommitted file along when the file is the
/// same in both commits and refuses the whole switch otherwise.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SwitchCarry {
    /// Uncommitted changes outside the specification roots: code that would travel along, so
    /// the person's own work would mix with the other version.
    pub outside_changes: bool,
    /// Uncommitted files inside the specification roots that are the same in both commits: Git
    /// carries them along unchanged.
    pub carried: u32,
    /// Uncommitted files inside the specification roots (repository-relative, `/`-separated)
    /// that differ between the two commits: Git would refuse the switch to keep them.
    pub conflicting: Vec<String>,
}

/// [`SwitchCarry`] for the checkout enclosing `path` and the commit `target` (a full commit
/// name the repository holds), with `specification_roots` as in [`checkout_state`]. Passive
/// inspection: status and a tree comparison, no network. `None` outside a Git repository.
pub(crate) fn switch_carry(
    data_directory: &Path,
    path: &Path,
    specification_roots: &[PathBuf],
    target: &str,
    cancellation: &Cancellation,
) -> Result<Option<SwitchCarry>, WorkbenchError> {
    inspect_repository(data_directory, path, cancellation, |reader| {
        super::require_commit(&reader.repository, target, cancellation)?;
        let (mut inside, outside) = reader.partition_changes(specification_roots, cancellation)?;
        inside.sort();
        inside.dedup();
        // The comparison is limited to the uncommitted specification files, so each file it
        // names is one of them.
        let conflicting = if inside.is_empty() {
            Vec::new()
        } else {
            // Literal pathspecs: a file name is never read as a pattern or a magic signature.
            let mut args = vec![
                "diff".to_owned(),
                "--no-renames".into(),
                "--name-only".into(),
                "-z".into(),
                "HEAD".into(),
                target.into(),
                "--".into(),
            ];
            args.extend(inside.iter().map(|path| format!(":(literal){path}")));
            let listed = reader.repository.run(&args, cancellation)?;
            listed
                .split(|byte| *byte == 0)
                .filter(|field| !field.is_empty())
                .map(|field| String::from_utf8_lossy(field).into_owned())
                .collect::<Vec<_>>()
        };
        Ok(SwitchCarry {
            outside_changes: !outside.is_empty(),
            carried: u32::try_from(inside.len().saturating_sub(conflicting.len()))
                .unwrap_or(u32::MAX),
            conflicting,
        })
    })
}

/// Whether the commit `ancestor` is an ancestor of (or equal to) `descendant` in `repository`,
/// both full commit names it holds.
pub(super) fn is_ancestor(
    repository: &RepositoryGit,
    ancestor: &str,
    descendant: &str,
    cancellation: &Cancellation,
) -> Result<bool, WorkbenchError> {
    Ok(repository
        .optional_text(
            &["merge-base", "--is-ancestor", ancestor, descendant],
            cancellation,
        )?
        .is_some())
}

/// The repository enclosing `path` and its identity: the lexicographically smallest root commit
/// reachable from HEAD (D16; never a remote URL or path). `None` outside a Git repository or
/// before the first commit.
pub(crate) fn repository_identity(
    data_directory: &Path,
    path: &Path,
    cancellation: &Cancellation,
) -> Result<Option<(PathBuf, String)>, WorkbenchError> {
    let found = inspect_repository(data_directory, path, cancellation, |reader| {
        let repository = &reader.repository;
        if repository
            .optional_text(&["rev-parse", "--verify", "--quiet", "HEAD"], cancellation)?
            .is_none()
        {
            return Ok(None);
        }
        let roots = repository.text(&["rev-list", "--max-parents=0", "HEAD"], cancellation)?;
        Ok(roots
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .min()
            .map(|identity| (reader.root.to_path_buf(), identity.to_owned())))
    })?;
    Ok(found.flatten())
}

/// What a repository knows about another checkout's HEAD, read without network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HeadPresence {
    /// The repository holds the commit.
    pub present: bool,
    /// The repository has a configured remote.
    pub has_remote: bool,
    /// Whether a remote-tracking branch with the checkout's branch name (`<remote>/<branch>`)
    /// contains the commit, as of the last fetch: false when the repository lacks the commit.
    /// `None` without a branch, for a name that cannot name a local branch, or without a remote.
    pub on_remote: Option<bool>,
}

impl RepositoryReader<'_> {
    /// How far the commit `head` is from the commit `base`, as `(ahead, behind)`: the commits
    /// reachable only from `head`, and those reachable only from `base` (`git rev-list
    /// --left-right --count head...base`). Both are full commit names the repository holds, as
    /// [`Self::head_presence`] tells; Git fails on one it lacks. `None` when the two histories
    /// share no commit: Git cannot count, and nothing is guessed.
    pub(crate) fn commit_distance(
        &self,
        head: &str,
        base: &str,
        cancellation: &Cancellation,
    ) -> Result<Option<(u32, u32)>, WorkbenchError> {
        if self
            .repository
            .optional_text(&["merge-base", head, base], cancellation)?
            .is_none()
        {
            return Ok(None);
        }
        let range = format!("{head}...{base}");
        let counts = self.repository.text(
            &["rev-list", "--left-right", "--count", &range],
            cancellation,
        )?;
        let invalid =
            || WorkbenchError::InvalidEncoding("Git returned an invalid commit count.".into());
        let mut fields = counts.split_whitespace().map(str::parse::<u32>);
        match (fields.next(), fields.next(), fields.next()) {
            (Some(Ok(ahead)), Some(Ok(behind)), None) => Ok(Some((ahead, behind))),
            _ => Err(invalid()),
        }
    }

    /// What the repository knows about each of `heads` (a full commit name and the branch it was
    /// checked out on, `None` when detached), in order. Reads refs and objects only: whether a
    /// branch is pushed is as of the last fetch.
    pub(crate) fn head_presence(
        &self,
        heads: &[(&str, Option<&str>)],
        cancellation: &Cancellation,
    ) -> Result<Vec<HeadPresence>, WorkbenchError> {
        let repository = &self.repository;
        let remotes = super::remotes(repository, cancellation)?;
        let mut found = Vec::with_capacity(heads.len());
        for (head, branch) in heads {
            let present = super::resolve_commit(repository, head, cancellation)?;
            let branch = branch.filter(|name| super::branch_name(name));
            let on_remote = match branch {
                None => None,
                Some(_) if remotes.is_empty() => None,
                // A commit the repository lacks is on none of its remote-tracking branches.
                Some(_) if !present => Some(false),
                Some(branch) => {
                    let candidates: Vec<String> = remotes
                        .iter()
                        .map(|remote| format!("refs/remotes/{remote}/{branch}"))
                        .collect();
                    let mut args = vec![
                        "for-each-ref".to_owned(),
                        "--format=%(refname)".into(),
                        format!("--contains={head}"),
                    ];
                    args.extend(candidates.iter().cloned());
                    let bytes = repository.run(&args, cancellation)?;
                    let text = String::from_utf8_lossy(&bytes);
                    Some(
                        text.lines()
                            .any(|reference| candidates.iter().any(|asked| asked == reference)),
                    )
                }
            };
            found.push(HeadPresence {
                present,
                has_remote: !remotes.is_empty(),
                on_remote,
            });
        }
        Ok(found)
    }

    /// The uncommitted changes (`git status`, untracked files included) as repository-relative
    /// paths, split into those inside `specification_roots` (absolute folders; those outside the
    /// repository are ignored) and those outside them.
    fn partition_changes(
        &self,
        specification_roots: &[PathBuf],
        cancellation: &Cancellation,
    ) -> Result<(Vec<String>, Vec<String>), WorkbenchError> {
        let status = self.repository.run(
            &[
                "status".into(),
                "--porcelain=v1".into(),
                "-z".into(),
                "--untracked-files=all".into(),
            ],
            cancellation,
        )?;
        let excluded = relative_roots(self.root, specification_roots);
        Ok(changed_paths(&status)?
            .into_iter()
            .partition(|path| excluded.iter().any(|root| within(path, root))))
    }
}

/// The specification roots inside `root`, as `/`-separated repository-relative prefixes (the
/// spelling of Git's porcelain paths). The repository root itself is the empty prefix.
fn relative_roots(root: &Path, specification_roots: &[PathBuf]) -> Vec<String> {
    specification_roots
        .iter()
        .filter_map(|folder| {
            let folder = crate::platform::canonicalize(folder).unwrap_or_else(|_| folder.clone());
            let relative = folder.strip_prefix(root).ok()?;
            let parts: Vec<String> = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect();
            Some(parts.join("/"))
        })
        .collect()
}

/// Whether the repository-relative `path` is `root` or lies below it.
fn within(path: &str, root: &str) -> bool {
    root.is_empty()
        || path == root
        || path
            .strip_prefix(root)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Every path named by `git status --porcelain=v1 -z`: each entry is `XY path`, and a rename or
/// copy is followed by its source path, which counts as changed too. A path that is not UTF-8 is
/// kept lossily: it can only count as an outside change.
fn changed_paths(status: &[u8]) -> Result<Vec<String>, WorkbenchError> {
    let invalid =
        || WorkbenchError::InvalidEncoding("Git returned an invalid status entry.".into());
    let mut fields = status
        .split(|byte| *byte == 0)
        .filter(|field| !field.is_empty());
    let mut paths = Vec::new();
    while let Some(entry) = fields.next() {
        if entry.len() < 4 || entry[2] != b' ' {
            return Err(invalid());
        }
        let (code, path) = (&entry[..2], &entry[3..]);
        paths.push(String::from_utf8_lossy(path).into_owned());
        if code.iter().any(|byte| matches!(byte, b'R' | b'C')) {
            let source = fields.next().ok_or_else(invalid)?;
            paths.push(String::from_utf8_lossy(source).into_owned());
        }
    }
    Ok(paths)
}

#[cfg(test)]
#[path = "checkout_tests.rs"]
mod tests;
