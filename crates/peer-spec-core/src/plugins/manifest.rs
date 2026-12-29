//! The `plugin.toml` manifest of an extension (SPEC-022 design, "Package and manifest"; SPEC-031
//! design §1).
//!
//! Parsing refuses rather than guesses: an unknown key or contribution point is named, a schema
//! version other than 1 is named, and only the `view` and `program` kinds are accepted. A
//! program-only key (`[program]`, a viewer's `requests`, validators, agent tools and agent notes)
//! without `kind = "program"` is refused naming the key. The checks here cover the manifest text
//! alone; whether each viewer's entry and this computer's program exist is the package's check
//! ([`super::package`]). Depends only on the error type and `toml`.
use crate::WorkbenchError;
use crate::spec_path::SpecPath;
use serde::Deserialize;

/// The largest `plugin.toml` read, in bytes.
pub(crate) const MANIFEST_LIMIT: u64 = 64 * 1024;

/// The manifest's file name at the package root and in the installed folder.
pub(crate) const MANIFEST_NAME: &str = "plugin.toml";

/// Suffixes the app opens itself; no extension may claim them.
pub(crate) const BUILT_IN_SUFFIXES: [&str; 7] =
    [".md", ".markdown", ".png", ".jpg", ".jpeg", ".gif", ".webp"];

/// The systems a `[program]` table names, each `<std::env::consts::OS>-<ARCH>`.
pub(crate) const PROGRAM_SYSTEMS: [&str; 3] = ["windows-x86_64", "macos-aarch64", "linux-x86_64"];

const TOP_LEVEL_KEYS: [&str; 9] = [
    "schema_version",
    "id",
    "name",
    "version",
    "publisher",
    "description",
    "kind",
    "program",
    "contributes",
];
const CONTRIBUTION_POINTS: [&str; 5] = [
    "viewers",
    "validators",
    "agent_tools",
    "agent_notes",
    "commands",
];
const COMMAND_KEYS: [&str; 3] = ["name", "description", "instructions"];
const VIEWER_KEYS: [&str; 11] = [
    "suffix",
    "entry",
    "requests",
    "preview_methods",
    "edits",
    "request_snapshots",
    "reveal_artifacts",
    "private_state",
    "import_label",
    "import_file",
    "import_entry",
];
/// The most methods a viewer may name in `preview_methods`.
const PREVIEW_METHOD_LIMIT: usize = 16;
const VALIDATOR_KEYS: [&str; 1] = ["suffix"];
/// `[contributes.agent_tools]` is an empty table.
const AGENT_TOOL_KEYS: [&str; 0] = [];
const AGENT_NOTE_KEYS: [&str; 1] = ["text"];
const TEXT_LIMIT: usize = 128;
const DESCRIPTION_LIMIT: usize = 1024;
const AGENT_NOTE_LIMIT: usize = 1000;
const SUFFIX_LIMIT: usize = 64;

/// A validated manifest of a view or program extension.
///
/// Invariant: `id` matches `^[a-z0-9][a-z0-9-]{0,63}$`, `version` is `major.minor.patch` without
/// leading zeros and no two viewers claim the same suffix. A view extension (`program` is `None`)
/// has at least one viewer and no viewer requests, validators, agent tools or agent note. Each
/// validator suffix is claimed by one of the extension's own viewers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub description: Option<String>,
    pub viewers: Vec<ViewerContribution>,
    /// The `[program]` table of a program extension; `None` for a view extension.
    pub program: Option<ProgramContribution>,
    /// The suffixes its `[[contributes.validators]]` check, in manifest order.
    pub validators: Vec<String>,
    /// Whether `[contributes.agent_tools]` is present: its program serves MCP tools to agents.
    pub agent_tools: bool,
    /// The text of `[contributes.agent_notes]`.
    pub agent_note: Option<String>,
    /// Explicit slash workflows, in manifest order; never activated by installation alone.
    pub commands: Vec<CommandContribution>,
}

impl Manifest {
    /// The suffixes its viewers claim, in manifest order.
    pub(crate) fn suffixes(&self) -> impl Iterator<Item = &str> {
        self.viewers.iter().map(|viewer| viewer.suffix.as_str())
    }

    /// The package-relative path of this computer's program, when this is a program extension
    /// that has one.
    pub(crate) fn current_program(&self) -> Option<&str> {
        self.program.as_ref()?.for_system(&current_system())
    }
}

/// One namespaced slash workflow. Names are unique within the extension; instructions are sent
/// only for a current human invocation, while the extension stays available on follow-ups.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CommandContribution {
    pub name: String,
    pub description: String,
    pub instructions: String,
}

