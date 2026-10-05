//! Codex owns discovery; this module binds explicit Markdown selections to verified package bytes.
use super::{
    AgentConfiguration, persistence, policy, repository::RepositoryContext, transport::Transport,
};
use crate::{Cancellation, Workbench, WorkbenchError, files};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::ops::Range;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

const PACKAGE_FILES: usize = 256;
const PACKAGE_BYTES: u64 = 8 * 1024 * 1024;
const CATALOG_LIMIT: usize = 2_000;
const MARKER: &str = "#peer-skill=";

/// A selectable provider skill retains its exact path; names need not be unique.
#[derive(Clone, Debug, serde::Serialize)]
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
pub struct SkillCatalog {
    pub skills: Vec<AgentSkill>,
    pub diagnostics: Vec<String>,
}

/// Provider input retains original catalog paths; copied packages are immutable review evidence.
pub(super) struct PreparedSkills {
    pub text: String,
    pub inputs: Vec<Value>,
}

/// Required provider metadata is decoded explicitly; malformed entries cannot become selections.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProviderSkill {
    name: String,
    description: String,
    path: String,
    scope: String,
    enabled: bool,
    plugin_id: Option<String>,
}

/// Discovery is partitioned by cwd, including parse failures surfaced by Codex.
#[derive(Deserialize)]
struct SkillEntry {
    cwd: String,
    skills: Vec<ProviderSkill>,
    errors: Vec<SkillError>,
}

/// A path-qualified provider parsing error is displayed without interpreting it as an instruction.
#[derive(Deserialize)]
struct SkillError {
    path: String,
    message: String,
}

/// One exact provider response can contain multiple requested working directories.
#[derive(Deserialize)]
struct SkillResponse {
    data: Vec<SkillEntry>,
}

/// An active Markdown selection stores the source range independently from its decoded path.
#[derive(Debug)]
struct Selection {
    range: Range<usize>,
    name: String,
    path: String,
    digest: String,
}

/// Regular package files retain executable bits because scripts must preserve their meaning.
struct PackageFile {
    relative: PathBuf,
    bytes: Vec<u8>,
    executable: bool,
}

/// A bounded, descriptor-read package is the single source for digesting and evidence capture.
struct Package {
    digest: String,
    files: Vec<PackageFile>,
}

impl Workbench {
    /// Global refinement settings can select personal skills without an open specification.
    /// A selected specification also supplies its project catalog; neither path starts a model turn.
    pub fn discover_refinement_skills(
        &self,
        specification_id: Option<&str>,
        cancellation: &Cancellation,
    ) -> Result<SkillCatalog, WorkbenchError> {
        let _temporary_files = self.temporary_files_lease()?;
        if let Some(id) = specification_id {
            return self.discover_skills(id, cancellation);
        }
        cancellation.check()?;
        let (configuration, scratch) = {
            let state = self.writer()?;
            (
                persistence::configuration(&state.store)?,
                state.store.directory.join("skill-discovery/global"),
            )
        };
        fs::create_dir_all(&scratch)?;
        let (cwd, identity) = files::canonical_directory(&scratch)?;
        let mut response = discover_at(configuration.as_ref(), &cwd, &cwd, cancellation)?;
        files::open_root(&cwd, Some(&identity))?;
        // The app-owned metadata cwd must not make ancestor project skills globally selectable.
        response.skills.retain(|skill| skill.scope != "repo");
        let roots = policy::skill_read_roots(configuration.as_ref(), &cwd)?
            .into_iter()
            .filter(|root| root != &cwd)
            .collect::<Vec<_>>();
        catalog(response, "", &roots, cancellation)
    }

    /// Starts only Codex metadata discovery for this specification, then verifies selectable packages.
    /// Cancellation terminates the metadata child and stops bounded filesystem reads.
    pub fn discover_skills(
        &self,
        specification_id: &str,
        cancellation: &Cancellation,
    ) -> Result<SkillCatalog, WorkbenchError> {
        let _temporary_files = self.temporary_files_lease()?;
        cancellation.check()?;
        let (configuration, repository, scratch, project_name) =
            self.skill_context(specification_id)?;
        if configuration
            .as_ref()
            .is_some_and(|value| !value.skills_enabled)
        {
            return Ok(SkillCatalog {
                skills: Vec::new(),
                diagnostics: vec!["Skills are disabled in Provider Settings.".into()],
            });
        }
        let response = discover(configuration.as_ref(), &repository, &scratch, cancellation)?;
        catalog(
            response,
            &project_name,
            &policy::skill_read_roots(configuration.as_ref(), &repository.root)?,
            cancellation,
        )
    }

