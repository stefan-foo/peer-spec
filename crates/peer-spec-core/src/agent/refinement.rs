//! Global prompt-refinement preferences and isolated, cancellable draft transformations.
//! Refinement never posts messages or borrows a discussion's provider continuity.
mod provider;

use super::{persistence, repository::RepositoryContext};
use crate::{Cancellation, Workbench, WorkbenchError, preferences::InlineChatDefaults};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

const FILE_NAME: &str = "prompt-refinement.json";
pub(super) const TEXT_LIMIT: usize = 64 * 1024;
const FILE_LIMIT: u64 = (TEXT_LIMIT * 6 + 4096) as u64;

/// Personal instructions can contain the same pinned skill mentions as the message composer.
/// An absent model requires explicit global setup; discussion model choices never substitute for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptRefinementSettings {
    pub instructions: String,
    pub model: Option<InlineChatDefaults>,
}

impl Default for PromptRefinementSettings {
    fn default() -> Self {
        Self {
            instructions: "Rewrite my draft as a clear, precise prompt. Preserve my intent, facts, constraints and language. Improve structure and remove ambiguity without inventing requirements. Keep it concise.".into(),
            model: None,
        }
    }
}

/// A separate versioned file adds global preferences without changing existing chat or database formats.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsFile {
    version: u32,
    settings: PromptRefinementSettings,
}

impl PromptRefinementSettings {
    fn validate(&self) -> Result<(), WorkbenchError> {
        validate_text(&self.instructions, "Refinement instructions")?;
        super::prompts::render_optional_comment(&self.instructions, "", "", "")?;
        if let Some(model) = &self.model {
            model.validate()?;
            if model.model.len() > 256 || model.reasoning_effort.len() > 64 {
                return Err(WorkbenchError::InvalidInput(
                    "Refinement model selection is too long.".into(),
                ));
            }
        }
        Ok(())
    }
}

impl Workbench {
    /// Reads local settings without contacting the provider. Only an absent file uses defaults.
    pub fn prompt_refinement_settings(&self) -> Result<PromptRefinementSettings, WorkbenchError> {
        load(&self.state()?.store.directory)
    }

    /// Validates and atomically saves global preferences; active refinements keep their captured settings.
    pub fn save_prompt_refinement_settings(
        &self,
        settings: PromptRefinementSettings,
    ) -> Result<(), WorkbenchError> {
        settings.validate()?;
        let bytes = serde_json::to_vec_pretty(&SettingsFile {
            version: 1,
            settings,
        })?;
        let state = self.state()?;
        let directory = &state.store.directory;
        let staged = directory.join(format!(".prompt-refinement-{}.json", uuid::Uuid::new_v4()));
        let result = (|| {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&staged)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            std::fs::rename(&staged, directory.join(FILE_NAME))?;
            File::open(directory)?.sync_all()?;
            Ok::<_, WorkbenchError>(())
        })();
        if result.is_err() && staged.exists() {
            std::fs::remove_file(staged)?;
        }
        result
    }

    /// Explicitly refines an unsent draft in a fresh provider thread using global settings.
    /// The caller owns cancellation and must compare its draft revision before applying the result.
    /// No conversation, draft or source record is modified, including on failure or cancellation.
    pub fn refine_prompt(
        &self,
        specification_id: &str,
        draft: &str,
        cancellation: &Cancellation,
    ) -> Result<String, WorkbenchError> {
        cancellation.check()?;
        validate_text(draft, "Draft")?;
        let (settings, mut configuration, repository, directory) = {
            let state = self.state()?;
            let settings = load(&state.store.directory)?;
            let configuration = persistence::configuration(&state.store)?.ok_or_else(|| {
                WorkbenchError::Unavailable(
                    "Configure Codex in Settings before refining a prompt.".into(),
                )
            })?;
            let specification = crate::specification(&state, specification_id)?;
            crate::files::open_root(
                Path::new(&specification.path),
                Some(&state.store.spec_identity(specification_id)?),
            )?;
            let repository = RepositoryContext::resolve(
                &state,
                specification_id,
                Path::new(&specification.path),
            )?;
            (
                settings,
                configuration,
                repository,
                state
                    .store
                    .directory
                    .join("prompt-refinements")
                    .join(uuid::Uuid::new_v4().to_string()),
            )
        };
        let model = settings.model.as_ref().ok_or_else(|| {
            WorkbenchError::InvalidInput(
                "Choose a global model in Prompt refiner settings before using Refine.".into(),
            )
        })?;
        configuration.model.clone_from(&model.model);
        configuration
            .reasoning_effort
            .clone_from(&model.reasoning_effort);
        std::fs::create_dir_all(directory.join("scratch"))?;
        std::fs::create_dir(directory.join("capture"))?;
        let result = provider::execute(
            &configuration,
            &repository,
            &directory.canonicalize()?,
            &settings.instructions,
            draft,
            cancellation,
        );
        let cleanup = std::fs::remove_dir_all(&directory);
        let result = result?;
        cleanup?;
        cancellation.check()?;
        Ok(result)
    }
}

fn load(directory: &Path) -> Result<PromptRefinementSettings, WorkbenchError> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(directory.join(FILE_NAME))
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(PromptRefinementSettings::default());
        }
        Err(error) => return Err(error.into()),
    };
    if !file.metadata()?.is_file() {
        return Err(WorkbenchError::InvalidInput(
            "prompt-refinement.json must be a regular file.".into(),
        ));
    }
    let mut bytes = Vec::new();
    file.take(FILE_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > FILE_LIMIT {
        return Err(WorkbenchError::Limit(
            "Refinement settings exceed their size limit.".into(),
        ));
    }
    let saved: SettingsFile = serde_json::from_slice(&bytes).map_err(|error| {
        WorkbenchError::InvalidInput(format!("Invalid prompt-refinement.json: {error}"))
    })?;
    if saved.version != 1 {
        return Err(WorkbenchError::InvalidInput(format!(
            "Unsupported refinement settings version {}.",
            saved.version
        )));
    }
    saved.settings.validate()?;
    Ok(saved.settings)
}

pub(super) fn validate_text(text: &str, label: &str) -> Result<(), WorkbenchError> {
    if text.trim().is_empty() {
        return Err(WorkbenchError::InvalidInput(format!(
            "{label} must not be blank."
        )));
    }
    if text.len() > TEXT_LIMIT {
        return Err(WorkbenchError::Limit(format!("{label} exceeds 64 KiB.")));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