/// One `[[contributes.viewers]]` entry: files whose name ends with `suffix` are drawn by the
/// package's `entry` page.
///
/// Invariant: `suffix` starts with `.`, is lowercase and is not built in; `entry` is a normalized
/// package-relative path ending in `.html`; `requests` is true only in a program extension;
/// `preview_methods` is empty unless `requests` is true, has at most 16 methods and no repeats;
/// `edits` and `reveal_artifacts` are true only with `requests`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ViewerContribution {
    pub suffix: String,
    pub entry: String,
    /// Whether the viewer may ask its program through the app (`peer-spec/request`).
    pub requests: bool,
    /// The request methods the viewer may ask while it draws one side of a change on the review
    /// page. Each only reads the document it is sent. Empty means a viewer that makes requests
    /// has no preview there.
    pub preview_methods: Vec<String>,
    /// Whether the viewer may change the documents it draws as the person's own change through
    /// its program (`peer-spec/edit`, `edits = true`). Off unless the manifest opts in.
    pub edits: bool,
    pub request_snapshots: bool,
    /// Allows the installed program to resolve an artifact id for native file-manager reveal.
    pub reveal_artifacts: bool,
    /// Device-only state for a live document, distinct from shared extension preferences.
    pub private_state: bool,
    /// A user-launched import surface. A normal viewer cannot invoke it.
    pub importer: Option<ImportContribution>,
}

/// A project action for one purpose-specific JSON file in a chosen folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ImportContribution {
    pub entry: String,
    pub label: String,
    pub file: String,
}

/// The `[program]` table: one package-relative program path per system it supports.
///
/// Invariant: at least one entry; each system is one of [`PROGRAM_SYSTEMS`] and appears once;
/// each path passes the package entry-name rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProgramContribution {
    pub programs: Vec<(String, String)>,
    /// Opt-in contained request process, currently supported on Windows only.
    pub request_session: bool,
}

impl ProgramContribution {
    /// The program path for `system` (such as `windows-x86_64`), if the table names one.
    pub(crate) fn for_system(&self, system: &str) -> Option<&str> {
        self.programs
            .iter()
            .find(|(name, _)| name == system)
            .map(|(_, path)| path.as_str())
    }
}

