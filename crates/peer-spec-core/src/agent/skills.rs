//! Codex owns discovery (`providers::codex::skills`); this module binds explicit Markdown
//! selections to verified package bytes.
use super::{
    AgentConfiguration, SessionSwitches, persistence,
    providers::codex::{
        policy,
        skills::{ProviderSkill, SkillEntry, discover_at},
    },
    repository::RepositoryContext,
};
use crate::conversations::DiscussionOwner;
use crate::platform::{self, AccessMode, FileCreation};
use crate::skill_mentions::{self, SkillMention};
use crate::spec_path::SpecPath;
use crate::{Cancellation, Workbench, WorkbenchError, files};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const PACKAGE_FILES: usize = 256;
const PACKAGE_BYTES: u64 = 8 * 1024 * 1024;

/// A selectable provider skill retains its exact path; names need not be unique.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentSkill {
    pub name: String,
    pub description: String,
    pub path: String,
    pub origin: String,
    pub is_project: bool,
    /// Persisted draft text pins the complete package digest without starting a model turn.
    pub mention: String,
}

/// Metadata discovery reports unavailable packages individually rather than hiding failed work.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SkillCatalog {
    pub skills: Vec<AgentSkill>,
    pub diagnostics: Vec<String>,
}

/// Provider input retains original catalog paths; copied packages are immutable review evidence.
pub(super) struct PreparedSkills {
    pub text: String,
    pub inputs: Vec<Value>,
}

/// Regular package files retain executable bits because scripts must preserve their meaning.
struct PackageFile {
    relative: SpecPath,
    bytes: Vec<u8>,
    executable: bool,
}

/// A bounded, descriptor-read package is the single source for digesting and evidence capture.
struct Package {
    digest: String,
    files: Vec<PackageFile>,
    instructions: String,
}

impl Workbench {
    /// Global refinement settings can select personal skills without an open specification.
    /// A selected discussion owner (a specification, or a project) also supplies its project
    /// catalog; neither path starts a model turn.
    pub fn discover_refinement_skills(
        &self,
        owner: Option<&DiscussionOwner>,
        cancellation: &Cancellation,
    ) -> Result<SkillCatalog, WorkbenchError> {
        let _temporary_files = self.temporary_files_lease()?;
        if let Some(owner) = owner {
            return self.discover_skills(owner, cancellation);
        }
        cancellation.check()?;
        let (settings, scratch) = {
            let state = self.writer()?;
            (
                persistence::settings(&state.store)?,
                state.store.directory.join("skill-discovery/global"),
            )
        };
        if !settings.codex.enabled {
            return Ok(codex_off_catalog());
        }
        fs::create_dir_all(&scratch)?;
        let (cwd, identity) = files::canonical_directory(&scratch)?;
        let executable = persistence::codex_executable(&settings.codex)?;
        let mut response = discover_at(
            Some(&executable),
            &settings.session_switches(),
            &cwd,
            &cwd,
            cancellation,
        )?;
        files::open_root(&cwd, Some(&identity))?;
        // The app-owned metadata cwd must not make ancestor project skills globally selectable.
        response.skills.retain(|skill| skill.scope != "repo");
        let roots = policy::skill_read_roots(&settings.session_switches(), &cwd)?
            .into_iter()
            .filter(|root| root != &cwd)
            .collect::<Vec<_>>();
        catalog(response, "", &roots, cancellation)
    }

    /// Starts only Codex metadata discovery for this discussion owner, then verifies selectable
    /// packages. A specification discovers from its folder; a project discussion from the
    /// project's repository root (SPEC-014 §4.4), so Codex reports that repository's skills and
    /// the personal ones. Cancellation terminates the metadata child and stops bounded filesystem
    /// reads. An untrusted project (or a specification of one) is refused with
    /// `ProjectNotTrusted` before Codex starts (D39), as is [`Self::validate_skill_mentions`].
    pub fn discover_skills(
        &self,
        owner: &DiscussionOwner,
        cancellation: &Cancellation,
    ) -> Result<SkillCatalog, WorkbenchError> {
        let _temporary_files = self.temporary_files_lease()?;
        cancellation.check()?;
        let (settings, repository, scratch, project_name) = self.skill_context(owner)?;
        if !settings.codex.enabled {
            return Ok(codex_off_catalog());
        }
        if !settings.codex.skills_enabled {
            return Ok(SkillCatalog {
                skills: Vec::new(),
                diagnostics: vec!["Skills are disabled in Provider Settings.".into()],
            });
        }
        let executable = persistence::codex_executable(&settings.codex)?;
        let response = discover(
            Some(&executable),
            &settings.session_switches(),
            &repository,
            &scratch,
            cancellation,
        )?;
        catalog(
            response,
            &project_name,
            &policy::skill_read_roots(&settings.session_switches(), &repository.root)?,
            cancellation,
        )
    }

