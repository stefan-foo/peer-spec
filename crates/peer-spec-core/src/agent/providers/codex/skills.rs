//! Codex skill discovery (`skills/list`): the catalog Codex reports for one working directory.
//! Binding selections to verified package bytes, and the other providers' catalogs, is
//! `agent::skills`.
use super::{executable, policy, transport::Transport};
use crate::agent::SessionSwitches;
use crate::platform;
use crate::{Cancellation, WorkbenchError};
use serde::Deserialize;
use serde_json::json;
use std::fs;
use std::path::Path;

/// Largest catalog Codex may report for one directory.
const CATALOG_LIMIT: usize = 2_000;

/// Required provider metadata is decoded explicitly; malformed entries cannot become selections.
/// The skill folders of the other providers (`agent::skills`) produce the same entries.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::agent) struct ProviderSkill {
    pub(in crate::agent) name: String,
    pub(in crate::agent) description: String,
    pub(in crate::agent) path: String,
    pub(in crate::agent) scope: String,
    pub(in crate::agent) enabled: bool,
    pub(in crate::agent) plugin_id: Option<String>,
}

/// Discovery is partitioned by cwd, including parse failures surfaced by Codex.
#[derive(Deserialize)]
pub(in crate::agent) struct SkillEntry {
    pub(in crate::agent) cwd: String,
    pub(in crate::agent) skills: Vec<ProviderSkill>,
    pub(in crate::agent) errors: Vec<SkillError>,
}

/// A path-qualified provider parsing error is displayed without interpreting it as an instruction.
#[derive(Deserialize)]
pub(in crate::agent) struct SkillError {
    pub(in crate::agent) path: String,
    pub(in crate::agent) message: String,
}

/// One exact provider response can contain multiple requested working directories.
#[derive(Deserialize)]
pub(in crate::agent) struct SkillResponse {
    pub(in crate::agent) data: Vec<SkillEntry>,
}

/// Metadata discovery owns only its child process and scratch directory, independent of execution grants.
pub(in crate::agent) fn discover_at(
    executable: Option<&Path>,
    switches: &SessionSwitches,
    working_directory: &Path,
    scratch: &Path,
    cancellation: &Cancellation,
) -> Result<SkillEntry, WorkbenchError> {
    cancellation.check()?;
    if !switches.skills_enabled {
        return Err(WorkbenchError::Unavailable(
            "Skills are disabled in Provider Settings.".into(),
        ));
    }
    fs::create_dir_all(scratch)?;
    let scratch = platform::canonicalize(scratch)?;
    let executable =
        executable.map_or_else(executable::default_executable, |path| Ok(path.to_owned()))?;
    executable::verify_binary(&executable)?;
    // The same integration switches as a turn (DR-07): a disabled MCP server or plugin does not
    // start during discovery either (SCN-226).
    let overrides = policy::spawn_overrides(switches);
    let mut transport = Transport::spawn(
        &executable,
        working_directory,
        &scratch,
        &overrides,
        &cancellation.into(),
        switches.debug_diagnostics,
    )?;
    let response: SkillResponse = serde_json::from_value(transport.request(
        "skills/list",
        json!({"cwds":[working_directory],"forceReload":true}),
    )?)?;
    let mut entries = response.data.into_iter();
    let entry = entries.next().ok_or_else(|| {
        WorkbenchError::Unavailable(
            "ChatGPT returned no skill catalog for the requested directory.".into(),
        )
    })?;
    if entries.next().is_some() || Path::new(&entry.cwd) != working_directory {
        return Err(WorkbenchError::Unavailable(
            "ChatGPT returned a skill catalog for a different working directory.".into(),
        ));
    }
    if entry.skills.len() > CATALOG_LIMIT {
        return Err(WorkbenchError::Limit(
            "The ChatGPT skill catalog exceeds 2,000 entries.".into(),
        ));
    }
    cancellation.check()?;
    Ok(entry)
}