    /// Rechecks selected paths against current provider discovery and refuses changed package bytes.
    /// Plain text and quoted/code examples do not start a provider or read skill files.
    pub fn validate_skill_mentions(
        &self,
        specification_id: &str,
        body: &str,
        cancellation: &Cancellation,
    ) -> Result<(), WorkbenchError> {
        let _temporary_files = self.temporary_files_lease()?;
        cancellation.check()?;
        let selections = selections(body)?;
        if selections.is_empty() {
            return Ok(());
        }
        let (configuration, repository, scratch, _) = self.skill_context(specification_id)?;
        let response = discover(configuration.as_ref(), &repository, &scratch, cancellation)?;
        resolve(
            &selections,
            &response.skills,
            &policy::skill_read_roots(configuration.as_ref(), &repository.root)?,
            cancellation,
        )?;
        Ok(())
    }

    fn skill_context(
        &self,
        specification_id: &str,
    ) -> Result<
        (
            Option<AgentConfiguration>,
            RepositoryContext,
            PathBuf,
            String,
        ),
        WorkbenchError,
    > {
        // Rows come from the published catalog and the read pool; the folder checks and the
        // repository walk run with no lock or connection held.
        let catalog = self.core.catalog();
        let specification = crate::specification(&catalog, specification_id)?;
        let (identity, project) = {
            let reads = self.core.reads()?;
            (
                crate::storage::spec_identity(&reads, specification_id)?,
                RepositoryContext::registered_project(&reads, specification_id)?,
            )
        };
        let configuration =
            persistence::configuration_at(self.core.directory(), || self.core.reads())?;
        files::open_root(Path::new(&specification.path), Some(&identity))?;
        let repository = RepositoryContext::resolve(project, Path::new(&specification.path))?;
        let project_name = specification
            .project_id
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
            configuration,
            repository,
            self.core.directory().join("skill-discovery"),
            project_name,
        ))
    }
}

fn discover(
    configuration: Option<&AgentConfiguration>,
    repository: &RepositoryContext,
    scratch: &Path,
    cancellation: &Cancellation,
) -> Result<SkillEntry, WorkbenchError> {
    repository.verify()?;
    let result = discover_at(
        configuration,
        &repository.working_directory,
        scratch,
        cancellation,
    )?;
    repository.verify()?;
    Ok(result)
}

