//! Agent schema and transitions share the workbench's single serialized SQLite writer.
use super::{
    AgentCaptureState, AgentConfiguration, AgentRun, AgentRunStatus, AgentSwitches,
    ClaudeCodeSettings, CodexSettings, ModelRef, ProviderKind, capture::FrozenInput,
    ownership::RunLease, policy::RunContainment,
    providers::codex::executable::configured_executable,
};
use crate::recovery::RunRecoveryFailure;
use crate::{ChangeKind, WorkbenchError, WriterSection, storage::Store};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;

const SETTINGS_FILE: &str = "settings.toml";

pub(crate) const SCHEMA: &str = "
CREATE TABLE agent_settings (id INTEGER PRIMARY KEY CHECK(id=1), configuration TEXT NOT NULL);
    CREATE TABLE agent_contexts (conversation_id TEXT PRIMARY KEY REFERENCES conversations(id), context_id TEXT NOT NULL, provider_thread_id TEXT);
    CREATE TABLE agent_runs (ordinal INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE, conversation_id TEXT NOT NULL REFERENCES conversations(id), snapshot TEXT NOT NULL,
        version INTEGER NOT NULL DEFAULT 0 CHECK(version>=0), steering_version INTEGER NOT NULL DEFAULT 0 CHECK(steering_version>=0));
    CREATE INDEX agent_runs_conversation ON agent_runs(conversation_id,ordinal);
    -- RunChanged notices carry version: every committed snapshot write advances it.
    CREATE TRIGGER agent_run_version AFTER UPDATE OF snapshot ON agent_runs BEGIN
        UPDATE agent_runs SET version=OLD.version+1 WHERE ordinal=NEW.ordinal;
    END;
    CREATE TABLE agent_captures (run_id TEXT PRIMARY KEY, manifest TEXT NOT NULL,digest TEXT NOT NULL);
    CREATE TABLE agent_answers (run_id TEXT NOT NULL REFERENCES agent_runs(id),request_id TEXT NOT NULL,answers TEXT NOT NULL,admission_id TEXT,delivery TEXT NOT NULL DEFAULT 'queued',message_id TEXT,PRIMARY KEY(run_id,request_id));
    CREATE TABLE agent_admissions (
        run_id TEXT PRIMARY KEY REFERENCES agent_runs(id), input TEXT NOT NULL, digest TEXT NOT NULL);
    CREATE TABLE agent_reservations (
        run_id TEXT PRIMARY KEY REFERENCES agent_runs(id), conversation_id TEXT NOT NULL REFERENCES conversations(id),
        editing_worker INTEGER NOT NULL DEFAULT 0 CHECK(editing_worker IN(0,1)),
        specification_id TEXT NOT NULL REFERENCES specifications(id), owner_id TEXT NOT NULL,
        cancel_requested INTEGER NOT NULL DEFAULT 0 CHECK(cancel_requested IN (0,1)));
CREATE UNIQUE INDEX agent_personal_reservation ON agent_reservations(conversation_id) WHERE editing_worker=0;
CREATE INDEX agent_reservations_specification ON agent_reservations(specification_id);";
/// Schema 11 → 12: the containment record of each run ([`RunContainment`], D19, REQ-053.3),
/// written when its provider session opens. A run that opened no session, or ran before schema
/// 12, has none.
pub(super) fn upgrade_to_12(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "ALTER TABLE agent_runs ADD COLUMN containment TEXT
             CHECK (containment IS NULL OR json_valid(containment));",
    )?;
    Ok(())
}

/// Schema 27 → 28, the agent context part (SPEC-016 D14, DD-09): every existing context is
/// closed with the recorded reason `PolicyUpgrade`, and every specification's worker context and
/// its provider thread are released. Rows are kept: the next admission in a discussion replaces
/// a closed context with a fresh one, and `agent_continuity` stays as evidence. Runs still
/// recorded as active are interrupted afterwards by the usual recovery under their closed
/// contexts.
pub(super) fn upgrade_to_28(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "ALTER TABLE agent_contexts ADD COLUMN closed_reason TEXT CHECK(closed_reason IS NULL OR
             closed_reason IN ('PolicyUpgrade','StartedFresh','IdleRotation','Compacted',
                 'DiscussionDeleted','SpecificationArchived'));
         UPDATE agent_contexts SET closed_reason='PolicyUpgrade';
         UPDATE editing_specs SET worker_context_id=NULL, worker_provider_thread_id=NULL;",
    )?;
    Ok(())
}

/// Schema 14 → 15, the reservation part (SPEC-014 DD-01): a run reservation names the
/// specification or the project its discussion belongs to, exactly one. Rebuilt inside the
/// store's upgrade transaction ([`crate::storage::rebuild_table`]) with every row and rowid kept;
/// its indexes are recreated and `agent_reservations_project` added. Every existing reservation
/// keeps its specification.
pub(super) fn upgrade_to_15(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE agent_reservations_v15 (
            run_id TEXT PRIMARY KEY REFERENCES agent_runs(id), conversation_id TEXT NOT NULL REFERENCES conversations(id),
            editing_worker INTEGER NOT NULL DEFAULT 0 CHECK(editing_worker IN(0,1)),
            specification_id TEXT REFERENCES specifications(id),
            project_id TEXT REFERENCES projects(id), owner_id TEXT NOT NULL,
            cancel_requested INTEGER NOT NULL DEFAULT 0 CHECK(cancel_requested IN (0,1)),
            CHECK((specification_id IS NULL) <> (project_id IS NULL)));
        INSERT INTO agent_reservations_v15(rowid,run_id,conversation_id,editing_worker,
            specification_id,project_id,owner_id,cancel_requested)
        SELECT rowid,run_id,conversation_id,editing_worker,specification_id,NULL,owner_id,
            cancel_requested
        FROM agent_reservations;",
    )?;
    crate::storage::rebuild_table(connection, "agent_reservations", "agent_reservations_v15")?;
    connection.execute_batch(
        "CREATE UNIQUE INDEX agent_personal_reservation ON agent_reservations(conversation_id) WHERE editing_worker=0;
        CREATE INDEX agent_reservations_specification ON agent_reservations(specification_id);
        CREATE INDEX agent_reservations_project ON agent_reservations(project_id) WHERE project_id IS NOT NULL;",
    )?;
    Ok(())
}

