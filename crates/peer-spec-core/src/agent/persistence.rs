//! Agent schema and transitions share the workbench's single serialized SQLite writer.
use super::{
    Access, AgentCaptureState, AgentConfiguration, AgentMode, AgentRun, AgentRunStatus,
    AgentSwitches, ClaudeCodeSettings, CodexSettings, LegacyAccessLevel, ModelRef, ProviderKind,
    ProviderProgram, SessionSwitch, SessionSwitches, SpecificationChanges, capture::FrozenInput,
    ownership::RunLease, policy::RunContainment,
    providers::codex::executable::configured_executable,
};
use crate::preferences::InlineChatDefaults;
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

/// The provider sections of the user's `settings.toml` (SPEC-021 REQ-139.2):
///
/// - `[provider]`: the default model (`model_provider`, `model`, `reasoning_effort`, all three
///   or none) and the shared switches ([`AgentSwitches`]);
/// - `[provider.codex]`: [`CodexSettings`] (on, executable, integration switches), `web`
///   (SPEC-026 D6) and `mode`, the provider's default [`AgentMode`];
/// - `[provider.claude]`: [`ClaudeCodeSettings`], `web` and `mode`;
/// - `[provider.opencode]` (optional): its program, `web` and `mode` (never auto review, which
///   OpenCode does not offer);
/// - `[agent]`: `specification_changes`, the default [`SpecificationChanges`] of discussions
///   that do not choose their own.
///
/// A store without the file reads as the documented defaults of a fresh store. A file that exists
/// overrides them key by key: a missing section or key keeps the fresh store's value, and a key
/// this build does not know (one an older or newer build wrote) is ignored; only a value that
/// cannot be read is refused with [`WorkbenchError::InvalidInput`]. The keys SPEC-035 replaced
/// (`approvals`, `auto_review` and Claude Code's `commands`) are ignored that way and are gone
/// after the next save. SPEC-035's one `[agent] access` level is read while the file has no
/// `specification_changes` ([`LegacyAccessLevel`]) and is gone after the next save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ProviderSettings {
    /// The default model and reasoning effort; `None` until one is saved.
    pub default_model: Option<InlineChatDefaults>,
    pub switches: AgentSwitches,
    pub codex: CodexSettings,
    pub claude: ClaudeCodeSettings,
    /// OpenCode's opt-in program. Older settings without this section keep it off.
    pub opencode: ProviderProgram,
    /// Whether OpenCode's web tools are offered.
    pub opencode_web: bool,
    /// Whether Codex turns may search the web (`[provider.codex] web`, SPEC-026 D6).
    pub codex_web: bool,
    /// Whether Claude Code turns get its web search and fetch tools (`[provider.claude] web`).
    pub claude_web: bool,
    /// Codex's default mode (`[provider.codex] mode`).
    pub codex_mode: AgentMode,
    /// Claude Code's default mode (`[provider.claude] mode`).
    pub claude_mode: AgentMode,
    /// OpenCode's default mode (`[provider.opencode] mode`); never auto review.
    pub opencode_mode: AgentMode,
    /// The specification changes of discussions without their own choice
    /// (`[agent] specification_changes`).
    pub specification_changes: SpecificationChanges,
}

impl Default for ProviderSettings {
    /// A fresh store: no default model, diagnostics off, Codex on with its integrations, Claude
    /// Code and OpenCode off, web access on, every provider asking, and specification changes
    /// reviewed.
    fn default() -> Self {
        Self {
            default_model: None,
            switches: AgentSwitches::default(),
            codex: CodexSettings::default(),
            claude: ClaudeCodeSettings::default(),
            opencode: ProviderProgram {
                enabled: false,
                executable_path: None,
            },
            opencode_web: true,
            codex_web: true,
            claude_web: true,
            codex_mode: AgentMode::Ask,
            claude_mode: AgentMode::Ask,
            opencode_mode: AgentMode::Ask,
            specification_changes: SpecificationChanges::Review,
        }
    }
}

impl ProviderSettings {
    /// The switches a provider spawn applies: Codex's integrations with the shared switches.
    pub fn session_switches(&self) -> SessionSwitches {
        SessionSwitches::resolve(&self.codex, self.switches)
    }

    /// `provider`'s program settings: whether it is on and the executable the person chose.
    pub fn program(&self, provider: ProviderKind) -> Result<ProviderProgram, WorkbenchError> {
        let (enabled, executable_path) = match provider {
            ProviderKind::Codex => (self.codex.enabled, &self.codex.executable_path),
            ProviderKind::ClaudeCode => (self.claude.enabled, &self.claude.executable_path),
            ProviderKind::OpenCode => (self.opencode.enabled, &self.opencode.executable_path),
            #[cfg(test)]
            ProviderKind::Fake => return Err(no_program(provider)),
        };
        Ok(ProviderProgram {
            enabled,
            executable_path: executable_path.clone(),
        })
    }

    /// Whether `provider`'s turns may use the web (SPEC-026 D6).
    pub fn web_access(&self, provider: ProviderKind) -> Result<bool, WorkbenchError> {
        match provider {
            ProviderKind::Codex => Ok(self.codex_web),
            ProviderKind::ClaudeCode => Ok(self.claude_web),
            ProviderKind::OpenCode => Ok(self.opencode_web),
            #[cfg(test)]
            ProviderKind::Fake => Err(no_program(provider)),
        }
    }

    fn web_access_mut(&mut self, provider: ProviderKind) -> Result<&mut bool, WorkbenchError> {
        match provider {
            ProviderKind::Codex => Ok(&mut self.codex_web),
            ProviderKind::ClaudeCode => Ok(&mut self.claude_web),
            ProviderKind::OpenCode => Ok(&mut self.opencode_web),
            #[cfg(test)]
            ProviderKind::Fake => Err(no_program(provider)),
        }
    }

    /// `provider`'s default mode. The test provider has no section and always asks.
    pub fn mode(&self, provider: ProviderKind) -> AgentMode {
        match provider {
            ProviderKind::Codex => self.codex_mode,
            ProviderKind::ClaudeCode => self.claude_mode,
            ProviderKind::OpenCode => self.opencode_mode,
            #[cfg(test)]
            ProviderKind::Fake => AgentMode::Ask,
        }
    }

    fn mode_mut(&mut self, provider: ProviderKind) -> Result<&mut AgentMode, WorkbenchError> {
        match provider {
            ProviderKind::Codex => Ok(&mut self.codex_mode),
            ProviderKind::ClaudeCode => Ok(&mut self.claude_mode),
            ProviderKind::OpenCode => Ok(&mut self.opencode_mode),
            #[cfg(test)]
            ProviderKind::Fake => Err(no_program(provider)),
        }
    }

