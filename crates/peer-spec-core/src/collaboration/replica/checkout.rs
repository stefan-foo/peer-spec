//! The guest's own checkout of the host's repository (SPEC-009 D16, "Match another person's
//! version", 2026-10-15): which local checkout a joined specification's agents read, and the copy
//! of the shared specification inside that checkout, which belongs to the host.
//!
//! The checkout is the one linked to the joined specification (`replica_checkouts`). While none
//! is linked, or the linked one can no longer be used (its project closed or untrusted, its
//! folder replaced), the guest's code watch links the one trusted, opened local project whose
//! repository has the host's identity (root commit) by itself, so a person who already has the
//! project open never links anything. Several such checkouts are never guessed between: the
//! person chooses one ([`crate::Workbench::link_replica_checkout`]).
//!
//! Repository identities are read with Git (passive inspection) on the code watch's thread and
//! remembered per project, so a project is inspected once while its watch runs (again only when
//! Git could not read it).
//!
//! Dependency direction: uses `binding`, `local_code`, `repository` and the catalog; the replica
//! module's code watch and status use it, and `review` and `conversations` ask [`shared_copy`].
use super::binding;
use crate::collaboration::local_code::{self, CheckoutCandidate, CheckoutMissing, LocalCode};
use crate::collaboration::protocol::scalar::WireUuid;
use crate::repository::{CheckoutState, checkout_specification_roots, checkout_state};
use crate::{
    Cancellation, CatalogSnapshot, ChangeKind, CoreState, ProjectRow, ProjectTrust, WorkbenchError,
    files,
};
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// What the guest's code watch found for one replica: its specification once registered, the
/// checkout folder and state when there is a usable checkout, and the [`LocalCode`] facts.
pub(crate) struct GuestCheckout {
    pub specification_id: Option<String>,
    pub folder: Option<PathBuf>,
    pub state: Option<CheckoutState>,
    pub local: LocalCode,
}

/// The repository root and identity of each opened local project as Git last read them, by
/// project ID with the path it was read at; `None` outside a Git repository with commits. A
/// project whose Git could not be read is not remembered, so a transient failure (an index lock)
/// never hides it: it is read again on the next refresh, and its failure is logged once.
#[derive(Default)]
pub(crate) struct RepositoryIdentities {
    known: HashMap<String, (String, Option<(PathBuf, String)>)>,
    /// The failure last logged for each project whose Git could not be read.
    unreadable: HashMap<String, String>,
}

/// The opened local projects in one repository root.
pub(super) struct RootProjects {
    pub root: PathBuf,
    /// In catalog order, trusted ones first.
    pub projects: Vec<ProjectRow>,
}

impl RootProjects {
    pub(super) fn trusted(&self) -> Option<&ProjectRow> {
        self.projects
            .iter()
            .find(|project| project.trust == ProjectTrust::Trusted)
    }
}

impl RepositoryIdentities {
    /// The opened local projects (not replicas) whose repository has the identity `host`,
    /// grouped by repository root in catalog order. Reads Git for projects not read before.
    pub(super) fn roots(
        &mut self,
        core: &CoreState,
        catalog: &CatalogSnapshot,
        host: &str,
        cancellation: &Cancellation,
    ) -> Result<Vec<RootProjects>, WorkbenchError> {
        let replica_projects: Vec<String> = core
            .reads()?
            .prepare("SELECT project_id FROM replica_bindings")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        let opened = |id: &String| catalog.projects.iter().any(|project| &project.id == id);
        self.known.retain(|id, _| opened(id));
        self.unreadable.retain(|id, _| opened(id));
        let mut roots: Vec<RootProjects> = Vec::new();
        for project in &catalog.projects {
            if replica_projects.contains(&project.id) {
                continue;
            }
            let fresh = self
                .known
                .get(&project.id)
                .is_none_or(|(path, _)| path != &project.path);
            if fresh {
                match crate::repository::repository_identity(
                    core.directory(),
                    Path::new(&project.path),
                    cancellation,
                ) {
                    Ok(read) => {
                        self.unreadable.remove(&project.id);
                        self.known
                            .insert(project.id.clone(), (project.path.clone(), read));
                    }
                    Err(error) if cancellation.is_cancelled() => return Err(error),
                    // A project whose Git cannot be read now is no checkout of the repository.
                    Err(error) => {
                        self.known.remove(&project.id);
                        let message = error.to_string();
                        if self.unreadable.get(&project.id) != Some(&message) {
                            crate::diagnostics_log::warning(
                                "replica",
                                format_args!(
                                    "The repository of project {} could not be read: {message}",
                                    project.id
                                ),
                            );
                            self.unreadable.insert(project.id.clone(), message);
                        }
                        continue;
                    }
                }
            }
            let Some((_, Some((root, identity)))) = self.known.get(&project.id) else {
                continue;
            };
            if identity != host {
                continue;
            }
            match roots.iter_mut().find(|group| &group.root == root) {
                Some(group) => group.projects.push(project.clone()),
                None => roots.push(RootProjects {
                    root: root.clone(),
                    projects: vec![project.clone()],
                }),
            }
        }
        for group in &mut roots {
            group
                .projects
                .sort_by_key(|project| project.trust != ProjectTrust::Trusted);
        }
        Ok(roots)
    }
}