/// Records what contained `run_id`'s provider session.
pub(super) fn record_containment(
    connection: &Connection,
    run_id: &str,
    containment: &RunContainment,
) -> Result<(), WorkbenchError> {
    let changed = connection.execute(
        "UPDATE agent_runs SET containment=?2 WHERE id=?1",
        params![run_id, serde_json::to_string(containment)?],
    )?;
    if changed != 1 {
        return Err(WorkbenchError::NotFound("Agent run is unavailable.".into()));
    }
    Ok(())
}

/// The containment record of `run_id`, `None` when its session has not opened (or opened
/// before schema 12).
pub(super) fn containment(
    connection: &Connection,
    run_id: &str,
) -> Result<Option<RunContainment>, WorkbenchError> {
    let value: Option<Option<String>> = connection
        .query_row(
            "SELECT containment FROM agent_runs WHERE id=?1",
            [run_id],
            |row| row.get(0),
        )
        .optional()?;
    value
        .ok_or_else(|| WorkbenchError::NotFound("Agent run is unavailable.".into()))?
        .map(|text| serde_json::from_str(&text).map_err(Into::into))
        .transpose()
}

pub(super) fn admission(
    connection: &Connection,
    run_id: &str,
) -> Result<FrozenInput, WorkbenchError> {
    let (input, digest): (String, String) = connection.query_row(
        "SELECT input,digest FROM agent_admissions WHERE run_id=?1",
        [run_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if crate::files::digest(input.as_bytes()) != digest {
        return Err(WorkbenchError::RecoveryRequired(
            "The immutable agent admission failed verification.".into(),
        ));
    }
    // Admissions are immutable (their digest covers the text), so one admitted before schema 12
    // keeps its bare Codex model and is read as that Codex model.
    let mut input: serde_json::Value = serde_json::from_str(&input)?;
    super::legacy_model(&mut input, "/configuration/model");
    Ok(serde_json::from_value(input)?)
}
pub(super) fn cancellation_requested(
    connection: &Connection,
    run_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT cancel_requested FROM agent_reservations WHERE run_id=?1",
            [run_id],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(false))
}
pub(super) fn require_reservation(
    connection: &Connection,
    run_id: &str,
    owner: &str,
) -> Result<(), WorkbenchError> {
    let permitted: bool=connection.query_row("SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE run_id=?1 AND owner_id=?2 AND cancel_requested=0)",params![run_id,owner],|row|row.get(0))?;
    if !permitted {
        return Err(WorkbenchError::Conflict(
            "The run no longer owns an uncancelled preparation.".into(),
        ));
    }
    Ok(())
}

/// The provider sections of the user's settings: the saved model selection, once a default model
/// was chosen, the switches, which exist without one (D19, REQ-053.3), Codex's own settings
/// (SPEC-010 E14) and Claude Code's own section (SPEC-010 E12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ProviderSettings {
    /// `None` until a default model is saved.
    pub configuration: Option<AgentConfiguration>,
    /// The saved switches; [`AgentSwitches::default`] while nothing was ever saved.
    pub switches: AgentSwitches,
    /// `[provider.codex]`: whether Codex is on and the executable the person chose. A file
    /// without the section reads as on, with the `[provider]` `executable_path` as the saved path.
    pub codex: CodexSettings,
    /// `[provider.claude]`; [`ClaudeCodeSettings::default`] (off) when the file has none.
    pub claude: ClaudeCodeSettings,
    /// `[provider.claude]` `commands`: whether Claude Code turns may run commands (SPEC-016
    /// DD-08). On unless saved off, also without the section.
    pub claude_commands: bool,
}

/// Reads the user-editable provider section before falling back to the legacy local database,
/// with the saved executable resolved ([`settings_at`]).
pub(super) fn settings(store: &Store) -> Result<ProviderSettings, WorkbenchError> {
    settings_at(&store.directory, || Ok(&store.connection))
}

/// The provider section exactly as saved, for the writers that keep part of it: a save never
/// replaces the person's executable with a resolved one.
pub(super) fn saved_settings(store: &Store) -> Result<ProviderSettings, WorkbenchError> {
    saved_settings_at(&store.directory, || Ok(&store.connection))
}

/// The saved model selection ([`settings`]), `None` until a default model is saved.
pub(super) fn configuration(store: &Store) -> Result<Option<AgentConfiguration>, WorkbenchError> {
    Ok(settings(store)?.configuration)
}

/// [`settings`] for callers without the writer: the settings file is read first, and the legacy
/// row through a connection borrowed only when the file is absent.
///
/// The Codex executable is resolved by the one executable rule ([`configured_executable`]) from
/// the saved Codex path, or by detection without one: a saved Codex that an update moved (a
/// version-stamped Windows app package, a relocated macOS bundle) reads as the installation that
/// replaced it. Every reader (discovery, composer state, admission, skills, refinement) therefore
/// judges and starts the same executable; the saved file is not rewritten.
pub(super) fn settings_at<C: std::ops::Deref<Target = Connection>>(
    directory: &std::path::Path,
    connection: impl FnOnce() -> Result<C, WorkbenchError>,
) -> Result<ProviderSettings, WorkbenchError> {
    let mut settings = saved_settings_at(directory, connection)?;
    settings.configuration = settings
        .configuration
        .map(|configuration| resolved(configuration, &settings.codex))
        .transpose()?;
    Ok(settings)
}

/// The Codex executable for `codex`, resolved by the one executable rule
/// ([`configured_executable`]). Fails with [`WorkbenchError::Unavailable`] when a moved saved path
/// cannot be searched again (the installed Codex app packages cannot be listed).
pub(super) fn codex_executable(
    codex: &CodexSettings,
) -> Result<std::path::PathBuf, WorkbenchError> {
    configured_executable(codex.executable_path.as_deref().map(std::path::Path::new))
}

/// `configuration` with its executable set to the resolved Codex executable of `codex`
/// ([`codex_executable`]); the saved `executable_path` of a selection only mirrors it.
pub(super) fn resolved(
    mut configuration: AgentConfiguration,
    codex: &CodexSettings,
) -> Result<AgentConfiguration, WorkbenchError> {
    configuration.executable_path = codex_executable(codex)?.to_string_lossy().into_owned();
    Ok(configuration)
}

