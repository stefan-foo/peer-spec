//! Canonical file authority shared by ACP, OpenCode server permissions and Claude project hooks.
use crate::agent::{Access, capture::SessionPlace, policy::ContainmentPolicy, unavailable};
use crate::{WorkbenchError, platform};
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

/// What file tools may do in one turn. Full access permits any valid path. Otherwise reads and
/// writes to denied paths are refused, writes inside the granted folders are allowed, writes
/// inside other protected folders are refused, and other writes ask the person. Resolving paths
/// first keeps a symlink from bypassing restricted access. An approved shell command is outside
/// this authority and carries an explicit unsandboxed warning.
#[derive(Clone)]
pub(in crate::agent) struct FileAuthority {
    writes: Vec<PathBuf>,
    protected: Vec<PathBuf>,
    denied: Vec<PathBuf>,
    access: Access,
}

/// What a file request may do under a [`FileAuthority`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agent) enum FileDecision {
    Allow,
    /// A write outside the turn's folders that is not protected: the person decides.
    Ask,
    Deny,
}

impl FileAuthority {
    /// The authority of a turn frozen with `access`. The supplied roots restrict turns without
    /// Full access.
    pub(in crate::agent) fn new(
        writes: Vec<PathBuf>,
        protected: Vec<PathBuf>,
        policy: &ContainmentPolicy,
        access: Access,
    ) -> Self {
        Self {
            writes,
            protected,
            denied: policy.denied_reads.clone(),
            access,
        }
    }

    /// The authority of a session in `place` with PeerSpec's `data_directory`: writes inside the
    /// private copy, selected project, `new-specification` folder and scratch; protected are
    /// the canonical repository (except for a project turn, which edits its project directly),
    /// the data folder and a side chat's parent workspace.
    pub(in crate::agent) fn for_place(
        place: &SessionPlace<'_>,
        data_directory: &Path,
        policy: &ContainmentPolicy,
    ) -> Self {
        Self::new(
            place
                .workspace
                .into_iter()
                .chain(place.project_directory)
                .chain(place.new_specification)
                .chain([place.scratch])
                .map(Path::to_path_buf)
                .collect(),
            place
                .project_directory
                .is_none()
                .then_some(place.repository.root.as_path())
                .into_iter()
                .chain([data_directory])
                .chain(place.parent_workspace)
                .map(Path::to_path_buf)
                .collect(),
            policy,
            place.access,
        )
    }

    /// Checks every reported file, including rename destinations: the strictest decision of
    /// them. Missing or malformed paths deny the operation; a new file is checked through its
    /// nearest existing ancestor.
    pub(in crate::agent) fn decide(&self, call: &Value, write: bool) -> FileDecision {
        let Some(locations) = call["locations"]
            .as_array()
            .filter(|paths| !paths.is_empty())
        else {
            return FileDecision::Deny;
        };
        let mut decision = FileDecision::Allow;
        for location in locations {
            match location["path"].as_str().map_or(FileDecision::Deny, |p| {
                self.decide_path(Path::new(p), write)
            }) {
                FileDecision::Deny => return FileDecision::Deny,
                FileDecision::Ask => decision = FileDecision::Ask,
                FileDecision::Allow => {}
            }
        }
        decision
    }

    /// Whether [`Self::decide`] allows `call` without asking.
    pub(in crate::agent) fn allows(&self, call: &Value, write: bool) -> bool {
        self.decide(call, write) == FileDecision::Allow
    }

    /// Whether a tool may enter `folder` (OpenCode 2.x's `external_directory` request). A valid
    /// folder is allowed under Full access; otherwise it must be outside the denied paths. A
    /// denied descendant is checked by its own file request.
    pub(in crate::agent) fn allows_folder(&self, folder: &Path) -> bool {
        resolve_path(folder)
            .is_ok_and(|folder| self.access.is_full() || !self.is_denied(&folder, false))
    }

    /// A read is allowed unless denied; a read of a folder's whole contents is refused when the
    /// folder holds a denied path too.
    fn decide_path(&self, path: &Path, write: bool) -> FileDecision {
        let Ok(path) = resolve_path(path) else {
            return FileDecision::Deny;
        };
        if self.access.is_full() {
            return FileDecision::Allow;
        }
        if (write && self.access.reads_only()) || self.is_denied(&path, !write) {
            return FileDecision::Deny;
        }
        if !write || within_any(&path, &self.writes) {
            return FileDecision::Allow;
        }
        if within_any(&path, &self.protected) {
            FileDecision::Deny
        } else {
            FileDecision::Ask
        }
    }

    /// `contents`: the path's whole contents are read, so a folder holding a denied path counts.
    fn is_denied(&self, path: &Path, contents: bool) -> bool {
        self.denied.iter().any(|denied| {
            let Ok(denied) = resolve_path(denied) else {
                return true;
            };
            within_denied(path, &denied)
                || (contents && path.is_dir() && within_denied(&denied, path))
        })
    }
}

/// Whether the canonical `path` lies inside one of `roots`.
fn within_any(path: &Path, roots: &[PathBuf]) -> bool {
    roots
        .iter()
        .any(|root| resolve_path(root).is_ok_and(|root| path.starts_with(&root)))
}

