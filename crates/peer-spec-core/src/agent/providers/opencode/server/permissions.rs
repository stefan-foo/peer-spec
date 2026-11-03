//! Peer Spec's decision on one OpenCode 2.x permission request (`permission.asked`), the 2.x
//! counterpart of the ACP turn's permission routing: file tools are checked against the turn's
//! [`FileAuthority`] (an edit outside the turn's folders asks the person unless the turn has full
//! access), web tools follow the Web access switch, shell commands follow the turn's access, and
//! every other action is refused.
//!
//! What OpenCode 2.1.4 asks (`packages/core/src/tool/plugin/*.ts`, `file-access.ts`):
//! `read` and `edit` name each file, relative to the session's directory when inside it (its
//! project too) and absolute otherwise; `glob` and `grep` name their patterns, with the searched
//! folder in `metadata.path` (the session's directory when absent); `external_directory` names
//! each folder outside the session's project as `<folder>/*`; `shell` names its parsed commands,
//! while the command line and its working folder are the tool call's input, which the
//! `session.tool.called` event reported before the request.
use crate::agent::providers::acp::file_authority::{FileAuthority, FileDecision};
use serde_json::{Value, json};
use std::path::{Component, Path, PathBuf};

/// What Peer Spec answers.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Decision {
    Allow,
    /// Refused, with the reason OpenCode passes to the model so it continues without the tool.
    Deny(&'static str),
    /// A shell command the turn's access decides.
    Command {
        command: String,
        cwd: Option<String>,
    },
    /// An edit outside the turn's folders that is not protected: the person decides.
    Edit {
        paths: Vec<String>,
    },
}

const OUTSIDE: &str = "Peer Spec refused this: the path is outside what this turn may use.";
const NO_WEB: &str = "Peer Spec refused this: Web access is off for this turn.";
const UNSUPPORTED: &str = "Peer Spec does not allow this tool in its sessions.";

/// Decides `request` of a session whose directory is `directory`. `input` is the requesting
/// tool call's input, when its `session.tool.called` event arrived.
pub(super) fn decide(
    request: &Value,
    input: Option<&Value>,
    directory: &Path,
    authority: &FileAuthority,
    web: bool,
) -> Decision {
    let Some(resources) = resources(request) else {
        return Decision::Deny(UNSUPPORTED);
    };
    let files = |write: bool, paths: &[PathBuf]| {
        if paths.is_empty() {
            return false;
        }
        let locations: Vec<_> = paths.iter().map(|path| json!({"path": path})).collect();
        authority.allows(&json!({ "locations": locations }), write)
    };
    let permitted = match request["action"].as_str() {
        Some("read") => {
            resolve_all(directory, &resources).is_some_and(|paths| files(false, &paths))
        }
        Some("edit") => {
            let Some(paths) = resolve_all(directory, &resources) else {
                return Decision::Deny(OUTSIDE);
            };
            let locations: Vec<_> = paths.iter().map(|path| json!({"path": path})).collect();
            return match authority.decide(&json!({ "locations": locations }), true) {
                FileDecision::Allow => Decision::Allow,
                FileDecision::Deny => Decision::Deny(OUTSIDE),
                FileDecision::Ask => Decision::Edit {
                    paths: paths
                        .iter()
                        .map(|path| path.to_string_lossy().into_owned())
                        .collect(),
                },
            };
        }
        Some("glob" | "grep") => {
            let folder = match &request["metadata"]["path"] {
                Value::String(path) => Some(path.as_str()),
                Value::Null => Some("."),
                _ => None,
            };
            resources.iter().all(|pattern| contained_pattern(pattern))
                && folder
                    .and_then(|folder| resolve(directory, folder))
                    .is_some_and(|folder| files(false, &[folder]))
        }
        // Entering a folder; each file used in it asks its own request.
        Some("external_directory") => resources
            .iter()
            .map(|resource| {
                resource
                    .strip_suffix("/*")
                    .filter(|folder| !folder.contains('*'))
            })
            .collect::<Option<Vec<_>>>()
            .and_then(|folders| resolve_all(directory, &folders))
            .is_some_and(|folders| folders.iter().all(|folder| authority.allows_folder(folder))),
        Some("shell") => {
            let command = input
                .and_then(|input| input["command"].as_str())
                .filter(|command| !command.trim().is_empty());
            return match command {
                Some(command) => Decision::Command {
                    command: command.to_owned(),
                    cwd: input
                        .and_then(|input| input["workdir"].as_str())
                        .map(str::to_owned),
                },
                None => Decision::Deny(UNSUPPORTED),
            };
        }
        Some("webfetch" | "websearch") => {
            return if web {
                Decision::Allow
            } else {
                Decision::Deny(NO_WEB)
            };
        }
        _ => return Decision::Deny(UNSUPPORTED),
    };
    if permitted {
        Decision::Allow
    } else {
        Decision::Deny(OUTSIDE)
    }
}