/// The checkout of the replica `session` (D16): the linked one while it can be used, else the
/// one trusted local checkout of the host's repository, which is then linked; see the module
/// documentation. Reads Git without network; run it off the execution lanes.
pub(crate) fn guest_checkout(
    core: &CoreState,
    session: WireUuid,
    identities: &mut RepositoryIdentities,
    cancellation: &Cancellation,
) -> Result<GuestCheckout, WorkbenchError> {
    let (binding, linked) = {
        let reads = core.reads()?;
        let Some(binding) = binding::by_session(&reads, session)? else {
            return Ok(GuestCheckout {
                specification_id: None,
                folder: None,
                state: None,
                local: LocalCode::missing(CheckoutMissing::NotRead, Vec::new()),
            });
        };
        let linked = binding::linked_checkout(&reads, &binding.specification_id)?;
        (binding, linked)
    };
    let specification_id = binding.specification_id.clone();
    let missing = |reason, candidates| GuestCheckout {
        specification_id: Some(specification_id.clone()),
        folder: None,
        state: None,
        local: LocalCode::missing(reason, candidates),
    };
    let Some(host) = binding.host_repository.as_deref() else {
        return Ok(missing(CheckoutMissing::NoRepositoryShared, Vec::new()));
    };
    let catalog = core.catalog();
    let roots = identities.roots(core, &catalog, host, cancellation)?;
    let candidates = roots
        .iter()
        .map(|group| {
            let project = group.trusted().unwrap_or(&group.projects[0]);
            Ok(CheckoutCandidate {
                project_label: project.label.clone(),
                root: files::path_string(&group.root)?,
                trusted: project.trust == ProjectTrust::Trusted,
            })
        })
        .collect::<Result<Vec<_>, WorkbenchError>>()?;
    let chosen = match linked.as_ref().and_then(|linked| usable(&catalog, linked)) {
        Some(chosen) => chosen,
        None => {
            let trusted: Vec<(&PathBuf, &ProjectRow)> = roots
                .iter()
                .filter_map(|group| Some((&group.root, group.trusted()?)))
                .collect();
            match trusted.as_slice() {
                [(root, project)] => {
                    link(core, &specification_id, root, &project.id)?;
                    ((*root).clone(), (*project).clone())
                }
                [] => {
                    let reason = match roots.first().map(|group| &group.projects[0]) {
                        Some(project) => CheckoutMissing::Untrusted {
                            project_id: project.id.clone(),
                            project_label: project.label.clone(),
                        },
                        None if linked.is_some() => CheckoutMissing::CheckoutClosed,
                        None => CheckoutMissing::NoMatchingProject,
                    };
                    return Ok(missing(reason, candidates));
                }
                _ => return Ok(missing(CheckoutMissing::SeveralCheckouts, candidates)),
            }
        }
    };
    let (root, project) = chosen;
    let specification_roots = checkout_specification_roots(&catalog, &root);
    let state = checkout_state(core.directory(), &root, &specification_roots, cancellation)?;
    let local = match &state {
        Some(state) if state.head.is_some() => {
            local_code::read_checkout(core, &project, state, candidates, cancellation)?
        }
        _ => LocalCode::missing(CheckoutMissing::NotGit, candidates),
    };
    Ok(GuestCheckout {
        specification_id: Some(specification_id),
        folder: Some(root),
        state,
        local,
    })
}

