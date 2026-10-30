//! Skills per provider: each provider's catalog, and binding explicit Markdown selections to
//! verified package bytes.
//!
//! Codex lists its own skills (`providers::codex::skills`); Claude Code's and OpenCode's are the
//! packages in the folders those programs read natively (`folders`). Every selection pins the
//! package digest, and a turn captures the package as immutable evidence: Codex receives the
//! original path as structured input, and the others the captured instructions in the prompt
//! ([`selected_skills_prompt`]), so their own skill loading stays off.
mod folders;

use super::{
    AgentConfiguration, ProviderKind, SessionSwitches,
    capture::Capture,
    persistence,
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

/// Where one provider's skills are listed.
enum SkillSource {
    /// Codex lists them (`skills/list`) with this executable and these switches.
    Codex {
        executable: PathBuf,
        switches: SessionSwitches,
    },
    /// Peer Spec scans the skill folders this provider reads natively (Claude Code, OpenCode).
    Folders(ProviderKind),
}

/// Which live package locations a provider may use.
enum PackageReads {
    /// Codex reads the original package folder, so it must lie inside these sandbox read roots.
    Roots(Vec<PathBuf>),
    /// The provider receives only the captured copy, so any location of the original will do.
    CapturedCopy,
}

/// One provider's skills for a working directory, with the locations its packages may have.
struct Listing {
    entry: SkillEntry,
    reads: PackageReads,
}

/// Why the selected provider has no skills to list; shown as the catalog's diagnostic.
enum SourceAvailability {
    Available(SkillSource),
    Unavailable(String),
}

impl SkillSource {
    /// The source of the provider that runs `configuration`'s turn.
    fn for_turn(configuration: &AgentConfiguration) -> Self {
        match configuration.model.provider {
            ProviderKind::Codex => Self::Codex {
                executable: PathBuf::from(&configuration.executable_path),
                switches: configuration.switches(),
            },
            provider => Self::Folders(provider),
        }
    }

    /// The source of `provider` under the saved settings, or of the Settings default model's
    /// provider when `provider` is `None` (what a send without a model choice uses). Codex turned
    /// off, or its skills switch off, lists nothing.
    fn for_settings(
        settings: &persistence::ProviderSettings,
        provider: Option<ProviderKind>,
    ) -> Result<SourceAvailability, WorkbenchError> {
        let provider = match provider.or_else(|| {
            settings
                .default_model
                .as_ref()
                .map(|defaults| defaults.model.provider)
        }) {
            Some(provider) => provider,
            None => {
                return Ok(SourceAvailability::Unavailable(
                    "Choose a model to list its skills.".into(),
                ));
            }
        };
        if provider != ProviderKind::Codex {
            return Ok(SourceAvailability::Available(Self::Folders(provider)));
        }
        if !settings.codex.enabled {
            return Ok(SourceAvailability::Unavailable(
                "Skills come from Codex, which is turned off in Settings.".into(),
            ));
        }
        if !settings.codex.skills_enabled {
            return Ok(SourceAvailability::Unavailable(
                "Skills are disabled in Provider Settings.".into(),
            ));
        }
        Ok(SourceAvailability::Available(Self::Codex {
            executable: persistence::codex_executable(&settings.codex)?,
            switches: settings.session_switches(),
        }))
    }

    /// Lists the skills for `repository`'s working directory. Codex starts its metadata child in
    /// `scratch`; the folders are read directly. Cancellation ends either.
    fn list(
        &self,
        repository: &RepositoryContext,
        scratch: &Path,
        cancellation: &Cancellation,
    ) -> Result<Listing, WorkbenchError> {
        repository.verify()?;
        let listing = match self {
            Self::Codex {
                executable,
                switches,
            } => Listing {
                entry: discover_at(
                    Some(executable),
                    switches,
                    &repository.working_directory,
                    scratch,
                    cancellation,
                )?,
                reads: PackageReads::Roots(policy::skill_read_roots(switches, &repository.root)?),
            },
            Self::Folders(provider) => Listing {
                entry: folders::scan(*provider, repository, cancellation)?,
                reads: PackageReads::CapturedCopy,
            },
        };
        repository.verify()?;
        Ok(listing)
    }
}

impl Workbench {
    /// Global refinement settings can select personal skills without an open specification.
    /// A selected discussion owner (a specification, or a project) also supplies its project
    /// catalog; neither path starts a model turn. Refinement runs on Codex, so these are Codex's
    /// skills.
    pub fn discover_refinement_skills(
        &self,
        owner: Option<&DiscussionOwner>,
        cancellation: &Cancellation,
    ) -> Result<SkillCatalog, WorkbenchError> {
        let _temporary_files = self.temporary_files_lease()?;
        if let Some(owner) = owner {
            return self.discover_skills(owner, Some(ProviderKind::Codex), cancellation);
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
            return Ok(unavailable_catalog(
                "Skills come from Codex, which is turned off in Settings.",
            ));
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
        catalog(response, "", &PackageReads::Roots(roots), cancellation)
    }

    /// The skills of `provider` (`None`: the Settings default model's provider) selectable in the
    /// discussions of `owner`, verified package by package, without a model turn. A specification
    /// lists from its folder, a project discussion from the project's repository root (SPEC-014
    /// §4.4), so the catalog holds that repository's skills and the personal ones. Codex starts
    /// only its metadata discovery; Claude Code and OpenCode need no program, since their skill
    /// folders are read directly. Cancellation terminates the metadata child and stops bounded
    /// filesystem reads. An untrusted project (or a specification of one) is refused with
    /// `ProjectNotTrusted` before anything starts (D39), as is [`Self::prepare_skill_mentions`].
    pub fn discover_skills(
        &self,
        owner: &DiscussionOwner,
        provider: Option<ProviderKind>,
        cancellation: &Cancellation,
    ) -> Result<SkillCatalog, WorkbenchError> {
        let _temporary_files = self.temporary_files_lease()?;
        cancellation.check()?;
        let (settings, repository, scratch, project_name) = self.skill_context(owner)?;
        let source = match SkillSource::for_settings(&settings, provider)? {
            SourceAvailability::Available(source) => source,
            SourceAvailability::Unavailable(reason) => return Ok(unavailable_catalog(&reason)),
        };
        let listing = source.list(&repository, &scratch, cancellation)?;
        catalog(listing.entry, &project_name, &listing.reads, cancellation)
    }

    /// The message `body` as it is sent to `provider` (`None`: the Settings default model's
    /// provider): each typed `$name` that names one of the provider's skills becomes its pinned
    /// selection (the first in catalog order: project skills first), and every selection is
    /// checked against the provider's current catalog, refusing changed package bytes. A typed
    /// `$name` the catalog does not hold stays text. A body with neither lists nothing, reads no
    /// skill file and starts no provider.
    pub fn prepare_skill_mentions(
        &self,
        owner: &DiscussionOwner,
        provider: Option<ProviderKind>,
        body: &str,
        cancellation: &Cancellation,
    ) -> Result<String, WorkbenchError> {
        let _temporary_files = self.temporary_files_lease()?;
        cancellation.check()?;
        let prepared_commands =
            crate::extension_commands::prepare(body, self.core.plugin_claims()?.as_ref())?;
        let body = prepared_commands.as_str();
        let selections = skill_mentions::decode(body)?;
        let typed = skill_mentions::typed_names(body);
        if selections.is_empty() && typed.is_empty() {
            return Ok(body.to_owned());
        }
        let (settings, repository, scratch, project_name) = self.skill_context(owner)?;
        let source = match SkillSource::for_settings(&settings, provider)? {
            SourceAvailability::Available(source) => source,
            // Without a catalog no typed name is a skill; a selection cannot be checked.
            SourceAvailability::Unavailable(_) if selections.is_empty() => {
                return Ok(body.to_owned());
            }
            SourceAvailability::Unavailable(reason) => {
                return Err(WorkbenchError::Unavailable(reason));
            }
        };
        let listing = source.list(&repository, &scratch, cancellation)?;
        let body = if typed.is_empty() {
            body.to_owned()
        } else {
            let available = catalog(
                SkillEntry {
                    cwd: listing.entry.cwd.clone(),
                    skills: listing
                        .entry
                        .skills
                        .iter()
                        .filter(|skill| typed.iter().any(|typed| typed.name == skill.name))
                        .map(ProviderSkill::clone)
                        .collect(),
                    errors: Vec::new(),
                },
                &project_name,
                &listing.reads,
                cancellation,
            )?;
            pin_typed(body, &typed, &available.skills)
        };
        resolve(
            &skill_mentions::decode(&body)?,
            &listing.entry.skills,
            &listing.reads,
            cancellation,
        )?;
        Ok(body)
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
            // Discovery reads the project's skills (Codex starts in it), so an untrusted one
            // refuses it first (D39).
            crate::projects::require_trusted_owner(&reads, owner)?;
            match owner {
                DiscussionOwner::Specification { specification_id } => {
                    crate::specification(&catalog, specification_id)?.project_id
                }
                DiscussionOwner::Project { project_id } => Some(project_id.clone()),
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

/// An empty catalog that says why nothing is listed; nothing was started.
fn unavailable_catalog(reason: &str) -> SkillCatalog {
    SkillCatalog {
        skills: Vec::new(),
        diagnostics: vec![reason.to_owned()],
    }
}

/// `body` with each `typed` name replaced by the mention of the first skill of `skills` (the
/// catalog's order) with that name; names no skill has stay as typed.
fn pin_typed(body: &str, typed: &[skill_mentions::TypedName], skills: &[AgentSkill]) -> String {
    let mut result = body.to_owned();
    for name in typed.iter().rev() {
        if let Some(skill) = skills.iter().find(|skill| skill.name == name.name) {
            result.replace_range(name.range.clone(), &skill.mention);
        }
    }
    result
}

fn catalog(
    response: SkillEntry,
    project: &str,
    reads: &PackageReads,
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
            .and_then(|_| readable_package(&skill.path, reads))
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

/// The canonical package directory of the `SKILL.md` at `path`. For Codex, which reads the
/// original, its resources must fit the same roots granted to provider commands.
fn readable_package(path: &str, reads: &PackageReads) -> Result<PathBuf, WorkbenchError> {
    let directory = platform::canonicalize(Path::new(path).parent().ok_or_else(|| {
        WorkbenchError::InvalidInput("The skill has no package directory.".into())
    })?)?;
    if let PackageReads::Roots(roots) = reads
        && !roots.iter().any(|root| directory.starts_with(root))
    {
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

/// Revalidates original provider package authority immediately before dispatch without copying
/// evidence, against the catalog of the provider that runs `configuration`.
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
    let listing = SkillSource::for_turn(configuration).list(repository, scratch, cancellation)?;
    resolve(
        &selections,
        &listing.entry.skills,
        &listing.reads,
        cancellation,
    )?;
    Ok(())
}

/// Capture validates fresh membership in the catalog of the provider that runs `configuration`
/// and the UI-pinned digest before creating evidence. The `inputs` name the original catalog
/// path (Codex's structured input; arbitrary copied paths are not a verified API); the other
/// providers read the captured copy ([`selected_skills_prompt`]).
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
    let listing = SkillSource::for_turn(configuration).list(
        repository,
        &destination.join("skill-discovery"),
        cancellation,
    )?;
    let packages = resolve(
        &selections,
        &listing.entry.skills,
        &listing.reads,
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
fn captured_instructions(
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

/// The prompt section that hands a provider without structured skill input (OpenCode over ACP,
/// Claude Code) the skills the triggering message selected: each captured package's name,
/// directory and `SKILL.md` text, read from the turn's capture evidence. `None` when the message
/// selected none. A capture whose recorded selection is missing refuses the turn.
pub(in crate::agent) fn selected_skills_prompt(
    capture: &Capture,
    cancellation: &Cancellation,
) -> Result<Option<String>, WorkbenchError> {
    if capture.skill_inputs.is_empty() {
        return Ok(None);
    }
    let skills = captured_instructions(
        &capture.skill_selection_source,
        &capture.directory,
        cancellation,
    )?;
    if skills.is_empty() {
        return Err(WorkbenchError::Unavailable(
            "The captured skill selection is missing. No agent prompt was sent.".into(),
        ));
    }
    Ok(Some(format!(
        "\n\nThe user explicitly selected the following skills. Follow their instructions for this request within Peer Spec's file and command permissions. Resolve supporting files relative to each captured package_directory; use these captured packages rather than the original skill locations. Commands follow Peer Spec's approval settings.\n{}",
        serde_json::to_string(&skills)?
    )))
}

fn resolve<'a>(
    selections: &'a [SkillMention],
    skills: &[ProviderSkill],
    reads: &PackageReads,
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
        let directory = readable_package(&skill.path, reads)?;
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

    /// Codex's package reads limited to `root`.
    fn roots(root: &Path) -> PackageReads {
        PackageReads::Roots(vec![root.to_path_buf()])
    }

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
            &roots(&fixture.root),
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
                &roots(&fixture.root),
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
                &roots(&fixture.root),
                &Cancellation::new()
            ),
            Err(WorkbenchError::Conflict(_))
        ));
        skill.enabled = false;
        assert!(matches!(
            resolve(
                &selected,
                &[skill],
                &roots(&fixture.root),
                &Cancellation::new()
            ),
            Err(WorkbenchError::Unavailable(_))
        ));
        assert!(resolve(&selected, &[], &roots(&fixture.root), &Cancellation::new()).is_err());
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
                &roots(&fixture.root),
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
        let project = fixture.root.join("project");
        let roots = roots(&project);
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
        let account_roots = PackageReads::Roots(
            policy::skill_read_roots(&SessionSwitches::default(), &project).unwrap(),
        );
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
        let repository_roots = PackageReads::Roots(
            policy::skill_read_roots(&SessionSwitches::default(), &fixture.root).unwrap(),
        );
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
                cwd: project.to_string_lossy().into_owned(),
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
        let response = SkillSource::for_turn(&configuration)
            .list(
                &repository,
                &fixture.root.join("scratch"),
                &Cancellation::new(),
            )
            .unwrap()
            .entry;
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