/// The request's resources: 1 to 64 non-empty strings.
fn resources(request: &Value) -> Option<Vec<&str>> {
    let resources = request["resources"].as_array()?;
    if resources.is_empty() || resources.len() > 64 {
        return None;
    }
    resources
        .iter()
        .map(|resource| {
            resource
                .as_str()
                .filter(|text| !text.is_empty() && text.len() <= 4096)
        })
        .collect()
}

fn resolve_all(directory: &Path, resources: &[&str]) -> Option<Vec<PathBuf>> {
    resources
        .iter()
        .map(|resource| resolve(directory, resource))
        .collect()
}

/// `resource` as an absolute path, resolved lexically against `directory` as OpenCode resolves it
/// (`path.resolve`): `.` and `..` are applied, and a `..` above the root is no path.
fn resolve(directory: &Path, resource: &str) -> Option<PathBuf> {
    let path = Path::new(resource);
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else if path.has_root() || matches!(path.components().next(), Some(Component::Prefix(_))) {
        // A rooted path without a drive, or a drive-relative path: not resolvable safely.
        return None;
    } else {
        directory.join(path)
    };
    let mut resolved = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                resolved.push(component.as_os_str());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if !resolved.pop() {
                    return None;
                }
            }
        }
    }
    resolved.is_absolute().then_some(resolved)
}

