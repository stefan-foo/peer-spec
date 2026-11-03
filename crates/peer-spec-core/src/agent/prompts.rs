//! The person's own instructions, sent ahead of every message to the agent (SPEC-035 D11).
//! They are file-backed personal settings (`prompts.json`); runtime permissions remain
//! provider-owned settings. Depends on `platform` and `storage` only.
use crate::platform::{self, OpenGuard};
use crate::storage::Store;
use crate::{SettingsArea, Workbench, WorkbenchError};
use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::Read;
use std::path::Path;

const FILE_NAME: &str = "prompts.json";
/// The longest instructions text. It equals the limit the replaced templates had, so every
/// customised template migrates.
pub const INSTRUCTIONS_LIMIT: usize = 64 * 1024;
// JSON can escape every byte with six bytes; the earlier file held three templates.
const FILE_LIMIT: u64 = (INSTRUCTIONS_LIMIT * 18 + 4096) as u64;
/// The token the replaced templates held exactly once, where the message went.
const LEGACY_COMMENT_TOKEN: &str = "{{comment}}";

/// The saved file: one text.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct InstructionsFile {
    instructions: String,
}

/// The replaced file: three wrapping templates, each holding the message at `{{comment}}`.
#[derive(Deserialize)]
struct LegacyFile {
    version: u32,
    templates: LegacyTemplates,
}

/// The replaced templates; only `request_edit`, which wrapped every ordinary message, is adopted.
#[derive(Deserialize)]
struct LegacyTemplates {
    request_edit: String,
}

/// What a read of `prompts.json` found.
enum Stored {
    /// No file: no instructions.
    Absent,
    /// The current format.
    Current(String),
    /// The replaced format, with the instructions it migrates to.
    Legacy(String),
}

impl Workbench {
    /// The instructions sent ahead of every message to the agent; empty when none are saved.
    /// Reads local settings only and starts no provider.
    pub fn agent_instructions(&self) -> Result<String, WorkbenchError> {
        load(self.core.directory())
    }

    /// Validates and atomically replaces the instructions; they apply from the next message.
    pub fn save_agent_instructions(&self, instructions: String) -> Result<(), WorkbenchError> {
        validate(&instructions)?;
        let body = file_bytes(instructions)?;
        let state = self.writer()?;
        state.save_personal_settings(FILE_NAME, &body, SettingsArea::Instructions)
    }
}

/// The instructions saved in the data `directory`. The replaced format reads as its migrated
/// instructions ([`adopt_legacy_templates`] rewrites the file when a store opens).
pub(super) fn load(directory: &Path) -> Result<String, WorkbenchError> {
    Ok(match read(directory)? {
        Stored::Absent => String::new(),
        Stored::Current(instructions) | Stored::Legacy(instructions) => instructions,
    })
}

/// Prepends `instructions` to `message`, as every message to the agent is sent (requests, `/ask`
/// and steering). Blank instructions send the message unchanged.
pub(super) fn prepend(instructions: &str, message: &str) -> String {
    if instructions.trim().is_empty() {
        message.to_owned()
    } else {
        format!("{}\n\n{message}", instructions.trim_end())
    }
}

/// Rewrites a replaced `prompts.json` as `{"instructions": "…"}` once, when a store opens
/// (SPEC-035 D11): a customised `request_edit` template, with `{{comment}}` removed, becomes the
/// instructions; otherwise they are empty. A file this build cannot read is reported in the
/// diagnostics log and left as it is; a message to the agent then fails with the same typed error
/// until the person replaces it. A store without the file, or with the current format, is left
/// as it is.
pub(crate) fn adopt_legacy_templates(store: &Store) -> Result<(), WorkbenchError> {
    match read(&store.directory) {
        Ok(Stored::Legacy(instructions)) => crate::storage::write_personal_settings(
            &store.directory,
            FILE_NAME,
            &file_bytes(instructions)?,
        ),
        Ok(Stored::Absent | Stored::Current(_)) => Ok(()),
        Err(_) => {
            crate::diagnostics_log::warning(
                "agent.settings",
                "prompts.json could not be read; messages to the agent are refused until it is replaced",
            );
            Ok(())
        }
    }
}

fn file_bytes(instructions: String) -> Result<Vec<u8>, WorkbenchError> {
    Ok(serde_json::to_vec_pretty(&InstructionsFile {
        instructions,
    })?)
}

fn validate(instructions: &str) -> Result<(), WorkbenchError> {
    if instructions.len() > INSTRUCTIONS_LIMIT {
        return Err(WorkbenchError::Limit(
            "Instructions must not exceed 64 KiB.".into(),
        ));
    }
    Ok(())
}

