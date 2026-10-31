//! The preferences extension viewers save, kept in the personal settings file
//! `<data>/plugin-preferences.json` (`{"preferences":{"<extension id>":"<JSON object text>"}}`).
//!
//! A viewer frame has an opaque origin and no storage of its own, so the app keeps one JSON object
//! per installed extension for it, shared by all of that extension's documents and windows and
//! removed when the extension is uninstalled. Reading never repairs anything: an absent file is
//! the empty one, a malformed file is an error. Writing goes through
//! [`crate::WriterSection::save_personal_settings`] (in [`super`]), so each change publishes
//! `SettingsChanged { area: Plugins }`.
use super::manifest;
use crate::WorkbenchError;
use crate::platform::{self, OpenGuard};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Read;
use std::path::Path;

/// The preferences file's name in the data directory.
pub(crate) const PREFERENCES_NAME: &str = "plugin-preferences.json";
/// The largest saved preferences of one extension, as JSON text in bytes.
pub(crate) const PREFERENCES_LIMIT: usize = 16 * 1024;
const FILE_LIMIT: u64 = 1024 * 1024;

/// The saved preferences of every extension that has any, by extension id. Each value is the
/// text of a JSON object of at most [`PREFERENCES_LIMIT`] bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PluginPreferences {
    pub preferences: BTreeMap<String, String>,
}

impl PluginPreferences {
    /// The bytes to save, refused with [`WorkbenchError::Limit`] when they exceed the file limit.
    pub(crate) fn to_bytes(&self) -> Result<Vec<u8>, WorkbenchError> {
        let bytes = serde_json::to_vec_pretty(self)?;
        if bytes.len() as u64 > FILE_LIMIT {
            return Err(WorkbenchError::Limit(
                "The saved preferences of all extensions together exceed 1 MiB.".into(),
            ));
        }
        Ok(bytes)
    }
}

/// Checks that `preferences` is the text of a JSON object of at most [`PREFERENCES_LIMIT`] bytes.
pub(crate) fn require_preferences(preferences: &str) -> Result<(), WorkbenchError> {
    if preferences.len() > PREFERENCES_LIMIT {
        return Err(WorkbenchError::Limit(
            "Extension preferences are larger than 16 KiB.".into(),
        ));
    }
    match serde_json::from_str::<serde_json::Value>(preferences) {
        Ok(serde_json::Value::Object(_)) => Ok(()),
        Ok(_) => Err(WorkbenchError::InvalidInput(
            "Extension preferences must be a JSON object.".into(),
        )),
        Err(error) => Err(WorkbenchError::InvalidInput(format!(
            "Extension preferences are not JSON: {error}"
        ))),
    }
}

/// Reads the preferences file of `directory`. Only an absent file is the empty one.
pub(crate) fn load(directory: &Path) -> Result<PluginPreferences, WorkbenchError> {
    let file = match platform::open_guarded(
        OpenOptions::new().read(true),
        &directory.join(PREFERENCES_NAME),
        OpenGuard::NoFollowNonBlocking,
    ) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(PluginPreferences::default());
        }
        Err(error) => return Err(error.into()),
    };
    if !file.metadata()?.is_file() {
        return Err(WorkbenchError::InvalidInput(format!(
            "{PREFERENCES_NAME} must be a regular file."
        )));
    }
    let mut bytes = Vec::new();
    file.take(FILE_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > FILE_LIMIT {
        return Err(WorkbenchError::Limit(format!(
            "{PREFERENCES_NAME} exceeds its size limit."
        )));
    }
    let invalid = |detail: String| {
        WorkbenchError::InvalidInput(format!("Invalid {PREFERENCES_NAME}: {detail}"))
    };
    let saved: PluginPreferences =
        serde_json::from_slice(&bytes).map_err(|error| invalid(error.to_string()))?;
    for (id, preferences) in &saved.preferences {
        manifest::require_id(id).map_err(|error| invalid(error.to_string()))?;
        require_preferences(preferences).map_err(|error| invalid(format!("{id}: {error}")))?;
    }
    Ok(saved)
}
