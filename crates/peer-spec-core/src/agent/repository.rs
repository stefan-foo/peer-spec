//! Resolves and verifies live repository access, and reads the repository's instruction files for
//! turns that run in a workspace outside it (SPEC-016 REQ-105.5).
use crate::cancellation::Cancellation;
use crate::spec_path::SpecPath;
use crate::{WorkbenchError, files};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The instruction files an agent reads in each folder of a repository (REQ-105.5).
const INSTRUCTION_FILES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];
/// Every file name a local agent may load from its working folder as its own instructions:
/// [`INSTRUCTION_FILES`] and their local overrides.
const AGENT_INSTRUCTION_NAMES: [&str; 4] = [
    "AGENTS.md",
    "AGENTS.override.md",
    "CLAUDE.md",
    "CLAUDE.local.md",
];
/// Folders whose files local agents load as configuration, skills, commands or subagents.
const AGENT_CONFIGURATION_FOLDERS: [&str; 4] = [".agents", ".claude", ".codex", ".opencode"];

/// Whether `path` is a file a local agent running in the folder would treat as trusted
/// instructions or configuration rather than as specification content: an instruction file in
/// any folder, or anything inside an agent configuration folder. Names compare ignoring case,
/// as Windows and macOS resolve them.
pub(crate) fn is_agent_instruction_path(path: &SpecPath) -> bool {
    let matches = |name: &str, names: &[&str]| names.iter().any(|n| n.eq_ignore_ascii_case(name));
    matches(path.file_name(), &AGENT_INSTRUCTION_NAMES)
        || path
            .names()
            .any(|name| matches(name, &AGENT_CONFIGURATION_FOLDERS))
}
/// Most bytes of repository instructions one turn includes (Codex's own default for project
/// instructions is 32 KiB).
const INSTRUCTION_LIMIT: u64 = 64 * 1024;

/// The repository's instruction files as one turn reads them ([`RepositoryContext::instructions`]).
pub(crate) struct RepositoryInstructions {
    /// Every file's text under its heading, and a note for each file left out; empty when there
    /// is none.
    pub text: String,
    /// The repository-relative names of the files whose text is included, root first.
    pub files: Vec<String>,
}

/// Admission retains the repository identity and specification cwd, not a snapshot of repository code.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct RepositoryContext {
    pub root: PathBuf,
    pub working_directory: PathBuf,
    identity: String,
    working_identity: String,
}

/// Where a specification's agents read code: the registered project locator (path, identity) of
/// the specification, if it belongs to one, and for a joined shared specification the guest's own
/// checkout linked to it (canonical repository root, identity; SPEC-009 D16).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProjectLocator {
    project: Option<(String, String)>,
    /// Whether the project is the folder of a joined shared specification (`replica_bindings`).
    /// Such a folder lies in Peer Spec's data directory and is its own root.
    replica_project: bool,
    linked_checkout: Option<(String, String)>,
}