    /// The access a turn of a discussion with `preferences` runs at on `provider`: the
    /// discussion's mode, else the provider's default, and its specification changes, else the
    /// default. Whether the provider offers the mode is not checked ([`Self::access`]).
    pub fn resolved(
        &self,
        preferences: &crate::conversations::ComposerPreferences,
        provider: ProviderKind,
    ) -> Access {
        Access::new(
            preferences.mode.unwrap_or(self.mode(provider)),
            preferences
                .specification_changes
                .unwrap_or(self.specification_changes),
        )
    }

    /// [`Self::resolved`], refusing a mode the provider does not offer (an auto review override
    /// on OpenCode) with [`WorkbenchError::InvalidInput`] naming the choice to make, never
    /// replacing it.
    pub fn access(
        &self,
        preferences: &crate::conversations::ComposerPreferences,
        provider: ProviderKind,
    ) -> Result<Access, WorkbenchError> {
        let access = self.resolved(preferences, provider);
        match provider.mode_unavailable(access.mode()) {
            Some(reason) => Err(WorkbenchError::InvalidInput(reason)),
            None => Ok(access),
        }
    }

    /// The saved default model as a turn configuration ([`Self::configuration_for`]); `None`
    /// until a default model is saved.
    pub fn configuration(&self) -> Result<Option<AgentConfiguration>, WorkbenchError> {
        self.default_model
            .as_ref()
            .map(|model| self.configuration_for(model))
            .transpose()
    }

    /// `model` as a turn configuration: the Codex executable resolved by the one executable rule
    /// ([`codex_executable`]) and the session switches of these settings. Every reader
    /// (discovery, composer state, admission, skills, refinement) therefore judges and starts the
    /// same executable; the saved path is never rewritten.
    pub fn configuration_for(
        &self,
        model: &InlineChatDefaults,
    ) -> Result<AgentConfiguration, WorkbenchError> {
        let executable = codex_executable(&self.codex)?;
        Ok(self.configuration_with(model, executable.to_string_lossy().into_owned()))
    }

    /// `model` as a turn configuration with `executable_path` taken as the Codex executable
    /// without resolving it, for a reader that reports a failed resolution itself (the composer).
    pub fn configuration_with(
        &self,
        model: &InlineChatDefaults,
        executable_path: String,
    ) -> AgentConfiguration {
        let switches = self.session_switches();
        AgentConfiguration {
            executable_path,
            model: model.model.clone(),
            reasoning_effort: model.reasoning_effort.clone(),
            mcp_servers_enabled: switches.mcp_servers_enabled,
            plugins_enabled: switches.plugins_enabled,
            skills_enabled: switches.skills_enabled,
            debug_diagnostics: switches.debug_diagnostics,
        }
    }
}

/// The provider settings of `store` ([`settings_at`]).
pub(super) fn settings(store: &Store) -> Result<ProviderSettings, WorkbenchError> {
    settings_at(&store.directory)
}

/// The provider settings saved in `directory`'s `settings.toml`, or the defaults of a fresh store
/// when there is no file. Reads the file only; nothing is resolved or started.
pub(super) fn settings_at(directory: &std::path::Path) -> Result<ProviderSettings, WorkbenchError> {
    let path = directory.join(SETTINGS_FILE);
    if !path.try_exists()? {
        return Ok(ProviderSettings::default());
    }
    parse_settings(&std::fs::read_to_string(path)?)
}

/// The saved default model's turn configuration, `None` until a default model is saved.
pub(super) fn configuration(store: &Store) -> Result<Option<AgentConfiguration>, WorkbenchError> {
    settings(store)?.configuration()
}

/// The Codex executable for `codex`, resolved by the one executable rule
/// ([`configured_executable`]): the saved path, or detection without one. A saved Codex that an
/// update moved (a version-stamped Windows app package, a relocated macOS bundle) reads as the
/// installation that replaced it. Fails with [`WorkbenchError::Unavailable`] when a moved saved
/// path cannot be searched again (the installed Codex app packages cannot be listed).
pub(super) fn codex_executable(
    codex: &CodexSettings,
) -> Result<std::path::PathBuf, WorkbenchError> {
    configured_executable(codex.executable_path.as_deref().map(std::path::Path::new))
}

/// Atomically saves the default model, keeping every other setting.
pub(super) fn save_default_model(
    store: &Store,
    model: &InlineChatDefaults,
) -> Result<(), WorkbenchError> {
    let mut settings = settings(store)?;
    settings.default_model = Some(model.clone());
    write_settings(store, &settings)
}

/// Moves only a saved default model after a visibility edit. Provider paths and switches stay
/// exactly as saved; this local preference repair starts no discovery or executable resolution.
pub(crate) fn repair_default_model(
    store: &Store,
    defaults: &InlineChatDefaults,
) -> Result<(), WorkbenchError> {
    if settings(store)?.default_model.is_some() {
        save_default_model(store, defaults)?;
    }
    Ok(())
}

/// The saved app model without resolving or starting its executable.
pub(crate) fn saved_default_model(
    store: &Store,
) -> Result<Option<InlineChatDefaults>, WorkbenchError> {
    settings(store)?
        .default_model
        .map(|defaults| {
            defaults.validate()?;
            Ok(defaults)
        })
        .transpose()
}

/// Atomically saves whether `provider` is on and its executable into its own section, keeping
/// every other setting (SPEC-010 E12, E14).
pub(super) fn save_program(
    store: &Store,
    provider: ProviderKind,
    program: &ProviderProgram,
) -> Result<(), WorkbenchError> {
    let mut settings = settings(store)?;
    let (enabled, executable_path) = match provider {
        ProviderKind::Codex => (
            &mut settings.codex.enabled,
            &mut settings.codex.executable_path,
        ),
        ProviderKind::ClaudeCode => (
            &mut settings.claude.enabled,
            &mut settings.claude.executable_path,
        ),
        ProviderKind::OpenCode => (
            &mut settings.opencode.enabled,
            &mut settings.opencode.executable_path,
        ),
        #[cfg(test)]
        ProviderKind::Fake => return Err(no_program(provider)),
    };
    *enabled = program.enabled;
    executable_path.clone_from(&program.executable_path);
    write_settings(store, &settings)
}

/// The test provider has no section of `settings.toml`.
#[cfg(test)]
fn no_program(provider: ProviderKind) -> WorkbenchError {
    WorkbenchError::InvalidInput(format!("{} has no saved program.", provider.display_name()))
}

/// Atomically saves one switch in the section that holds it (Codex's integrations, or the
/// shared `[provider]` switches), keeping every other setting; returns the switches as saved.
pub(super) fn save_session_switch(
    store: &Store,
    switch: SessionSwitch,
    enabled: bool,
) -> Result<SessionSwitches, WorkbenchError> {
    let mut settings = settings(store)?;
    *match switch {
        SessionSwitch::McpServersEnabled => &mut settings.codex.mcp_servers_enabled,
        SessionSwitch::PluginsEnabled => &mut settings.codex.plugins_enabled,
        SessionSwitch::SkillsEnabled => &mut settings.codex.skills_enabled,
        SessionSwitch::DebugDiagnostics => &mut settings.switches.debug_diagnostics,
    } = enabled;
    write_settings(store, &settings)?;
    Ok(settings.session_switches())
}