/// Metadata discovery owns only its child process and scratch directory, independent of execution grants.
fn discover_at(
    configuration: Option<&AgentConfiguration>,
    working_directory: &Path,
    scratch: &Path,
    cancellation: &Cancellation,
) -> Result<SkillEntry, WorkbenchError> {
    cancellation.check()?;
    if configuration.is_some_and(|value| !value.skills_enabled) {
        return Err(WorkbenchError::Unavailable(
            "Skills are disabled in Provider Settings.".into(),
        ));
    }
    fs::create_dir_all(scratch)?;
    let scratch = scratch.canonicalize()?;
    let executable = configuration
        .map(|value| PathBuf::from(&value.executable_path))
        .unwrap_or_else(policy::default_executable);
    policy::verify_binary(&executable)?;
    let mut overrides = policy::base_overrides();
    if configuration.is_some_and(|value| !value.plugins_enabled) {
        overrides.push(("features.plugins".into(), "false".into()));
    }
    let mut transport = Transport::spawn(
        &executable,
        working_directory,
        &scratch,
        &overrides,
        &cancellation.into(),
        configuration.is_some_and(|value| value.debug_diagnostics),
    )?;
    let response: SkillResponse = serde_json::from_value(transport.request(
        "skills/list",
        json!({"cwds":[working_directory],"forceReload":true}),
    )?)?;
    let mut entries = response.data.into_iter();
    let entry = entries.next().ok_or_else(|| {
        WorkbenchError::Unavailable(
            "Codex returned no skill catalog for the requested directory.".into(),
        )
    })?;
    if entries.next().is_some() || Path::new(&entry.cwd) != working_directory {
        return Err(WorkbenchError::Unavailable(
            "Codex returned a skill catalog for a different working directory.".into(),
        ));
    }
    if entry.skills.len() > CATALOG_LIMIT {
        return Err(WorkbenchError::Limit(
            "The Codex skill catalog exceeds 2,000 entries.".into(),
        ));
    }
    cancellation.check()?;
    Ok(entry)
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
        let mention = format!(
            "[${}](<{}{MARKER}{}>)",
            skill.name,
            encode_path(&skill.path),
            package.digest
        );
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
    if skill.name.is_empty()
        || skill.name.len() > 256
        || !skill
            .name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
    {
        return Err(WorkbenchError::InvalidInput(
            "The skill has an unsupported invocation name.".into(),
        ));
    }
    let path = Path::new(&skill.path);
    if !path.is_absolute()
        || path.file_name().is_none_or(|name| name != "SKILL.md")
        || skill.path.chars().any(char::is_control)
    {
        return Err(WorkbenchError::InvalidInput(
            "The skill must identify an absolute SKILL.md path.".into(),
        ));
    }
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
    let selected = selections(source_body)?;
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
    let directory = Path::new(path)
        .parent()
        .ok_or_else(|| WorkbenchError::InvalidInput("The skill has no package directory.".into()))?
        .canonicalize()?;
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
        let mut values: Vec<_> = selections(body)?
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
    let selections = selections(body)?;
    if selections.is_empty() {
        return Ok(());
    }
    let response = discover(Some(configuration), repository, scratch, cancellation)?;
    resolve(
        &selections,
        &response.skills,
        &policy::skill_read_roots(Some(configuration), &repository.root)?,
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
    let selections = selections(body)?;
    if selections.is_empty() {
        return Ok(PreparedSkills {
            text: body.into(),
            inputs: Vec::new(),
        });
    }
    let response = discover(
        Some(configuration),
        repository,
        &destination.join("skill-discovery"),
        cancellation,
    )?;
    let packages = resolve(
        &selections,
        &response.skills,
        &policy::skill_read_roots(Some(configuration), &repository.root)?,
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
                let target = path.join(&file.relative);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut output = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(if file.executable { 0o500 } else { 0o400 })
                    .open(&target)?;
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

fn resolve<'a>(
    selections: &'a [Selection],
    skills: &[ProviderSkill],
    read_roots: &[PathBuf],
    cancellation: &Cancellation,
) -> Result<Vec<(&'a Selection, Package)>, WorkbenchError> {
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

fn selections(body: &str) -> Result<Vec<Selection>, WorkbenchError> {
    let mut result = Vec::new();
    let mut quoted = 0usize;
    let mut current: Option<(Range<usize>, String, String)> = None;
    for (event, range) in Parser::new(body).into_offset_iter() {
        match event {
            Event::Start(Tag::BlockQuote(_)) => quoted += 1,
            Event::End(TagEnd::BlockQuote(_)) => quoted = quoted.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. })
                if quoted == 0 && dest_url.contains(MARKER) =>
            {
                current = Some((range, dest_url.to_string(), String::new()));
            }
            Event::Text(text) if current.is_some() => {
                if let Some((_, _, label)) = &mut current {
                    label.push_str(&text);
                }
            }
            Event::End(TagEnd::Link) => {
                if let Some((mut source, destination, label)) = current.take() {
                    source.end = range.end;
                    let Some(name) = label.strip_prefix('$') else {
                        return Err(WorkbenchError::InvalidInput(
                            "A skill selection must have a $skill-name label.".into(),
                        ));
                    };
                    let (path, digest) = destination.rsplit_once(MARKER).ok_or_else(|| {
                        WorkbenchError::InvalidInput("Invalid skill selection.".into())
                    })?;
                    if digest.len() != 64
                        || !digest
                            .bytes()
                            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
                    {
                        return Err(WorkbenchError::InvalidInput(
                            "The selected skill has an invalid package digest. Select it again."
                                .into(),
                        ));
                    }
                    result.push(Selection {
                        range: source,
                        name: name.into(),
                        path: decode_path(path)?,
                        digest: digest.into(),
                    });
                }
            }
            _ => {}
        }
    }
    Ok(result)
}

fn encode_path(path: &str) -> String {
    let mut result = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            result.push(char::from(byte));
        } else {
            result.push_str(&format!("%{byte:02X}"));
        }
    }
    result
}

fn decode_path(path: &str) -> Result<String, WorkbenchError> {
    let mut bytes = Vec::new();
    let mut remaining = path.as_bytes();
    while let Some((&first, rest)) = remaining.split_first() {
        if first == b'%' {
            let value = rest
                .get(..2)
                .and_then(|hex| std::str::from_utf8(hex).ok())
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                .ok_or_else(|| {
                    WorkbenchError::InvalidInput(
                        "The selected skill path has invalid escaping.".into(),
                    )
                })?;
            bytes.push(value);
            remaining = &rest[2..];
        } else {
            bytes.push(first);
            remaining = rest;
        }
    }
    String::from_utf8(bytes).map_err(|_| {
        WorkbenchError::InvalidEncoding("The selected skill path is not UTF-8.".into())
    })
}