impl RepositoryContext {
    /// Reads the specification's registered project locator. This is the only database input of
    /// [`Self::resolve`], so callers can read it through any connection and release that
    /// connection before the file-system work.
    pub fn registered_project(
        connection: &rusqlite::Connection,
        specification_id: &str,
    ) -> Result<ProjectLocator, WorkbenchError> {
        Ok(connection.query_row(
            "SELECT p.path,p.identity,c.path,c.identity,
                    EXISTS(SELECT 1 FROM replica_bindings b WHERE b.project_id=p.id)
             FROM specifications s
             LEFT JOIN projects p ON p.id=s.project_id
             LEFT JOIN replica_checkouts c ON c.specification_id=s.id WHERE s.id=?1",
            [specification_id],
            |row| {
                Ok(ProjectLocator {
                    project: row
                        .get::<_, Option<String>>(0)?
                        .zip(row.get::<_, Option<String>>(1)?),
                    replica_project: row.get(4)?,
                    linked_checkout: row
                        .get::<_, Option<String>>(2)?
                        .zip(row.get::<_, Option<String>>(3)?),
                })
            },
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
    /// A joined shared specification without a linked checkout uses its replica project folder as
    /// the root and never searches above it: the folder lies in Peer Spec's data directory, so a
    /// `.git` above it (a home folder, for example) is not its repository. A joined shared specification with a linked checkout reads that checkout instead, opened by
    /// its recorded identity, as its root and working directory (D16); its specification files
    /// still come from the replica folder through the capture.
    /// File-system work only: callers hold no lock or connection while it runs.
    pub fn resolve(locator: ProjectLocator, path: &Path) -> Result<Self, WorkbenchError> {
        let (working_directory, working_identity) = files::canonical_directory(path)?;
        if let Some((path, identity)) = &locator.project {
            files::open_root(Path::new(path), Some(identity))?;
            if !working_directory.starts_with(path) {
                return Err(WorkbenchError::Conflict(
                    "The specification is outside its registered project.".into(),
                ));
            }
        }
        if let Some((checkout, identity)) = &locator.linked_checkout {
            return Self::resolve_project(Path::new(checkout), identity, false);
        }
        // Non-Git projects use their configured root; an independent folder uses itself.
        let configured = locator.project.map(|(path, _)| PathBuf::from(path));
        let root = match configured {
            Some(project) if locator.replica_project => project,
            configured => git_root(&working_directory)?
                .unwrap_or_else(|| configured.unwrap_or_else(|| working_directory.clone())),
        };
        let (root, identity) = files::canonical_directory(&root)?;
        Ok(Self {
            root,
            working_directory,
            identity,
            working_identity,
        })
    }

    /// The context of a project discussion's run (SPEC-014 DD-04): opens the project folder by
    /// its registered identity, and uses the Git root above it (the same `.git` rule as
    /// [`Self::resolve`]) or else the project folder as both root and working directory. A
    /// `replica` project (a joined shared specification's folder) never searches above itself.
    /// File-system work only: callers hold no lock or connection while it runs.
    pub fn resolve_project(
        path: &Path,
        identity: &str,
        replica: bool,
    ) -> Result<Self, WorkbenchError> {
        files::open_root(path, Some(identity))?;
        let (project, _) = files::canonical_directory(path)?;
        let root = if replica {
            project
        } else {
            git_root(&project)?.unwrap_or(project)
        };
        let (root, identity) = files::canonical_directory(&root)?;
        Ok(Self {
            working_directory: root.clone(),
            working_identity: identity.clone(),
            root,
            identity,
        })
    }

    /// Resolves the live repository of a discussion owner: the specification's context, or the
    /// project's (from its registered path and identity). Reads rows through the read pool and the
    /// published catalog, then does the file-system work with no lock or connection held.
    pub(crate) fn resolve_owner(
        core: &crate::CoreState,
        owner: &crate::conversations::DiscussionOwner,
    ) -> Result<Self, WorkbenchError> {
        match owner {
            crate::conversations::DiscussionOwner::Specification { specification_id } => {
                let (identity, project) = {
                    let reads = core.reads()?;
                    (
                        crate::storage::spec_identity(&reads, specification_id)?,
                        Self::registered_project(&reads, specification_id)?,
                    )
                };
                let path = crate::specification(&core.catalog(), specification_id)?.path;
                files::open_root(Path::new(&path), Some(&identity))?;
                Self::resolve(project, Path::new(&path))
            }
            crate::conversations::DiscussionOwner::Project { project_id } => {
                let (path, identity, replica) = project_locator(&*core.reads()?, project_id)?;
                Self::resolve_project(Path::new(&path), &identity, replica)
            }
        }
    }

    /// The repository's instruction files as instruction text for a turn whose working directory
    /// is the context's workspace, outside the repository (SPEC-016 REQ-105.5, D12): Codex then
    /// loads only the workspace's own `AGENTS.md` (checked with the installed Codex, T6), so the
    /// `AGENTS.md` and `CLAUDE.md` of each folder from the repository root down to the
    /// specification's parent folder are supplied here, root first. The specification folder's
    /// own files are in the workspace copy; when the working directory is the repository root
    /// (a specification that is the whole repository, or a linked checkout), the root's files are
    /// included. Files are read as they are now, opened below the repository root by its recorded
    /// identity one name at a time without following links, at most [`INSTRUCTION_LIMIT`] bytes in
    /// total; a link, a file that is not ordinary or one beyond the limit is named as left out. A
    /// file inside a `denied_reads` location of the containment policy is never read or named.
    pub(crate) fn instructions(
        &self,
        denied_reads: &[PathBuf],
    ) -> Result<RepositoryInstructions, WorkbenchError> {
        self.read_instructions(&self.working_directory, false, denied_reads)
    }

    /// Root-to-project instructions for direct project turns, including the selected folder.
    /// Capturing them does not grant the provider access to an enclosing writable directory.
    pub(crate) fn project_instructions(
        &self,
        project: &Path,
        denied_reads: &[PathBuf],
    ) -> Result<RepositoryInstructions, WorkbenchError> {
        self.read_instructions(project, true, denied_reads)
    }

    fn read_instructions(
        &self,
        directory: &Path,
        include_directory: bool,
        denied_reads: &[PathBuf],
    ) -> Result<RepositoryInstructions, WorkbenchError> {
        let relative = directory.strip_prefix(&self.root).map_err(|_| {
            WorkbenchError::Conflict(
                "The agent working directory is outside its repository.".into(),
            )
        })?;
        let root = files::open_root(&self.root, Some(&self.identity))?;
        let mut folders: Vec<Vec<String>> = vec![Vec::new()];
        let mut components: Vec<_> = relative.components().collect();
        if !include_directory {
            components.pop();
        }
        for component in components {
            let mut next = folders[folders.len() - 1].clone();
            next.push(component.as_os_str().to_string_lossy().into_owned());
            folders.push(next);
        }
        let cancellation = Cancellation::new();
        let mut sections = Vec::new();
        let mut included = Vec::new();
        let mut total = 0_u64;
        for folder in folders {
            for name in INSTRUCTION_FILES {
                let shown = folder
                    .iter()
                    .map(String::as_str)
                    .chain([name])
                    .collect::<Vec<_>>()
                    .join("/");
                let path = self.root.join(&shown);
                if denied_reads.iter().any(|denied| path.starts_with(denied)) {
                    continue;
                }
                // A folder name that cannot be addressed one name at a time holds no file here.
                let Ok(relative) = SpecPath::parse(&shown) else {
                    continue;
                };
                match files::read_verified_with_cancellation(
                    &root,
                    &relative,
                    INSTRUCTION_LIMIT - total,
                    &cancellation,
                ) {
                    Ok(bytes) => {
                        total += bytes.len() as u64;
                        let access = if include_directory { "" } else { " (read-only)" };
                        sections.push(format!(
                            "Repository instructions from {shown}{access}:\n{}",
                            String::from_utf8_lossy(&bytes)
                        ));
                        included.push(shown);
                    }
                    Err(WorkbenchError::NotFound(_)) => {}
                    Err(_) => sections.push(format!(
                        "Repository instructions from {shown} were left out: they are not an ordinary file below the repository or exceed the {} KiB limit for repository instructions.",
                        INSTRUCTION_LIMIT / 1024
                    )),
                }
            }
        }
        Ok(RepositoryInstructions {
            text: sections.join("\n\n"),
            files: included,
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

/// The registered path and identity of an opened project and whether it is a joined shared
/// specification's replica folder, read through `connection`; a removed or unknown project is
/// refused as its discussions are.
pub(crate) fn project_locator(
    connection: &rusqlite::Connection,
    project_id: &str,
) -> Result<(String, String, bool), WorkbenchError> {
    crate::conversations::DiscussionOwner::project(project_id).require_available(connection)?;
    Ok(connection.query_row(
        "SELECT path,identity,EXISTS(SELECT 1 FROM replica_bindings WHERE project_id=projects.id)
         FROM projects WHERE id=?1",
        [project_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?)
}

/// The nearest ancestor of `directory` (itself included) holding a Git repository marker: a
/// `.git` directory with a `HEAD` file, or a `.git` file naming its `gitdir:` (a worktree or
/// submodule). Any other regular `.git` entry (an empty folder, a stray file) is no marker and
/// the search continues above it; an irregular entry (a link, for example) is refused.
fn git_root(directory: &Path) -> Result<Option<PathBuf>, WorkbenchError> {
    for ancestor in directory.ancestors() {
        let marker = ancestor.join(".git");
        match std::fs::symlink_metadata(&marker) {
            Ok(metadata) if metadata.is_dir() => {
                if marker.join("HEAD").is_file() {
                    return Ok(Some(ancestor.to_path_buf()));
                }
            }
            Ok(metadata) if metadata.is_file() => {
                if std::fs::read(&marker)?.starts_with(b"gitdir:") {
                    return Ok(Some(ancestor.to_path_buf()));
                }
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
    Ok(None)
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

    /// SPEC-016 REQ-105.5: the instruction files from the repository root down to the
    /// specification's parent folder are supplied root first; the specification folder's own file
    /// (in the workspace copy) is not, and a file beyond the limit is named as left out.
    #[test]
    fn instruction_files_above_the_specification_are_supplied_root_first() {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-instructions-{}", uuid::Uuid::new_v4()));
        let spec = base.join("repo/specs/change");
        std::fs::create_dir_all(&spec).unwrap();
        std::fs::write(base.join("repo/.git"), "gitdir: /unused-test-metadata\n").unwrap();
        std::fs::write(base.join("repo/AGENTS.md"), "Root rules.").unwrap();
        std::fs::write(base.join("repo/specs/CLAUDE.md"), "Specification rules.").unwrap();
        std::fs::write(spec.join("AGENTS.md"), "Copied with the specification.").unwrap();
        let context = RepositoryContext::resolve(
            ProjectLocator {
                project: None,
                replica_project: false,
                linked_checkout: None,
            },
            &spec,
        )
        .unwrap();
        let instructions = context.instructions(&[]).unwrap();
        assert_eq!(instructions.files, ["AGENTS.md", "specs/CLAUDE.md"]);
        assert_eq!(
            instructions.text,
            "Repository instructions from AGENTS.md (read-only):\nRoot rules.\n\n\
             Repository instructions from specs/CLAUDE.md (read-only):\nSpecification rules."
        );
        std::fs::write(
            base.join("repo/specs/CLAUDE.md"),
            "x".repeat(INSTRUCTION_LIMIT as usize),
        )
        .unwrap();
        let instructions = context.instructions(&[]).unwrap();
        assert_eq!(instructions.files, ["AGENTS.md"]);
        let text = instructions.text;
        assert!(text.contains("Root rules."));
        assert!(
            text.contains("from specs/CLAUDE.md were left out"),
            "{text}"
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    /// Review finding (T6): an instruction file that is a link is not followed out of the
    /// repository, and one inside a denied location is neither read nor named.
    #[test]
    fn instruction_files_are_not_followed_through_links_or_read_when_denied() {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-instructions-{}", uuid::Uuid::new_v4()));
        let spec = base.join("repo/specs/change");
        std::fs::create_dir_all(&spec).unwrap();
        std::fs::write(base.join("repo/.git"), "gitdir: /unused-test-metadata\n").unwrap();
        std::fs::write(base.join("secret.md"), "Outside the repository.").unwrap();
        crate::platform::symlink(base.join("secret.md"), base.join("repo/AGENTS.md")).unwrap();
        std::fs::write(base.join("repo/specs/CLAUDE.md"), "Denied rules.").unwrap();
        let context = RepositoryContext::resolve(
            ProjectLocator {
                project: None,
                replica_project: false,
                linked_checkout: None,
            },
            &spec,
        )
        .unwrap();
        let text = context
            .instructions(&[context.root.join("specs")])
            .unwrap()
            .text;
        assert!(!text.contains("Outside the repository."), "{text}");
        assert!(text.contains("from AGENTS.md were left out"), "{text}");
        assert!(!text.contains("CLAUDE.md"), "{text}");
        std::fs::remove_dir_all(base).unwrap();
    }

    /// A `.git` that is not a repository (an empty folder, a stray file) is no marker: the search
    /// continues above it and finds the real repository, else none.
    #[test]
    fn only_a_real_git_marker_makes_a_repository_root() {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-git-marker-{}", uuid::Uuid::new_v4()));
        let nested = base.join("repo/a/b");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir(base.join("repo/a/.git")).unwrap();
        std::fs::write(base.join("repo/a/b/.git"), "not a gitdir file\n").unwrap();
        assert_eq!(git_root(&nested).unwrap(), None);
        std::fs::write(base.join("repo/.git"), "gitdir: /unused-test-metadata\n").unwrap();
        assert_eq!(git_root(&nested).unwrap(), Some(base.join("repo")));
        std::fs::write(base.join("repo/a/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        assert_eq!(git_root(&nested).unwrap(), Some(base.join("repo/a")));
        std::fs::remove_dir_all(base).unwrap();
    }

    /// SPEC-014 DD-04: a project discussion's run starts in the Git root above the project
    /// folder, else in the project folder; a replaced project folder is refused by identity.
    #[test]
    fn project_context_uses_the_git_root_above_else_the_project_folder() {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-project-root-{}", uuid::Uuid::new_v4()));
        let nested = base.join("repo/apps/web");
        let plain = base.join("plain");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(base.join("repo/.git"), "gitdir: /unused-test-metadata\n").unwrap();
        for (project, expected) in [(&nested, base.join("repo")), (&plain, plain.clone())] {
            let (path, identity) = files::canonical_directory(project).unwrap();
            let context = RepositoryContext::resolve_project(&path, &identity, false).unwrap();
            let expected = crate::platform::canonicalize(&expected).unwrap();
            assert_eq!(context.root, expected);
            assert_eq!(context.working_directory, expected);
            context.verify().unwrap();
        }
        let (path, identity) = files::canonical_directory(&plain).unwrap();
        std::fs::rename(&plain, base.join("old-plain")).unwrap();
        std::fs::create_dir(&plain).unwrap();
        assert!(RepositoryContext::resolve_project(&path, &identity, false).is_err());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn non_git_project_uses_registered_root_and_independent_folder_uses_itself() {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-project-context-{}", uuid::Uuid::new_v4()));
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
    #[test]
    fn direct_project_instructions_include_ancestors_and_selected_folder_with_denied_reads_kept() {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("project-instructions-{}", uuid::Uuid::new_v4()));
        let project = base.join("repo/apps/selected");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir(base.join("repo/.git")).unwrap();
        std::fs::write(base.join("repo/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(base.join("repo/AGENTS.md"), "Repository rules").unwrap();
        std::fs::write(base.join("repo/apps/CLAUDE.md"), "Ancestor rules").unwrap();
        std::fs::write(project.join("AGENTS.md"), "Selected project rules").unwrap();
        let (project, identity) = files::canonical_directory(&project).unwrap();
        let repository = RepositoryContext::resolve_project(&project, &identity, false).unwrap();
        let instructions = repository.project_instructions(&project, &[]).unwrap();
        assert_eq!(
            instructions.files,
            ["AGENTS.md", "apps/CLAUDE.md", "apps/selected/AGENTS.md"]
        );
        assert!(instructions.text.contains("Selected project rules"));
        let denied = repository
            .project_instructions(&project, &[repository.root.join("apps/CLAUDE.md")])
            .unwrap();
        assert_eq!(denied.files, ["AGENTS.md", "apps/selected/AGENTS.md"]);
        assert!(!denied.text.contains("Ancestor rules"));
        std::fs::remove_dir_all(base).unwrap();
    }
}