/// [`settings_at`] without resolving the saved executable: the provider section exactly as saved.
pub(super) fn saved_settings_at<C: std::ops::Deref<Target = Connection>>(
    directory: &std::path::Path,
    connection: impl FnOnce() -> Result<C, WorkbenchError>,
) -> Result<ProviderSettings, WorkbenchError> {
    let path = directory.join(SETTINGS_FILE);
    if path.try_exists()? {
        return parse_settings(&std::fs::read_to_string(path)?);
    }
    let legacy: Option<AgentConfiguration> = connection()?
        .query_row(
            "SELECT configuration FROM agent_settings WHERE id=1",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .map(|value| serde_json::from_str(&value))
        .transpose()?;
    Ok(ProviderSettings {
        switches: legacy
            .as_ref()
            .map(AgentConfiguration::switches)
            .unwrap_or_default(),
        codex: CodexSettings {
            enabled: true,
            executable_path: legacy.as_ref().map(|c| c.executable_path.clone()),
        },
        configuration: legacy,
        claude: ClaudeCodeSettings::default(),
        claude_commands: true,
    })
}

/// [`settings_at`]'s saved model selection, `None` until a default model is saved.
#[cfg(test)]
pub(super) fn configuration_at<C: std::ops::Deref<Target = Connection>>(
    directory: &std::path::Path,
    connection: impl FnOnce() -> Result<C, WorkbenchError>,
) -> Result<Option<AgentConfiguration>, WorkbenchError> {
    Ok(settings_at(directory, connection)?.configuration)
}

/// Atomically writes only personal provider choices; review and source records remain in SQLite.
/// The default model is written as its provider's identifier (`model_provider`) and model
/// identifier (`model`).
///
/// The switches are saved on their own ([`save_switches`]) and may change while the caller
/// validates its selection, so a store that already holds settings keeps its saved switches; the
/// caller's switches are used only for the first save.
///
/// The selection's `executable_path` names the Codex executable. When it is not the one the saved
/// Codex settings resolve to, the person chose another and it becomes the saved Codex path; when
/// it is, the Codex settings are unchanged, so choosing a model never pins a detected executable.
pub(super) fn save_configuration(
    store: &Store,
    configuration: &AgentConfiguration,
) -> Result<(), WorkbenchError> {
    let mut stored = saved_settings(store)?;
    let first_save =
        stored.configuration.is_none() && !store.directory.join(SETTINGS_FILE).try_exists()?;
    let switches = if first_save {
        configuration.switches()
    } else {
        stored.switches
    };
    if std::path::Path::new(&configuration.executable_path) != codex_executable(&stored.codex)? {
        stored.codex.executable_path = Some(configuration.executable_path.clone());
    }
    write_settings(
        store,
        Some(&configuration.clone().with_switches(switches)),
        &switches,
        &stored.codex,
        &stored.claude,
        stored.claude_commands,
    )
}

/// Moves only a saved default model after a visibility edit. Provider paths and switches stay
/// exactly as saved; this local preference repair starts no discovery or executable resolution.
pub(crate) fn save_default_model(
    store: &Store,
    defaults: &crate::preferences::InlineChatDefaults,
) -> Result<(), WorkbenchError> {
    let mut stored = saved_settings(store)?;
    if let Some(configuration) = &mut stored.configuration {
        configuration.model.clone_from(&defaults.model);
        configuration
            .reasoning_effort
            .clone_from(&defaults.reasoning_effort);
        write_settings(
            store,
            stored.configuration.as_ref(),
            &stored.switches,
            &stored.codex,
            &stored.claude,
            stored.claude_commands,
        )?;
    }
    Ok(())
}

/// The saved app model without resolving or starting its executable.
pub(crate) fn saved_default_model(
    store: &Store,
) -> Result<Option<crate::preferences::InlineChatDefaults>, WorkbenchError> {
    saved_settings(store)?
        .configuration
        .map(|configuration| {
            let defaults = crate::preferences::InlineChatDefaults {
                model: configuration.model,
                reasoning_effort: configuration.reasoning_effort,
            };
            defaults.validate()?;
            Ok(defaults)
        })
        .transpose()
}

/// Atomically saves the switches, keeping the saved model selection as it is. Without a saved
/// model the file holds the switches alone.
pub(super) fn save_switches(store: &Store, switches: AgentSwitches) -> Result<(), WorkbenchError> {
    let stored = saved_settings(store)?;
    let saved = stored
        .configuration
        .map(|saved| saved.with_switches(switches));
    write_settings(
        store,
        saved.as_ref(),
        &switches,
        &stored.codex,
        &stored.claude,
        stored.claude_commands,
    )
}

/// Atomically saves Codex's settings, keeping the model selection, the switches and Claude Code's
/// section as they are (SPEC-010 E14). The selection's `executable_path` is a mirror no reader
/// uses for resolution, so it is not rewritten.
pub(super) fn save_codex(store: &Store, codex: &CodexSettings) -> Result<(), WorkbenchError> {
    let stored = saved_settings(store)?;
    write_settings(
        store,
        stored.configuration.as_ref(),
        &stored.switches,
        codex,
        &stored.claude,
        stored.claude_commands,
    )
}

/// Atomically saves Claude Code's section, keeping the Codex selection and the switches as they
/// are (SPEC-010 E12).
pub(super) fn save_claude(
    store: &Store,
    claude: &ClaudeCodeSettings,
) -> Result<(), WorkbenchError> {
    let stored = saved_settings(store)?;
    write_settings(
        store,
        stored.configuration.as_ref(),
        &stored.switches,
        &stored.codex,
        claude,
        stored.claude_commands,
    )
}

/// Atomically saves whether Claude Code turns may run commands, keeping every other setting.
pub(super) fn save_claude_commands(store: &Store, commands: bool) -> Result<(), WorkbenchError> {
    let stored = saved_settings(store)?;
    write_settings(
        store,
        stored.configuration.as_ref(),
        &stored.switches,
        &stored.codex,
        &stored.claude,
        commands,
    )
}

fn write_settings(
    store: &Store,
    configuration: Option<&AgentConfiguration>,
    switches: &AgentSwitches,
    codex: &CodexSettings,
    claude: &ClaudeCodeSettings,
    claude_commands: bool,
) -> Result<(), WorkbenchError> {
    let mut body = String::from(
        "# Peer Spec user settings. Other sections may be added without changing provider settings.\n\n[provider]\n",
    );
    if let Some(configuration) = configuration {
        body.push_str(&format!(
            "executable_path = {}\nmodel_provider = {}\nmodel = {}\nreasoning_effort = {}\n",
            serde_json::to_string(&configuration.executable_path)?,
            serde_json::to_string(configuration.model.provider.id())?,
            serde_json::to_string(&configuration.model.model_id)?,
            serde_json::to_string(&configuration.reasoning_effort)?,
        ));
    }
    body.push_str(&format!(
        "mcp_servers_enabled = {}\nplugins_enabled = {}\nskills_enabled = {}\ndebug_diagnostics = {}\n",
        switches.mcp_servers_enabled,
        switches.plugins_enabled,
        switches.skills_enabled,
        switches.debug_diagnostics,
    ));
    // Builds before SPEC-010 read only `[provider]` and skip the sections below. Codex's section is
    // always written: without it a reader takes the mirrored `executable_path` above as the
    // person's choice.
    body.push_str(&format!(
        "\n[{CODEX_SECTION}]\nenabled = {}\n",
        codex.enabled
    ));
    if let Some(path) = &codex.executable_path {
        body.push_str(&format!(
            "executable_path = {}\n",
            serde_json::to_string(path)?
        ));
    }
    // A file that never changed Claude Code's settings keeps its earlier shape.
    if *claude != ClaudeCodeSettings::default() || !claude_commands {
        body.push_str(&format!(
            "\n[{CLAUDE_SECTION}]\nenabled = {}\n",
            claude.enabled
        ));
        if let Some(path) = &claude.executable_path {
            body.push_str(&format!(
                "executable_path = {}\n",
                serde_json::to_string(path)?
            ));
        }
        // Written only when off: absent means on.
        if !claude_commands {
            body.push_str("commands = false\n");
        }
    }
    crate::storage::write_personal_settings(&store.directory, SETTINGS_FILE, body.as_bytes())
}

/// The section header of Claude Code's settings, without brackets.
const CLAUDE_SECTION: &str = "provider.claude";
/// The section header of Codex's settings, without brackets.
const CODEX_SECTION: &str = "provider.codex";

/// The `enabled` and `executable_path` keys of a provider section; `None` for a missing `enabled`.
fn parse_provider_section(
    values: &BTreeMap<&str, &str>,
    name: &str,
) -> Result<(Option<bool>, Option<String>), WorkbenchError> {
    let invalid =
        || WorkbenchError::InvalidInput(format!("Invalid {name} setting in settings.toml."));
    if values
        .keys()
        .any(|key| !["enabled", "executable_path"].contains(key))
    {
        return Err(invalid());
    }
    Ok((
        values
            .get("enabled")
            .map(|value| value.parse::<bool>().map_err(|_| invalid()))
            .transpose()?,
        values
            .get("executable_path")
            .map(|value| serde_json::from_str(value).map_err(|_| invalid()))
            .transpose()?,
    ))
}

/// Reads `[provider.claude]` from its `values`: the section and the commands setting. An absent
/// section is the default (off) with commands on.
fn parse_claude(
    values: &BTreeMap<&str, &str>,
) -> Result<(ClaudeCodeSettings, bool), WorkbenchError> {
    let mut values = values.clone();
    let commands = values
        .remove("commands")
        .map(|value| {
            value.parse::<bool>().map_err(|_| {
                WorkbenchError::InvalidInput("Invalid Claude Code setting in settings.toml.".into())
            })
        })
        .transpose()?
        .unwrap_or(true);
    let (enabled, executable_path) = parse_provider_section(&values, "Claude Code")?;
    Ok((
        ClaudeCodeSettings {
            enabled: enabled.unwrap_or(false),
            executable_path,
        },
        commands,
    ))
}

/// Reads `[provider.codex]` from its `values`. `section` tells whether the file has the section:
/// without it Codex is on and the legacy `[provider]` `executable_path` (`legacy`) is the saved
/// path, as it was before Codex could be turned off; with it, the section decides and a missing
/// path is detection.
fn parse_codex(
    values: &BTreeMap<&str, &str>,
    section: bool,
    legacy: Option<String>,
) -> Result<CodexSettings, WorkbenchError> {
    if !section {
        return Ok(CodexSettings {
            enabled: true,
            executable_path: legacy,
        });
    }
    let (enabled, executable_path) = parse_provider_section(values, "Codex")?;
    Ok(CodexSettings {
        enabled: enabled.unwrap_or(true),
        executable_path,
    })
}

fn parse_settings(source: &str) -> Result<ProviderSettings, WorkbenchError> {
    /// The section a line belongs to; other sections are left to their own readers.
    enum Section {
        Provider,
        Codex,
        Claude,
        Other,
    }
    let mut section = Section::Other;
    let mut values = BTreeMap::new();
    let mut codex_values = BTreeMap::new();
    let mut codex_section = false;
    let mut claude_values = BTreeMap::new();
    for raw in source.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = match &line[1..line.len() - 1] {
                "provider" => Section::Provider,
                CODEX_SECTION => {
                    codex_section = true;
                    Section::Codex
                }
                CLAUDE_SECTION => Section::Claude,
                _ => Section::Other,
            };
            continue;
        }
        let values = match section {
            Section::Provider => &mut values,
            Section::Codex => &mut codex_values,
            Section::Claude => &mut claude_values,
            Section::Other => continue,
        };
        let Some((key, value)) = line.split_once('=') else {
            return Err(WorkbenchError::InvalidInput(
                "Invalid provider setting in settings.toml.".into(),
            ));
        };
        if values.insert(key.trim(), value.trim()).is_some() {
            return Err(WorkbenchError::InvalidInput(
                "Duplicate provider setting in settings.toml.".into(),
            ));
        }
    }
    let (claude, claude_commands) = parse_claude(&claude_values)?;
    let string = |name| {
        values
            .get(name)
            .ok_or_else(|| {
                WorkbenchError::InvalidInput("Missing provider setting in settings.toml.".into())
            })
            .and_then(|value| serde_json::from_str(value).map_err(Into::into))
    };
    let boolean = |name| {
        values
            .get(name)
            .ok_or_else(|| {
                WorkbenchError::InvalidInput("Missing provider setting in settings.toml.".into())
            })
            .and_then(|value| {
                value.parse::<bool>().map_err(|_| {
                    WorkbenchError::InvalidInput(
                        "Invalid provider setting in settings.toml.".into(),
                    )
                })
            })
    };
    let switches = AgentSwitches {
        mcp_servers_enabled: boolean("mcp_servers_enabled")?,
        plugins_enabled: boolean("plugins_enabled")?,
        skills_enabled: boolean("skills_enabled")?,
        debug_diagnostics: if values.contains_key("debug_diagnostics") {
            boolean("debug_diagnostics")?
        } else {
            false
        },
    };
    // A file saved before a default model was chosen holds the switches alone.
    if !values.contains_key("model") {
        if ["executable_path", "model_provider", "reasoning_effort"]
            .iter()
            .any(|name| values.contains_key(name))
        {
            return Err(WorkbenchError::InvalidInput(
                "Missing provider setting in settings.toml.".into(),
            ));
        }
        return Ok(ProviderSettings {
            configuration: None,
            switches,
            codex: parse_codex(&codex_values, codex_section, None)?,
            claude,
            claude_commands,
        });
    }
    // A file written before schema 12 has no `model_provider`: its model is a Codex model, the
    // only provider then.
    let provider = if values.contains_key("model_provider") {
        let id: String = string("model_provider")?;
        ProviderKind::from_id(&id).ok_or_else(|| {
            WorkbenchError::InvalidInput(format!("Unknown model provider {id:?} in settings.toml."))
        })?
    } else {
        ProviderKind::Codex
    };
    let executable_path: String = string("executable_path")?;
    Ok(ProviderSettings {
        codex: parse_codex(&codex_values, codex_section, Some(executable_path.clone()))?,
        configuration: Some(AgentConfiguration {
            executable_path,
            model: ModelRef {
                provider,
                model_id: string("model")?,
            },
            reasoning_effort: string("reasoning_effort")?,
            mcp_servers_enabled: switches.mcp_servers_enabled,
            plugins_enabled: switches.plugins_enabled,
            skills_enabled: switches.skills_enabled,
            debug_diagnostics: switches.debug_diagnostics,
        }),
        switches,
        claude,
        claude_commands,
    })
}
pub(crate) fn load(connection: &Connection, id: &str) -> Result<Option<AgentRun>, WorkbenchError> {
    connection
        .query_row("SELECT snapshot FROM agent_runs WHERE id=?1", [id], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
        .map(|value| serde_json::from_str(&value).map_err(Into::into))
        .transpose()
}
/// Snapshot keys the run's typed value does not carry: the work steps, the context usage
/// (SPEC-012 D4) and why its session takes no steered messages (SPEC-016 DD-13a). The turn records
/// them; [`save`] keeps whichever exist when it rewrites the run.
const RECORDED_KEYS: [&str; 3] = [
    "$.work_steps",
    "$.context_usage",
    super::steering::UNAVAILABLE_KEY,
];

/// Replaces a run's snapshot with `?2`, keeping its [`RECORDED_KEYS`].
static SAVE_SNAPSHOT: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let value = RECORDED_KEYS.iter().fold("?2".to_owned(), |value, key| {
        format!(
            "CASE WHEN json_type(snapshot,'{key}') IS NULL THEN {value} ELSE json_set({value},'{key}',json_extract(snapshot,'{key}')) END"
        )
    });
    format!("UPDATE agent_runs SET snapshot={value} WHERE id=?1")
});

