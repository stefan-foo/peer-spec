//! Canonical file authority shared by ACP, OpenCode server permissions and Claude project hooks.
use crate::agent::{policy::ContainmentPolicy, unavailable};
use crate::{WorkbenchError, platform};
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

/// File tools read the granted roots; writes stay inside the private copy, selected project,
/// historical creation folder and scratch as explicitly granted. Canonical paths reject symlink escapes. An
/// approved shell command is outside this authority and carries an explicit unsandboxed warning.
#[derive(Clone)]
pub(in crate::agent) struct FileAuthority {
    reads: Reads,
    writes: Vec<PathBuf>,
    denied: Vec<PathBuf>,
}

/// Where file tools may read.
#[derive(Clone)]
enum Reads {
    /// Inside these roots only.
    Roots(Vec<PathBuf>),
    /// Anywhere (Full access).
    Anywhere,
}

impl FileAuthority {
    pub(in crate::agent) fn new(
        reads: Vec<PathBuf>,
        writes: Vec<PathBuf>,
        policy: &ContainmentPolicy,
    ) -> Self {
        Self {
            reads: Reads::Roots(reads),
            writes,
            denied: policy.denied_reads.clone(),
        }
    }

    /// This authority under Full access: reads are allowed anywhere, while the denied paths stay
    /// refused and writes keep their roots, so agent edits still reach the source only through
    /// proposal review.
    pub(in crate::agent) fn reading_anywhere(&self) -> Self {
        Self {
            reads: Reads::Anywhere,
            ..self.clone()
        }
    }

    /// Checks every reported file, including rename destinations. Missing or malformed paths
    /// deny the operation; a new file is checked through its nearest existing ancestor.
    pub(in crate::agent) fn allows(&self, call: &Value, write: bool) -> bool {
        let Some(locations) = call["locations"]
            .as_array()
            .filter(|paths| !paths.is_empty())
        else {
            return false;
        };
        locations.iter().all(|location| {
            location["path"]
                .as_str()
                .is_some_and(|p| self.allows_path(Path::new(p), write))
        })
    }

    /// Whether a tool may enter `folder` (OpenCode 2.x's `external_directory` request): it is
    /// readable and not inside a denied path. Unlike a read of the folder, a denied path inside
    /// it does not refuse it, because each file used there is checked by its own request.
    pub(in crate::agent) fn allows_folder(&self, folder: &Path) -> bool {
        self.allows_resolved(folder, false, false)
    }

    fn allows_path(&self, path: &Path, write: bool) -> bool {
        self.allows_resolved(path, write, !write)
    }

    /// `contents`: the path's whole contents are read, so a folder holding a denied path is
    /// refused too.
    fn allows_resolved(&self, path: &Path, write: bool, contents: bool) -> bool {
        let Ok(path) = resolve_path(path) else {
            return false;
        };
        if self.denied.iter().any(|denied| {
            let Ok(denied) = resolve_path(denied) else {
                return true;
            };
            within_denied(&path, &denied)
                || (contents && path.is_dir() && within_denied(&denied, &path))
        }) {
            return false;
        }
        let roots = match (&self.reads, write) {
            (_, true) => &self.writes,
            (Reads::Roots(reads), false) => reads,
            (Reads::Anywhere, false) => return true,
        };
        roots
            .iter()
            .any(|root| resolve_path(root).is_ok_and(|root| path.starts_with(&root)))
    }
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

fn resolve_path(path: &Path) -> Result<PathBuf, WorkbenchError> {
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
        let authority = FileAuthority::new(vec![root.clone()], vec![workspace.clone()], &policy);
        let call = |p: &Path| json!({"locations":[{"path":p}]});
        assert!(authority.allows(&call(&workspace.join("new/f.md")), true));
        assert!(!authority.allows(&call(&repository.join("f.md")), true));
        assert!(!authority.allows(&call(&secret.join("key")), false));
        assert!(!authority.allows(&call(&repository), false));
        assert!(!authority.allows(&json!({}), true));
        assert!(!authority.allows(&call(&workspace.join("../repository/f.md")), true));
        // ACP 1.x checks a folder entry as a read of the folder: one holding a denied path is
        // refused. Only OpenCode 2.x, whose every file use asks again, may enter it; the denied
        // path itself and anything in it stay refused either way.
        assert!(!authority.allows(&call(&repository), false));
        assert!(authority.allows_folder(&repository));
        assert!(!authority.allows_folder(&secret));
        assert!(!authority.allows_folder(&root.parent().unwrap().join("elsewhere")));
        assert!(!authority.allows(&call(&secret), false));
        // Full access reads anywhere but the denied paths; writes keep their roots.
        let elsewhere = root.parent().unwrap().join("elsewhere");
        let anywhere = authority.reading_anywhere();
        assert!(anywhere.allows(&call(&elsewhere.join("f.md")), false));
        assert!(anywhere.allows_folder(&elsewhere));
        assert!(!anywhere.allows(&call(&secret.join("key")), false));
        assert!(!anywhere.allows_folder(&secret));
        assert!(!anywhere.allows(&call(&elsewhere.join("f.md")), true));
        assert!(!anywhere.allows(&call(&repository.join("f.md")), true));
        std::fs::remove_dir_all(root).unwrap();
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
        let authority =
            FileAuthority::new(vec![workspace.clone()], vec![workspace.clone()], &policy);
        assert!(!authority.allows(
            &json!({"locations":[{"path":workspace.join("escape/f.md")}]}),
            true
        ));
        std::fs::remove_dir_all(root).unwrap();
    }
}
