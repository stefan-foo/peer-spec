//! Catalog presentation, repository membership and file watching for the native app. Mapping only:
//! the core owns ordering, manual order, the archive split, the worktree subset, component-wise
//! membership, watch-root resolution and change coalescing (`core::catalog_view`, `core::watch`).
use crate::{ProjectRow, SpecificationRow, Workbench, WorkbenchError, run};
use peer_spec_core as core;
use peer_spec_core::Lane;

/// Legacy default registration used by the main native reader. Detached editors use explicit
/// view identities through `set_open_documents_for_view` and release only their own documents.
const NATIVE_VIEW: &str = "native";

/// How projects are ordered. Named `...Key` so it does not clash with the native app's own
/// `ProjectSort` while that still exists.
#[derive(uniffi::Enum)]
pub enum ProjectSortKey {
    LastUpdate,
    LastActivity,
    Manual,
}

/// How specifications are ordered.
#[derive(uniffi::Enum)]
pub enum SpecificationSortKey {
    LastUpdate,
    LastActivity,
    AlphabeticalAscending,
    AlphabeticalDescending,
}

/// The ordering the caller displays; `manual_project_order` is the saved manual order of project
/// identities and also breaks ties of the other project sorts.
#[derive(uniffi::Record)]
pub struct CatalogSort {
    pub projects: ProjectSortKey,
    pub specifications: SpecificationSortKey,
    pub manual_project_order: Vec<String>,
}

/// Which specifications `catalog_view` returns inside `projects` and `standalone_specs`.
#[derive(uniffi::Enum)]
pub enum CatalogVisibility {
    /// Available specifications only, limited to each project's saved selection.
    Sidebar,
    /// Every registered specification, ignoring selections.
    Complete,
}

/// The ordered, filtered and projected catalog of one published generation.
#[derive(uniffi::Record)]
pub struct CatalogPresentation {
    pub catalog_generation: u64,
    pub projects: Vec<ProjectRow>,
    pub standalone_specs: Vec<SpecificationRow>,
    /// Specifications whose source is unavailable, in catalog order.
    pub archived: Vec<SpecificationRow>,
}

/// The opened projects and specifications that a checkout root contains.
#[derive(uniffi::Record)]
pub struct RepositoryMembership {
    pub project_ids: Vec<String>,
    pub specification_ids: Vec<String>,
}

/// What a watch root belongs to.
#[derive(uniffi::Enum)]
pub enum WatchOwner {
    Project { project_id: String },
    StandaloneSpecifications,
}

/// Existing directories to watch for one owner, as absolute paths.
#[derive(uniffi::Record)]
pub struct WatchRoot {
    pub owner: WatchOwner,
    pub paths: Vec<String>,
}

/// The directories to watch for one published catalog generation.
#[derive(uniffi::Record)]
pub struct WatchRoots {
    pub catalog_generation: u64,
    pub roots: Vec<WatchRoot>,
}

/// A document the app displays, with the revision it displays.
#[derive(uniffi::Record)]
pub struct OpenDocument {
    pub specification_id: String,
    pub relative_path: String,
    pub revision: String,
}

impl From<CatalogSort> for core::CatalogSort {
    fn from(v: CatalogSort) -> Self {
        Self {
            projects: match v.projects {
                ProjectSortKey::LastUpdate => core::ProjectSort::LastUpdate,
                ProjectSortKey::LastActivity => core::ProjectSort::LastActivity,
                ProjectSortKey::Manual => core::ProjectSort::Manual,
            },
            specifications: match v.specifications {
                SpecificationSortKey::LastUpdate => core::SpecificationSort::LastUpdate,
                SpecificationSortKey::LastActivity => core::SpecificationSort::LastActivity,
                SpecificationSortKey::AlphabeticalAscending => {
                    core::SpecificationSort::AlphabeticalAscending
                }
                SpecificationSortKey::AlphabeticalDescending => {
                    core::SpecificationSort::AlphabeticalDescending
                }
            },
            manual_project_order: v.manual_project_order,
        }
    }
}

impl From<CatalogVisibility> for core::CatalogVisibility {
    fn from(v: CatalogVisibility) -> Self {
        match v {
            CatalogVisibility::Sidebar => Self::Sidebar,
            CatalogVisibility::Complete => Self::Complete,
        }
    }
}