pub(super) fn save(connection: &Connection, run: &AgentRun) -> Result<(), WorkbenchError> {
    let transaction = if connection.is_autocommit() {
        Some(connection.unchecked_transaction()?)
    } else {
        None
    };
    if !run.status.is_active() && run.status != AgentRunStatus::Queued {
        // Shared queue observers must see terminal providers even while dispatch is paused.
        // Only the actual active-to-terminal transition advances freshness; source settlement
        // remains the dispatcher's responsibility and unchanged terminal saves are idempotent.
        connection.execute(
            "UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?2 AND EXISTS(SELECT 1 FROM editing_jobs j WHERE j.id IN(?1,(SELECT origin_run_id FROM agent_reconciliation_requests WHERE run_id=?1)) AND j.mode!='ParallelSessions') AND EXISTS(SELECT 1 FROM agent_runs WHERE id=?1 AND json_extract(snapshot,'$.status') IN('Preparing','Running','WaitingForAnswers','Applying'))",
            params![run.run_id,run.specification_id],
        )?;
    }
    connection.execute(
        &SAVE_SNAPSHOT,
        params![run.run_id, serde_json::to_string(run)?],
    )?;
    if !run.status.is_active() {
        super::steering::finish(connection, &run.run_id)?;
        super::questions::finish(connection, &run.run_id)?;
        connection.execute(
            "DELETE FROM agent_reservations WHERE run_id=?1",
            [&run.run_id],
        )?;
        // Every terminal path (completion, failure, stop, recovery, owner loss) passes here.
        super::workspace::release(connection, &run.run_id)?;
        if run.status.ended_without_answer() {
            super::requests::record_unfinished(connection, &run.run_id)?;
        }
    }
    if let Some(transaction) = transaction {
        transaction.commit()?;
    }
    Ok(())
}
/// Saves `run` in its own transaction on the section's writer, then publishes it with
/// [`publish_run`]. The section must not have a transaction open.
pub(super) fn save_published(
    state: &WriterSection<'_>,
    run: &AgentRun,
) -> Result<(), WorkbenchError> {
    if !state.store.connection.is_autocommit() {
        return Err(WorkbenchError::RecoveryRequired(
            "A run snapshot cannot be saved and published inside another transaction.".into(),
        ));
    }
    save(&state.store.connection, run)?;
    publish_run(state, &run.run_id)
}
/// Publishes the committed state around one run after the commit that changed it: `RunChanged`,
/// `SteeringChanged`, `ConversationChanged` for its discussion (agent replies and provider titles)
/// and `EditingChanged` for its specification, each only when its version advanced, and
/// `DiscussionGroupChanged` when the run's change altered what its discussion needs.
///
/// A run whose new snapshot is terminal may have released one of the shared provider reservations
/// (REQ-050.10), so it raises every queue dispatcher's wake signal. Every publication also updates
/// the in-memory agent activity of hosted shares and live replicas
/// ([`crate::collaboration::activity::run_published`]).
pub(crate) fn publish_run(state: &WriterSection<'_>, run_id: &str) -> Result<(), WorkbenchError> {
    let row = state.store.connection.query_row(
        "SELECT r.version,r.steering_version,r.conversation_id,c.version,c.specification_id,json_extract(r.snapshot,'$.status'),c.project_id
         FROM agent_runs r JOIN conversations c ON c.id=r.conversation_id WHERE r.id=?1",
        [run_id],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        },
    );
    let Ok((
        version,
        steering,
        conversation_id,
        conversation,
        specification_id,
        status,
        project_id,
    )) = row
    else {
        state.publish(ChangeKind::Resync)?;
        return Ok(());
    };
    let run_changed = state.publish(ChangeKind::committed(Ok(version), |version| {
        ChangeKind::RunChanged {
            run_id: run_id.to_owned(),
            version,
        }
    }))?;
    // A run that never had a steering request has nothing to announce.
    if steering > 0 {
        state.publish(ChangeKind::committed(Ok(steering), |version| {
            ChangeKind::SteeringChanged {
                run_id: run_id.to_owned(),
                version,
            }
        }))?;
    }
    state.publish(ChangeKind::committed(Ok(conversation), |version| {
        ChangeKind::ConversationChanged {
            conversation_id: conversation_id.clone(),
            version,
        }
    }))?;
    // A project discussion has no editing queue.
    if let Some(specification_id) = &specification_id {
        super::scheduling::publish_editing(state, specification_id)?;
    }
    if run_changed {
        let owner = crate::conversations::DiscussionOwner::from_columns(
            specification_id.as_deref(),
            project_id.as_deref(),
        )?;
        crate::conversations::publish_groups(state, &owner, Some(&conversation_id))?;
    }
    let status: Option<AgentRunStatus> =
        serde_json::from_value(serde_json::Value::String(status)).ok();
    if run_changed
        && status.is_none_or(|status| !status.is_active() && status != AgentRunStatus::Queued)
    {
        state.queue_wakeups().raise_all();
    }
    // The agent activity shared people see (SPEC-018 design §6); memory only.
    crate::collaboration::activity::run_published(state, run_id, &conversation_id, status)?;
    // A run that ended without an answer to an approved request tells the requester (SPEC-020 D6).
    if status.is_some_and(AgentRunStatus::ended_without_answer)
        && let Some(message_id) =
            super::requests::unfinished_request(&state.store.connection, run_id)?
    {
        state.relay_agent_outcome(&message_id);
    }
    Ok(())
}
/// What one pass of run recovery did.
pub(crate) struct RunRecovery {
    /// Runs marked `Interrupted`, for the caller to publish after their commits.
    pub interrupted: Vec<String>,
    /// Runs whose recovery failed; each stays as stored and becomes a blocker for its discussion.
    pub failures: Vec<RunRecoveryFailure>,
}