    /// Rechecks selected paths against current provider discovery and refuses changed package bytes.
    /// Plain text and quoted/code examples do not start a provider or read skill files.
    pub fn validate_skill_mentions(
        &self,
        owner: &DiscussionOwner,
        body: &str,
        cancellation: &Cancellation,
    ) -> Result<(), WorkbenchError> {
        let _temporary_files = self.temporary_files_lease()?;
        cancellation.check()?;
        let selections = skill_mentions::decode(body)?;
        if selections.is_empty() {
            return Ok(());
        }
        let (settings, repository, scratch, _) = self.skill_context(owner)?;
        super::providers::codex::executable::require_enabled(&settings.codex)?;
        let executable = persistence::codex_executable(&settings.codex)?;
        let response = discover(
            Some(&executable),
            &settings.session_switches(),
            &repository,
            &scratch,
            cancellation,
        )?;
        resolve(
            &selections,
            &response.skills,
            &policy::skill_read_roots(&settings.session_switches(), &repository.root)?,
            cancellation,
        )?;
        Ok(())
    }

    fn skill_context(
        &self,
        owner: &DiscussionOwner,
    ) -> Result<
        (
            persistence::ProviderSettings,
            RepositoryContext,
            PathBuf,
            String,
        ),
        WorkbenchError,
    > {
        // Rows come from the published catalog and the read pool; the folder checks and the
        // repository walk run with no lock or connection held.
        let catalog = self.core.catalog();
        let project_id = {
            let reads = self.core.reads()?;
            // Discovery starts Codex in the project, so an untrusted one refuses it first (D39).
            match owner {
                DiscussionOwner::Specification { specification_id } => {
                    crate::projects::require_trusted_specification(&reads, specification_id)?;
                    crate::specification(&catalog, specification_id)?.project_id
                }
                DiscussionOwner::Project { project_id } => {
                    crate::projects::require_trusted_project(&reads, project_id)?;
                    Some(project_id.clone())
                }
            }
        };
        let settings = persistence::settings_at(self.core.directory())?;
        let repository = RepositoryContext::resolve_owner(&self.core, owner)?;
        let project_name = project_id
            .as_ref()
            .and_then(|id| catalog.projects.iter().find(|project| &project.id == id))
            .map(|project| project.label.clone())
            .unwrap_or_else(|| {
                repository
                    .root
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Project".into())
            });
        Ok((
            settings,
            repository,
            self.core.directory().join("skill-discovery"),
            project_name,
        ))
    }
}

/// The skill catalog of a turned-off Codex: empty, with the reason, and nothing started.
fn codex_off_catalog() -> SkillCatalog {
    SkillCatalog {
        skills: Vec::new(),
        diagnostics: vec!["Skills come from Codex, which is turned off in Settings.".into()],
    }
}

fn discover(
    executable: Option<&Path>,
    switches: &SessionSwitches,
    repository: &RepositoryContext,
    scratch: &Path,
    cancellation: &Cancellation,
) -> Result<SkillEntry, WorkbenchError> {
    repository.verify()?;
    let result = discover_at(
        executable,
        switches,
        &repository.working_directory,
        scratch,
        cancellation,
    )?;
    repository.verify()?;
    Ok(result)
}

fn catalog(
    response: SkillEntry,
    project: &str,
    read_roots: &[PathBuf],
    cancellation: &Cancellation,
) -> Result<SkillCatalog, WorkbenchError> {
    let mut result = SkillCatalog {
        skills: Vec::new(),
        diagnostics: response
            .errors
            .into_iter()
            .map(|error| format!("{}: {}", error.path, error.message))
            .collect(),
    };
    let mut seen = HashSet::new();
    for skill in response.skills {
        cancellation.check()?;
        if !seen.insert((skill.name.clone(), skill.path.clone())) {
            continue;
        }
        if !skill.enabled {
            result
                .diagnostics
                .push(format!("{} is disabled ({}).", skill.name, skill.path));
            continue;
        }
        let package = match validate_metadata(&skill)
            .and_then(|_| readable_package(&skill.path, read_roots))
            .and_then(|directory| read_package(&directory.join("SKILL.md"), cancellation))
        {
            Ok(package) => package,
            Err(error) => {
                cancellation.check()?;
                result
                    .diagnostics
                    .push(format!("{} ({}): {error}", skill.name, skill.path));
                continue;
            }
        };
        let is_project = skill.scope == "repo";
        let origin = match skill.scope.as_str() {
            "repo" => project.to_owned(),
            "user" => "Personal".into(),
            "system" => "Built-in".into(),
            "admin" => "Administrator".into(),
            _ => unreachable!("validated scope"),
        };
        let origin = skill
            .plugin_id
            .as_ref()
            .map(|plugin| format!("{origin} · {plugin}"))
            .unwrap_or(origin);
        let mention = skill_mentions::encode(&skill.name, &skill.path, &package.digest)?;
        result.skills.push(AgentSkill {
            name: skill.name,
            description: skill.description,
            path: skill.path,
            origin,
            is_project,
            mention,
        });
    }
    result.skills.sort_by(|left, right| {
        right
            .is_project
            .cmp(&left.is_project)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.origin.cmp(&right.origin))
            .then_with(|| left.path.cmp(&right.path))
    });
    Ok(result)
}