fn read_package(path: &Path, cancellation: &Cancellation) -> Result<Package, WorkbenchError> {
    let parent = path.parent().ok_or_else(|| {
        WorkbenchError::InvalidInput("The skill has no package directory.".into())
    })?;
    // Codex permits a symlinked package root. Descendants are still descriptor-relative and no-follow.
    let (directory, identity) = files::canonical_directory(parent)?;
    let root = files::open_root(&directory, Some(&identity))?;
    let mut entries = Vec::new();
    let mut pending = vec![PathBuf::new()];
    let mut total = 0u64;
    let mut visited = 0usize;
    while let Some(relative) = pending.pop() {
        cancellation.check()?;
        let folder = if relative.as_os_str().is_empty() {
            root.try_clone()?
        } else {
            files::open_relative(&root, &relative, true)?
        };
        for name in files::names_with_cancellation(&folder, cancellation)? {
            cancellation.check()?;
            visited += 1;
            if visited > PACKAGE_FILES * 2 {
                return Err(WorkbenchError::Limit(
                    "A skill package has too many entries (512 maximum).".into(),
                ));
            }
            let child_relative = relative.join(&name);
            let child = files::open_child(&folder, &name, false)?;
            let metadata = child.metadata()?;
            if metadata.is_dir() {
                if child_relative.components().count() > 32 {
                    return Err(WorkbenchError::Limit(
                        "A skill package exceeds 32 directory levels.".into(),
                    ));
                }
                pending.push(child_relative);
                continue;
            }
            if !metadata.is_file() {
                return Err(WorkbenchError::InvalidInput(format!(
                    "Skill resource {} is not a regular file.",
                    child_relative.display()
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
                executable: metadata.permissions().mode() & 0o111 != 0,
            });
        }
    }
    entries.sort_by(|left, right| left.relative.cmp(&right.relative));
    let instructions = entries
        .iter()
        .find(|entry| entry.relative == Path::new("SKILL.md"))
        .ok_or_else(|| WorkbenchError::NotFound("The skill package has no SKILL.md.".into()))?;
    std::str::from_utf8(&instructions.bytes)
        .map_err(|_| WorkbenchError::InvalidEncoding("SKILL.md must contain UTF-8 text.".into()))?;
    let mut digest_input = Vec::new();
    for entry in &entries {
        let name = files::path_string(&entry.relative)?;
        digest_input.extend_from_slice(&(name.len() as u64).to_le_bytes());
        digest_input.extend_from_slice(name.as_bytes());
        digest_input.push(u8::from(entry.executable));
        digest_input.extend_from_slice(&(entry.bytes.len() as u64).to_le_bytes());
        digest_input.extend_from_slice(&entry.bytes);
    }
    files::open_root(&directory, Some(&identity))?;
    if parent.canonicalize()? != directory {
        return Err(WorkbenchError::Conflict(
            "The skill package location changed while being read.".into(),
        ));
    }
    Ok(Package {
        digest: files::digest(&digest_input),
        files: entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Disposable package fixtures contain real files and are always removed after a test.
    struct Fixture {
        root: PathBuf,
    }
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("peer-skills-{}", uuid::Uuid::new_v4()));
            fs::create_dir(&root).unwrap();
            Self {
                root: root.canonicalize().unwrap(),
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
        std::os::unix::fs::symlink(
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
    fn symlinked_package_root_is_supported_but_resource_mode_changes_affect_digest() {
        let fixture = Fixture::new();
        let skill = fixture.skill("source", "test", "user");
        std::os::unix::fs::symlink(fixture.root.join("source"), fixture.root.join("alias"))
            .unwrap();
        let original = read_package(Path::new(&skill.path), &Cancellation::new())
            .unwrap()
            .digest;
        assert_eq!(
            original,
            read_package(&fixture.root.join("alias/SKILL.md"), &Cancellation::new())
                .unwrap()
                .digest
        );
        fs::set_permissions(
            fixture.root.join("source/references/rules.md"),
            fs::Permissions::from_mode(0o700),
        )
        .unwrap();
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
        let response = json!({"id":2,"result":{"data":[{"cwd":spec,"skills":[{"name":skill.name,"description":skill.description,"path":skill.path,"scope":skill.scope,"enabled":true}],"errors":[]}]}});
        let executable = fixture.root.join("provider");
        fs::write(&executable, format!("#!/bin/sh\nread -r first\nprintf '%s\\n' '{{\"id\":1,\"result\":{{}}}}'\nread -r initialized\nread -r request\nprintf '%s\\n' '{}'\nread -r eof\n", response)).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        let configuration = AgentConfiguration {
            executable_path: executable.to_string_lossy().into_owned(),
            model: "unused".into(),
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
        std::os::unix::fs::symlink(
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
        let account_roots = policy::skill_read_roots(None, &roots[0]).unwrap();
        let resolved = resolve(
            &selected,
            std::slice::from_ref(&external),
            &account_roots,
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
        fs::write(project.join("spec/README.md"), "# Test specification").unwrap();
        let project_skill = fixture.skill("repo/.agents/skills/shared", "shared-test", "repo");
        let personal_skill = fixture.skill("home/.codex/skills/shared", "shared-test", "user");
        let executable = policy::default_executable();
        policy::verify_binary(&executable).unwrap();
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
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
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
            model: "unused".into(),
            reasoning_effort: "low".into(),
            mcp_servers_enabled: false,
            plugins_enabled: false,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let response = discover(
            Some(&configuration),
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
