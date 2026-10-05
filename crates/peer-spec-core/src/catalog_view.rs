//! Catalog presentation rules and repository membership (REQ-047.1; design §6).
//!
//! These rules used to live in the native app (`CatalogOrdering.swift`, `SpecificationArchive.swift`,
//! the sidebar selection in `RepositoryWorkspace.swift` and the `root + "/"` string checks of
//! `WorkbenchViewModel.swift`). The core now owns them, so every interface shows the same order,
//! the same archive and the same worktree subset:
//!
//! - **Ordering.** Projects sort by last update time (newest available specification), last
//!   activity or manual order; ties and unranked projects fall back to the saved manual order and
//!   then to catalog order. Specifications sort by last update, last activity or name; ties fall
//!   back to name, then relative path, then identity. Unknown dates sort last.
//! - **Archive split.** Specifications whose source is unavailable are never part of the current
//!   tree; they are returned separately, in catalog order, from the unfiltered catalog.
//! - **Worktree subset.** A project with a saved specification selection shows only the selected
//!   relative paths in the sidebar. The unselected sources stay registered and retained.
//! - **Membership.** A checkout root affects exactly the opened projects and specifications whose
//!   folder is the root or lies under it, compared component by component, so `/a/b` never
//!   contains `/a/bc`.
//!
//! Everything is computed from the published catalog snapshot and the read pool. No writer
//! section is entered, so these queries belong on the interactive lane and never wait for a scan.
//! Saved preferences stay where they are (`presentation.json`); the caller passes the sort it
//! displays.
use crate::{
    CatalogSnapshot, ProjectRow, SpecificationRow, Workbench, WorkbenchError, catalog, storage,
};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// How projects are ordered in the catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ProjectSort {
    /// Newest modification time among the project's available specifications first.
    LastUpdate,
    /// Newest committed activity among the project's available specifications first.
    LastActivity,
    /// The saved manual order; projects missing from it follow in catalog order.
    Manual,
}

/// How specifications are ordered inside a project and among standalone specifications.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SpecificationSort {
    LastUpdate,
    LastActivity,
    AlphabeticalAscending,
    AlphabeticalDescending,
}

/// The ordering the caller displays. `manual_project_order` is the saved manual order of project
/// identities; it also breaks ties of the other project sorts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CatalogSort {
    pub projects: ProjectSort,
    pub specifications: SpecificationSort,
    pub manual_project_order: Vec<String>,
}

/// Which specifications [`Workbench::catalog_view`] returns inside `projects` and
/// `standalone_specs`. The archive is always returned beside them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CatalogVisibility {
    /// What the sidebar tree shows: available specifications only, and for a project with a saved
    /// selection only its selected relative paths.
    Sidebar,
    /// Every registered specification of every project, available or not, ignoring selections.
    Complete,
}

/// The ordered, filtered and projected catalog of one published generation.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CatalogPresentation {
    /// The generation of the published catalog this view was computed from, as carried by
    /// `CatalogChanged`.
    pub catalog_generation: u64,
    /// Projects in display order. A search keeps the order of the whole catalog. Specifications
    /// are sorted and projected as `visibility` says; a project may have none left.
    pub projects: Vec<ProjectRow>,
    pub standalone_specs: Vec<SpecificationRow>,
    /// Specifications whose source is no longer available at the recorded folder, in catalog
    /// order. Independent of the query, the visibility and the selections.
    pub archived: Vec<SpecificationRow>,
}

/// The opened projects and specifications that a checkout root contains.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryMembership {
    pub project_ids: Vec<String>,
    pub specification_ids: Vec<String>,
}

impl Workbench {
    /// Orders, filters and projects the published catalog (REQ-047.1).
    ///
    /// `query` is the sidebar search: blank shows everything; otherwise a project matching by label
    /// keeps all its specifications and a project matching only through specifications keeps those
    /// (see `catalog::filter`). Matching runs against the whole catalog, selections and
    /// availability apply afterwards, and the project order is the order of the whole catalog.
    pub fn catalog_view(
        &self,
        sort: &CatalogSort,
        query: &str,
        visibility: CatalogVisibility,
    ) -> Result<CatalogPresentation, WorkbenchError> {
        let (generation, catalog) = self.catalog_with_activity()?;
        let selections = match visibility {
            CatalogVisibility::Sidebar => self
                .project_specification_selections()?
                .into_iter()
                .map(|s| (s.project_id, s.relative_paths.into_iter().collect()))
                .collect(),
            CatalogVisibility::Complete => HashMap::new(),
        };
        Ok(present(
            generation,
            &catalog,
            sort,
            query,
            &selections,
            visibility,
        ))
    }