fn validate_metadata(skill: &ProviderSkill) -> Result<(), WorkbenchError> {
    skill_mentions::validate_identity(&skill.name, &skill.path)?;
    if !matches!(skill.scope.as_str(), "repo" | "user" | "system" | "admin") {
        return Err(WorkbenchError::InvalidInput(
            "The skill has an unsupported origin.".into(),
        ));
    }
    Ok(())
}

/// Preserves activation chosen in the comment even when a personal template quotes that comment.
/// Only active source selections authorize replacements; template text cannot activate another skill.
pub(super) fn rewrite_mentions(
    source_body: &str,
    rendered_prompt: &str,
) -> Result<String, WorkbenchError> {
    let selected = skill_mentions::decode(source_body)?;
    let mut rendered = rendered_prompt.to_owned();
    let mut seen = HashSet::new();
    for selection in selected {
        let mention = &source_body[selection.range];
        if !seen.insert(mention) {
            continue;
        }
        if !rendered.contains(mention) {
            return Err(WorkbenchError::Conflict(
                "The rendered prompt no longer contains its selected skill mention.".into(),
            ));
        }
        rendered = rendered.replace(mention, &format!("${}", selection.name));
    }
    Ok(rendered)
}

/// Canonical package resources must fit the same roots granted to provider commands.
fn readable_package(path: &str, roots: &[PathBuf]) -> Result<PathBuf, WorkbenchError> {
    let directory = platform::canonicalize(Path::new(path).parent().ok_or_else(|| {
        WorkbenchError::InvalidInput("The skill has no package directory.".into())
    })?)?;
    if !roots.iter().any(|root| directory.starts_with(root)) {
        return Err(WorkbenchError::Unavailable(
            "This skill's resources are outside the permitted filesystem read roots.".into(),
        ));
    }
    Ok(directory)
}

/// A background rewrite must not remove, change or introduce explicit skill activations in the draft.
pub(super) fn validate_refined_mentions(
    original: &str,
    refined: &str,
) -> Result<(), WorkbenchError> {
    let mentions = |body: &str| -> Result<Vec<String>, WorkbenchError> {
        let mut values: Vec<_> = skill_mentions::decode(body)?
            .into_iter()
            .map(|selection| body[selection.range].to_owned())
            .collect();
        values.sort();
        Ok(values)
    };
    if mentions(original)? != mentions(refined)? {
        return Err(WorkbenchError::Conflict(
            "Refinement changed an explicit skill selection. Your original draft was kept.".into(),
        ));
    }
    Ok(())
}

/// Revalidates original provider package authority immediately before dispatch without copying evidence.
pub(super) fn validate_mentions(
    body: &str,
    configuration: &AgentConfiguration,
    repository: &RepositoryContext,
    scratch: &Path,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    cancellation.check()?;
    let selections = skill_mentions::decode(body)?;
    if selections.is_empty() {
        return Ok(());
    }
    let response = discover(
        Some(Path::new(&configuration.executable_path)),
        &configuration.switches(),
        repository,
        scratch,
        cancellation,
    )?;
    resolve(
        &selections,
        &response.skills,
        &policy::skill_read_roots(&configuration.switches(), &repository.root)?,
        cancellation,
    )?;
    Ok(())
}

/// Capture validates fresh provider membership and the UI-pinned digest before creating evidence.
/// Provider input uses the original catalog path because arbitrary copied paths are not a verified API.
pub(super) fn capture_mentions(
    body: &str,
    configuration: &AgentConfiguration,
    repository: &RepositoryContext,
    destination: &Path,
    cancellation: &Cancellation,
) -> Result<PreparedSkills, WorkbenchError> {
    cancellation.check()?;
    let selections = skill_mentions::decode(body)?;
    if selections.is_empty() {
        return Ok(PreparedSkills {
            text: body.into(),
            inputs: Vec::new(),
        });
    }
    let response = discover(
        Some(Path::new(&configuration.executable_path)),
        &configuration.switches(),
        repository,
        &destination.join("skill-discovery"),
        cancellation,
    )?;
    let packages = resolve(
        &selections,
        &response.skills,
        &policy::skill_read_roots(&configuration.switches(), &repository.root)?,
        cancellation,
    )?;
    let mut text = body.to_owned();
    for selection in selections.iter().rev() {
        text.replace_range(selection.range.clone(), &format!("${}", selection.name));
    }
    let mut inputs = Vec::new();
    for (selection, package) in packages {
        cancellation.check()?;
        let path = destination.join("skills").join(&package.digest);
        if !path.exists() {
            fs::create_dir_all(&path)?;
            for file in &package.files {
                cancellation.check()?;
                let target = files::os_path(&path, &file.relative);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut output = platform::create_file(
                    &target,
                    FileCreation::New,
                    if file.executable {
                        AccessMode::OWNER_READ_EXECUTE
                    } else {
                        AccessMode::OWNER_READ
                    },
                )?;
                output.write_all(&file.bytes)?;
                output.sync_all()?;
            }
        }
        let evidence = read_package(&path.join("SKILL.md"), cancellation)?;
        if evidence.digest != package.digest {
            return Err(WorkbenchError::Conflict(
                "Captured skill evidence does not match the selected package.".into(),
            ));
        }
        inputs.push(json!({"type":"skill","name":selection.name,"path":selection.path}));
    }
    Ok(PreparedSkills { text, inputs })
}

