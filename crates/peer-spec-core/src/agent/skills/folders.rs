//! The skill folders of providers that do not list their skills themselves (Claude Code and
//! OpenCode). Peer Spec scans the folders each provider reads natively: a personal folder in the
//! home folder and a project folder in every directory from the working directory up to the
//! repository root. Each `<folder>/<name>/SKILL.md` is a package; its front matter names it.
//!
//! Dependency direction: produces the same [`ProviderSkill`] entries Codex reports, so
//! `agent::skills` verifies and pins them alike. Reads only these folders; starts nothing.
use crate::agent::ProviderKind;
use crate::agent::providers::codex::skills::{ProviderSkill, SkillEntry, SkillError};
use crate::agent::repository::RepositoryContext;
use crate::{Cancellation, WorkbenchError, files, platform};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Largest catalog the folders of one provider may hold, as for Codex.
const CATALOG_LIMIT: usize = 2_000;
/// Largest `SKILL.md` whose front matter is read; the package itself is bounded when verified.
const INSTRUCTIONS_BYTES: u64 = 1024 * 1024;

/// One folder a provider reads skills from, and whether it belongs to the project.
struct Folder {
    path: PathBuf,
    scope: &'static str,
}

/// The folders `provider` reads skills from, project folders first (from `working_directory` up
/// to the repository `root`, nearest first), then the personal ones in `home`, when known.
fn folders(
    provider: ProviderKind,
    working_directory: &Path,
    root: &Path,
    home: Option<&Path>,
) -> Vec<Folder> {
    // Claude Code reads `.claude/skills`; OpenCode reads its own folders and the Claude Code and
    // agent-standard ones (opencode.ai/docs/skills).
    let (project, personal): (&[&str], &[&str]) = match provider {
        ProviderKind::ClaudeCode => (&[".claude/skills"], &[".claude/skills"]),
        ProviderKind::OpenCode => (
            &[".opencode/skills", ".claude/skills", ".agents/skills"],
            &[
                ".config/opencode/skills",
                ".claude/skills",
                ".agents/skills",
            ],
        ),
        // Codex lists its own skills; the test provider has none.
        _ => (&[], &[]),
    };
    let mut result = Vec::new();
    let mut directory = Some(working_directory);
    while let Some(current) = directory {
        result.extend(project.iter().map(|relative| Folder {
            path: current.join(relative),
            scope: "repo",
        }));
        if current == root {
            break;
        }
        directory = current.parent().filter(|parent| parent.starts_with(root));
    }
    if let Some(home) = home {
        result.extend(personal.iter().map(|relative| Folder {
            path: home.join(relative),
            scope: "user",
        }));
    }
    result
}

/// The skills of `provider`'s folders for `repository`. A folder that does not exist has no
/// skills; a folder or folder entry that cannot be read, and a package whose `SKILL.md` cannot be
/// read or named, is reported in `errors` while the rest is still listed. A package
/// reachable through two folders (a link) is listed once, under the first.
pub(super) fn scan(
    provider: ProviderKind,
    repository: &RepositoryContext,
    cancellation: &Cancellation,
) -> Result<SkillEntry, WorkbenchError> {
    scan_folders(
        folders(
            provider,
            &repository.working_directory,
            &repository.root,
            platform::user_folders().home.as_deref(),
        ),
        &repository.working_directory,
        cancellation,
    )
}

fn scan_folders(
    folders: Vec<Folder>,
    working_directory: &Path,
    cancellation: &Cancellation,
) -> Result<SkillEntry, WorkbenchError> {
    let mut entry = SkillEntry {
        cwd: files::path_string(working_directory)?,
        skills: Vec::new(),
        errors: Vec::new(),
    };
    let mut seen = HashSet::new();
    for folder in folders {
        cancellation.check()?;
        let names = match fs::read_dir(&folder.path) {
            Ok(names) => names,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                entry.errors.push(SkillError {
                    path: folder.path.to_string_lossy().into_owned(),
                    message: error.to_string(),
                });
                continue;
            }
        };
        let packages = readable(
            names.map(|name| name.map(|name| name.path())),
            &folder.path,
            &mut entry.errors,
        );
        for package in packages {
            cancellation.check()?;
            let instructions = package.join("SKILL.md");
            if !instructions.is_file() {
                continue;
            }
            let identity = match platform::canonicalize(&instructions) {
                Ok(identity) => identity,
                Err(error) => {
                    entry.errors.push(SkillError {
                        path: instructions.to_string_lossy().into_owned(),
                        message: error.to_string(),
                    });
                    continue;
                }
            };
            if !seen.insert(identity) {
                continue;
            }
            if entry.skills.len() >= CATALOG_LIMIT {
                return Err(WorkbenchError::Limit(
                    "The skill folders hold more than 2,000 skills.".into(),
                ));
            }
            match skill(&package, &instructions, folder.scope) {
                Ok(skill) => entry.skills.push(skill),
                Err(error) => entry.errors.push(SkillError {
                    path: instructions.to_string_lossy().into_owned(),
                    message: error.to_string(),
                }),
            }
        }
    }
    Ok(entry)
}