    /// The saved manual order after dragging `project_id` to the insertion gap `destination`
    /// (0 to the number of opened projects, counted in the current manual display order).
    ///
    /// Returns the complete order to save: the opened projects in their new order followed by the
    /// saved identities of closed projects, so reopening a project keeps its place.
    pub fn moved_manual_order(
        &self,
        sort: &CatalogSort,
        project_id: &str,
        destination: usize,
    ) -> Result<Vec<String>, WorkbenchError> {
        if sort.projects != ProjectSort::Manual {
            return Err(WorkbenchError::InvalidInput(
                "Projects can be reordered only while the manual order is shown.".into(),
            ));
        }
        moved_order(
            project_order(&self.core.catalog(), sort),
            &sort.manual_project_order,
            project_id,
            destination,
        )
    }

    /// The opened projects and registered specifications (available or not) whose folder is `root`
    /// or lies under it. Folders compare by path components, never by string prefix.
    ///
    /// `root` must be an absolute path; a relative or empty root would match everything.
    pub fn repository_membership(
        &self,
        root: &str,
    ) -> Result<RepositoryMembership, WorkbenchError> {
        let root = Path::new(root);
        if !root.is_absolute() {
            return Err(WorkbenchError::InvalidInput(
                "Name the checkout root by its absolute path.".into(),
            ));
        }
        Ok(membership(&self.core.catalog(), root))
    }

    /// A copy of the published catalog and its generation, with each specification's last
    /// committed activity read through the read pool. The published snapshot itself is untouched
    /// (REQ-050.8).
    pub(crate) fn catalog_with_activity(&self) -> Result<(u64, CatalogSnapshot), WorkbenchError> {
        let published = self.core.published_catalog();
        let mut catalog = (*published.snapshot).clone();
        let activity = storage::specification_activity(&*self.core.reads()?)?;
        for row in catalog
            .projects
            .iter_mut()
            .flat_map(|p| &mut p.specifications)
            .chain(&mut catalog.standalone_specs)
        {
            row.last_activity_at = activity.get(&row.id).cloned();
        }
        Ok((published.generation, catalog))
    }
}

/// The opened projects and specifications whose folder is `root` or lies under it.
fn membership(catalog: &CatalogSnapshot, root: &Path) -> RepositoryMembership {
    RepositoryMembership {
        project_ids: catalog
            .projects
            .iter()
            .filter(|project| Path::new(&project.path).starts_with(root))
            .map(|project| project.id.clone())
            .collect(),
        specification_ids: catalog
            .projects
            .iter()
            .flat_map(|project| &project.specifications)
            .chain(&catalog.standalone_specs)
            .filter(|specification| Path::new(&specification.path).starts_with(root))
            .map(|specification| specification.id.clone())
            .collect(),
    }
}

/// Moves `project_id` within the displayed manual `order` to the insertion gap `destination`,
/// then appends the saved identities of projects that are not opened.
fn moved_order(
    mut order: Vec<String>,
    saved: &[String],
    project_id: &str,
    destination: usize,
) -> Result<Vec<String>, WorkbenchError> {
    let source = order
        .iter()
        .position(|id| id == project_id)
        .ok_or_else(|| WorkbenchError::Unavailable("The project is no longer opened.".into()))?;
    if destination > order.len() {
        return Err(WorkbenchError::InvalidInput(
            "Drop the project between opened projects.".into(),
        ));
    }
    let moved = order.remove(source);
    let index = if destination > source {
        destination - 1
    } else {
        destination
    };
    order.insert(index.min(order.len()), moved);
    let closed: Vec<String> = saved
        .iter()
        .filter(|saved| !order.contains(saved))
        .cloned()
        .collect();
    order.extend(closed);
    Ok(order)
}

/// Pure projection of `catalog` (with activity attached) for one query, order and visibility.
pub(crate) fn present(
    generation: u64,
    catalog: &CatalogSnapshot,
    sort: &CatalogSort,
    query: &str,
    selections: &HashMap<String, HashSet<String>>,
    visibility: CatalogVisibility,
) -> CatalogPresentation {
    let archived = catalog
        .projects
        .iter()
        .flat_map(|project| &project.specifications)
        .chain(&catalog.standalone_specs)
        .filter(|specification| !specification.available)
        .cloned()
        .collect();
    // A matching subset keeps the order of the whole catalog, so rank against the full ordering.
    let ranks: HashMap<String, usize> = project_order(catalog, sort)
        .into_iter()
        .enumerate()
        .map(|(rank, id)| (id, rank))
        .collect();
    let filtered;
    let source = if query.trim().is_empty() {
        catalog
    } else {
        filtered = catalog::filter(catalog, query);
        &filtered
    };
    let mut projects = source.projects.clone();
    projects.sort_by_key(|project| ranks.get(&project.id).copied().unwrap_or(usize::MAX));
    let mut standalone_specs = source.standalone_specs.clone();
    sort_specifications(&mut standalone_specs, sort.specifications);
    for project in &mut projects {
        sort_specifications(&mut project.specifications, sort.specifications);
        if visibility == CatalogVisibility::Sidebar {
            if let Some(selected) = selections.get(&project.id) {
                project
                    .specifications
                    .retain(|specification| selected.contains(&specification.relative_path));
            }
            project
                .specifications
                .retain(|specification| specification.available);
        }
    }
    if visibility == CatalogVisibility::Sidebar {
        standalone_specs.retain(|specification| specification.available);
    }
    CatalogPresentation {
        catalog_generation: generation,
        projects,
        standalone_specs,
        archived,
    }
}