/// Supplies explicitly selected, digest-verified capture packages to a text-only provider.
/// It reads immutable capture evidence, never the live catalog path. Supporting files remain
/// inside the same package directory, where the provider's ordinary file policy still applies.
pub(super) fn captured_instructions(
    body: &str,
    capture: &Path,
    cancellation: &Cancellation,
) -> Result<Vec<Value>, WorkbenchError> {
    let selections = skill_mentions::decode(body)?;
    if selections.len() > 16 {
        return Err(WorkbenchError::Limit(
            "A message can select at most 16 skills.".into(),
        ));
    }
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for selection in selections {
        cancellation.check()?;
        if !seen.insert((selection.path, selection.digest.clone())) {
            continue;
        }
        let directory = platform::canonicalize(capture)?
            .join("skills")
            .join(&selection.digest);
        if platform::canonicalize(&directory)? != directory {
            return Err(WorkbenchError::Conflict(
                "The captured skill package location changed.".into(),
            ));
        }
        let package = read_package(&directory.join("SKILL.md"), cancellation)?;
        if package.digest != selection.digest {
            return Err(WorkbenchError::Conflict(
                "The captured skill package changed. No agent prompt was sent.".into(),
            ));
        }
        result.push(json!({"name":selection.name,"package_directory":directory,"instructions":package.instructions}));
    }
    Ok(result)
}

fn resolve<'a>(
    selections: &'a [SkillMention],
    skills: &[ProviderSkill],
    read_roots: &[PathBuf],
    cancellation: &Cancellation,
) -> Result<Vec<(&'a SkillMention, Package)>, WorkbenchError> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    let mut total_files = 0usize;
    let mut total_bytes = 0u64;
    if selections.len() > 16 {
        return Err(WorkbenchError::Limit(
            "A message can select at most 16 skills.".into(),
        ));
    }
    for selection in selections {
        cancellation.check()?;
        let skill = skills
            .iter()
            .find(|skill| skill.name == selection.name && skill.path == selection.path)
            .ok_or_else(|| {
                WorkbenchError::Unavailable(format!(
                    "Selected skill ${} is no longer available at {}. Select it again.",
                    selection.name, selection.path
                ))
            })?;
        if !skill.enabled {
            return Err(WorkbenchError::Unavailable(format!(
                "Selected skill ${} is disabled. Enable it or remove the selection.",
                selection.name
            )));
        }
        validate_metadata(skill)?;
        if !seen.insert((&selection.path, &selection.digest)) {
            continue;
        }
        let directory = readable_package(&skill.path, read_roots)?;
        let package = read_package(&directory.join("SKILL.md"), cancellation)?;
        if package.digest != selection.digest {
            return Err(WorkbenchError::Conflict(format!(
                "Selected skill ${} changed. Remove the selection and choose it again to review the current package.",
                selection.name
            )));
        }
        total_files += package.files.len();
        total_bytes += package
            .files
            .iter()
            .map(|file| file.bytes.len() as u64)
            .sum::<u64>();
        if total_files > PACKAGE_FILES || total_bytes > PACKAGE_BYTES {
            return Err(WorkbenchError::Limit(
                "Selected skills together exceed 256 files or 8 MiB.".into(),
            ));
        }
        result.push((selection, package));
    }
    Ok(result)
}