/// Atomically saves whether `provider`'s turns may use the web, keeping every other setting.
pub(super) fn save_web_access(
    store: &Store,
    provider: ProviderKind,
    enabled: bool,
) -> Result<(), WorkbenchError> {
    let mut settings = settings(store)?;
    *settings.web_access_mut(provider)? = enabled;
    write_settings(store, &settings)
}

/// Atomically saves `provider`'s default mode, keeping every other setting. A mode the provider
/// does not offer is refused with [`WorkbenchError::InvalidInput`].
pub(super) fn save_mode(
    store: &Store,
    provider: ProviderKind,
    mode: AgentMode,
) -> Result<(), WorkbenchError> {
    if let Some(reason) = provider.mode_unavailable(mode) {
        return Err(WorkbenchError::InvalidInput(reason));
    }
    let mut settings = settings(store)?;
    *settings.mode_mut(provider)? = mode;
    write_settings(store, &settings)
}

/// Atomically saves the default specification changes, keeping every other setting.
pub(super) fn save_specification_changes(
    store: &Store,
    specification_changes: SpecificationChanges,
) -> Result<(), WorkbenchError> {
    let mut settings = settings(store)?;
    settings.specification_changes = specification_changes;
    write_settings(store, &settings)
}

/// The app-wide "Auto-accept edits" file that Access replaced (SPEC-035 D4).
const AGENT_EDITS_FILE: &str = "agent-edits.json";

/// Adopts the replaced `agent-edits.json` once, when a store opens (SPEC-035 D4): a saved
/// `"automatically_apply": true` makes applying specification changes directly the default; then
/// the file is removed, so it is read only once. Any other content seeds nothing: a file this
/// build cannot read is reported in the diagnostics log and removed too, since nothing reads it
/// any more. A store without the file is left as it is.
pub(crate) fn adopt_agent_edits(store: &Store) -> Result<(), WorkbenchError> {
    let path = store.directory.join(AGENT_EDITS_FILE);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    match serde_json::from_slice::<serde_json::Value>(&bytes) {
        Ok(value) if value["automatically_apply"] == true => {
            save_specification_changes(store, SpecificationChanges::ApplyDirectly)?;
        }
        Ok(_) => {}
        Err(_) => crate::diagnostics_log::warning(
            "agent.settings",
            "agent-edits.json could not be read; the default specification changes are kept",
        ),
    }
    std::fs::remove_file(&path)?;
    Ok(())
}

/// Writes every provider section of `settings`; other sections of the file are not kept (this
/// file holds only provider settings).
fn write_settings(store: &Store, settings: &ProviderSettings) -> Result<(), WorkbenchError> {
    let mut body = String::from(
        "# Peer Spec user settings. Other sections may be added without changing provider settings.\n\n[provider]\n",
    );
    if let Some(model) = &settings.default_model {
        body.push_str(&format!(
            "model_provider = {}\nmodel = {}\nreasoning_effort = {}\n",
            serde_json::to_string(model.model.provider.id())?,
            serde_json::to_string(&model.model.model_id)?,
            serde_json::to_string(&model.reasoning_effort)?,
        ));
    }
    body.push_str(&format!(
        "debug_diagnostics = {}\n",
        settings.switches.debug_diagnostics
    ));
    let codex = &settings.codex;
    body.push_str(&format!(
        "\n[{CODEX_SECTION}]\nenabled = {}\n",
        codex.enabled
    ));
    push_executable_path(&mut body, codex.executable_path.as_deref())?;
    body.push_str(&format!(
        "mcp_servers_enabled = {}\nplugins_enabled = {}\nskills_enabled = {}\nweb = {}\nmode = {}\n",
        codex.mcp_servers_enabled,
        codex.plugins_enabled,
        codex.skills_enabled,
        settings.codex_web,
        serde_json::to_string(&settings.codex_mode)?,
    ));
    body.push_str(&format!(
        "\n[{CLAUDE_SECTION}]\nenabled = {}\n",
        settings.claude.enabled
    ));
    push_executable_path(&mut body, settings.claude.executable_path.as_deref())?;
    body.push_str(&format!(
        "web = {}\nmode = {}\n",
        settings.claude_web,
        serde_json::to_string(&settings.claude_mode)?
    ));
    body.push_str(&format!(
        "\n[{OPENCODE_SECTION}]\nenabled = {}\n",
        settings.opencode.enabled
    ));
    push_executable_path(&mut body, settings.opencode.executable_path.as_deref())?;
    body.push_str(&format!(
        "web = {}\nmode = {}\n",
        settings.opencode_web,
        serde_json::to_string(&settings.opencode_mode)?
    ));
    body.push_str(&format!(
        "\n[{AGENT_SECTION}]\nspecification_changes = {}\n",
        serde_json::to_string(&settings.specification_changes)?
    ));
    crate::storage::write_personal_settings(&store.directory, SETTINGS_FILE, body.as_bytes())
}

/// Appends an `executable_path` line for a saved path; detection writes none.
fn push_executable_path(body: &mut String, path: Option<&str>) -> Result<(), WorkbenchError> {
    if let Some(path) = path {
        body.push_str(&format!(
            "executable_path = {}\n",
            serde_json::to_string(path)?
        ));
    }
    Ok(())
}

/// The section header of the shared provider settings, without brackets.
const PROVIDER_SECTION: &str = "provider";
/// The section header of Claude Code's settings, without brackets.
const CLAUDE_SECTION: &str = "provider.claude";
/// The section header of Codex's settings, without brackets.
const CODEX_SECTION: &str = "provider.codex";
/// OpenCode's optional settings, added without rewriting existing files on read.
const OPENCODE_SECTION: &str = "provider.opencode";
/// The agent settings that belong to no provider (SPEC-035 D2), without brackets.
const AGENT_SECTION: &str = "agent";

/// The keys of one provider section as written, read by type. A key this build does not read
/// (one an older or newer build wrote) is ignored, and a missing key or section keeps the value of
/// a fresh store; only a value that cannot be read is refused.
struct SectionValues<'a> {
    name: &'static str,
    values: BTreeMap<&'a str, &'a str>,
}

impl<'a> SectionValues<'a> {
    /// The section `name` of `sections`; a missing section reads as an empty one.
    fn take(
        sections: &mut BTreeMap<&'a str, BTreeMap<&'a str, &'a str>>,
        name: &'static str,
    ) -> Self {
        Self {
            name,
            values: sections.remove(name).unwrap_or_default(),
        }
    }

    fn invalid(&self, key: &str) -> WorkbenchError {
        WorkbenchError::InvalidInput(format!(
            "Invalid {key} in [{}] of settings.toml.",
            self.name
        ))
    }