/// Project identities in display order for the whole catalog.
fn project_order(catalog: &CatalogSnapshot, sort: &CatalogSort) -> Vec<String> {
    let manual: HashMap<&str, usize> = {
        let mut ranks = HashMap::new();
        for (rank, id) in sort.manual_project_order.iter().enumerate() {
            ranks.entry(id.as_str()).or_insert(rank);
        }
        ranks
    };
    let unranked = sort.manual_project_order.len();
    // Maxima are computed once, so comparisons never rescan a project's specifications.
    let newest = |project: &ProjectRow| {
        project
            .specifications
            .iter()
            .filter(|s| s.available)
            .filter_map(|s| s.modified_at)
            .max()
            .unwrap_or(i64::MIN)
    };
    let latest_activity = |project: &ProjectRow| {
        project
            .specifications
            .iter()
            .filter(|s| s.available)
            .filter_map(|s| s.last_activity_at.as_deref())
            .max()
            .unwrap_or("")
            .to_owned()
    };
    let mut keyed: Vec<_> = catalog
        .projects
        .iter()
        .enumerate()
        .map(|(position, project)| {
            let rank = manual
                .get(project.id.as_str())
                .copied()
                .unwrap_or(unranked + position);
            (newest(project), latest_activity(project), rank, &project.id)
        })
        .collect();
    keyed.sort_by(
        |(update_a, activity_a, rank_a, _), (update_b, activity_b, rank_b, _)| match sort.projects {
            ProjectSort::LastUpdate if update_a != update_b => update_b.cmp(update_a),
            ProjectSort::LastActivity if activity_a != activity_b => activity_b.cmp(activity_a),
            _ => rank_a.cmp(rank_b),
        },
    );
    keyed.into_iter().map(|(.., id)| id.clone()).collect()
}

fn sort_specifications(rows: &mut Vec<SpecificationRow>, sort: SpecificationSort) {
    // Folded titles are computed once per row, not once per comparison.
    let mut keyed: Vec<(String, SpecificationRow)> = rows
        .drain(..)
        .map(|row| (catalog::folded(&row.title), row))
        .collect();
    keyed.sort_by(|(name_a, a), (name_b, b)| compare_specifications(sort, name_a, name_b, a, b));
    rows.extend(keyed.into_iter().map(|(_, row)| row));
}

fn compare_specifications(
    sort: SpecificationSort,
    name_a: &str,
    name_b: &str,
    a: &SpecificationRow,
    b: &SpecificationRow,
) -> Ordering {
    match sort {
        SpecificationSort::LastUpdate => {
            let (x, y) = (
                a.modified_at.unwrap_or(i64::MIN),
                b.modified_at.unwrap_or(i64::MIN),
            );
            if x != y {
                return y.cmp(&x);
            }
        }
        SpecificationSort::LastActivity => {
            let (x, y) = (
                a.last_activity_at.as_deref().unwrap_or(""),
                b.last_activity_at.as_deref().unwrap_or(""),
            );
            if x != y {
                return y.cmp(x);
            }
        }
        SpecificationSort::AlphabeticalAscending | SpecificationSort::AlphabeticalDescending => {}
    }
    let by_name = natural_cmp(name_a, name_b);
    if by_name != Ordering::Equal {
        return if sort == SpecificationSort::AlphabeticalDescending {
            by_name.reverse()
        } else {
            by_name
        };
    }
    a.relative_path
        .cmp(&b.relative_path)
        .then_with(|| a.id.cmp(&b.id))
}

/// Compares case- and accent-folded names the way Finder lists them: runs of digits compare by
/// numeric value ("Spec 2" before "Spec 10"), everything else by scalar value. This approximates
/// `localizedStandardCompare`, which the native app used, without locale collation tables.
fn natural_cmp(left: &str, right: &str) -> Ordering {
    let (mut left, mut right) = (left.chars().peekable(), right.chars().peekable());
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(a), Some(b)) if a.is_ascii_digit() && b.is_ascii_digit() => {
                let (x, y) = (digits(&mut left), digits(&mut right));
                let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                let order = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(a), Some(b)) => {
                if a != b {
                    return a.cmp(&b);
                }
                left.next();
                right.next();
            }
        }
    }
}

fn digits(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut run = String::new();
    while let Some(digit) = chars.next_if(char::is_ascii_digit) {
        run.push(digit);
    }
    run
}

#[cfg(test)]
mod tests;