fn read_package(path: &Path, cancellation: &Cancellation) -> Result<Package, WorkbenchError> {
    let parent = path.parent().ok_or_else(|| {
        WorkbenchError::InvalidInput("The skill has no package directory.".into())
    })?;
    // Codex permits a symlinked package root. Descendants are still descriptor-relative and no-follow.
    let (directory, identity) = files::canonical_directory(parent)?;
    let root = files::open_root(&directory, Some(&identity))?;
    let mut entries = Vec::new();
    let mut pending: Vec<Option<SpecPath>> = vec![None];
    let mut total = 0u64;
    let mut visited = 0usize;
    while let Some(relative) = pending.pop() {
        cancellation.check()?;
        let folder = match &relative {
            None => root.try_clone()?,
            Some(relative) => files::open_relative(&root, relative, true)?,
        };
        for name in files::names_with_cancellation(&folder, cancellation)? {
            cancellation.check()?;
            visited += 1;
            if visited > PACKAGE_FILES * 2 {
                return Err(WorkbenchError::Limit(
                    "A skill package has too many entries (512 maximum).".into(),
                ));
            }
            let child_relative = match &relative {
                None => SpecPath::name(&name)?,
                Some(relative) => relative.join(&name)?,
            };
            let child = files::open_child(&folder, &name, false)?;
            let metadata = child.metadata()?;
            if metadata.is_dir() {
                if child_relative.depth() > 32 {
                    return Err(WorkbenchError::Limit(
                        "A skill package exceeds 32 directory levels.".into(),
                    ));
                }
                pending.push(Some(child_relative));
                continue;
            }
            if !metadata.is_file() {
                return Err(WorkbenchError::InvalidInput(format!(
                    "Skill resource {child_relative} is not a regular file."
                )));
            }
            if entries.len() >= PACKAGE_FILES {
                return Err(WorkbenchError::Limit(
                    "A skill package exceeds 256 files.".into(),
                ));
            }
            let bytes = files::read_verified_with_cancellation(
                &root,
                &child_relative,
                PACKAGE_BYTES.saturating_sub(total),
                cancellation,
            )?;
            total += bytes.len() as u64;
            if total > PACKAGE_BYTES {
                return Err(WorkbenchError::Limit(
                    "A skill package exceeds 8 MiB.".into(),
                ));
            }
            entries.push(PackageFile {
                relative: child_relative,
                bytes,
                executable: platform::is_executable(&metadata),
            });
        }
    }
    // Name by name, as the package digest has always been ordered.
    entries.sort_by(|left, right| left.relative.names().cmp(right.relative.names()));
    let instructions = entries
        .iter()
        .find(|entry| entry.relative.as_str() == "SKILL.md")
        .ok_or_else(|| WorkbenchError::NotFound("The skill package has no SKILL.md.".into()))?;
    let instructions = std::str::from_utf8(&instructions.bytes)
        .map_err(|_| WorkbenchError::InvalidEncoding("SKILL.md must contain UTF-8 text.".into()))?
        .to_owned();
    let mut digest_input = Vec::new();
    for entry in &entries {
        let name = entry.relative.as_str();
        digest_input.extend_from_slice(&(name.len() as u64).to_le_bytes());
        digest_input.extend_from_slice(name.as_bytes());
        digest_input.push(u8::from(entry.executable));
        digest_input.extend_from_slice(&(entry.bytes.len() as u64).to_le_bytes());
        digest_input.extend_from_slice(&entry.bytes);
    }
    files::open_root(&directory, Some(&identity))?;
    if platform::canonicalize(parent)? != directory {
        return Err(WorkbenchError::Conflict(
            "The skill package location changed while being read.".into(),
        ));
    }
    Ok(Package {
        digest: files::digest(&digest_input),
        files: entries,
        instructions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skill_mentions::{MARKER, decode as selections, encode_path};

    /// Disposable package fixtures contain real files and are always removed after a test.
    struct Fixture {
        root: PathBuf,
    }
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("peer-skills-{}", uuid::Uuid::new_v4()));
            fs::create_dir(&root).unwrap();
            Self {
                root: crate::platform::canonicalize(&root).unwrap(),
            }
        }
        fn skill(&self, directory: &str, name: &str, scope: &str) -> ProviderSkill {
            let path = self.root.join(directory);
            fs::create_dir_all(path.join("references")).unwrap();
            fs::write(
                path.join("SKILL.md"),
                format!(
                    "---\nname: {name}\ndescription: A test skill\n---\nRead references/rules.md.\n"
                ),
            )
            .unwrap();
            fs::write(path.join("references/rules.md"), "Exact rules").unwrap();
            ProviderSkill {
                name: name.into(),
                description: "A test skill".into(),
                path: files::path_string(&path.join("SKILL.md")).unwrap(),
                scope: scope.into(),
                enabled: true,
                plugin_id: None,
            }
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn catalog_preserves_duplicate_names_puts_project_first_and_reports_disabled_packages() {
        let fixture = Fixture::new();
        let personal = fixture.skill("personal", "duplicate", "user");
        let project = fixture.skill("project", "duplicate", "repo");
        let mut disabled = fixture.skill("disabled", "disabled", "user");
        disabled.enabled = false;
        let result = catalog(
            SkillEntry {
                cwd: fixture.root.to_string_lossy().into_owned(),
                skills: vec![personal, project, disabled],
                errors: vec![],
            },
            "example-storefront",
            std::slice::from_ref(&fixture.root),
            &Cancellation::new(),
        )
        .unwrap();
        assert_eq!(result.skills.len(), 2);
        assert_eq!(result.skills[0].origin, "example-storefront");
        assert!(result.skills[0].is_project);
        assert_eq!(result.skills[1].origin, "Personal");
        assert_ne!(result.skills[0].mention, result.skills[1].mention);
        assert!(result.diagnostics[0].contains("disabled"));
    }

    #[test]
    fn only_active_markdown_links_activate_and_encoded_paths_round_trip() {
        let path = "/tmp/a space/#percent%/навигација/SKILL.md";
        let mention = format!("[$test](<{}{MARKER}{}>)", encode_path(path), "a".repeat(64));
        let body = format!(
            "Before {mention} after\n\n`{mention}`\n\n```\n{mention}\n```\n\n> {mention}\n"
        );
        let parsed = selections(&body).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].path, path);
        assert_eq!(&body[parsed[0].range.clone()], mention);
        assert!(selections("Just $test and $HOME").unwrap().is_empty());
        assert!(selections("[$test](</tmp/SKILL.md#peer-skill=bad>)").is_err());
    }

    #[test]
    fn selected_package_changes_disable_and_disappearance_are_rejected() {
        let fixture = Fixture::new();
        let mut skill = fixture.skill("source", "test", "user");
        let digest = read_package(Path::new(&skill.path), &Cancellation::new())
            .unwrap()
            .digest;
        let mention = format!("[$test](<{}{MARKER}{digest}>)", encode_path(&skill.path));
        let selected = selections(&mention).unwrap();
        assert!(
            resolve(
                &selected,
                std::slice::from_ref(&skill),
                std::slice::from_ref(&fixture.root),
                &Cancellation::new()
            )
            .is_ok()
        );
        fs::write(
            fixture.root.join("source/references/rules.md"),
            "Changed rules",
        )
        .unwrap();
        assert!(matches!(
            resolve(
                &selected,
                std::slice::from_ref(&skill),
                std::slice::from_ref(&fixture.root),
                &Cancellation::new()
            ),
            Err(WorkbenchError::Conflict(_))
        ));
        skill.enabled = false;
        assert!(matches!(
            resolve(
                &selected,
                &[skill],
                std::slice::from_ref(&fixture.root),
                &Cancellation::new()
            ),
            Err(WorkbenchError::Unavailable(_))
        ));
        assert!(
            resolve(
                &selected,
                &[],
                std::slice::from_ref(&fixture.root),
                &Cancellation::new()
            )
            .is_err()
        );
    }

    #[test]
    fn package_reads_reject_symlink_escape_and_enforce_cancellation_and_file_budget() {
        let fixture = Fixture::new();
        let skill = fixture.skill("source", "test", "user");
        fs::write(fixture.root.join("outside"), "private").unwrap();
        crate::platform::symlink(
            fixture.root.join("outside"),
            fixture.root.join("source/escape"),
        )
        .unwrap();
        assert!(read_package(Path::new(&skill.path), &Cancellation::new()).is_err());
        fs::remove_file(fixture.root.join("source/escape")).unwrap();
        assert!(read_package(Path::new(&skill.path), &Cancellation::after_checkpoints(0)).is_err());
        for index in 0..PACKAGE_FILES {
            fs::write(fixture.root.join(format!("source/file-{index}")), "x").unwrap();
        }
        assert!(matches!(
            read_package(Path::new(&skill.path), &Cancellation::new()),
            Err(WorkbenchError::Limit(_))
        ));
    }

    #[test]
    fn symlinked_package_root_preserves_resources_and_digest() {
        let fixture = Fixture::new();
        let skill = fixture.skill("source", "test", "user");
        crate::platform::symlink(fixture.root.join("source"), fixture.root.join("alias")).unwrap();
        let original = read_package(Path::new(&skill.path), &Cancellation::new())
            .unwrap()
            .digest;
        assert_eq!(
            original,
            read_package(&fixture.root.join("alias/SKILL.md"), &Cancellation::new())
                .unwrap()
                .digest
        );
        assert_eq!(
            fs::read(fixture.root.join("alias/references/rules.md")).unwrap(),
            b"Exact rules"
        );
    }

    #[cfg_attr(not(unix), ignore = "no executable bit on Windows (T1.2)")]
    #[test]
    fn resource_executable_mode_changes_affect_digest() {
        let fixture = Fixture::new();
        let skill = fixture.skill("source", "test", "user");
        let original = read_package(Path::new(&skill.path), &Cancellation::new())
            .unwrap()
            .digest;
        crate::platform::fixtures::make_executable(
            &fixture.root.join("source/references/rules.md"),
        );
        assert_ne!(
            original,
            read_package(Path::new(&skill.path), &Cancellation::new())
                .unwrap()
                .digest
        );
    }

    #[test]
    fn capture_preserves_resources_and_original_provider_path_while_rewriting_selection() {
        let fixture = Fixture::new();
        let skill = fixture.skill("source", "test", "user");
        fs::create_dir(fixture.root.join(".git")).unwrap();
        fs::write(fixture.root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let spec = fixture.root.join("spec");
        fs::create_dir(&spec).unwrap();
        fs::write(spec.join("README.md"), "# Specification").unwrap();
        let app = Workbench::new(fixture.root.join("state").to_str().unwrap()).unwrap();
        let specification = app.open_specification(spec.to_str().unwrap()).unwrap();
        let repository = RepositoryContext::resolve_registered(
            &app.writer().unwrap().store.connection,
            &specification.id,
            &spec,
        )
        .unwrap();
        let result = json!({"data":[{"cwd":spec,"skills":[{"name":skill.name,"description":skill.description,"path":skill.path,"scope":skill.scope,"enabled":true}],"errors":[]}]});
        let executable = crate::test_support::fake_provider::install(
            &fixture.root,
            "provider",
            &json!({
                "rules": [{"method": "initialize", "steps": [{"respond": {}}]}],
                "default": [{"respond": result}]
            }),
        );
        let configuration = AgentConfiguration {
            executable_path: executable.to_string_lossy().into_owned(),
            model: crate::agent::ModelRef::codex("unused"),
            reasoning_effort: "low".into(),
            mcp_servers_enabled: false,
            plugins_enabled: false,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let package = read_package(Path::new(&skill.path), &Cancellation::new()).unwrap();
        let mention = format!(
            "[$test](<{}{MARKER}{}>)",
            encode_path(&skill.path),
            package.digest
        );
        let body = format!("Use {mention} now.");
        let destination = fixture.root.join("capture");
        let result = capture_mentions(
            &body,
            &configuration,
            &repository,
            &destination,
            &Cancellation::new(),
        )
        .unwrap();
        assert_eq!(result.text, "Use $test now.");
        assert_eq!(
            result.inputs,
            vec![json!({"type":"skill","name":"test","path":skill.path})]
        );
        assert_eq!(
            fs::read(
                destination
                    .join("skills")
                    .join(&package.digest)
                    .join("references/rules.md")
            )
            .unwrap(),
            b"Exact rules"
        );
        fs::write(
            fixture.root.join("source/references/rules.md"),
            "Changed rules",
        )
        .unwrap();
        assert!(matches!(
            validate_mentions(
                &body,
                &configuration,
                &repository,
                &fixture.root.join("recheck"),
                &Cancellation::new()
            ),
            Err(WorkbenchError::Conflict(_))
        ));
        let mut unavailable = configuration;
        unavailable.executable_path = "/missing/provider".into();
        let plain = capture_mentions(
            "Ordinary text",
            &unavailable,
            &repository,
            &fixture.root.join("unused"),
            &Cancellation::new(),
        )
        .unwrap();
        assert!(plain.inputs.is_empty());
        assert!(!fixture.root.join("unused").exists());
    }

    #[test]
    fn captured_skill_instructions_use_verified_evidence_and_refuse_changed_resources() {
        let fixture = Fixture::new();
        let skill = fixture.skill("source", "selected", "user");
        let package = read_package(Path::new(&skill.path), &Cancellation::new()).unwrap();
        let mention = skill_mentions::encode(&skill.name, &skill.path, &package.digest).unwrap();
        let capture = fixture.root.join("capture");
        fs::create_dir_all(capture.join("skills")).unwrap();
        let captured = capture.join("skills").join(&package.digest);
        fs::rename(fixture.root.join("source"), &captured).unwrap();
        let selected = captured_instructions(&mention, &capture, &Cancellation::new()).unwrap();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0]["name"], "selected");
        assert!(
            selected[0]["instructions"]
                .as_str()
                .unwrap()
                .contains("Read references/rules.md.")
        );
        assert_eq!(selected[0]["package_directory"], json!(captured));
        assert!(
            !Path::new(&skill.path).exists(),
            "live source is not required"
        );
        fs::write(
            captured.join("references/rules.md"),
            "Changed after capture",
        )
        .unwrap();
        assert!(matches!(
            captured_instructions(&mention, &capture, &Cancellation::new()),
            Err(WorkbenchError::Conflict(_))
        ));
    }

    #[test]
    fn selected_packages_share_one_aggregate_resource_budget() {
        let fixture = Fixture::new();
        let one = fixture.skill("one", "one", "user");
        let two = fixture.skill("two", "two", "user");
        for directory in ["one", "two"] {
            for index in 0..128 {
                fs::write(
                    fixture
                        .root
                        .join(directory)
                        .join(format!("resource-{index}")),
                    "x",
                )
                .unwrap();
            }
        }
        let mentions = [&one, &two]
            .into_iter()
            .map(|skill| {
                let package = read_package(Path::new(&skill.path), &Cancellation::new()).unwrap();
                format!(
                    "[${}](<{}{MARKER}{}>)",
                    skill.name,
                    encode_path(&skill.path),
                    package.digest
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        let selected = selections(&mentions).unwrap();
        assert!(matches!(
            resolve(
                &selected,
                &[one, two],
                std::slice::from_ref(&fixture.root),
                &Cancellation::new()
            ),
            Err(WorkbenchError::Limit(_))
        ));
    }

    #[test]
    fn source_activation_survives_quoted_and_fenced_personal_templates() {
        let mention = format!("[$test](</project/SKILL.md{MARKER}{}>)", "a".repeat(64));
        let source = format!("Use {mention} please.");
        for (prefix, suffix) in [("> ", ""), ("Answer:\n```text\n", "\n```")] {
            let rendered = format!("{prefix}{source}{suffix}");
            assert!(selections(&rendered).unwrap().is_empty());
            assert_eq!(
                rewrite_mentions(&source, &rendered).unwrap(),
                format!("{prefix}Use $test please.{suffix}")
            );
        }
        let quoted_source = format!("`{mention}`");
        assert_eq!(
            rewrite_mentions(&quoted_source, &quoted_source).unwrap(),
            quoted_source
        );
        assert_eq!(
            rewrite_mentions("Ordinary comment", &format!("Ordinary comment {mention}")).unwrap(),
            format!("Ordinary comment {mention}")
        );
        assert!(rewrite_mentions(&source, "No selected comment").is_err());
    }

    #[cfg_attr(not(unix), ignore = "requires the Unix symlink fixture")]
    #[test]
    fn catalog_and_submission_follow_runtime_read_roots() {
        let fixture = Fixture::new();
        let local = fixture.skill("project/local", "local", "repo");
        let external = fixture.skill("plugin/external", "external", "user");
        let roots = vec![fixture.root.join("project")];
        let package = read_package(Path::new(&external.path), &Cancellation::new()).unwrap();
        let mention = format!(
            "[$external](<{}{MARKER}{}>)",
            encode_path(&external.path),
            package.digest
        );
        let selected = selections(&mention).unwrap();
        assert!(matches!(
            resolve(
                &selected,
                std::slice::from_ref(&external),
                &roots,
                &Cancellation::new()
            ),
            Err(WorkbenchError::Unavailable(_))
        ));
        crate::platform::symlink(
            fixture.root.join("plugin/external"),
            fixture.root.join("project/linked"),
        )
        .unwrap();
        assert!(
            readable_package(
                fixture
                    .root
                    .join("project/linked/SKILL.md")
                    .to_str()
                    .unwrap(),
                &roots
            )
            .is_err()
        );
        assert!(readable_package(&local.path, &roots).is_ok());
        let account_roots =
            policy::skill_read_roots(&SessionSwitches::default(), &roots[0]).unwrap();
        assert!(matches!(
            resolve(
                &selected,
                std::slice::from_ref(&external),
                &account_roots,
                &Cancellation::new(),
            ),
            Err(WorkbenchError::Unavailable(_))
        ));
        // This package becomes readable only when it belongs to the actual repository root.
        let repository_roots =
            policy::skill_read_roots(&SessionSwitches::default(), &fixture.root).unwrap();
        let resolved = resolve(
            &selected,
            std::slice::from_ref(&external),
            &repository_roots,
            &Cancellation::new(),
        )
        .unwrap();
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].1.digest, package.digest);
        let result = catalog(
            SkillEntry {
                cwd: roots[0].to_string_lossy().into_owned(),
                skills: vec![local, external],
                errors: vec![],
            },
            "Project",
            &roots,
            &Cancellation::new(),
        )
        .unwrap();
        assert_eq!(result.skills.len(), 1);
        assert_eq!(result.skills[0].name, "local");
        assert_eq!(result.diagnostics.len(), 1);
        assert!(result.diagnostics[0].contains("outside the permitted filesystem read roots"));
    }

    /// Runs the installed provider's metadata endpoint with disposable home/config, never a model turn.
    #[test]
    #[ignore = "requires a runnable installed Codex app-server; no model service is contacted"]
    fn real_codex_lists_project_and_personal_duplicate_names_without_a_turn() {
        let fixture = Fixture::new();
        let project = fixture.root.join("repo");
        fs::create_dir_all(project.join("spec")).unwrap();
        fs::create_dir(project.join(".git")).unwrap();
        fs::write(project.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(project.join("spec/README.md"), "# Test specification").unwrap();
        let project_skill = fixture.skill("repo/.agents/skills/shared", "shared-test", "repo");
        let personal_skill = fixture.skill("home/.codex/skills/shared", "shared-test", "user");
        let executable = crate::agent::providers::codex::executable::default_executable().unwrap();
        crate::agent::providers::codex::executable::verify_binary(&executable).unwrap();
        let wrapper = fixture.root.join("provider");
        let quote = |path: &Path| format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"));
        fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\nexport HOME={}\nexport CODEX_HOME={}\nexec {} \"$@\"\n",
                quote(&fixture.root.join("home")),
                quote(&fixture.root.join("home/.codex")),
                quote(&executable)
            ),
        )
        .unwrap();
        crate::platform::fixtures::make_executable(&wrapper);
        let app = Workbench::new(fixture.root.join("state").to_str().unwrap()).unwrap();
        let specification = app
            .open_specification(project.join("spec").to_str().unwrap())
            .unwrap();
        let repository = RepositoryContext::resolve_registered(
            &app.writer().unwrap().store.connection,
            &specification.id,
            &project.join("spec"),
        )
        .unwrap();
        let configuration = AgentConfiguration {
            executable_path: wrapper.to_string_lossy().into_owned(),
            model: crate::agent::ModelRef::codex("unused"),
            reasoning_effort: "low".into(),
            mcp_servers_enabled: false,
            plugins_enabled: false,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let response = discover(
            Some(Path::new(&configuration.executable_path)),
            &configuration.switches(),
            &repository,
            &fixture.root.join("scratch"),
            &Cancellation::new(),
        )
        .unwrap();
        assert!(response.errors.is_empty());
        assert!(
            response
                .skills
                .iter()
                .any(|skill| skill.path == project_skill.path && skill.scope == "repo")
        );
        assert!(
            response
                .skills
                .iter()
                .any(|skill| skill.path == personal_skill.path && skill.scope == "user")
        );
        assert_eq!(
            response
                .skills
                .iter()
                .filter(|skill| skill.name == "shared-test")
                .count(),
            2
        );
    }
}