    /// The boolean `key`, or `default` when the section does not hold it.
    fn boolean(&mut self, key: &str, default: bool) -> Result<bool, WorkbenchError> {
        self.values.remove(key).map_or(Ok(default), |value| {
            value.parse().map_err(|_| self.invalid(key))
        })
    }

    /// The provider's `mode`, `None` when the section does not hold it; a mode `provider` does not
    /// offer cannot be read.
    fn mode(&mut self, provider: ProviderKind) -> Result<Option<AgentMode>, WorkbenchError> {
        let mode = self.optional::<AgentMode>("mode")?;
        if mode.is_some_and(|mode| provider.mode_unavailable(mode).is_some()) {
            return Err(self.invalid("mode"));
        }
        Ok(mode)
    }

    /// The optional JSON value `key` (a string, or an enum such as the mode `"full_access"`);
    /// `None` when absent.
    fn optional<T: serde::de::DeserializeOwned>(
        &mut self,
        key: &str,
    ) -> Result<Option<T>, WorkbenchError> {
        self.values
            .remove(key)
            .map(|value| serde_json::from_str(value).map_err(|_| self.invalid(key)))
            .transpose()
    }
}

fn parse_settings(source: &str) -> Result<ProviderSettings, WorkbenchError> {
    // The provider sections by name; other sections are left to their own readers.
    let mut sections: BTreeMap<&str, BTreeMap<&str, &str>> = BTreeMap::new();
    let mut current: Option<&str> = None;
    for raw in source.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            current = [
                PROVIDER_SECTION,
                CODEX_SECTION,
                CLAUDE_SECTION,
                OPENCODE_SECTION,
                AGENT_SECTION,
            ]
            .contains(&name)
            .then_some(name);
            if let Some(name) = current
                && sections.insert(name, BTreeMap::new()).is_some()
            {
                return Err(WorkbenchError::InvalidInput(format!(
                    "settings.toml has two [{name}] sections."
                )));
            }
            continue;
        }
        let Some(name) = current else { continue };
        let Some((key, value)) = line.split_once('=') else {
            return Err(WorkbenchError::InvalidInput(format!(
                "Invalid line in [{name}] of settings.toml."
            )));
        };
        let values = sections.get_mut(name).expect("the section was inserted");
        if values.insert(key.trim(), value.trim()).is_some() {
            return Err(WorkbenchError::InvalidInput(format!(
                "Duplicate setting {} in [{name}] of settings.toml.",
                key.trim()
            )));
        }
    }

    let fresh = ProviderSettings::default();
    let mut provider = SectionValues::take(&mut sections, PROVIDER_SECTION);
    let model_provider = provider.optional::<String>("model_provider")?;
    let model = provider.optional::<String>("model")?;
    let reasoning_effort = provider.optional::<String>("reasoning_effort")?;
    let default_model = match (model_provider, model, reasoning_effort) {
        (None, None, None) => None,
        (Some(id), Some(model_id), Some(reasoning_effort)) => {
            let provider = ProviderKind::from_id(&id).ok_or_else(|| {
                WorkbenchError::InvalidInput(format!(
                    "Unknown model provider {id:?} in settings.toml."
                ))
            })?;
            let defaults = InlineChatDefaults {
                model: ModelRef { provider, model_id },
                reasoning_effort,
            };
            defaults.validate()?;
            Some(defaults)
        }
        _ => {
            return Err(WorkbenchError::InvalidInput(
                "settings.toml names part of a default model: model_provider, model and reasoning_effort are saved together.".into(),
            ));
        }
    };
    let switches = AgentSwitches {
        debug_diagnostics: provider
            .boolean("debug_diagnostics", fresh.switches.debug_diagnostics)?,
    };

    let mut codex = SectionValues::take(&mut sections, CODEX_SECTION);
    let codex_settings = CodexSettings {
        enabled: codex.boolean("enabled", fresh.codex.enabled)?,
        executable_path: codex.optional("executable_path")?,
        mcp_servers_enabled: codex
            .boolean("mcp_servers_enabled", fresh.codex.mcp_servers_enabled)?,
        plugins_enabled: codex.boolean("plugins_enabled", fresh.codex.plugins_enabled)?,
        skills_enabled: codex.boolean("skills_enabled", fresh.codex.skills_enabled)?,
    };
    let codex_web = codex.boolean("web", fresh.codex_web)?;
    let codex_mode = codex.mode(ProviderKind::Codex)?;

    let mut claude = SectionValues::take(&mut sections, CLAUDE_SECTION);
    let claude_settings = ClaudeCodeSettings {
        enabled: claude.boolean("enabled", fresh.claude.enabled)?,
        executable_path: claude.optional("executable_path")?,
    };
    let claude_web = claude.boolean("web", fresh.claude_web)?;
    let claude_mode = claude.mode(ProviderKind::ClaudeCode)?;

    let mut opencode_section = SectionValues::take(&mut sections, OPENCODE_SECTION);
    let opencode = ProviderProgram {
        enabled: opencode_section.boolean("enabled", fresh.opencode.enabled)?,
        executable_path: opencode_section.optional("executable_path")?,
    };
    let opencode_web = opencode_section.boolean("web", fresh.opencode_web)?;
    let opencode_mode = opencode_section.mode(ProviderKind::OpenCode)?;
    let mut agent = SectionValues::take(&mut sections, AGENT_SECTION);
    let (specification_changes, legacy_mode) = match agent.optional("specification_changes")? {
        Some(specification_changes) => (specification_changes, None),
        None => match agent.optional::<LegacyAccessLevel>("access")? {
            Some(level) => {
                let access = level.into_pair();
                (access.specification_changes(), Some(access.mode()))
            }
            None => (fresh.specification_changes, None),
        },
    };
    let mode = |saved: Option<AgentMode>| saved.or(legacy_mode).unwrap_or(AgentMode::Ask);

    Ok(ProviderSettings {
        default_model,
        switches,
        codex: codex_settings,
        claude: claude_settings,
        opencode,
        opencode_web,
        codex_web,
        claude_web,
        codex_mode: mode(codex_mode),
        claude_mode: mode(claude_mode),
        opencode_mode: mode(opencode_mode),
        specification_changes,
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

/// The proposal run `run_id` published, from its result receipt; `None` while no result was
/// committed or when the result published none.
pub(super) fn run_proposal_id(
    connection: &Connection,
    run_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT proposal_id FROM agent_result_receipts WHERE run_id=?1",
            [run_id],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten())
}

/// Snapshot keys the run's typed value does not carry: the work steps, the context usage
/// (SPEC-012 D4), steering availability (SPEC-016 DD-13a), the capacity retry request/budget,
/// the failed run an automatic retry repeats (`retries`) and the failed run after which a
/// follow-up was delivered (`follow_ups`). The turn or its admission records them;
/// [`save`] keeps whichever exist when it rewrites the run.
const RECORDED_KEYS: [&str; 8] = [
    "$.capacity_retry_requested",
    "$.capacity_retry_used",
    super::retries::AUTOMATIC_RETRY_KEY,
    super::follow_ups::FAILURE_FOLLOW_UP_KEY,
    "$.work_steps",
    "$.context_usage",
    super::steering::UNAVAILABLE_KEY,
    super::in_place::SETTLED_KEY,
];

/// A top-level key no run snapshot has: [`SAVE_SNAPSHOT`] writes the recorded keys the old
/// snapshot lacks there and removes it, so `?2` is bound and parsed once.
const UNRECORDED_KEY: &str = "$.__unrecorded";

/// Replaces a run's snapshot with `?2`, keeping those of its [`RECORDED_KEYS`] the old snapshot
/// has. One `json_set` applies the keys in order; an absent key is directed to
/// [`UNRECORDED_KEY`], which is removed afterwards.
static SAVE_SNAPSHOT: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let edits = RECORDED_KEYS
        .iter()
        .map(|key| {
            format!(
                "CASE WHEN json_type(snapshot,'{key}') IS NULL THEN '{UNRECORDED_KEY}' ELSE '{key}' END,json_extract(snapshot,'{key}')"
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "UPDATE agent_runs SET snapshot=json_remove(json_set(?2,{edits}),'{UNRECORDED_KEY}') WHERE id=?1"
    )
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
            "UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?2 AND EXISTS(SELECT 1 FROM editing_jobs j WHERE j.id=?1 AND j.mode!='ParallelSessions') AND EXISTS(SELECT 1 FROM agent_runs WHERE id=?1 AND json_extract(snapshot,'$.status') IN('Preparing','Running','WaitingForAnswers','Applying'))",
            params![run.run_id,run.specification_id],
        )?;
    }
    // The rendered preview is a presentation of `provisional_text`, never stored.
    let stored = AgentRun {
        provisional_html: None,
        capacity_retry: if run.status.is_active() {
            run.capacity_retry.clone()
        } else {
            None
        },
        ..run.clone()
    };
    connection
        .prepare_cached(&SAVE_SNAPSHOT)?
        .execute(params![run.run_id, serde_json::to_string(&stored)?])?;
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
    let row = state
        .store
        .connection
        .query_row(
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
        )
        .optional()?;
    let Some((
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
    fn opencode_settings_upgrade_keeps_existing_sections_and_defaults_missing_keys() {
        let fixture = SettingsStore::new();
        write_settings(fixture.store(), &ProviderSettings::default()).unwrap();
        let current = fixture.source();
        let legacy = current.split("[provider.opencode]").next().unwrap();
        let loaded = parse_settings(legacy).unwrap();
        assert!(!loaded.opencode.enabled);
        assert!(loaded.opencode_web);
        assert_eq!(loaded.codex, ProviderSettings::default().codex);
        let partial =
            parse_settings(&format!("{legacy}[provider.opencode]\nenabled = true\n")).unwrap();
        assert!(partial.opencode.enabled);
        assert!(partial.opencode_web);
        let source = format!("{legacy}[provider.opencode]\nenabled = true\nweb = false\n");
        std::fs::write(fixture.directory.join(SETTINGS_FILE), source).unwrap();
        save_program(
            fixture.store(),
            ProviderKind::OpenCode,
            &program("/fixture/opencode"),
        )
        .unwrap();
        let loaded = settings(fixture.store()).unwrap();
        assert!(loaded.opencode.enabled);
        assert!(!loaded.opencode_web);
        assert_eq!(loaded.codex, ProviderSettings::default().codex);
    }

    /// A provider saved before SPEC-021 named it by its variant (`inline-chat-defaults.json` holds
    /// `"ClaudeCode"`): it still reads, and is written by its id.
    #[test]
    fn providers_read_their_earlier_variant_names_and_write_their_ids() {
        for (earlier, provider) in [
            ("Codex", ProviderKind::Codex),
            ("ClaudeCode", ProviderKind::ClaudeCode),
            ("OpenCode", ProviderKind::OpenCode),
        ] {
            let read: ProviderKind = serde_json::from_str(&format!("{earlier:?}")).unwrap();
            assert_eq!(read, provider);
            assert_eq!(
                serde_json::to_string(&read).unwrap(),
                format!("{:?}", provider.id())
            );
        }
    }

    /// A file another build wrote keeps loading: keys this build does not know are ignored (here
    /// Codex's switches written under `[provider]`), missing keys keep a fresh store's values, and
    /// what it does hold is read. A value that cannot be read is still refused.
    #[test]
    fn settings_ignore_unknown_keys_and_default_missing_ones() {
        let source = "[provider]\nexecutable_path = \"C:\\\\codex.exe\"\nmcp_servers_enabled = true\nplugins_enabled = true\ndebug_diagnostics = true\n\n\
            [provider.codex]\nenabled = false\n\n\
            [provider.claude]\nenabled = true\n\n\
            [provider.future]\nanything = 1\n";
        let loaded = parse_settings(source).unwrap();
        let fresh = ProviderSettings::default();
        assert!(loaded.switches.debug_diagnostics);
        assert!(!loaded.codex.enabled);
        assert_eq!(
            loaded.codex.mcp_servers_enabled,
            fresh.codex.mcp_servers_enabled
        );
        assert!(loaded.claude.enabled);
        assert_eq!(
            (
                loaded.codex_web,
                loaded.specification_changes,
                loaded.codex_mode
            ),
            (
                fresh.codex_web,
                fresh.specification_changes,
                fresh.codex_mode
            )
        );
        assert_eq!(parse_settings("").unwrap(), fresh);
        assert!(parse_settings("[provider.codex]\nenabled = maybe\n").is_err());
    }

    /// SPEC-035 D4: a file written before Access keeps loading. Its approval modes, auto review and
    /// Claude Code commands keys are ignored (an earlier full access reads as Ask) and gone after
    /// the next save, which writes each provider's `mode` and the `[agent]` default instead.
    #[test]
    fn earlier_approval_keys_are_ignored_and_gone_after_the_next_save() {
        let fixture = SettingsStore::new();
        let legacy = "[provider]\ndebug_diagnostics = false\n\n\
            [provider.codex]\nenabled = true\nmcp_servers_enabled = true\nplugins_enabled = true\nskills_enabled = true\nweb = true\nauto_review = true\napprovals = \"full_access\"\n\n\
            [provider.claude]\nenabled = true\ncommands = true\nweb = true\napprovals = \"auto_review\"\n\n\
            [provider.opencode]\nenabled = true\nweb = true\napprovals = \"full_access\"\n";
        std::fs::write(fixture.directory.join(SETTINGS_FILE), legacy).unwrap();
        let loaded = settings(fixture.store()).unwrap();
        assert_eq!(
            (
                loaded.codex_mode,
                loaded.claude_mode,
                loaded.opencode_mode,
                loaded.specification_changes
            ),
            (
                AgentMode::Ask,
                AgentMode::Ask,
                AgentMode::Ask,
                SpecificationChanges::Review
            )
        );
        save_specification_changes(fixture.store(), SpecificationChanges::ApplyDirectly).unwrap();
        let saved = fixture.source();
        for key in ["auto_review =", "approvals =", "commands ="] {
            assert!(!saved.contains(key), "{key} in {saved}");
        }
        assert!(
            saved.ends_with("\n[agent]\nspecification_changes = \"apply_directly\"\n"),
            "{saved}"
        );
        assert_eq!(
            settings(fixture.store()).unwrap().specification_changes,
            SpecificationChanges::ApplyDirectly
        );
    }

    /// SPEC-035's one `[agent] access` level is read while the file has no specification changes:
    /// review changes reviews, edit automatically applies directly, and full access applies
    /// directly with every provider section without its own mode at full access. The next save
    /// writes the pair instead, and the old key is ignored once `specification_changes` is there.
    #[test]
    fn spec_035_access_becomes_the_modes_and_specification_changes_once() {
        let file = |access: &str, opencode_mode: &str| {
            format!(
                "[provider]\ndebug_diagnostics = false\n\n[provider.codex]\nenabled = true\n\n[provider.opencode]\nenabled = true\n{opencode_mode}\n[agent]\naccess = \"{access}\"\n"
            )
        };
        for (access, changes, mode) in [
            (
                "review_changes",
                SpecificationChanges::Review,
                AgentMode::Ask,
            ),
            (
                "edit_automatically",
                SpecificationChanges::ApplyDirectly,
                AgentMode::Ask,
            ),
            (
                "full_access",
                SpecificationChanges::ApplyDirectly,
                AgentMode::FullAccess,
            ),
        ] {
            let loaded = parse_settings(&file(access, "")).unwrap();
            assert_eq!(loaded.specification_changes, changes, "{access}");
            assert_eq!(
                (loaded.codex_mode, loaded.claude_mode, loaded.opencode_mode),
                (mode, mode, mode),
                "{access}"
            );
        }
        // A provider's own mode stays its own.
        let loaded = parse_settings(&file("full_access", "mode = \"ask\"\n")).unwrap();
        assert_eq!(
            (loaded.codex_mode, loaded.opencode_mode),
            (AgentMode::FullAccess, AgentMode::Ask)
        );

        let fixture = SettingsStore::new();
        std::fs::write(
            fixture.directory.join(SETTINGS_FILE),
            file("full_access", ""),
        )
        .unwrap();
        save_web_access(fixture.store(), ProviderKind::Codex, false).unwrap();
        let saved = fixture.source();
        assert!(!saved.contains("access ="), "{saved}");
        assert!(
            saved.ends_with("\n[agent]\nspecification_changes = \"apply_directly\"\n"),
            "{saved}"
        );
        assert_eq!(
            saved.matches("mode = \"full_access\"").count(),
            3,
            "{saved}"
        );
        let ignored = format!("{saved}access = \"review_changes\"\n");
        let loaded = parse_settings(&ignored).unwrap();
        assert_eq!(
            (loaded.specification_changes, loaded.claude_mode),
            (SpecificationChanges::ApplyDirectly, AgentMode::FullAccess)
        );
    }

    /// A discussion that chose review changes or edit automatically before schema 50 keeps
    /// asking after the upgrade, even when the same file's `[agent] access = "full_access"` makes
    /// full access every provider's default; one that followed the default follows it.
    #[test]
    fn an_upgraded_discussion_choice_keeps_asking_under_a_full_access_default() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            r#"CREATE TABLE conversations(id TEXT, composer_preferences TEXT);
               CREATE TABLE drafts(id TEXT, composer_preferences TEXT);
               CREATE TABLE design_drafts(id TEXT, preferences TEXT);
               INSERT INTO conversations VALUES
                   ('review','{"to":{"kind":"own_agent"},"model":null,"access":"review_changes"}'),
                   ('edit','{"to":{"kind":"own_agent"},"model":null,"access":"edit_automatically"}'),
                   ('default','{"to":{"kind":"own_agent"},"model":null,"access":null}');"#,
        )
        .unwrap();
        crate::conversations::upgrade_to_50(&db).unwrap();
        let settings = parse_settings(
            "[provider.codex]
enabled = true

[agent]
access = \"full_access\"
",
        )
        .unwrap();
        for (id, expected) in [
            ("review", Access::REVIEW),
            ("edit", Access::APPLY_DIRECTLY),
            ("default", Access::FULL),
        ] {
            let stored: String = db
                .query_row(
                    "SELECT composer_preferences FROM conversations WHERE id=?1",
                    [id],
                    |row| row.get(0),
                )
                .unwrap();
            let preferences = serde_json::from_str(&stored).unwrap();
            assert_eq!(
                settings.resolved(&preferences, ProviderKind::Codex),
                expected,
                "{id}: {stored}"
            );
        }
    }

    /// Each provider has its own default mode. Auto review needs the provider's reviewer: saving
    /// it for OpenCode is refused, and a file that names it there cannot be read.
    #[test]
    fn provider_modes_are_saved_per_provider_and_auto_review_needs_a_reviewer() {
        let fixture = SettingsStore::new();
        let store = fixture.store();
        save_mode(store, ProviderKind::Codex, AgentMode::AutoReview).unwrap();
        save_mode(store, ProviderKind::ClaudeCode, AgentMode::FullAccess).unwrap();
        save_mode(store, ProviderKind::OpenCode, AgentMode::FullAccess).unwrap();
        let refused = save_mode(store, ProviderKind::OpenCode, AgentMode::AutoReview).unwrap_err();
        assert!(
            matches!(&refused, WorkbenchError::InvalidInput(reason)
                if reason == "OpenCode has no automatic reviewer. Choose Ask or Full access."),
            "{refused:?}"
        );
        let saved = settings(store).unwrap();
        assert_eq!(
            [
                ProviderKind::Codex,
                ProviderKind::ClaudeCode,
                ProviderKind::OpenCode
            ]
            .map(|provider| saved.mode(provider)),
            [
                AgentMode::AutoReview,
                AgentMode::FullAccess,
                AgentMode::FullAccess
            ]
        );
        assert!(
            parse_settings(&fixture.source().replace(
                "mode = \"full_access\"\n\n[agent]",
                "mode = \"auto_review\"\n\n[agent]"
            ))
            .is_err()
        );
        assert_eq!(
            crate::agent::ProviderModes::new(ProviderKind::OpenCode, AgentMode::Ask).offered,
            [AgentMode::Ask, AgentMode::FullAccess]
        );
        assert_eq!(
            crate::agent::ProviderModes::new(ProviderKind::ClaudeCode, AgentMode::Ask).offered,
            [AgentMode::Ask, AgentMode::AutoReview, AgentMode::FullAccess]
        );
    }

    /// SPEC-035 D4: `agent-edits.json` is adopted once. Automatic application seeds Edit
    /// automatically; anything else (off, or a file that cannot be read) seeds nothing. The file
    /// is removed either way, so a later open reads nothing.
    #[test]
    fn agent_edits_file_sets_the_specification_changes_once_and_is_removed() {
        for (content, seeded) in [
            (
                r#"{"automatically_apply":true}"#,
                SpecificationChanges::ApplyDirectly,
            ),
            (
                r#"{"automatically_apply":false}"#,
                SpecificationChanges::Review,
            ),
            ("not json", SpecificationChanges::Review),
        ] {
            let fixture = SettingsStore::new();
            let file = fixture.directory.join(AGENT_EDITS_FILE);
            std::fs::write(&file, content).unwrap();
            adopt_agent_edits(fixture.store()).unwrap();
            assert_eq!(
                settings(fixture.store()).unwrap().specification_changes,
                seeded,
                "{content}"
            );
            assert!(!file.exists(), "{content}");
            save_specification_changes(fixture.store(), SpecificationChanges::Review).unwrap();
            adopt_agent_edits(fixture.store()).unwrap();
            assert_eq!(
                settings(fixture.store()).unwrap().specification_changes,
                SpecificationChanges::Review,
                "{content}"
            );
        }
    }

    /// A store with a fresh data directory, removed by [`Self::drop`].
    struct SettingsStore {
        directory: std::path::PathBuf,
        store: Option<Store>,
    }

    impl SettingsStore {
        fn new() -> Self {
            let directory =
                std::env::temp_dir().join(format!("peer-settings-{}", uuid::Uuid::new_v4()));
            let store =
                Store::open(crate::storage::DataDirectory::acquire(&directory, "test").unwrap())
                    .unwrap();
            Self {
                directory,
                store: Some(store),
            }
        }

        fn store(&self) -> &Store {
            self.store.as_ref().unwrap()
        }

        fn source(&self) -> String {
            std::fs::read_to_string(self.directory.join(SETTINGS_FILE)).unwrap()
        }
    }

    impl Drop for SettingsStore {
        fn drop(&mut self) {
            drop(self.store.take());
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }

    /// A provider turned on with `path` as its chosen executable.
    fn program(path: &str) -> ProviderProgram {
        ProviderProgram {
            enabled: true,
            executable_path: Some(path.into()),
        }
    }

    fn saved_program(store: &Store, provider: ProviderKind) -> ProviderProgram {
        settings(store).unwrap().program(provider).unwrap()
    }

    fn default_model() -> InlineChatDefaults {
        InlineChatDefaults {
            model: ModelRef::codex("gpt-6-astra"),
            reasoning_effort: "high".into(),
        }
    }

    /// SPEC-021 REQ-139.2: a store without a file reads as a fresh store; every writer keeps the
    /// other sections; the default model and shared switches are in `[provider]` and Codex's
    /// executable and integration switches in `[provider.codex]`.
    #[test]
    fn provider_settings_round_trip_in_their_own_sections() {
        let fixture = SettingsStore::new();
        let store = fixture.store();
        assert_eq!(settings(store).unwrap(), ProviderSettings::default());
        assert_eq!(configuration(store).unwrap(), None);
        // SPEC-026 D6: web access on for both; every provider asks and specification changes are
        // reviewed.
        let fresh = ProviderSettings::default();
        assert!(fresh.codex_web && fresh.claude_web);
        assert_eq!(
            (fresh.codex_mode, fresh.specification_changes),
            (AgentMode::Ask, SpecificationChanges::Review)
        );

        let codex = CodexSettings {
            enabled: true,
            executable_path: Some("/fixture/codex".into()),
            mcp_servers_enabled: false,
            plugins_enabled: true,
            skills_enabled: false,
        };
        let claude = ClaudeCodeSettings {
            enabled: true,
            executable_path: Some("/fixture/claude".into()),
        };
        let switches = AgentSwitches {
            debug_diagnostics: true,
        };
        save_program(store, ProviderKind::Codex, &program("/fixture/codex")).unwrap();
        for (switch, enabled) in [
            (SessionSwitch::McpServersEnabled, false),
            (SessionSwitch::SkillsEnabled, false),
            (SessionSwitch::DebugDiagnostics, true),
        ] {
            save_session_switch(store, switch, enabled).unwrap();
        }
        save_default_model(store, &default_model()).unwrap();
        save_program(store, ProviderKind::ClaudeCode, &program("/fixture/claude")).unwrap();
        save_web_access(store, ProviderKind::Codex, false).unwrap();
        save_specification_changes(store, SpecificationChanges::ApplyDirectly).unwrap();
        save_mode(store, ProviderKind::ClaudeCode, AgentMode::AutoReview).unwrap();
        let expected = ProviderSettings {
            default_model: Some(default_model()),
            switches,
            codex: codex.clone(),
            claude: claude.clone(),
            opencode: ProviderProgram {
                enabled: false,
                executable_path: None,
            },
            opencode_web: true,
            codex_web: false,
            claude_web: true,
            codex_mode: AgentMode::Ask,
            claude_mode: AgentMode::AutoReview,
            opencode_mode: AgentMode::Ask,
            specification_changes: SpecificationChanges::ApplyDirectly,
        };
        assert_eq!(settings(store).unwrap(), expected);
        assert_eq!(
            fixture.source(),
            "# Peer Spec user settings. Other sections may be added without changing provider settings.\n\n\
             [provider]\nmodel_provider = \"codex\"\nmodel = \"gpt-6-astra\"\nreasoning_effort = \"high\"\ndebug_diagnostics = true\n\n\
             [provider.codex]\nenabled = true\nexecutable_path = \"/fixture/codex\"\nmcp_servers_enabled = false\nplugins_enabled = true\nskills_enabled = false\nweb = false\nmode = \"ask\"\n\n\
             [provider.claude]\nenabled = true\nexecutable_path = \"/fixture/claude\"\nweb = true\nmode = \"auto_review\"\n\n\
             [provider.opencode]\nenabled = false\nweb = true\nmode = \"ask\"\n\n\
             [agent]\nspecification_changes = \"apply_directly\"\n"
        );

        // The session switches combine Codex's integrations with the shared switches, and the
        // default model's configuration carries them.
        assert_eq!(
            expected.session_switches(),
            SessionSwitches {
                mcp_servers_enabled: false,
                plugins_enabled: true,
                skills_enabled: false,
                debug_diagnostics: true,
            }
        );
        let configuration = expected.configuration().unwrap().unwrap();
        assert_eq!(configuration.switches(), expected.session_switches());
        assert_eq!(configuration.model, default_model().model);

        // Each writer changes only its own values.
        let reset = CodexSettings {
            executable_path: None,
            ..codex
        };
        let unchosen = ProviderProgram {
            enabled: true,
            executable_path: None,
        };
        save_program(store, ProviderKind::Codex, &unchosen).unwrap();
        assert_eq!(saved_program(store, ProviderKind::Codex), unchosen);
        let switches = save_session_switch(store, SessionSwitch::DebugDiagnostics, false).unwrap();
        assert!(!switches.debug_diagnostics);
        let saved = settings(store).unwrap();
        assert_eq!(saved.codex, reset);
        assert_eq!(saved.switches, AgentSwitches::default());
        assert_eq!(saved.default_model, Some(default_model()));
        assert!(!saved.web_access(ProviderKind::Codex).unwrap());
        assert_eq!(saved.claude, claude);
        save_web_access(store, ProviderKind::ClaudeCode, false).unwrap();
        save_web_access(store, ProviderKind::Codex, true).unwrap();
        let saved = settings(store).unwrap();
        assert_eq!((saved.codex_web, saved.claude_web), (true, false));
        assert_eq!(
            (saved.specification_changes, saved.claude_mode),
            (SpecificationChanges::ApplyDirectly, AgentMode::AutoReview),
            "saving web access keeps the defaults"
        );
        assert!(
            !fixture
                .source()
                .contains("executable_path = \"/fixture/codex\"")
        );
    }

    /// A value that cannot be read, a partial default model or a duplicated key or section is a
    /// typed error, never a default. Unlike REQ-139.2 as first specified, keys another build wrote
    /// (an unknown key, an earlier layout's Codex switches in `[provider]`) are ignored and missing
    /// keys or sections keep a fresh store's values (2026-10-23, at the person's request).
    #[test]
    fn unreadable_provider_settings_are_typed_errors_and_unknown_or_missing_keys_are_not() {
        let valid = "[provider]\nmodel_provider = \"codex\"\nmodel = \"m\"\nreasoning_effort = \"high\"\ndebug_diagnostics = false\n\n\
            [provider.codex]\nenabled = true\nmcp_servers_enabled = true\nplugins_enabled = true\nskills_enabled = true\nweb = true\n\n\
            [provider.claude]\nenabled = false\nweb = false\n\n[agent]\naccess = \"full_access\"\n\n[appearance]\ntheme = \"dark\"\n";
        let parsed = parse_settings(valid).unwrap();
        assert_eq!(parsed.codex, CodexSettings::default());
        assert_eq!((parsed.codex_web, parsed.claude_web), (true, false));
        assert_eq!(
            (parsed.specification_changes, parsed.codex_mode),
            (SpecificationChanges::ApplyDirectly, AgentMode::FullAccess)
        );
        assert_eq!(
            parse_settings(&valid.replace(
                "model_provider = \"codex\"\nmodel = \"m\"\nreasoning_effort = \"high\"\n",
                ""
            ))
            .unwrap()
            .default_model,
            None,
            "a file without a default model holds the switches alone"
        );
        // Keys another build wrote or left out still load: an unknown key is ignored and a missing
        // key or section keeps a fresh store's value.
        let tolerated = [
            ("debug_diagnostics = false\n", ""),
            (
                "[provider]\n",
                "[provider]\nexecutable_path = \"/fixture/codex\"\n",
            ),
            ("[provider]\n", "[provider]\nmcp_servers_enabled = true\n"),
            ("skills_enabled = true\n", ""),
            ("[provider.codex]\nenabled = true\n", "[provider.codex]\n"),
            ("\n[provider.claude]\nenabled = false\nweb = false\n", ""),
            ("web = true\n", ""),
            ("\n[agent]\naccess = \"full_access\"\n", ""),
            ("web = false\n", "web = false\ncolor = \"blue\"\n"),
            // Keys of earlier builds (SPEC-035 D4).
            (
                "web = false\n",
                "web = false\ncommands = true\napprovals = \"auto_review\"\nauto_review = true\n",
            ),
        ];
        for (from, to) in tolerated {
            let changed = valid.replacen(from, to, 1);
            assert_ne!(changed, valid, "{from:?}");
            assert!(parse_settings(&changed).is_ok(), "{from:?} -> {to:?}");
        }
        let cases = [
            ("debug_diagnostics = false", "debug_diagnostics = sometimes"),
            ("model_provider = \"codex\"\n", ""),
            ("\"codex\"", "\"unknown\""),
            ("model = \"m\"", "model = \"\""),
            ("plugins_enabled = true", "plugins_enabled = yes"),
            ("web = true", "web = \"live\""),
            ("web = false", "web = off"),
            ("\"full_access\"", "\"sometimes\""),
            ("\"full_access\"", "full_access"),
            ("enabled = false", "enabled = false\nenabled = true"),
            ("[appearance]", "[provider.codex]"),
        ];
        for (from, to) in cases {
            let changed = valid.replacen(from, to, 1);
            assert_ne!(changed, valid, "{from:?}");
            assert!(
                matches!(
                    parse_settings(&changed),
                    Err(WorkbenchError::InvalidInput(_))
                ),
                "{from:?} -> {to:?}"
            );
        }
    }

    /// Regression (2026-10-08): the composer refused "Codex is unavailable" while discovery found
    /// Codex, because discovery resolved the saved executable and the composer judged the saved
    /// path as written. A saved Codex app path whose version-stamped package an update replaced
    /// now reads, for every reader, as the one executable rule resolves it, and the settings file
    /// keeps the person's saved path through a later save.
    #[test]
    fn readers_resolve_a_moved_saved_executable_and_writers_keep_the_saved_path() {
        let fixture = SettingsStore::new();
        let store = fixture.store();
        // A Codex app package version that is no longer installed (Windows relocates it; other
        // systems keep it as saved).
        let moved = fixture
            .directory
            .join("WindowsApps")
            .join("OpenAI.Codex_0.0.0.1_x64__2p2nqsd0c76g0")
            .join("app")
            .join("resources")
            .join("codex.exe");
        save_program(
            store,
            ProviderKind::Codex,
            &program(&moved.to_string_lossy()),
        )
        .unwrap();
        save_default_model(store, &default_model()).unwrap();
        let resolved = configured_executable(Some(&moved)).unwrap();
        assert_eq!(
            cfg!(windows),
            crate::platform::codex_relocation(&moved).is_some(),
            "only Windows knows how a Codex app package moves"
        );
        for read in [
            settings(store).unwrap().configuration().unwrap(),
            configuration(store).unwrap(),
        ] {
            assert_eq!(
                read.unwrap().executable_path,
                resolved.to_string_lossy(),
                "every reader judges the executable discovery starts"
            );
        }
        save_session_switch(store, SessionSwitch::DebugDiagnostics, false).unwrap();
        assert_eq!(
            settings(store).unwrap().codex.executable_path.as_deref(),
            Some(moved.to_string_lossy().as_ref()),
            "a save never replaces the saved path with the resolved one"
        );
    }

    #[test]
    fn saved_json_before_capability_switches_keeps_all_capabilities_enabled() {
        let configuration: AgentConfiguration = serde_json::from_str(
            r#"{"executable_path":"/fixture/provider","model":{"provider":"codex","model_id":"fixture"},"reasoning_effort":"high"}"#,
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
            false,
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