/// Whether a search pattern stays inside its folder: relative, with no `..` segment.
fn contained_pattern(pattern: &str) -> bool {
    let normalized = pattern.replace('\\', "/");
    !normalized.starts_with('/')
        && !Path::new(pattern).is_absolute()
        && !normalized.split('/').any(|segment| segment == "..")
        && !normalized.contains(':')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{Access, policy::ContainmentPolicy};

    struct Folders {
        root: PathBuf,
        workspace: PathBuf,
        repository: PathBuf,
        authority: FileAuthority,
        full_access: FileAuthority,
    }

    impl Folders {
        fn new() -> Self {
            let root =
                std::env::temp_dir().join(format!("peer-oc-permissions-{}", uuid::Uuid::new_v4()));
            let workspace = root.join("workspace");
            let repository = root.join("repository");
            std::fs::create_dir_all(&workspace).unwrap();
            std::fs::create_dir_all(repository.join("secret")).unwrap();
            std::fs::create_dir_all(repository.join("docs")).unwrap();
            let root = crate::platform::canonicalize(&root).unwrap();
            let workspace = root.join("workspace");
            let repository = root.join("repository");
            let authority = |access| {
                FileAuthority::new(
                    vec![workspace.clone()],
                    vec![repository.clone()],
                    &ContainmentPolicy {
                        denied_reads: vec![repository.join("secret")],
                    },
                    access,
                )
            };
            Self {
                authority: authority(Access::ReviewChanges),
                full_access: authority(Access::FullAccess),
                root,
                workspace,
                repository,
            }
        }

        fn decide(&self, request: Value) -> Decision {
            decide(&request, None, &self.workspace, &self.authority, false)
        }

        fn decide_with_full_access(&self, request: Value) -> Decision {
            decide(&request, None, &self.workspace, &self.full_access, false)
        }
    }

    impl Drop for Folders {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.root).unwrap();
        }
    }

    #[test]
    fn file_requests_are_checked_against_the_turn_authority() {
        let folders = Folders::new();
        let ask = |action: &str, resources: Value| json!({"id":"per_1","action":action,"resources":resources});
        assert_eq!(
            folders.decide(ask("read", json!(["notes.md"]))),
            Decision::Allow
        );
        assert_eq!(
            folders.decide(ask("edit", json!(["new/notes.md"]))),
            Decision::Allow
        );
        // The repository is readable, not writable (protected); relative paths resolve like
        // OpenCode's.
        assert_eq!(
            folders.decide(ask("read", json!(["../repository/a.md"]))),
            Decision::Allow
        );
        assert_eq!(
            folders.decide(ask("edit", json!(["../repository/a.md"]))),
            Decision::Deny(OUTSIDE)
        );
        let absolute = folders
            .repository
            .join("a.md")
            .to_string_lossy()
            .replace('\\', "/");
        assert_eq!(
            folders.decide(ask("edit", json!([absolute]))),
            Decision::Deny(OUTSIDE)
        );
        assert_eq!(
            folders.decide(ask("read", json!(["../repository/secret/key"]))),
            Decision::Deny(OUTSIDE)
        );
        // Every resource of a batch is checked.
        assert_eq!(
            folders.decide(ask("edit", json!(["a.md", "../repository/b.md"]))),
            Decision::Deny(OUTSIDE)
        );
        assert_eq!(
            folders.decide(ask("read", json!([]))),
            Decision::Deny(UNSUPPORTED)
        );
        let outside = folders
            .root
            .parent()
            .unwrap()
            .join("elsewhere")
            .to_string_lossy()
            .replace('\\', "/");
        // Reads go anywhere but the denied paths.
        assert_eq!(
            folders.decide(ask("external_directory", json!([format!("{outside}/*")]))),
            Decision::Allow
        );
        let repository = folders.repository.to_string_lossy().replace('\\', "/");
        // Entering the repository is allowed although it holds a denied folder; entering that is not.
        assert_eq!(
            folders.decide(ask(
                "external_directory",
                json!([format!("{repository}/*")])
            )),
            Decision::Allow
        );
        assert_eq!(
            folders.decide(ask(
                "external_directory",
                json!([format!("{repository}/secret/*")])
            )),
            Decision::Deny(OUTSIDE)
        );
        assert_eq!(
            folders.decide(ask("external_directory", json!([repository]))),
            Decision::Deny(OUTSIDE)
        );
    }

    /// Entering a folder that holds a denied path grants nothing inside it: every read, search
    /// and edit there is its own request and is checked again (deny by default).
    #[test]
    fn entering_a_folder_grants_no_file_inside_it() {
        let folders = Folders::new();
        let repository = folders.repository.to_string_lossy().replace('\\', "/");
        assert_eq!(
            folders.decide(
                json!({"action":"external_directory","resources":[format!("{repository}/*")]})
            ),
            Decision::Allow
        );
        for (action, resource) in [
            ("read", format!("{repository}/secret/key")),
            ("read", format!("{repository}/secret")),
            ("read", repository.clone()),
            ("edit", format!("{repository}/docs/a.md")),
        ] {
            assert_eq!(
                folders.decide(json!({"action":action,"resources":[resource]})),
                Decision::Deny(OUTSIDE),
                "{action} {resource}"
            );
        }
        for (pattern, path) in [
            ("**/*", repository.clone()),
            ("*", format!("{repository}/secret")),
        ] {
            assert_eq!(
                folders.decide(
                    json!({"action":"glob","resources":[pattern],"metadata":{"path":path}})
                ),
                Decision::Deny(OUTSIDE),
                "{pattern} in {path}"
            );
        }
        // A file beside the denied folder is still readable, by its own request.
        assert_eq!(
            folders
                .decide(json!({"action":"read","resources":[format!("{repository}/docs/a.md")]})),
            Decision::Allow
        );
    }

    #[test]
    fn searches_check_their_folder_and_keep_patterns_inside_it() {
        let folders = Folders::new();
        let search = |pattern: &str, path: Value| json!({"action":"grep","resources":[pattern],"metadata":{"path":path}});
        assert_eq!(
            folders.decide(search("**/*.md", Value::Null)),
            Decision::Allow
        );
        assert_eq!(
            folders.decide(search("*.md", json!("../repository/docs"))),
            Decision::Allow
        );
        // A search reads a whole folder: one holding a denied path is refused.
        assert_eq!(
            folders.decide(search("*.md", json!("../repository"))),
            Decision::Deny(OUTSIDE)
        );
        assert_eq!(
            folders.decide(search("*.md", json!("../repository/secret"))),
            Decision::Deny(OUTSIDE)
        );
        assert_eq!(
            folders.decide(search("../../**", Value::Null)),
            Decision::Deny(OUTSIDE)
        );
        assert_eq!(
            folders.decide(search("*.md", json!(42))),
            Decision::Deny(OUTSIDE)
        );
    }

    #[test]
    fn commands_web_and_other_tools_follow_their_rules() {
        let folders = Folders::new();
        let shell = json!({"action":"shell","resources":["git status"]});
        assert_eq!(
            decide(
                &shell,
                Some(&json!({"command":"git status","workdir":"sub"})),
                &folders.workspace,
                &folders.authority,
                false
            ),
            Decision::Command {
                command: "git status".into(),
                cwd: Some("sub".into())
            }
        );
        // Without the tool call's input there is no command line to show: refused.
        assert_eq!(folders.decide(shell), Decision::Deny(UNSUPPORTED));
        let fetch = json!({"action":"webfetch","resources":["https://example.com"]});
        assert_eq!(folders.decide(fetch.clone()), Decision::Deny(NO_WEB));
        assert_eq!(
            decide(&fetch, None, &folders.workspace, &folders.authority, true),
            Decision::Allow
        );
        for action in [
            "subagent",
            "skill",
            "todowrite",
            "question",
            "opencode_read_mcp_resource",
        ] {
            assert_eq!(
                folders.decide(json!({"action":action,"resources":["*"]})),
                Decision::Deny(UNSUPPORTED),
                "{action}"
            );
        }
    }

    /// Files, searches and folders outside the turn's roots are readable at every access level.
    /// An edit outside them asks the person, or is allowed under full access; the denied paths
    /// and the protected repository stay refused at every level (SPEC-035 D1).
    #[test]
    fn reads_go_anywhere_and_edits_outside_ask_unless_full_access() {
        let folders = Folders::new();
        let outside = folders.root.parent().unwrap().join("elsewhere");
        let outside = outside.to_string_lossy().replace('\\', "/");
        let repository = folders.repository.to_string_lossy().replace('\\', "/");
        for request in [
            json!({"action":"read","resources":[format!("{outside}/plan.json")]}),
            json!({"action":"external_directory","resources":[format!("{outside}/*")]}),
            json!({"action":"glob","resources":["**/*.json"],"metadata":{"path":outside}}),
        ] {
            assert_eq!(
                folders.decide(request.clone()),
                Decision::Allow,
                "{request}"
            );
            assert_eq!(
                folders.decide_with_full_access(request.clone()),
                Decision::Allow,
                "{request}"
            );
        }
        let edit = json!({"action":"edit","resources":[format!("{outside}/plan.json")]});
        assert!(matches!(
            folders.decide(edit.clone()),
            Decision::Edit { paths } if paths.len() == 1 && paths[0].ends_with("plan.json")
        ));
        assert_eq!(folders.decide_with_full_access(edit), Decision::Allow);
        for request in [
            json!({"action":"read","resources":[format!("{repository}/secret/key")]}),
            json!({"action":"external_directory","resources":[format!("{repository}/secret/*")]}),
            json!({"action":"edit","resources":[format!("{repository}/docs/a.md")]}),
        ] {
            assert_eq!(
                folders.decide_with_full_access(request.clone()),
                Decision::Deny(OUTSIDE),
                "{request}"
            );
        }
    }

    #[test]
    fn resolution_is_lexical_and_never_climbs_above_the_root() {
        let base = std::env::temp_dir().join("a");
        assert_eq!(resolve(&base, "b/../c"), Some(base.join("c")));
        assert_eq!(resolve(&base, "./b"), Some(base.join("b")));
        let depth = base.components().count();
        assert_eq!(resolve(&base, &"../".repeat(depth + 1)), None);
    }
}
