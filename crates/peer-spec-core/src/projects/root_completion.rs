//! Explicit location completion inspects one directory through the project's verified file authority.
use crate::platform::OpenRefusal;
use crate::{Cancellation, Workbench, WorkbenchError, files, project};
use std::path::{Component, Path};

impl Workbench {
    /// Returns sorted project-relative directory matches, with a trailing slash for further completion.
    /// Empty input lists the project root. Only the typed parent is enumerated, with existing entry
    /// limits and cancellation; links, excluded folders and files are never suggested. This neither
    /// saves discovery roots nor creates folders. Invalid paths, stale identities and I/O errors fail.
    pub fn complete_project_location(
        &self,
        project_id: &str,
        prefix: &str,
        cancellation: &Cancellation,
    ) -> Result<Vec<String>, WorkbenchError> {
        cancellation.check()?;
        let (parent, fragment) = prefix
            .rsplit_once('/')
            .map_or(("", prefix), |(p, f)| (&prefix[..p.len() + 1], f));
        if prefix.starts_with('/') || prefix.contains('\0') || fragment == ".." {
            return Err(WorkbenchError::InvalidInput(
                "Complete a relative location inside the project.".into(),
            ));
        }
        if !parent.is_empty() {
            let path = files::relative_path(parent)?;
            if path.components().any(|component| {
                matches!(component, Component::Normal(name) if name.to_str().is_some_and(files::skipped))
            }) {
                return Err(WorkbenchError::InvalidInput(
                    "This folder is excluded from specification discovery.".into(),
                ));
            }
        }
        let observed = project(&self.core.catalog(), project_id)?;
        let expected = crate::storage::project_identity(&*self.core.reads()?, project_id)?;
        let root = files::open_root(Path::new(&observed.path), Some(&expected))?;
        let directory = files::open_relative(&root, Path::new(parent), true)?;
        let mut matches = Vec::new();
        for name in files::names_with_cancellation(&directory, cancellation)? {
            cancellation.check()?;
            if !name.starts_with(fragment) || files::skipped(&name) {
                continue;
            }
            match files::open_child(&directory, &name, true) {
                Ok(_) => matches.push(format!("{parent}{name}/")),
                Err(error)
                    if matches!(
                        crate::platform::open_refusal(&error),
                        Some(
                            OpenRefusal::Link | OpenRefusal::NotFound | OpenRefusal::NotADirectory
                        )
                    ) => {}
                Err(error) => return Err(error.into()),
            }
        }
        cancellation.check()?;
        files::open_root(Path::new(&observed.path), Some(&expected))?;
        let current = project(&self.core.catalog(), project_id)?;
        if current.catalog_generation != observed.catalog_generation
            || current.path != observed.path
        {
            return Err(WorkbenchError::Conflict(
                "The project changed while completing its location. Try again.".into(),
            ));
        }
        Ok(matches)
    }
}
