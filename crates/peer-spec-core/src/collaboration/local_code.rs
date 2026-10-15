//! This device's checkouts of a shared specification's repository (SPEC-009 D16, "Match another
//! person's version", 2026-10-15): the checkout whose code this device's agents read for the
//! specification, the repository's worktrees and whether it has a remote, and on a guest the
//! opened local projects of the host's repository. A person's version is matched from these
//! facts: switch or move forward the current checkout, use a worktree already on their commit, or
//! open a new worktree; interfaces decide which to offer, the repository commands act.
//!
//! On the host the checkout is the shared specification's own project. On a guest it is the
//! checkout linked to the joined specification, which the guest's code watch links by itself
//! when exactly one trusted local project has the host's repository ([`super::replica`]):
//! repositories match by identity (their root commit), never by name or path.
//!
//! The code watch of a share or a replica reads these facts with Git (passive inspection, no
//! network) on its own thread and keeps them in a [`LocalCodeCell`]; interfaces read them from
//! memory with the code context, so drawing a notice or opening a menu starts no Git process.
//! Only whether an agent works in the checkout is read when the code context is read, from the
//! store.
//!
//! Dependency direction: uses `repository` (Git inspection) and the catalog; `code_context`,
//! `hosting` and `replica` use it.
use crate::execution::recover_lock;
use crate::repository::{CheckoutState, repository_layout};
use crate::{Cancellation, CoreState, ProjectRow, WorkbenchError, files, platform};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// This device's code for a shared specification, as its code watch last read it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LocalCode {
    /// The checkout this device's agents read for the specification, or why there is none.
    pub checkout: LocalCheckout,
    /// The worktrees of that checkout's repository as Git lists them, the checkout itself
    /// included; empty without a checkout.
    pub worktrees: Vec<LocalWorktree>,
    /// The checkout's repository has a configured remote, so a fetch can bring commits.
    pub has_remote: bool,
    /// On a guest, the opened local projects of the host's repository by repository root (one
    /// entry per root), which the guest may choose as their checkout; empty on the host.
    pub candidates: Vec<CheckoutCandidate>,
}

/// The checkout this device's agents read for a shared specification.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum LocalCheckout {
    /// The trusted local project whose repository holds this device's code; the repository
    /// commands take `project_id`.
    Ready {
        project_id: String,
        project_label: String,
        /// The canonical repository root (the worktree's top folder).
        root: String,
        /// An agent turn is reserved or running for a specification in the checkout, so a
        /// switch there would be refused; read when the code context is read.
        agent_running: bool,
    },
    /// No checkout: see the reason.
    Missing { reason: CheckoutMissing },
}

/// Why this device has no checkout for a shared specification.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CheckoutMissing {
    /// The code watch has not read it yet.
    NotRead,
    /// The specification is an independent folder, not part of a project.
    NotInProject,
    /// The project is not in a Git repository with commits.
    NotGit,
    /// A guest whose host shares no repository.
    NoRepositoryShared,
    /// A guest with no opened local project of the host's repository.
    NoMatchingProject,
    /// A guest with several trusted local checkouts of the host's repository and none linked:
    /// the guest chooses one.
    SeveralCheckouts,
    /// The only local project of the repository is not trusted, so Git and agents are turned
    /// off for it (D39).
    Untrusted {
        project_id: String,
        project_label: String,
    },
    /// The linked checkout's project was closed or its folder replaced, and no other local
    /// project of the repository can take its place.
    CheckoutClosed,
}

/// One worktree of the checkout's repository.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LocalWorktree {
    /// The worktree's folder as Git reports it.
    pub path: String,
    /// The checked-out branch; `None` when detached.
    pub branch: Option<String>,
    /// The full HEAD commit; `None` before the first commit.
    pub head: Option<String>,
    /// The opened local project inside the worktree, if any (the first in catalog order).
    pub project_id: Option<String>,
    pub project_label: Option<String>,
    /// It is the checkout this device's agents read for the specification.
    pub current: bool,
}