/// Recovery never interrupts a live lease owner or starts a provider. Unowned activity is retained
/// as Interrupted; only incomplete application-owned capture files may be discarded.
///
/// Each run is recovered in its own immediate transaction while its lease is held (design §4.3):
/// an unreadable snapshot, a lease or capture-discard failure, or a failed save leaves that run as
/// stored and is reported in [`RunRecovery::failures`]; other runs are unaffected. Only a failure
/// to list the runs is an error.
pub(crate) fn recover(store: &Store) -> Result<RunRecovery, WorkbenchError> {
    let candidates = {
        // An unreadable snapshot is listed too, so that it becomes a blocker instead of
        // failing the query.
        let mut query = store.connection.prepare(
            "SELECT r.id,r.conversation_id,c.specification_id,r.snapshot FROM agent_runs r
             LEFT JOIN conversations c ON c.id=r.conversation_id
             WHERE NOT json_valid(r.snapshot)
                OR json_extract(r.snapshot,'$.status') IN ('Preparing','Running','WaitingForAnswers','Applying')
             ORDER BY r.ordinal",
        )?;
        query
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
    };
    let mut recovery = RunRecovery {
        interrupted: Vec::new(),
        failures: Vec::new(),
    };
    for (run_id, conversation_id, specification_id, snapshot) in candidates {
        match recover_run(store, &snapshot) {
            Ok(true) => recovery.interrupted.push(run_id),
            Ok(false) => {}
            Err(error) => recovery.failures.push(RunRecoveryFailure {
                run_id,
                conversation_id,
                specification_id,
                diagnostic: format!(
                    "This agent run could not be recovered: {error}. It is left as stored and recovery is retried when Peer Spec restarts."
                ),
            }),
        }
    }
    Ok(recovery)
}