/// This computer's `[program]` key, `<std::env::consts::OS>-<std::env::consts::ARCH>`, such as
/// `windows-x86_64`.
pub(crate) fn current_system() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    id: String,
    name: String,
    version: String,
    publisher: String,
    description: Option<String>,
    kind: String,
    program: Option<toml::Table>,
    #[serde(default)]
    contributes: RawContributes,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawContributes {
    #[serde(default)]
    viewers: Vec<RawViewer>,
    #[serde(default)]
    validators: Vec<RawValidator>,
    agent_tools: Option<RawAgentTools>,
    agent_notes: Option<RawAgentNotes>,
    #[serde(default)]
    commands: Vec<CommandContribution>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawViewer {
    suffix: String,
    entry: String,
    #[serde(default)]
    requests: bool,
    #[serde(default)]
    preview_methods: Vec<String>,
    #[serde(default)]
    edits: bool,
    #[serde(default)]
    request_snapshots: bool,
    #[serde(default)]
    reveal_artifacts: bool,
    #[serde(default)]
    private_state: bool,
    import_label: Option<String>,
    import_file: Option<String>,
    import_entry: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawValidator {
    suffix: String,
}

/// `[contributes.agent_tools]` is an empty table: the program lists its tools itself over MCP.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAgentTools {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAgentNotes {
    text: String,
}

/// Parses and validates `plugin.toml` text.
///
/// Errors are [`WorkbenchError::InvalidInput`] naming the refused key, version, kind or value.
pub(crate) fn parse(text: &str) -> Result<Manifest, WorkbenchError> {
    let mut table: toml::Table = toml::from_str(text).map_err(|error| invalid(error.message()))?;
    match table.get("schema_version") {
        None => return Err(invalid("schema_version is missing.")),
        Some(toml::Value::Integer(1)) => {}
        Some(toml::Value::Integer(other)) => {
            return Err(invalid(&format!(
                "Schema version {other} is not supported; this version of PeerSpec reads schema version 1."
            )));
        }
        Some(_) => return Err(invalid("schema_version must be a whole number.")),
    }
    for key in table.keys() {
        if !TOP_LEVEL_KEYS.contains(&key.as_str()) {
            return Err(invalid(&format!("Unknown key `{key}`.")));
        }
    }
    if let Some(contributes) = table.get("contributes") {
        let toml::Value::Table(points) = contributes else {
            return Err(invalid("contributes must be a table."));
        };
        for point in points.keys() {
            if !CONTRIBUTION_POINTS.contains(&point.as_str()) {
                return Err(invalid(&format!("Unknown contribution point `{point}`.")));
            }
        }
        for (point, keys) in [
            ("viewers", VIEWER_KEYS.as_slice()),
            ("validators", VALIDATOR_KEYS.as_slice()),
            ("commands", COMMAND_KEYS.as_slice()),
        ] {
            if let Some(toml::Value::Array(entries)) = points.get(point) {
                for entry in entries {
                    if let toml::Value::Table(entry) = entry {
                        require_known_keys(entry, keys, &format!("contributes.{point}"))?;
                        if point == "viewers"
                            && entry.get("request_snapshots").is_some_and(|v| !v.is_bool())
                        {
                            return Err(invalid(
                                "contributes.viewers.request_snapshots must be a boolean.",
                            ));
                        }
                    }
                }
            }
        }
        for (point, keys) in [
            ("agent_tools", AGENT_TOOL_KEYS.as_slice()),
            ("agent_notes", AGENT_NOTE_KEYS.as_slice()),
        ] {
            if let Some(toml::Value::Table(entries)) = points.get(point) {
                require_known_keys(entries, keys, &format!("contributes.{point}"))?;
            }
        }
    }
    if let Some(toml::Value::Table(program)) = table.get("program") {
        let mut keys = PROGRAM_SYSTEMS.to_vec();
        keys.push("request_mode");
        require_known_keys(program, &keys, "program")?;
    }
    // Checked above; the typed form holds only what the version-1 schema describes.
    table.remove("schema_version");
    let raw: RawManifest = table
        .try_into()
        .map_err(|error: toml::de::Error| invalid(error.message()))?;
    let is_program = match raw.kind.as_str() {
        "view" => false,
        "program" => true,
        other => return Err(invalid(&format!("Unknown extension kind `{other}`."))),
    };
    if !is_program && let Some(key) = program_only_key(&raw) {
        return Err(invalid(&format!(
            "`{key}` needs kind = \"program\"; a view extension has no program."
        )));
    }
    require_id(&raw.id)?;
    require_version(&raw.version)?;
    let name = require_text("name", raw.name, TEXT_LIMIT)?;
    let publisher = require_text("publisher", raw.publisher, TEXT_LIMIT)?;
    let description = raw
        .description
        .map(|description| require_text("description", description, DESCRIPTION_LIMIT))
        .transpose()?;
    if !is_program && raw.contributes.viewers.is_empty() {
        return Err(invalid(
            "A view extension needs at least one [[contributes.viewers]] entry.",
        ));
    }
    let program = match raw.program {
        Some(program) => Some(require_program(program)?),
        None if is_program => {
            return Err(invalid(
                "A program extension needs a [program] table naming its program.",
            ));
        }
        None => None,
    };
    let mut viewers: Vec<ViewerContribution> = Vec::new();
    for viewer in raw.contributes.viewers {
        require_suffix(&viewer.suffix)?;
        if viewers.iter().any(|known| known.suffix == viewer.suffix) {
            return Err(invalid(&format!(
                "The suffix {} is claimed twice.",
                viewer.suffix
            )));
        }
        if viewer.private_state && (is_program || viewer.request_snapshots) {
            return Err(invalid(
                "`private_state` needs a view extension without `request_snapshots`.",
            ));
        }
        let preview_methods = require_preview_methods(&viewer)?;
        // Edits are computed by the program, so only a viewer that asks it may make them.
        if viewer.edits && !viewer.requests {
            return Err(invalid(&format!(
                "`edits` of the viewer {} needs `requests = true`.",
                viewer.suffix
            )));
        }
        if viewer.reveal_artifacts && !viewer.requests {
            return Err(invalid("`reveal_artifacts` needs `requests = true`."));
        }
        let importer = require_import(
            &viewer.suffix,
            viewer.import_label,
            viewer.import_file,
            viewer.import_entry,
        )?;
        viewers.push(ViewerContribution {
            suffix: viewer.suffix,
            importer,
            private_state: viewer.private_state,
            entry: require_entry(&viewer.entry)?,
            requests: viewer.requests,
            preview_methods,
            edits: viewer.edits,
            request_snapshots: viewer.request_snapshots,
            reveal_artifacts: viewer.reveal_artifacts,
        });
    }
    for import in viewers.iter().filter_map(|viewer| viewer.importer.as_ref()) {
        if viewers
            .iter()
            .any(|viewer| viewer.entry.eq_ignore_ascii_case(&import.entry))
        {
            return Err(invalid(
                "Use a separate import_entry page for the import dialog.",
            ));
        }
    }
    let mut validators: Vec<String> = Vec::new();
    for validator in raw.contributes.validators {
        if !viewers
            .iter()
            .any(|viewer| viewer.suffix == validator.suffix)
        {
            return Err(invalid(&format!(
                "The suffix `{}` in contributes.validators is not claimed by a viewer of this extension.",
                validator.suffix
            )));
        }
        if validators.contains(&validator.suffix) {
            return Err(invalid(&format!(
                "The suffix {} is validated twice.",
                validator.suffix
            )));
        }
        validators.push(validator.suffix);
    }
    let agent_note = raw
        .contributes
        .agent_notes
        .map(|note| require_text("contributes.agent_notes.text", note.text, AGENT_NOTE_LIMIT))
        .transpose()?;
    let mut commands: Vec<CommandContribution> = Vec::new();
    for command in raw.contributes.commands {
        require_id(&command.name)?;
        if commands.iter().any(|known| known.name == command.name) {
            return Err(invalid(&format!(
                "The command `{}` is declared twice.",
                command.name
            )));
        }
        commands.push(CommandContribution {
            name: command.name,
            description: require_text(
                "contributes.commands.description",
                command.description,
                DESCRIPTION_LIMIT,
            )?,
            instructions: require_text(
                "contributes.commands.instructions",
                command.instructions,
                8000,
            )?,
        });
    }
    Ok(Manifest {
        id: raw.id,
        name,
        version: raw.version,
        publisher,
        description,
        viewers,
        program,
        validators,
        agent_tools: raw.contributes.agent_tools.is_some(),
        agent_note,
        commands,
    })
}

/// Checks the `preview_methods` of `viewer`: only with `requests = true`, at most
/// [`PREVIEW_METHOD_LIMIT`], each a valid request method and none twice.
fn require_preview_methods(viewer: &RawViewer) -> Result<Vec<String>, WorkbenchError> {
    let methods = &viewer.preview_methods;
    if !methods.is_empty() && !viewer.requests {
        return Err(invalid(&format!(
            "`preview_methods` of the viewer {} needs `requests = true`.",
            viewer.suffix
        )));
    }
    if methods.len() > PREVIEW_METHOD_LIMIT {
        return Err(invalid(&format!(
            "`preview_methods` of the viewer {} names more than {PREVIEW_METHOD_LIMIT} methods.",
            viewer.suffix
        )));
    }
    for (index, method) in methods.iter().enumerate() {
        super::require_method(method)?;
        if methods[..index].contains(method) {
            return Err(invalid(&format!(
                "`preview_methods` of the viewer {} names `{method}` twice.",
                viewer.suffix
            )));
        }
    }
    Ok(methods.clone())
}

/// The first key of `raw` that only a program extension may have, as the manifest names it.
fn program_only_key(raw: &RawManifest) -> Option<&'static str> {
    if raw.program.is_some() {
        Some("program")
    } else if raw.contributes.viewers.iter().any(|viewer| viewer.requests) {
        Some("requests")
    } else if !raw.contributes.validators.is_empty() {
        Some("contributes.validators")
    } else if raw.contributes.agent_tools.is_some() {
        Some("contributes.agent_tools")
    } else if raw.contributes.agent_notes.is_some() {
        Some("contributes.agent_notes")
    } else {
        None
    }
}