/// Case folding is conservative on case-sensitive hosts too: denying an additional spelling is
/// preferable to granting an alias to a protected path on case-insensitive macOS/Windows volumes.
fn within_denied(path: &Path, root: &Path) -> bool {
    let path = path.to_string_lossy().replace('\\', "/").to_lowercase();
    let root = root
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase();
    path == root
        || path
            .strip_prefix(&root)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

pub(in crate::agent) fn resolve_path(path: &Path) -> Result<PathBuf, WorkbenchError> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err(unavailable(
            "The agent requested a non-canonical file path.",
        ));
    }
    let mut ancestor = path;
    let mut tail = Vec::new();
    loop {
        match platform::canonicalize(ancestor) {
            Ok(mut resolved) => {
                for part in tail.iter().rev() {
                    resolved.push(part);
                }
                return Ok(resolved);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                // A dangling symlink is not a new file or folder.
                if std::fs::symlink_metadata(ancestor).is_ok() {
                    return Err(error.into());
                }
                tail.push(
                    ancestor
                        .file_name()
                        .ok_or_else(|| unavailable("The agent requested an invalid file path."))?,
                );
                ancestor = ancestor
                    .parent()
                    .ok_or_else(|| unavailable("The agent requested an invalid file path."))?;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn file_authority_rejects_repository_writes_credentials_and_symlink_escapes() {
        let root =
            std::env::temp_dir().join(format!("peer-acp-authority-{}", uuid::Uuid::new_v4()));
        let workspace = root.join("workspace");
        let repository = root.join("repository");
        let secret = repository.join("secret");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(&secret).unwrap();
        std::fs::write(secret.join("key"), "secret").unwrap();
        let policy = ContainmentPolicy {
            denied_reads: vec![secret.clone()],
        };
        let authority = |access| {
            FileAuthority::new(
                vec![workspace.clone()],
                vec![repository.clone()],
                &policy,
                access,
            )
        };
        let review = authority(Access::ASK);
        let call = |p: &Path| json!({"locations":[{"path":p}]});
        let elsewhere = root.parent().unwrap().join("elsewhere");
        assert!(review.allows(&call(&workspace.join("new/f.md")), true));
        assert_eq!(
            review.decide(&call(&repository.join("f.md")), true),
            FileDecision::Deny
        );
        assert!(!review.allows(&call(&secret.join("key")), false));
        assert!(!review.allows(&json!({}), true));
        assert!(!review.allows(&call(&workspace.join("../repository/f.md")), true));
        // Reads go anywhere but the denied paths; a folder holding one is refused as a whole.
        assert!(review.allows(&call(&elsewhere.join("f.md")), false));
        assert!(review.allows(&call(&repository.join("f.md")), false));
        assert!(!review.allows(&call(&repository), false));
        assert!(!review.allows(&call(&secret), false));
        // Only OpenCode 2.x, whose every file use asks again, may enter such a folder; the
        // denied path itself stays refused.
        assert!(review.allows_folder(&repository));
        assert!(review.allows_folder(&elsewhere));
        assert!(!review.allows_folder(&secret));
        // A write outside asks the person; one asking path makes a batch ask.
        assert_eq!(
            review.decide(&call(&elsewhere.join("f.md")), true),
            FileDecision::Ask
        );
        assert_eq!(
            review.decide(
                &json!({"locations":[{"path":workspace.join("a.md")},{"path":elsewhere.join("b.md")}]}),
                true
            ),
            FileDecision::Ask
        );
        let full = authority(Access::FULL);
        assert!(full.allows(&call(&elsewhere.join("f.md")), true));
        assert!(full.allows(&call(&repository.join("f.md")), true));
        assert!(full.allows(&call(&secret.join("key")), false));
        assert!(full.allows(&call(&secret.join("key")), true));
        assert!(full.allows_folder(&secret));
        assert!(!full.allows_folder(Path::new("relative")));
        assert!(!full.allows(&json!({}), true));
        assert!(!full.allows(&call(&workspace.join("../repository/f.md")), true));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_turn_that_only_reads_writes_nowhere() {
        let folder = std::env::temp_dir();
        let policy = ContainmentPolicy {
            denied_reads: Vec::new(),
        };
        let call = json!({"locations":[{"path":folder.join("f.md")}]});
        for access in [Access::ASK, Access::FULL] {
            let authority = FileAuthority::new(
                vec![folder.clone()],
                Vec::new(),
                &policy,
                access.reading_only(),
            );
            assert_eq!(authority.decide(&call, true), FileDecision::Deny);
            assert_eq!(authority.decide(&call, false), FileDecision::Allow);
        }
    }

    #[cfg(unix)] // A directory symlink fixture uses the Unix-only platform primitive.
    #[test]
    fn acp_file_authority_rejects_symlink_escapes() {
        let root = std::env::temp_dir().join(format!("peer-acp-links-{}", uuid::Uuid::new_v4()));
        let workspace = root.join("workspace");
        let repository = root.join("repository");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(&repository).unwrap();
        platform::symlink(&repository, workspace.join("escape")).unwrap();
        let policy = ContainmentPolicy {
            denied_reads: Vec::new(),
        };
        let authority = FileAuthority::new(
            vec![workspace.clone()],
            vec![repository.clone()],
            &policy,
            Access::ASK,
        );
        assert!(!authority.allows(
            &json!({"locations":[{"path":workspace.join("escape/f.md")}]}),
            true
        ));
        std::fs::remove_dir_all(root).unwrap();
    }
}
