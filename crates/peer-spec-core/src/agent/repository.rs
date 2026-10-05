//! Resolves and verifies live repository access. Codex, not this module, discovers instruction files.
use crate::{WorkbenchError, files};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Admission retains the repository identity and specification cwd, not a snapshot of repository code.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct RepositoryContext {
    pub root: PathBuf,
    pub working_directory: PathBuf,
    identity: String,
    working_identity: String,
}

/// The registered project locator (path, identity) of a specification, if it belongs to one.
pub(crate) type ProjectLocator = Option<(String, String)>;

impl RepositoryContext {
    /// Reads the specification's registered project locator. This is the only database input of
    /// [`Self::resolve`], so callers can read it through any connection and release that
    /// connection before the file-system work.
    pub fn registered_project(
        connection: &rusqlite::Connection,
        specification_id: &str,
    ) -> Result<ProjectLocator, WorkbenchError> {
        Ok(connection.query_row(
            "SELECT p.path,p.identity FROM specifications s LEFT JOIN projects p ON p.id=s.project_id WHERE s.id=?1",
            [specification_id],
            |row| Ok(row.get::<_, Option<String>>(0)?.zip(row.get::<_, Option<String>>(1)?)),
        )?)
    }

    /// Reads the locator through `connection` and resolves it immediately (test convenience).
    #[cfg(test)]
    pub fn resolve_registered(
        connection: &rusqlite::Connection,
        specification_id: &str,
        path: &Path,
    ) -> Result<Self, WorkbenchError> {
        Self::resolve(
            Self::registered_project(connection, specification_id)?,
            path,
        )
    }

    /// Canonicalizes the specification folder and walks its ancestors for the enclosing Git root.
    /// File-system work only: callers hold no lock or connection while it runs.
    pub fn resolve(project: ProjectLocator, path: &Path) -> Result<Self, WorkbenchError> {
        let (working_directory, working_identity) = files::canonical_directory(path)?;
        if let Some((path, identity)) = &project {
            files::open_root(Path::new(path), Some(identity))?;
            if !working_directory.starts_with(path) {
                return Err(WorkbenchError::Conflict(
                    "The specification is outside its registered project.".into(),
                ));
            }
        }
        let mut repository = None;
        for ancestor in working_directory.ancestors() {
            match std::fs::symlink_metadata(ancestor.join(".git")) {
                Ok(metadata) if metadata.is_dir() || metadata.is_file() => {
                    repository = Some(ancestor.to_path_buf());
                    break;
                }
                Ok(_) => {
                    return Err(WorkbenchError::InvalidInput(
                        "The repository's .git entry is not a regular file or directory.".into(),
                    ));
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        // Non-Git projects use their configured root; an independent folder uses itself.
        let root = repository.unwrap_or_else(|| {
            project
                .map(|(path, _)| PathBuf::from(path))
                .unwrap_or_else(|| working_directory.clone())
        });
        let (root, identity) = files::canonical_directory(&root)?;
        Ok(Self {
            root,
            working_directory,
            identity,
            working_identity,
        })
    }

    /// Refuse replaced directories before capture and again immediately before starting a provider thread.
    pub fn verify(&self) -> Result<(), WorkbenchError> {
        files::open_root(&self.root, Some(&self.identity))?;
        files::open_root(&self.working_directory, Some(&self.working_identity))?;
        if !self.working_directory.starts_with(&self.root) {
            return Err(WorkbenchError::Conflict(
                "The agent working directory is outside its repository.".into(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Workbench;

    #[test]
    fn repository_context_uses_whole_git_root_and_rejects_replaced_working_directory() {
        let base = std::env::temp_dir().join(format!("peer-repository-{}", uuid::Uuid::new_v4()));
        let spec = base.join("repo/specs/change");
        std::fs::create_dir_all(&spec).unwrap();
        // A worktree's .git file defines the same directory boundary as a .git directory.
        std::fs::write(base.join("repo/.git"), "gitdir: /unused-test-metadata\n").unwrap();
        std::fs::write(spec.join("README.md"), "# Specification\n").unwrap();
        let app = Workbench::new(base.join("state").to_str().unwrap()).unwrap();
        let id = app.open_specification(spec.to_str().unwrap()).unwrap().id;
        let context = RepositoryContext::resolve_registered(
            &app.writer().unwrap().store.connection,
            &id,
            &spec,
        )
        .unwrap();
        assert_eq!(
            context.root,
            crate::platform::canonicalize(&base.join("repo")).unwrap()
        );
        assert_eq!(
            context.working_directory,
            crate::platform::canonicalize(&spec).unwrap()
        );
        context.verify().unwrap();
        std::fs::rename(&spec, base.join("old-spec")).unwrap();
        std::fs::create_dir(&spec).unwrap();
        assert!(context.verify().is_err());
        drop(app);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[cfg_attr(not(unix), ignore = "temp folder is inside a Git repo here (T1.18)")]
    #[test]
    fn non_git_project_uses_registered_root_and_independent_folder_uses_itself() {
        let base =
            std::env::temp_dir().join(format!("peer-project-context-{}", uuid::Uuid::new_v4()));
        let spec = base.join("project/.specs/change");
        std::fs::create_dir_all(&spec).unwrap();
        std::fs::write(spec.join("README.md"), "# Specification\n").unwrap();
        let app = Workbench::new(base.join("state").to_str().unwrap()).unwrap();
        let id = app.open_specification(spec.to_str().unwrap()).unwrap().id;
        let independent = RepositoryContext::resolve_registered(
            &app.writer().unwrap().store.connection,
            &id,
            &spec,
        )
        .unwrap();
        assert_eq!(
            independent.root,
            crate::platform::canonicalize(&spec).unwrap()
        );
        app.add_project(
            base.join("project").to_str().unwrap(),
            "Project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
        let registered = RepositoryContext::resolve_registered(
            &app.writer().unwrap().store.connection,
            &id,
            &spec,
        )
        .unwrap();
        assert_eq!(
            registered.root,
            crate::platform::canonicalize(&base.join("project")).unwrap()
        );
        drop(app);
        std::fs::remove_dir_all(base).unwrap();
    }
}