/// Refuses a key of `table` (at `place` in the manifest) that is not one of `known`.
fn require_known_keys(
    table: &toml::Table,
    known: &[&str],
    place: &str,
) -> Result<(), WorkbenchError> {
    match table.keys().find(|key| !known.contains(&key.as_str())) {
        Some(key) => Err(invalid(&format!("Unknown key `{key}` in {place}."))),
        None => Ok(()),
    }
}

/// Checks the `[program]` table, whose keys were checked against [`PROGRAM_SYSTEMS`]: at least one
/// program, each a path string that passes the package entry-name rule.
fn require_program(mut table: toml::Table) -> Result<ProgramContribution, WorkbenchError> {
    let request_session = match table.remove("request_mode") {
        None => false,
        Some(toml::Value::String(value)) if value == "session" => true,
        Some(_) => {
            return Err(invalid(
                "program.request_mode must be \"session\" when present.",
            ));
        }
    };
    let mut programs = Vec::with_capacity(table.len());
    for (system, path) in table {
        let toml::Value::String(path) = path else {
            return Err(invalid(&format!("program.{system} must be a path string.")));
        };
        super::package::require_entry_name(&path)?;
        programs.push((system, path));
    }
    if programs.is_empty() {
        return Err(invalid(
            "[program] needs a program for at least one of windows-x86_64, macos-aarch64 and linux-x86_64.",
        ));
    }
    Ok(ProgramContribution {
        programs,
        request_session,
    })
}

