//! Another person's code in a shared specification (SPEC-009 D16): which of this device's
//! projects holds the code for the specification, and whether Git commands can act on it there
//! (open the person's branch in a new worktree, switch to it). The commands themselves are the
//! `repository` module's, which check trust (D39), identities and revisions again.
//!
//! On the host the shared specification's own project holds the code. On a guest it is the
//! checkout linked to the joined specification, through the local project the link recorded:
//! the same project whose trust gates the linked checkout's agents (D39), so the repository
//! commands act on it with the trust, identity and revision checks they apply to any project.
//!
//! Reading starts no fetch, hook or agent: interfaces read it when a person's menu opens.
//!
//! Dependency direction: uses the catalog, `hosting` (whether the specification is shared now),
//! `replica::binding` (the linked checkout) and `repository` (Git inspection); interfaces use it.
use super::replica::binding;
use crate::repository::SwitchBlocker;
use crate::{Cancellation, ProjectTrust, Workbench, WorkbenchError, files};
use std::path::Path;

/// Where this device would act on another person's code in a shared specification.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SharedCheckout {
    /// The catalog project whose repository holds this device's code for the specification; the
    /// repository commands take it.
    Ready {
        project_id: String,
        /// The repository has a configured remote, so a fetch can bring the person's commits.
        has_remote: bool,
        /// Why switching this checkout to the person's branch would be refused now; `None` when
        /// it may be tried.
        switch_blocker: Option<SwitchBlocker>,
    },
    /// No Git command can act on the code here.
    Unavailable { reason: CheckoutUnavailable },
}

/// Why no Git command can act on this device's code for a shared specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CheckoutUnavailable {
    /// The specification is an independent folder, not part of a project.
    NotInProject,
    /// The project is not in a Git repository.
    NotGit,
    /// The project is not trusted, so network Git and checkouts are turned off for it (D39).
    Untrusted,
    /// A guest who has not linked their own checkout of the host's repository.
    NoLinkedCheckout,
    /// The linked checkout must be linked again: it was linked before links recorded their
    /// project, its project is no longer open, or its folder is no longer the one linked.
    RelinkCheckout,
}

impl Workbench {
    /// Where this device would act on the code of a person on the branch `branch` (`None`:
    /// detached) in the shared specification `specification_id`, and whether it can: see
    /// [`SharedCheckout`]. Reads the catalog, the linked checkout and the project's Git metadata,
    /// never the network. `Unavailable` when this device neither shares nor joined the
    /// specification.
    pub fn shared_checkout(
        &self,
        specification_id: &str,
        branch: Option<&str>,
        cancellation: &Cancellation,
    ) -> Result<SharedCheckout, WorkbenchError> {
        if !self.core.shares.hosts_now(specification_id) {
            let linked = {
                let reads = self.core.reads()?;
                if binding::by_specification(&reads, specification_id)?.is_none() {
                    return Err(WorkbenchError::Unavailable(
                        "This specification is not shared now.".into(),
                    ));
                }
                binding::linked_checkout(&reads, specification_id)?
            };
            return match linked {
                None => Ok(unavailable(CheckoutUnavailable::NoLinkedCheckout)),
                Some(linked) => self.linked_checkout(&linked, branch, cancellation),
            };
        }
        let catalog = self.core.catalog();
        let Some(project_id) = crate::specification(&catalog, specification_id)?.project_id else {
            return Ok(unavailable(CheckoutUnavailable::NotInProject));
        };
        self.project_checkout(&project_id, branch, cancellation)
    }

    /// The [`SharedCheckout`] of a guest's linked checkout: its recorded project, while that
    /// project is open and still inside the linked folder, which must still be the one linked.
    fn linked_checkout(
        &self,
        linked: &binding::LinkedCheckout,
        branch: Option<&str>,
        cancellation: &Cancellation,
    ) -> Result<SharedCheckout, WorkbenchError> {
        let catalog = self.core.catalog();
        let Some(project) = linked
            .project_id
            .as_deref()
            .and_then(|id| catalog.projects.iter().find(|project| project.id == id))
        else {
            return Ok(unavailable(CheckoutUnavailable::RelinkCheckout));
        };
        let (root, identity) = files::canonical_directory(Path::new(&linked.path))?;
        let (project_path, _) = files::canonical_directory(Path::new(&project.path))?;
        if identity != linked.identity || !project_path.starts_with(&root) {
            return Ok(unavailable(CheckoutUnavailable::RelinkCheckout));
        }
        self.project_checkout(&project.id, branch, cancellation)
    }

    /// The [`SharedCheckout`] of the opened project `project_id`.
    fn project_checkout(
        &self,
        project_id: &str,
        branch: Option<&str>,
        cancellation: &Cancellation,
    ) -> Result<SharedCheckout, WorkbenchError> {
        let project = crate::project(&self.core.catalog(), project_id)?;
        if project.trust != ProjectTrust::Trusted {
            return Ok(unavailable(CheckoutUnavailable::Untrusted));
        }
        Ok(
            match self.checkout_access(project_id, branch, cancellation)? {
                None => unavailable(CheckoutUnavailable::NotGit),
                Some(access) => SharedCheckout::Ready {
                    project_id: project.id,
                    has_remote: access.has_remote,
                    switch_blocker: access.switch_blocker,
                },
            },
        )
    }
}

fn unavailable(reason: CheckoutUnavailable) -> SharedCheckout {
    SharedCheckout::Unavailable { reason }
}

#[cfg(test)]
#[path = "person_code_tests.rs"]
mod tests;