/// An opened local project of the host's repository that a guest may choose as their checkout.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CheckoutCandidate {
    pub project_label: String,
    /// The canonical repository root, the path to link.
    pub root: String,
    /// The project is trusted (D39); only a trusted project's checkout can be linked.
    pub trusted: bool,
}

impl LocalCode {
    /// No checkout, for `reason`, with `candidates` to choose from.
    pub(crate) fn missing(reason: CheckoutMissing, candidates: Vec<CheckoutCandidate>) -> Self {
        Self {
            checkout: LocalCheckout::Missing { reason },
            worktrees: Vec::new(),
            has_remote: false,
            candidates,
        }
    }
}

/// The last [`LocalCode`] a code watch read, shared with interfaces through status reads.
pub(crate) struct LocalCodeCell(Mutex<LocalCode>);

impl Default for LocalCodeCell {
    fn default() -> Self {
        Self(Mutex::new(LocalCode::missing(
            CheckoutMissing::NotRead,
            Vec::new(),
        )))
    }
}

impl LocalCodeCell {
    /// Keeps `local`; true when it differs from the facts held before.
    pub(crate) fn set(&self, local: LocalCode) -> bool {
        let mut held = recover_lock(&self.0);
        let changed = *held != local;
        *held = local;
        changed
    }

    pub(crate) fn get(&self) -> LocalCode {
        recover_lock(&self.0).clone()
    }
}

/// The [`LocalCode`] of the checkout `state` (read in the repository of `project`, a trusted
/// opened project inside it): Git's worktree list and remotes, each worktree with the opened
/// project inside it. Passive inspection without network; run it off the execution lanes.
/// `agent_running` stays false here: it is read with the code context.
pub(crate) fn read_checkout(
    core: &CoreState,
    project: &ProjectRow,
    state: &CheckoutState,
    candidates: Vec<CheckoutCandidate>,
    cancellation: &Cancellation,
) -> Result<LocalCode, WorkbenchError> {
    let Some(layout) = repository_layout(core.directory(), &state.root, cancellation)? else {
        return Ok(LocalCode::missing(CheckoutMissing::NotGit, candidates));
    };
    let catalog = core.catalog();
    let folders: Vec<PathBuf> = layout
        .worktrees
        .iter()
        .map(|worktree| canonical(Path::new(&worktree.path)))
        .collect();
    let worktrees = layout
        .worktrees
        .into_iter()
        .zip(&folders)
        .map(|(worktree, folder)| {
            // A linked worktree may live inside another one (under `.claude/worktrees`): a project
            // belongs to the innermost worktree folder that holds it.
            let opened = catalog.projects.iter().find(|candidate| {
                let project = Path::new(&candidate.path);
                project.starts_with(folder)
                    && !folders.iter().any(|other| {
                        other != folder && other.starts_with(folder) && project.starts_with(other)
                    })
            });
            LocalWorktree {
                current: *folder == state.root,
                project_id: opened.map(|project| project.id.clone()),
                project_label: opened.map(|project| project.label.clone()),
                path: worktree.path,
                branch: worktree.branch,
                head: worktree.head,
            }
        })
        .collect();
    Ok(LocalCode {
        checkout: LocalCheckout::Ready {
            project_id: project.id.clone(),
            project_label: project.label.clone(),
            root: files::path_string(&state.root)?,
            agent_running: false,
        },
        worktrees,
        has_remote: layout.has_remote,
        candidates,
    })
}

/// A folder in the catalog's spelling (canonical), or as given when it cannot be resolved now.
fn canonical(folder: &Path) -> PathBuf {
    platform::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf())
}

impl crate::Workbench {
    /// `local` with what is read only now: whether an agent works in its checkout.
    pub(crate) fn with_agent_state(
        &self,
        mut local: LocalCode,
    ) -> Result<LocalCode, WorkbenchError> {
        if let LocalCheckout::Ready {
            root,
            agent_running,
            ..
        } = &mut local.checkout
        {
            *agent_running = self.agent_working_in_checkout(Path::new(root.as_str()))?;
        }
        Ok(local)
    }
}

#[cfg(test)]
#[path = "local_code_tests.rs"]
mod tests;