/// The entries of the skill folder `folder` in name order. An entry that cannot be read is
/// reported in `errors` under the folder and skipped; the other packages are still listed.
fn readable(
    entries: impl Iterator<Item = std::io::Result<PathBuf>>,
    folder: &Path,
    errors: &mut Vec<SkillError>,
) -> Vec<PathBuf> {
    let mut packages: Vec<PathBuf> = entries
        .filter_map(|entry| {
            entry
                .map_err(|error| {
                    errors.push(SkillError {
                        path: folder.to_string_lossy().into_owned(),
                        message: error.to_string(),
                    });
                })
                .ok()
        })
        .collect();
    packages.sort();
    packages
}

/// The catalog entry of the package `directory`: its front matter's `name` (else the folder's
/// name) and `description`.
fn skill(
    directory: &Path,
    instructions: &Path,
    scope: &str,
) -> Result<ProviderSkill, WorkbenchError> {
    if fs::metadata(instructions)?.len() > INSTRUCTIONS_BYTES {
        return Err(WorkbenchError::Limit("SKILL.md exceeds 1 MiB.".into()));
    }
    let text = String::from_utf8(fs::read(instructions)?)
        .map_err(|_| WorkbenchError::InvalidEncoding("SKILL.md must contain UTF-8 text.".into()))?;
    let front = FrontMatter::read(&text);
    let name = match front.name {
        Some(name) => name,
        None => directory
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .ok_or_else(|| WorkbenchError::InvalidInput("The skill folder has no name.".into()))?,
    };
    Ok(ProviderSkill {
        name,
        description: front.description.unwrap_or_default(),
        path: files::path_string(instructions)?,
        scope: scope.into(),
        enabled: true,
        plugin_id: None,
    })
}

/// The two keys a catalog shows from a `SKILL.md`'s leading `---` block. Values are plain or
/// quoted scalars, or folded (`>`) and literal (`|`) blocks, which are joined with spaces.
#[derive(Debug, Default, PartialEq, Eq)]
struct FrontMatter {
    name: Option<String>,
    description: Option<String>,
}

impl FrontMatter {
    fn read(text: &str) -> Self {
        let mut result = Self::default();
        let mut lines = text.lines();
        if lines.next().map(str::trim_end) != Some("---") {
            return result;
        }
        let lines: Vec<&str> = lines.take_while(|line| line.trim_end() != "---").collect();
        let mut index = 0;
        while index < lines.len() {
            let line = lines[index];
            index += 1;
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            if key.starts_with(char::is_whitespace) {
                continue;
            }
            let value = value.trim();
            let value = if value.starts_with('>') || value.starts_with('|') {
                let mut block = Vec::new();
                while index < lines.len()
                    && (lines[index].starts_with(char::is_whitespace)
                        || lines[index].trim().is_empty())
                {
                    block.push(lines[index].trim());
                    index += 1;
                }
                block
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                unquoted(value).to_owned()
            };
            match key.trim() {
                "name" if !value.is_empty() => result.name = Some(value),
                "description" if !value.is_empty() => result.description = Some(value),
                _ => {}
            }
        }
        result
    }
}