/// The linked checkout's root and project while it can be used: its project is opened and
/// trusted and inside the linked folder, which is still the folder that was linked.
fn usable(
    catalog: &CatalogSnapshot,
    linked: &binding::LinkedCheckout,
) -> Option<(PathBuf, ProjectRow)> {
    let project = catalog
        .projects
        .iter()
        .find(|project| Some(&project.id) == linked.project_id.as_ref())?;
    if project.trust != ProjectTrust::Trusted {
        return None;
    }
    let (root, identity) = files::canonical_directory(Path::new(&linked.path)).ok()?;
    let (project_path, _) = files::canonical_directory(Path::new(&project.path)).ok()?;
    (identity == linked.identity && project_path.starts_with(&root))
        .then(|| (root, project.clone()))
}

/// Links the checkout at the repository root `root` to `specification_id` through the local
/// project `project_id`, recording the root with its folder identity, and announces
/// `ShareChanged`: the one way a checkout is linked, by the code watch or by the person
/// ([`crate::Workbench::link_replica_checkout`]). `ProjectNotTrusted` unless the project is
/// opened and trusted, checked in the writer section.
pub(super) fn link(
    core: &CoreState,
    specification_id: &str,
    root: &Path,
    project_id: &str,
) -> Result<(), WorkbenchError> {
    let (root, identity) = files::canonical_directory(root)?;
    let checkout = binding::LinkedCheckout {
        path: files::path_string(&root)?,
        identity,
        project_id: Some(project_id.to_owned()),
    };
    let state = core.writer()?;
    crate::projects::require_trusted_checkout(&state.store.connection, Some(project_id))?;
    binding::set_linked_checkout(&state.store.connection, specification_id, Some(&checkout))?;
    state.publish(ChangeKind::ShareChanged {
        specification_id: specification_id.to_owned(),
    })?;
    Ok(())
}

/// A local specification that is a copy of a joined shared specification: it lies in the
/// checkout linked to that joined specification (the checkout on the host's code) and has the
/// same folder name. The shared specification is the host's, so this copy is read only: its agent
/// edits and accepted suggestions are refused. The host shares no repository path, so the folder
/// name is what identifies the copy.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SharedCopy {
    /// The joined (shared) specification.
    pub specification_id: String,
    /// The host as the joined specification names them.
    pub host_label: String,
}

/// The joined specification `specification_id` is a copy of, if any: see [`SharedCopy`]. A
/// replica that was left or whose sharing ended has no copies. Reads the store only.
pub(crate) fn shared_copy(
    connection: &Connection,
    specification_id: &str,
) -> Result<Option<SharedCopy>, WorkbenchError> {
    // Most devices link no checkout: then nothing is a copy.
    let linked: bool = connection
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM replica_checkouts)")?
        .query_row([], |row| row.get(0))?;
    if !linked {
        return Ok(None);
    }
    let local: Option<(Option<String>, String)> = connection
        .prepare_cached(
            "SELECT s.project_id,s.path FROM specifications s
             WHERE s.id=?1 AND NOT EXISTS
                (SELECT 1 FROM replica_bindings b WHERE b.specification_id=s.id)",
        )?
        .query_row([specification_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    let Some((Some(_), path)) = local else {
        return Ok(None);
    };
    shared_copy_at(connection, Path::new(&path))
}

/// Matches an existing or proposed specification path against the active linked checkouts.
/// A creation has no specification ID yet, but the same folder-name rule already applies.
pub(crate) fn shared_copy_at(
    connection: &Connection,
    path: &Path,
) -> Result<Option<SharedCopy>, WorkbenchError> {
    let Some(folder) = path.file_name() else {
        return Ok(None);
    };
    let mut query = connection.prepare_cached(
        "SELECT c.specification_id,c.path,b.host_label,r.path FROM replica_checkouts c
         JOIN replica_bindings b ON b.specification_id=c.specification_id
         JOIN specifications r ON r.id=c.specification_id
         WHERE b.state NOT IN ('left','ended')",
    )?;
    let joined = query
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(joined
        .into_iter()
        .find(|(_, root, _, replica)| {
            path.starts_with(root) && Path::new(replica).file_name() == Some(folder)
        })
        .map(|(specification_id, _, host_label, _)| SharedCopy {
            specification_id,
            host_label,
        }))
}

/// Refuses writing the source of `specification_id` when it is a [`SharedCopy`]: a suggestion
/// accepted or applied there would change the host's specification in a checkout of the guest.
pub(crate) fn require_not_shared_copy(
    connection: &Connection,
    specification_id: &str,
) -> Result<(), WorkbenchError> {
    match shared_copy(connection, specification_id)? {
        None => Ok(()),
        Some(copy) => Err(WorkbenchError::Conflict(format!(
            "This is a copy of {}'s shared specification, so it is read only here. Suggest the change in the shared specification instead.",
            copy.host_label
        ))),
    }
}