/// Refuses an extension id outside `^[a-z0-9][a-z0-9-]{0,63}$`.
pub(crate) fn require_id(id: &str) -> Result<(), WorkbenchError> {
    let mut characters = id.chars();
    let valid = characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && id.len() <= 64
        && characters.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if valid {
        Ok(())
    } else {
        Err(invalid(&format!(
            "The id `{id}` is not valid: use 1 to 64 lowercase letters, digits and hyphens, starting with a letter or digit."
        )))
    }
}

fn require_version(version: &str) -> Result<(), WorkbenchError> {
    let parts: Vec<&str> = version.split('.').collect();
    let valid = parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.len() <= 9
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0'))
        });
    if valid {
        Ok(())
    } else {
        Err(invalid(&format!(
            "The version `{version}` is not valid: use major.minor.patch, such as 1.0.0."
        )))
    }
}

fn require_text(field: &str, value: String, limit: usize) -> Result<String, WorkbenchError> {
    if value.trim().is_empty() {
        return Err(invalid(&format!("{field} is empty.")));
    }
    if value.chars().count() > limit {
        return Err(invalid(&format!(
            "{field} is longer than {limit} characters."
        )));
    }
    if value.chars().any(char::is_control) {
        return Err(invalid(&format!("{field} contains control characters.")));
    }
    Ok(value)
}

fn require_suffix(suffix: &str) -> Result<(), WorkbenchError> {
    let rest = suffix.strip_prefix('.').unwrap_or_default();
    let valid = suffix.starts_with('.')
        && !rest.is_empty()
        && suffix.len() <= SUFFIX_LIMIT
        && !rest.ends_with('.')
        && rest
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_'));
    if !valid {
        return Err(invalid(&format!(
            "The suffix `{suffix}` is not valid: it starts with a dot and uses lowercase letters, digits, dots, hyphens and underscores."
        )));
    }
    if BUILT_IN_SUFFIXES.contains(&suffix) {
        return Err(invalid(&format!(
            "The suffix {suffix} is opened by PeerSpec itself and cannot be claimed."
        )));
    }
    Ok(())
}

// An importer may own data like Cards.flashcards.json. A broad .json viewer must never
// acquire a project action for an existing configuration file such as package.json.
fn require_import(
    suffix: &str,
    label: Option<String>,
    file: Option<String>,
    entry: Option<String>,
) -> Result<Option<ImportContribution>, WorkbenchError> {
    let (label, file, entry) = match (label, file, entry) {
        (None, None, None) => return Ok(None),
        (Some(label), Some(file), Some(entry)) => (
            require_text("import_label", label, 64)?,
            file,
            require_entry(&entry)?,
        ),
        _ => {
            return Err(invalid(
                "Declare import_label, import_file and import_entry together.",
            ));
        }
    };
    let tag = suffix
        .strip_prefix('.')
        .and_then(|value| value.strip_suffix(".json"));
    let stem = file.strip_suffix(suffix);
    if !tag.is_some_and(|tag| {
        tag.starts_with(|c: char| c.is_ascii_lowercase())
            && tag
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    }) || !stem.is_some_and(|stem| {
        stem.len() <= 64
            && stem.starts_with(|c: char| c.is_ascii_alphanumeric())
            && stem
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    }) || crate::creation::reserved_name(&file)
    {
        return Err(invalid(
            "Use a single portable import_file with this viewer's .format.json suffix.",
        ));
    }
    Ok(Some(ImportContribution { label, file, entry }))
}

fn require_entry(entry: &str) -> Result<String, WorkbenchError> {
    super::package::require_entry_name(entry)?;
    if !entry.to_ascii_lowercase().ends_with(".html") {
        return Err(invalid(&format!(
            "The viewer entry {entry} is not an .html file."
        )));
    }
    // The package rule is stricter than the specification path rule; both agree on the result.
    SpecPath::parse(entry)?;
    Ok(entry.to_owned())
}

fn invalid(detail: &str) -> WorkbenchError {
    WorkbenchError::InvalidInput(format!("plugin.toml: {}", detail.trim_end()))
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;