fn unquoted(value: &str) -> &str {
    ['"', '\'']
        .into_iter()
        .find_map(|quote| {
            value
                .strip_prefix(quote)
                .and_then(|inner| inner.strip_suffix(quote))
        })
        .unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_matter_reads_plain_quoted_and_block_values() {
        assert_eq!(
            FrontMatter::read(
                "---\nname: grill-me\ndescription: \"Ask: hard questions\"\n---\nBody"
            ),
            FrontMatter {
                name: Some("grill-me".into()),
                description: Some("Ask: hard questions".into()),
            }
        );
        assert_eq!(
            FrontMatter::read(
                "---\ndescription: >\n  Two\n  lines\nmetadata:\n  name: nested\n---\n"
            ),
            FrontMatter {
                name: None,
                description: Some("Two lines".into()),
            }
        );
        assert_eq!(
            FrontMatter::read("# No front matter\nname: x"),
            FrontMatter::default()
        );
    }

    /// A disposable repository with personal and project skill folders, removed after the test.
    struct Fixture {
        root: PathBuf,
    }
    impl Fixture {
        fn new() -> Self {
            let root =
                std::env::temp_dir().join(format!("peer-skill-folders-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(root.join("repo/.git")).unwrap();
            fs::create_dir_all(root.join("repo/spec")).unwrap();
            fs::create_dir_all(root.join("home")).unwrap();
            Self {
                root: platform::canonicalize(&root).unwrap(),
            }
        }
        fn package(&self, folder: &str, name: &str, front: &str) {
            let path = self.root.join(folder).join(name);
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("SKILL.md"), format!("{front}Instructions\n")).unwrap();
        }
        fn scan(&self, provider: ProviderKind) -> SkillEntry {
            let working_directory = self.root.join("repo/spec");
            scan_folders(
                folders(
                    provider,
                    &working_directory,
                    &self.root.join("repo"),
                    Some(&self.root.join("home")),
                ),
                &working_directory,
                &Cancellation::new(),
            )
            .unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn listed(entry: &SkillEntry) -> Vec<(String, String)> {
        entry
            .skills
            .iter()
            .map(|skill| (skill.name.clone(), skill.scope.clone()))
            .collect()
    }

    #[test]
    fn each_provider_lists_its_own_project_and_personal_folders() {
        let fixture = Fixture::new();
        let named = |name: &str| format!("---\nname: {name}\ndescription: Does {name}\n---\n");
        fixture.package("home/.claude/skills", "grill-me", &named("grill-me"));
        fixture.package(
            "home/.agents/skills",
            "agents-personal",
            &named("agents-personal"),
        );
        fixture.package(
            "home/.config/opencode/skills",
            "opencode-personal",
            &named("opencode-personal"),
        );
        fixture.package(
            "repo/.claude/skills",
            "claude-project",
            &named("claude-project"),
        );
        fixture.package("repo/spec/.opencode/skills", "nearest", &named("nearest"));
        // No front matter: the folder names the skill.
        fixture.package("repo/.agents/skills", "folder-named", "");
        // A folder without SKILL.md is not a skill.
        fs::create_dir_all(fixture.root.join("home/.claude/skills/empty")).unwrap();

        let claude = fixture.scan(ProviderKind::ClaudeCode);
        assert_eq!(
            listed(&claude),
            [
                ("claude-project".into(), "repo".into()),
                ("grill-me".into(), "user".into())
            ]
        );
        assert!(claude.errors.is_empty());
        assert_eq!(claude.skills[1].description, "Does grill-me");

        let opencode = fixture.scan(ProviderKind::OpenCode);
        assert_eq!(
            listed(&opencode),
            [
                ("nearest".into(), "repo".into()),
                ("claude-project".into(), "repo".into()),
                ("folder-named".into(), "repo".into()),
                ("opencode-personal".into(), "user".into()),
                ("grill-me".into(), "user".into()),
                ("agents-personal".into(), "user".into()),
            ]
        );
        assert!(fixture.scan(ProviderKind::Codex).skills.is_empty());
    }

    /// One entry of a skill folder that cannot be read is reported with its folder; the folder's
    /// other packages are still listed instead of the whole catalog failing.
    #[test]
    fn an_unreadable_entry_is_reported_and_the_other_packages_listed() {
        let folder = Path::new("skills");
        let mut errors = Vec::new();
        let packages = readable(
            [
                Ok(folder.join("b")),
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "entry unreadable",
                )),
                Ok(folder.join("a")),
            ]
            .into_iter(),
            folder,
            &mut errors,
        );
        assert_eq!(packages, [folder.join("a"), folder.join("b")]);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].path, "skills");
        assert!(errors[0].message.contains("entry unreadable"));
    }
}