impl From<core::CatalogPresentation> for CatalogPresentation {
    fn from(v: core::CatalogPresentation) -> Self {
        Self {
            catalog_generation: v.catalog_generation,
            projects: v.projects.into_iter().map(Into::into).collect(),
            standalone_specs: v.standalone_specs.into_iter().map(Into::into).collect(),
            archived: v.archived.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<core::RepositoryMembership> for RepositoryMembership {
    fn from(v: core::RepositoryMembership) -> Self {
        Self {
            project_ids: v.project_ids,
            specification_ids: v.specification_ids,
        }
    }
}

impl From<core::WatchOwner> for WatchOwner {
    fn from(v: core::WatchOwner) -> Self {
        match v {
            core::WatchOwner::Project { project_id } => Self::Project { project_id },
            core::WatchOwner::StandaloneSpecifications => Self::StandaloneSpecifications,
        }
    }
}

impl From<core::WatchRoots> for WatchRoots {
    fn from(v: core::WatchRoots) -> Self {
        Self {
            catalog_generation: v.catalog_generation,
            roots: v
                .roots
                .into_iter()
                .map(|root| WatchRoot {
                    owner: root.owner.into(),
                    paths: root.paths,
                })
                .collect(),
        }
    }
}

impl From<OpenDocument> for core::OpenDocument {
    fn from(v: OpenDocument) -> Self {
        Self {
            specification_id: v.specification_id,
            relative_path: v.relative_path,
            revision: v.revision,
        }
    }
}

#[uniffi::export]
impl Workbench {
    /// The catalog ordered by `sort`, searched by `query` (blank for none) and projected by
    /// `visibility`, with the archive of unavailable specifications beside it.
    pub async fn catalog_view(
        &self,
        sort: CatalogSort,
        query: String,
        visibility: CatalogVisibility,
    ) -> Result<CatalogPresentation, WorkbenchError> {
        let inner = self.inner.clone();
        let sort = core::CatalogSort::from(sort);
        let visibility = core::CatalogVisibility::from(visibility);
        Ok(run(Lane::Interactive, move |_| {
            inner.catalog_view(&sort, &query, visibility)
        })
        .await?
        .into())
    }

    /// The complete manual order to save after dragging `project_id` to the insertion gap
    /// `destination` among the opened projects.
    pub async fn moved_manual_order(
        &self,
        sort: CatalogSort,
        project_id: String,
        destination: u64,
    ) -> Result<Vec<String>, WorkbenchError> {
        let inner = self.inner.clone();
        let sort = core::CatalogSort::from(sort);
        run(Lane::Interactive, move |_| {
            let destination = usize::try_from(destination).map_err(|_| {
                core::WorkbenchError::InvalidInput(
                    "Drop the project between opened projects.".into(),
                )
            })?;
            inner.moved_manual_order(&sort, &project_id, destination)
        })
        .await
    }

    /// The opened projects and specifications whose folder is `root` (an absolute path) or lies
    /// under it, compared by path components.
    pub async fn repository_membership(
        &self,
        root: String,
    ) -> Result<RepositoryMembership, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.repository_membership(&root)
        })
        .await?
        .into())
    }

    /// Starts the core-owned file-event source. The core updates its roots as the catalog changes
    /// and stops the source before releasing storage; repeated calls are harmless.
    pub async fn start_file_events(&self) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::External, move |_| inner.start_file_events()).await
    }

    /// Reports changed absolute paths from the app's own file-event source. Records them and arms
    /// the core timer without scanning or waiting, so it is safe in an event callback; the refresh
    /// follows as `CatalogChanged` and `DocumentChanged` notices.
    pub fn note_file_events(&self, paths: Vec<String>) -> Result<(), WorkbenchError> {
        Ok(self.inner.note_file_events(&paths)?)
    }

    /// The directories the app's file-event source should watch for the opened projects and
    /// standalone specifications. Resolve again when `CatalogChanged` carries a newer generation.
    pub async fn watch_roots(&self) -> Result<WatchRoots, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| Ok(inner.watch_roots()))
            .await?
            .into())
    }

    /// Replaces the documents the app displays, so the core announces a change of their saved
    /// bytes (`DocumentChanged`) after a refresh.
    pub fn set_open_documents(&self, documents: Vec<OpenDocument>) -> Result<(), WorkbenchError> {
        Ok(self.inner.set_open_documents_for_view(
            NATIVE_VIEW,
            documents.into_iter().map(Into::into).collect(),
        )?)
    }

    /// Replaces one native view's saved source registrations. An empty list releases only that
    /// view; reader and other discussion windows retain their independent registrations.
    pub fn set_open_documents_for_view(
        &self,
        view_id: String,
        documents: Vec<OpenDocument>,
    ) -> Result<(), WorkbenchError> {
        Ok(self.inner.set_open_documents_for_view(
            &view_id,
            documents.into_iter().map(Into::into).collect(),
        )?)
    }
}