fn read(directory: &Path) -> Result<Stored, WorkbenchError> {
    let file = match platform::open_guarded(
        OpenOptions::new().read(true),
        &directory.join(FILE_NAME),
        OpenGuard::NoFollowNonBlocking,
    ) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Stored::Absent);
        }
        Err(error) => return Err(error.into()),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(WorkbenchError::InvalidInput(
            "prompts.json must be a regular file.".into(),
        ));
    }
    if metadata.len() > FILE_LIMIT {
        return Err(WorkbenchError::Limit(
            "prompts.json exceeds its size limit.".into(),
        ));
    }
    let mut bytes = Vec::new();
    file.take(FILE_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > FILE_LIMIT {
        return Err(WorkbenchError::Limit(
            "prompts.json exceeds its size limit.".into(),
        ));
    }
    let invalid = |error: serde_json::Error| {
        WorkbenchError::InvalidInput(format!("Invalid prompts.json: {error}"))
    };
    let saved: serde_json::Value = serde_json::from_slice(&bytes).map_err(invalid)?;
    if saved.get("instructions").is_some() {
        let current: InstructionsFile = serde_json::from_value(saved).map_err(invalid)?;
        validate(&current.instructions)?;
        return Ok(Stored::Current(current.instructions));
    }
    let legacy: LegacyFile = serde_json::from_value(saved).map_err(invalid)?;
    if legacy.version != 1 {
        return Err(WorkbenchError::InvalidInput(format!(
            "Unsupported prompts.json version {}.",
            legacy.version
        )));
    }
    let instructions = legacy
        .templates
        .request_edit
        .replace(LEGACY_COMMENT_TOKEN, "")
        .trim()
        .to_owned();
    validate(&instructions)?;
    Ok(Stored::Legacy(instructions))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fixtures;

    fn data_directory() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("peer-prompts-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn instructions_persist_across_restart_and_are_isolated() {
        let root = data_directory();
        let first = root.join("first");
        let second = root.join("second");
        {
            let app = Workbench::new(first.to_str().unwrap()).unwrap();
            assert_eq!(app.agent_instructions().unwrap(), "");
            app.save_agent_instructions("Answer in German.\nBe brief.".into())
                .unwrap();
        }
        let app = Workbench::new(first.to_str().unwrap()).unwrap();
        assert_eq!(
            app.agent_instructions().unwrap(),
            "Answer in German.\nBe brief."
        );
        let isolated = Workbench::new(second.to_str().unwrap()).unwrap();
        assert_eq!(isolated.agent_instructions().unwrap(), "");
        assert_eq!(
            fixtures::access_mode(&first.join(FILE_NAME)),
            crate::platform::AccessMode::OWNER_READ_WRITE
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(
                &std::fs::read(first.join(FILE_NAME)).unwrap()
            )
            .unwrap(),
            serde_json::json!({"instructions": "Answer in German.\nBe brief."})
        );
        drop(app);
        drop(isolated);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn instructions_beyond_the_limit_are_refused_and_keep_the_saved_text() {
        let root = data_directory();
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        app.save_agent_instructions("Keep this.".into()).unwrap();
        let before = std::fs::read(root.join(FILE_NAME)).unwrap();
        assert!(matches!(
            app.save_agent_instructions("x".repeat(INSTRUCTIONS_LIMIT + 1)),
            Err(WorkbenchError::Limit(_))
        ));
        assert_eq!(std::fs::read(root.join(FILE_NAME)).unwrap(), before);
        app.save_agent_instructions("x".repeat(INSTRUCTIONS_LIMIT))
            .unwrap();
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_customised_request_template_becomes_the_instructions_when_a_store_opens() {
        let root = data_directory();
        drop(Workbench::new(root.to_str().unwrap()).unwrap());
        std::fs::write(
            root.join(FILE_NAME),
            r#"{"version":1,"templates":{"ask":"Ask: {{comment}}","request_edit":"Answer in German.\n\n{{comment}}\n","steer":"{{comment}}"}}"#,
        )
        .unwrap();
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.agent_instructions().unwrap(), "Answer in German.");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(
                &std::fs::read(root.join(FILE_NAME)).unwrap()
            )
            .unwrap(),
            serde_json::json!({"instructions": "Answer in German."})
        );
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unchanged_request_templates_migrate_to_empty_instructions() {
        let root = data_directory();
        drop(Workbench::new(root.to_str().unwrap()).unwrap());
        // A customised ask or steer template alone is not adopted.
        std::fs::write(
            root.join(FILE_NAME),
            r#"{"version":1,"templates":{"ask":"Ask: {{comment}}","request_edit":"{{comment}}","steer":"Steer: {{comment}}"}}"#,
        )
        .unwrap();
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.agent_instructions().unwrap(), "");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(
                &std::fs::read(root.join(FILE_NAME)).unwrap()
            )
            .unwrap(),
            serde_json::json!({"instructions": ""})
        );
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unreadable_files_are_typed_errors_and_never_replaced() {
        let root = data_directory();
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        for invalid in [
            "invalid",
            r#"{"version":2,"templates":{"ask":"a","request_edit":"b","steer":"c"}}"#,
            r#"{"version":1,"templates":{}}"#,
            r#"{"instructions":"a","other":1}"#,
        ] {
            std::fs::write(root.join(FILE_NAME), invalid).unwrap();
            assert!(
                matches!(
                    app.agent_instructions(),
                    Err(WorkbenchError::InvalidInput(_))
                ),
                "{invalid}"
            );
            assert_eq!(
                std::fs::read_to_string(root.join(FILE_NAME)).unwrap(),
                invalid
            );
        }
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn non_regular_and_oversized_files_are_rejected() {
        let root = data_directory();
        std::fs::create_dir_all(root.join(FILE_NAME)).unwrap();
        assert!(load(&root).is_err());
        std::fs::remove_dir(root.join(FILE_NAME)).unwrap();
        let file = std::fs::File::create(root.join(FILE_NAME)).unwrap();
        file.set_len(FILE_LIMIT + 1).unwrap();
        assert!(load(&root).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn instructions_go_ahead_of_the_message_and_blank_ones_change_nothing() {
        assert_eq!(prepend("", "Fix the title."), "Fix the title.");
        assert_eq!(prepend(" \n", "Fix the title."), "Fix the title.");
        assert_eq!(
            prepend("Answer in German.\n", "Fix the title."),
            "Answer in German.\n\nFix the title."
        );
    }
}
