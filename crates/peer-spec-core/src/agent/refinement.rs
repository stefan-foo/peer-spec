//! Global prompt-refinement preferences and isolated, cancellable draft transformations.
//! Refinement never posts messages or borrows a discussion's provider continuity.

use super::{
    AgentConfiguration, ProviderKind, persistence, providers, repository::RepositoryContext,
};
use crate::platform::{self, OpenGuard};
use crate::{
    Cancellation, SettingsArea, Workbench, WorkbenchError,
    conversations::DiscussionOwner,
    preferences::{InlineChatDefaults, ModelDefault},
};
use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::Read;
use std::path::Path;

const FILE_NAME: &str = "prompt-refinement.json";
pub(super) const TEXT_LIMIT: usize = 64 * 1024;
const FILE_LIMIT: u64 = (TEXT_LIMIT * 6 + 4096) as u64;

/// Personal instructions can contain the same pinned skill mentions as the message composer.
/// Inherited models resolve from the current app Discussions defaults at run admission.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PromptRefinementSettings {
    pub instructions: String,
    pub model: ModelDefault,
}

impl Default for PromptRefinementSettings {
    fn default() -> Self {
        Self {
            instructions: "Rewrite my draft as a clear, precise prompt. Preserve my intent, facts, constraints and language. Improve structure and remove ambiguity without inventing requirements. Keep it concise.".into(),
            model: ModelDefault::Inherit,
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
        self.model.validate()?;
        if let ModelDefault::Explicit { selection: model } = &self.model {
            if model.model.model_id.len() > 256 || model.reasoning_effort.len() > 64 {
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
        read_settings(&self.writer()?)
    }

    /// Effective choice for the next refinement; an unset Discussions default requires setup.
    pub fn effective_prompt_refinement_model(&self) -> Result<InlineChatDefaults, WorkbenchError> {
        let state = self.writer()?;
        read_settings(&state)?.model.resolve_at(&state.store)
    }

    /// Validates and atomically saves global preferences; active refinements keep their captured settings.
    pub fn save_prompt_refinement_settings(
        &self,
        settings: PromptRefinementSettings,
    ) -> Result<(), WorkbenchError> {
        settings.validate()?;
        let bytes = settings_bytes(settings)?;
        let state = self.writer()?;
        state.save_personal_settings(FILE_NAME, &bytes, SettingsArea::PromptRefinement)
    }

    /// Captures instructions, the effective model and provider switches under one settings writer.
    /// An explicit refiner needs no unrelated Discussions selection; only inheritance reads it.
    fn prepare_refinement(
        &self,
    ) -> Result<(PromptRefinementSettings, AgentConfiguration), WorkbenchError> {
        let (settings, model, provider) = {
            let state = self.writer()?;
            let settings = read_settings(&state)?;
            let model = settings.model.resolve_at(&state.store)?;
            let provider = persistence::saved_settings(&state.store)?;
            (settings, model, provider)
        };
        match model.model.provider {
            ProviderKind::Codex => providers::codex::executable::require_enabled(&provider.codex)?,
            // SPEC-010 E13: prompt refinement with Claude Code is a later increment.
            ProviderKind::ClaudeCode => {
                return Err(super::unavailable(
                    "Claude Code cannot refine prompts in Peer Spec yet. Choose a Codex model for the prompt refiner in Settings.",
                ));
            }
            #[cfg(test)]
            ProviderKind::Fake => {
                return Err(super::unavailable(
                    "The fake provider does not refine prompts.",
                ));
            }
        }
        let configuration = AgentConfiguration {
            executable_path: persistence::codex_executable(&provider.codex)?
                .to_string_lossy()
                .into_owned(),
            model: model.model,
            reasoning_effort: model.reasoning_effort,
            mcp_servers_enabled: provider.switches.mcp_servers_enabled,
            plugins_enabled: provider.switches.plugins_enabled,
            skills_enabled: provider.switches.skills_enabled,
            debug_diagnostics: provider.switches.debug_diagnostics,
        };
        Ok((settings, configuration))
    }

    /// Explicitly refines an unsent draft in a fresh provider thread using global settings.
    /// The caller owns cancellation and must compare its draft revision before applying the result.
    /// No conversation, draft or source record is modified, including on failure or cancellation.
    /// The provider runs where the discussion `owner`'s turns run: the specification's repository,
    /// or a project discussion's repository root (SPEC-014 T5).
    pub fn refine_prompt(
        &self,
        owner: &DiscussionOwner,
        draft: &str,
        cancellation: &Cancellation,
    ) -> Result<String, WorkbenchError> {
        let _temporary_files = self.temporary_files_lease()?;
        let _in_flight = self.agents.begin_refinement();
        cancellation.check()?;
        validate_text(draft, "Draft")?;
        // Refinement starts a provider in the project; an untrusted one refuses it first (D39).
        {
            let reads = self.core.reads()?;
            match owner {
                DiscussionOwner::Specification { specification_id } => {
                    crate::projects::require_trusted_specification(&reads, specification_id)?;
                }
                DiscussionOwner::Project { project_id } => {
                    crate::projects::require_trusted_project(&reads, project_id)?;
                }
            }
        }
        // Capture settings together, then resolve the repository with no writer held.
        let (settings, configuration, repository, directory) = {
            let (settings, configuration) = self.prepare_refinement()?;
            let repository = RepositoryContext::resolve_owner(&self.core, owner)?;
            (
                settings,
                configuration,
                repository,
                self.core
                    .directory()
                    .join("prompt-refinements")
                    .join(uuid::Uuid::new_v4().to_string()),
            )
        };
        std::fs::create_dir_all(directory.join("scratch"))?;
        std::fs::create_dir(directory.join("capture"))?;
        let result = providers::codex::refinement::execute(
            self.core.provider_cache(),
            &configuration,
            &super::policy::ContainmentPolicy::current(self.core.directory())?,
            &repository,
            &crate::platform::canonicalize(&directory)?,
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

fn read_settings(
    state: &crate::WriterSection<'_>,
) -> Result<PromptRefinementSettings, WorkbenchError> {
    let (settings, upgrade) = load_stored(&state.store.directory)?;
    if upgrade {
        state.save_personal_settings(
            FILE_NAME,
            &settings_bytes(settings.clone())?,
            SettingsArea::PromptRefinement,
        )?;
    }
    Ok(settings)
}

pub(crate) fn settings_bytes(
    settings: PromptRefinementSettings,
) -> Result<Vec<u8>, WorkbenchError> {
    Ok(serde_json::to_vec_pretty(&SettingsFile {
        version: 2,
        settings,
    })?)
}

pub(crate) fn load_stored(
    directory: &Path,
) -> Result<(PromptRefinementSettings, bool), WorkbenchError> {
    let file = match platform::open_guarded(
        OpenOptions::new().read(true),
        &directory.join(FILE_NAME),
        OpenGuard::NoFollowNonBlocking,
    ) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((PromptRefinementSettings::default(), false));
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
    let invalid = |error: serde_json::Error| {
        WorkbenchError::InvalidInput(format!("Invalid prompt-refinement.json: {error}"))
    };
    let mut saved: serde_json::Value = serde_json::from_slice(&bytes).map_err(invalid)?;
    providers::legacy_model(&mut saved, "/settings/model/model");
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct LegacySettings {
        instructions: String,
        #[serde(deserialize_with = "crate::wire::required_option")]
        model: Option<InlineChatDefaults>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct LegacyFile {
        version: u32,
        settings: LegacySettings,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Current(SettingsFile),
        Legacy(LegacyFile),
    }
    let (saved, upgrade) = match serde_json::from_value::<Stored>(saved).map_err(invalid)? {
        Stored::Current(file) => (file, false),
        Stored::Legacy(file) if file.version == 1 => (
            SettingsFile {
                version: 2,
                settings: PromptRefinementSettings {
                    instructions: file.settings.instructions,
                    model: file
                        .settings
                        .model
                        .map_or(ModelDefault::Inherit, |selection| ModelDefault::Explicit {
                            selection,
                        }),
                },
            },
            true,
        ),
        Stored::Legacy(file) => {
            return Err(WorkbenchError::InvalidInput(format!(
                "Unsupported refinement settings version {}.",
                file.version
            )));
        }
    };
    if saved.version != 2 {
        return Err(WorkbenchError::InvalidInput(format!(
            "Unsupported refinement settings version {}.",
            saved.version
        )));
    }
    saved.settings.validate()?;
    Ok((saved.settings, upgrade))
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
