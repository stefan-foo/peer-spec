//! OpenCode launch isolation and file authority. The CLI retains its credential data directory
//! and backend API-key environment, but gets an empty configuration directory, no project
//! configuration, no external plugins, skills, MCP servers, formatters or language servers.
use crate::agent::{policy::ContainmentPolicy, unavailable};
use crate::{WorkbenchError, platform};
use serde_json::{Value, json};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// Starts only the verified ACP contract, with an explicit primary agent whose tools always ask.
pub(super) fn command(executable: &Path, scratch: &Path) -> Result<Command, WorkbenchError> {
    let config = scratch.join("opencode-config");
    std::fs::create_dir_all(&config)?;
    let permissions = json!({"*":"deny", "read":"ask", "glob":"ask", "grep":"ask", "edit":"ask",
        "bash":"ask", "external_directory":"ask", "webfetch":"ask", "websearch":"ask", "codesearch":"ask"});
    let content = json!({"$schema":"https://opencode.ai/config.json", "autoupdate":false, "share":"disabled",
        "lsp":false,"formatter":false,"permission":permissions,
        "default_agent":"peer-spec", "agent":{"peer-spec":{"mode":"primary","description":"Peer Spec's controlled authoring session","permission":permissions}}});
    let empty = config.join("empty.json");
    std::fs::write(&empty, b"{}")?;
    let mut command = Command::new(executable);
    command
        .args(["acp", "--pure", "--hostname", "127.0.0.1", "--port", "0"])
        .env("XDG_CONFIG_HOME", &config)
        .env("OPENCODE_CONFIG_DIR", &config)
        .env("OPENCODE_CONFIG", &empty)
        .env("OPENCODE_CONFIG_CONTENT", serde_json::to_string(&content)?)
        .env("OPENCODE_PERMISSION", serde_json::to_string(&permissions)?)
        .env("OPENCODE_DISABLE_PROJECT_CONFIG", "true")
        .env("OPENCODE_DISABLE_EXTERNAL_SKILLS", "true")
        .env("OPENCODE_DISABLE_CLAUDE_CODE", "true")
        .env("OPENCODE_DISABLE_DEFAULT_PLUGINS", "true")
        .env("OPENCODE_DISABLE_LSP_DOWNLOAD", "true")
        .env("OPENCODE_DISABLE_AUTOUPDATE", "true")
        .env("OPENCODE_DISABLE_AUTO_SHARE", "true")
        .env("OPENCODE_PURE", "true")
        .env_remove("OPENCODE_SERVER_PASSWORD")
        .env_remove("OPENCODE_SERVER_USERNAME");
    Ok(command)
}

/// File tools may read the repository, the private copy and this capture; only the private copy,
/// the creation folder and scratch may be edited. Canonical paths reject symlink escapes. An
/// approved shell command is outside this authority and carries an explicit unsandboxed warning.
pub(super) struct FileAuthority {
    reads: Vec<PathBuf>,
    writes: Vec<PathBuf>,
    denied: Vec<PathBuf>,
}

impl FileAuthority {
    pub(super) fn new(
        reads: Vec<PathBuf>,
        writes: Vec<PathBuf>,
        policy: &ContainmentPolicy,
    ) -> Self {
        Self {
            reads,
            writes,
            denied: policy.denied_reads.clone(),
        }
    }

    /// Checks every reported file, including rename destinations. Missing or malformed paths
    /// deny the operation; a new file is checked through its nearest existing ancestor.
    pub(super) fn allows(&self, call: &Value, write: bool) -> bool {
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

    fn allows_path(&self, path: &Path, write: bool) -> bool {
        let Ok(path) = resolve_path(path) else {
            return false;
        };
        if self.denied.iter().any(|denied| {
            let Ok(denied) = resolve_path(denied) else {
                return true;
            };
            within_denied(&path, &denied)
                || (!write && path.is_dir() && within_denied(&denied, &path))
        }) {
            return false;
        }
        let roots = if write { &self.writes } else { &self.reads };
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
        return Err(unavailable("OpenCode requested a non-canonical file path."));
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
                        .ok_or_else(|| unavailable("OpenCode requested an invalid file path."))?,
                );
                ancestor = ancestor
                    .parent()
                    .ok_or_else(|| unavailable("OpenCode requested an invalid file path."))?;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_authority_rejects_repository_writes_credentials_and_symlink_escapes() {
        let root =
            std::env::temp_dir().join(format!("peer-opencode-authority-{}", uuid::Uuid::new_v4()));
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
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)] // A directory symlink fixture uses the Unix-only platform primitive.
    #[test]
    fn opencode_file_authority_rejects_symlink_escapes() {
        let root =
            std::env::temp_dir().join(format!("peer-opencode-links-{}", uuid::Uuid::new_v4()));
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