/// Recovers one run; returns whether it was marked `Interrupted`.
fn recover_run(store: &Store, snapshot: &str) -> Result<bool, WorkbenchError> {
    let mut run: AgentRun = serde_json::from_str(snapshot).map_err(|error| {
        WorkbenchError::RecoveryRequired(format!("its stored record is unreadable ({error})"))
    })?;
    if !run.status.is_active() {
        return Ok(false);
    }
    let Some(_lease) = RunLease::acquire(&store.directory, &run.run_id)? else {
        return Ok(false);
    };
    let transaction = rusqlite::Transaction::new_unchecked(
        &store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    if run.capture == AgentCaptureState::Pending {
        super::capture::discard_pending(&store.directory, &run.run_id)?;
    }
    run.status = AgentRunStatus::Interrupted;
    run.question_request = None;
    run.error=Some("The run owner stopped before a confirmed outcome. Its admitted input is retained; a retry returns this outcome without recapturing or restarting.".into());
    save(&transaction, &run)?;
    transaction.commit()?;
    Ok(true)
}

/// [`recover`] on the section's writer, publishing every run it interrupted after its commit.
/// A run whose recovery fails becomes a blocker for its discussion (with `RecoveryChanged` for
/// its specification) instead of failing the caller; a run that recovers clears its blocker with
/// the same notice.
pub(super) fn recover_published(state: &WriterSection<'_>) -> Result<(), WorkbenchError> {
    let recovery = recover(&state.store)?;
    for run_id in recovery.interrupted {
        let cleared = state.recovery().run_recovered(&run_id);
        publish_run(state, &run_id)?;
        if let Some(blocker) = cleared {
            match blocker.specification_id {
                Some(specification_id) => {
                    state.publish(ChangeKind::RecoveryChanged { specification_id })?
                }
                None => state.publish(ChangeKind::Resync)?,
            };
        }
    }
    for failure in recovery.failures {
        let specification_id = failure.specification_id.clone();
        if !state.recovery().run_failed(failure) {
            continue;
        }
        match specification_id {
            Some(specification_id) => {
                state.publish(ChangeKind::RecoveryChanged { specification_id })?
            }
            None => state.publish(ChangeKind::Resync)?,
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_settings_toml_round_trips_and_is_authoritative() {
        let directory =
            std::env::temp_dir().join(format!("peer-settings-{}", uuid::Uuid::new_v4()));
        let store =
            Store::open(crate::storage::DataDirectory::acquire(&directory, "test").unwrap())
                .unwrap();
        let expected = AgentConfiguration {
            executable_path: "/Applications/Codex.app/Contents/Resources/codex".into(),
            model: ModelRef::codex("gpt-6-astra"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: false,
            plugins_enabled: true,
            skills_enabled: false,
            debug_diagnostics: true,
        };
        save_configuration(&store, &expected).unwrap();
        assert_eq!(
            saved_settings(&store).unwrap().configuration,
            Some(expected)
        );
        let source = std::fs::read_to_string(directory.join(SETTINGS_FILE)).unwrap();
        assert!(source.contains("[provider]"));
        assert!(source.contains("mcp_servers_enabled = false"));
        assert!(source.contains("debug_diagnostics = true"));
        assert!(source.contains("model_provider = \"codex\"\nmodel = \"gpt-6-astra\""));
        let legacy = source.replace("debug_diagnostics = true\n", "");
        assert!(!parse_settings(&legacy).unwrap().switches.debug_diagnostics);
        // A file written before schema 12 names no provider: its model is a Codex model.
        let before_providers = source.replace("model_provider = \"codex\"\n", "");
        assert_eq!(
            parse_settings(&before_providers)
                .unwrap()
                .configuration
                .unwrap()
                .model,
            ModelRef::codex("gpt-6-astra")
        );
        assert!(
            parse_settings(&source.replace("\"codex\"", "\"unknown\"")).is_err(),
            "an unregistered provider is refused, not read as Codex"
        );
        assert!(
            parse_settings(
                &source.replace("debug_diagnostics = true", "debug_diagnostics = invalid")
            )
            .is_err()
        );
        drop(store);
        std::fs::remove_dir_all(directory).unwrap();
    }

    /// SPEC-010 E12: Claude Code's section is optional and independent. A file without it (every
    /// earlier file) reads as Claude Code off with Codex unchanged; saving it keeps the Codex
    /// selection and switches, and saving those keeps it.
    #[test]
    fn the_claude_code_section_is_optional_and_kept_by_every_writer() {
        let directory =
            std::env::temp_dir().join(format!("peer-claude-settings-{}", uuid::Uuid::new_v4()));
        let store =
            Store::open(crate::storage::DataDirectory::acquire(&directory, "test").unwrap())
                .unwrap();
        let selection = AgentConfiguration {
            executable_path: "/fixture/codex".into(),
            model: ModelRef::codex("gpt-6-astra"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        save_configuration(&store, &selection).unwrap();
        let before = std::fs::read_to_string(directory.join(SETTINGS_FILE)).unwrap();
        assert!(
            !before.contains("provider.claude"),
            "an untouched file keeps its shape"
        );
        assert_eq!(
            saved_settings(&store).unwrap().claude,
            ClaudeCodeSettings::default()
        );

        let claude = ClaudeCodeSettings {
            enabled: true,
            executable_path: Some("/fixture/claude".into()),
        };
        save_claude(&store, &claude).unwrap();
        save_switches(&store, AgentSwitches::default()).unwrap();
        save_configuration(&store, &selection).unwrap();
        let saved = saved_settings(&store).unwrap();
        assert_eq!(saved.claude, claude);
        assert_eq!(saved.configuration, Some(selection.clone()));
        let source = std::fs::read_to_string(directory.join(SETTINGS_FILE)).unwrap();
        assert!(
            source.starts_with(&before),
            "the [provider] section is unchanged"
        );
        assert!(source.contains(
            "[provider.claude]\nenabled = true\nexecutable_path = \"/fixture/claude\"\n"
        ));
        for invalid in [
            "enabled = maybe",
            "enabled = true\ncolor = \"blue\"",
            "enabled = true\ncommands = sometimes",
        ] {
            let changed = source.replace("\nenabled = true", &format!("\n{invalid}"));
            assert_ne!(changed, source);
            assert!(parse_settings(&changed).is_err(), "{invalid}");
        }
        // SPEC-016: Claude Code's commands are on unless saved off, and every writer keeps them.
        assert!(saved.claude_commands);
        save_claude_commands(&store, false).unwrap();
        save_claude(&store, &claude).unwrap();
        save_configuration(&store, &selection).unwrap();
        let saved = saved_settings(&store).unwrap();
        assert!(!saved.claude_commands);
        assert_eq!(saved.claude, claude);
        save_claude_commands(&store, true).unwrap();
        let on = std::fs::read_to_string(directory.join(SETTINGS_FILE)).unwrap();
        assert_eq!(on, source, "commands on writes the earlier shape");
        drop(store);
        std::fs::remove_dir_all(directory).unwrap();
    }

    /// SPEC-010 E14: a file written before Codex could be turned off reads as Codex on with its
    /// `[provider]` path as the saved executable; once the section exists it decides, and a
    /// missing path there is detection. An unknown or malformed key is refused.
    #[test]
    fn the_codex_section_defaults_to_on_with_the_legacy_path() {
        let legacy = "[provider]\nexecutable_path = \"/fixture/codex\"\nmodel_provider = \"codex\"\nmodel = \"m\"\nreasoning_effort = \"high\"\nmcp_servers_enabled = true\nplugins_enabled = true\nskills_enabled = true\n";
        assert_eq!(
            parse_settings(legacy).unwrap().codex,
            CodexSettings {
                enabled: true,
                executable_path: Some("/fixture/codex".into()),
            }
        );
        assert_eq!(
            parse_settings(&format!("{legacy}\n[provider.codex]\nenabled = false\n"))
                .unwrap()
                .codex,
            CodexSettings {
                enabled: false,
                executable_path: None,
            }
        );
        let switches_only = "[provider]\nmcp_servers_enabled = true\nplugins_enabled = true\nskills_enabled = true\n";
        assert_eq!(
            parse_settings(switches_only).unwrap().codex,
            CodexSettings::default()
        );
        for invalid in ["enabled = maybe", "color = \"blue\""] {
            assert!(
                parse_settings(&format!("{legacy}\n[provider.codex]\n{invalid}\n")).is_err(),
                "{invalid}"
            );
        }
    }

    /// Choosing a model never pins a detected executable, while a selection that names another
    /// executable than the one resolved is the person's choice and is kept as the Codex path.
    #[test]
    fn a_selection_pins_only_an_executable_the_person_chose() {
        let directory =
            std::env::temp_dir().join(format!("peer-codex-pin-{}", uuid::Uuid::new_v4()));
        let store =
            Store::open(crate::storage::DataDirectory::acquire(&directory, "test").unwrap())
                .unwrap();
        let detected = codex_executable(&CodexSettings::default())
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let mut selection = AgentConfiguration {
            executable_path: detected,
            model: ModelRef::codex("gpt-6-astra"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        save_configuration(&store, &selection).unwrap();
        assert_eq!(saved_settings(&store).unwrap().codex.executable_path, None);

        selection.executable_path = crate::test_support::absolute("/fixture/chosen-codex");
        save_configuration(&store, &selection).unwrap();
        let saved = saved_settings(&store).unwrap();
        assert_eq!(
            saved.codex.executable_path.as_deref(),
            Some(selection.executable_path.as_str())
        );
        // Resetting to detection keeps the model selection.
        save_codex(&store, &CodexSettings::default()).unwrap();
        let reset = saved_settings(&store).unwrap();
        assert_eq!(reset.codex, CodexSettings::default());
        assert_eq!(reset.configuration.unwrap().model, selection.model);
        drop(store);
        std::fs::remove_dir_all(directory).unwrap();
    }

    /// The switches save and read back without a default model, and a later model selection
    /// keeps them (the Agent safety switches never wait for a model).
    #[test]
    fn switches_are_saved_without_a_model_and_survive_choosing_one() {
        let directory =
            std::env::temp_dir().join(format!("peer-switches-{}", uuid::Uuid::new_v4()));
        let store =
            Store::open(crate::storage::DataDirectory::acquire(&directory, "test").unwrap())
                .unwrap();
        assert_eq!(settings(&store).unwrap().switches, AgentSwitches::default());
        let switches = AgentSwitches {
            mcp_servers_enabled: false,
            plugins_enabled: true,
            skills_enabled: false,
            debug_diagnostics: true,
        };
        save_switches(&store, switches).unwrap();
        let saved = settings(&store).unwrap();
        assert_eq!((saved.configuration, saved.switches), (None, switches));
        let selection = AgentConfiguration {
            executable_path: "/fixture/codex".into(),
            model: ModelRef::codex("gpt-6-astra"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: switches.mcp_servers_enabled,
            plugins_enabled: switches.plugins_enabled,
            skills_enabled: switches.skills_enabled,
            debug_diagnostics: switches.debug_diagnostics,
        };
        save_configuration(&store, &selection).unwrap();
        let flipped = AgentSwitches {
            skills_enabled: true,
            ..switches
        };
        save_switches(&store, flipped).unwrap();
        let saved = settings(&store).unwrap();
        assert_eq!(saved.switches, flipped);
        assert_eq!(
            saved.configuration,
            Some(AgentConfiguration {
                skills_enabled: true,
                ..selection.clone()
            })
        );
        // A selection validated before the switches changed does not write its stale switches.
        save_configuration(&store, &selection).unwrap();
        assert_eq!(settings(&store).unwrap().switches, flipped);
        let source = std::fs::read_to_string(directory.join(SETTINGS_FILE)).unwrap();
        assert!(
            parse_settings(&source.replace("model = \"gpt-6-astra\"\n", "")).is_err(),
            "a selection without its model is refused, not read as switches only"
        );
        drop(store);
        std::fs::remove_dir_all(directory).unwrap();
    }

    /// Regression (2026-10-08): the composer refused "Codex is unavailable" while discovery found
    /// Codex, because discovery resolved the saved executable and the composer judged the saved
    /// path as written. A saved Codex app path whose version-stamped package an update replaced
    /// now reads, for every reader, as the one executable rule resolves it, and the settings file
    /// keeps the person's saved path through a later save.
    #[test]
    fn readers_resolve_a_moved_saved_executable_and_writers_keep_the_saved_path() {
        let directory =
            std::env::temp_dir().join(format!("peer-moved-codex-{}", uuid::Uuid::new_v4()));
        let store =
            Store::open(crate::storage::DataDirectory::acquire(&directory, "test").unwrap())
                .unwrap();
        // A Codex app package version that is no longer installed (Windows relocates it; other
        // systems keep it as saved).
        let moved = directory
            .join("WindowsApps")
            .join("OpenAI.Codex_0.0.0.1_x64__2p2nqsd0c76g0")
            .join("app")
            .join("resources")
            .join("codex.exe");
        let saved = AgentConfiguration {
            executable_path: moved.to_string_lossy().into_owned(),
            model: ModelRef::codex("gpt-6-astra"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        save_configuration(&store, &saved).unwrap();
        let resolved = configured_executable(Some(&moved)).unwrap();
        assert_eq!(
            cfg!(windows),
            crate::platform::codex_relocation(&moved).is_some(),
            "only Windows knows how a Codex app package moves"
        );
        for read in [
            settings(&store).unwrap().configuration,
            configuration(&store).unwrap(),
            configuration_at(&directory, || Ok(&store.connection)).unwrap(),
        ] {
            assert_eq!(
                read.unwrap().executable_path,
                resolved.to_string_lossy(),
                "every reader judges the executable discovery starts"
            );
        }
        save_switches(&store, AgentSwitches::default()).unwrap();
        assert_eq!(
            saved_settings(&store)
                .unwrap()
                .configuration
                .unwrap()
                .executable_path,
            saved.executable_path,
            "a save never replaces the saved path with the resolved one"
        );
        drop(store);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn saved_json_before_capability_switches_keeps_all_capabilities_enabled() {
        let configuration: AgentConfiguration = serde_json::from_str(
            r#"{"executable_path":"/fixture/provider","model":{"provider":"Codex","model_id":"fixture"},"reasoning_effort":"high"}"#,
        ).unwrap();
        assert!(configuration.mcp_servers_enabled);
        assert!(configuration.plugins_enabled);
        assert!(configuration.skills_enabled);
        assert!(!configuration.debug_diagnostics);
    }

    /// REQ-053.8: the run's enforcement matrix is stored when its session opens and read back
    /// unchanged for its details, with the weakest label derivable from it.
    #[test]
    fn the_stored_enforcement_matrix_round_trips() {
        use crate::agent::policy::*;
        let fixture = crate::review::test_support::ProposalFixture::new();
        let app = fixture.app();
        assert_eq!(app.agent_run_containment(&fixture.run_id).unwrap(), None);
        let policy = ContainmentPolicy {
            denied_reads: Vec::new(),
        };
        let record = RunContainment::new(
            ProviderKind::Codex,
            &policy,
            super::super::providers::codex::policy::matrix(&policy, crate::platform::HOST_OS),
            vec![IntegrationRecord::new(
                Integration::WebSearch,
                IntegrationState::Enabled,
            )],
        );
        record_containment(&fixture.database(), &fixture.run_id, &record).unwrap();
        let stored = app.agent_run_containment(&fixture.run_id).unwrap().unwrap();
        assert_eq!(stored, record);
        assert_eq!(stored.weakest_label(), Some(Enforcement::NotSandboxed));
        assert!(matches!(
            record_containment(&fixture.database(), "missing", &record),
            Err(WorkbenchError::NotFound(_))
        ));
    }
}
