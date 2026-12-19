//! Global prompt-refinement preferences (the refiner's model) and isolated, cancellable draft
//! transformations with the refiner's built-in instructions.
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
// Earlier files also held the instructions (up to `TEXT_LIMIT`, JSON-escaped), which are read to migrate.
const FILE_LIMIT: u64 = (TEXT_LIMIT * 6 + 4096) as u64;
/// The wording that turns a draft into a refined prompt. It is not editable (SPEC-035 D11).
pub(super) const INSTRUCTIONS: &str = "Rewrite my draft as a clear, precise prompt. Preserve my intent, facts, constraints and language. Improve structure and remove ambiguity without inventing requirements. Keep it concise.";
/// The version of the saved file; version 2 also held editable instructions.
const FILE_VERSION: u32 = 3;

/// The refiner's model. Inherited models resolve from the current app Discussions defaults at run
/// admission.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PromptRefinementSettings {
    pub model: ModelDefault,
}

impl Default for PromptRefinementSettings {
    fn default() -> Self {
        Self {
            model: ModelDefault::Inherit,
        }
    }
}

/// A separate versioned file adds global preferences without changing existing chat or database formats.
#[derive(Serialize, Deserialize)]
struct SettingsFile {
    version: u32,
    settings: PromptRefinementSettings,
}

impl PromptRefinementSettings {
    fn validate(&self) -> Result<(), WorkbenchError> {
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
            let provider = persistence::settings(&state.store)?;
            (settings, model, provider)
        };
        model.model.provider.require_available()?;
        match model.model.provider {
            ProviderKind::Codex => providers::codex::executable::require_enabled(&provider.codex)?,
            // SPEC-010 E13: prompt refinement with Claude Code is a later increment.
            ProviderKind::ClaudeCode | ProviderKind::OpenCode | ProviderKind::Antigravity => {
                return Err(super::unavailable(&format!(
                    "{} cannot refine prompts in PeerSpec yet. Choose a ChatGPT model for the prompt refiner in Settings.",
                    model.model.provider.display_name()
                )));
            }
            #[cfg(test)]
            ProviderKind::Fake => {
                return Err(super::unavailable(
                    "The fake provider does not refine prompts.",
                ));
            }
        }
        let configuration = provider.configuration_for(&model)?;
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
        crate::projects::require_trusted_owner(&*self.core.reads()?, owner)?;
        // Capture the model and switches together, then resolve the repository with no writer held.
        let (configuration, repository, directory) = {
            let (_, configuration) = self.prepare_refinement()?;
            let repository = RepositoryContext::resolve_owner(&self.core, owner)?;
            (
                configuration,
                repository,
                self.core
                    .directory()
                    .join("prompt-refinements")
                    .join(uuid::Uuid::new_v4().to_string()),
            )
        };
        // Web access is the thread's, like a discussion thread's (SPEC-026 D6).
        let web = persistence::settings_at(self.core.directory())?.codex_web;
        std::fs::create_dir_all(directory.join("scratch"))?;
        std::fs::create_dir(directory.join("capture"))?;
        let result = providers::codex::refinement::execute(
            self.core.provider_cache(),
            &configuration,
            &super::policy::ContainmentPolicy::current(self.core.directory())?,
            &repository,
            &crate::platform::canonicalize(&directory)?,
            draft,
            web,
            cancellation,
        );
        let cleanup = std::fs::remove_dir_all(&directory);
        let result = result?;
        cleanup?;
        cancellation.check()?;
        Ok(result)
    }
}

pub(crate) fn read_settings(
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
        version: FILE_VERSION,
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
    /// Version 1 held the instructions and an optional explicit model.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct LegacySettingsV1 {
        #[allow(dead_code)]
        instructions: String,
        #[serde(deserialize_with = "crate::wire::required_option")]
        model: Option<InlineChatDefaults>,
    }
    /// Version 2 held the instructions and the model choice.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct LegacySettingsV2 {
        #[allow(dead_code)]
        instructions: String,
        model: ModelDefault,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct LegacyFile<Settings> {
        #[allow(dead_code)]
        version: u32,
        settings: Settings,
    }
    // The editable instructions are gone (SPEC-035 D11); an earlier file keeps its model.
    let (settings, upgrade) = match saved.get("version").and_then(serde_json::Value::as_u64) {
        Some(1) => {
            let file: LegacyFile<LegacySettingsV1> =
                serde_json::from_value(saved).map_err(invalid)?;
            let model = file
                .settings
                .model
                .map_or(ModelDefault::Inherit, |selection| ModelDefault::Explicit {
                    selection,
                });
            (PromptRefinementSettings { model }, true)
        }
        Some(2) => {
            let file: LegacyFile<LegacySettingsV2> =
                serde_json::from_value(saved).map_err(invalid)?;
            (
                PromptRefinementSettings {
                    model: file.settings.model,
                },
                true,
            )
        }
        Some(version) if version == u64::from(FILE_VERSION) => {
            let file: SettingsFile = serde_json::from_value(saved).map_err(invalid)?;
            (file.settings, false)
        }
        version => {
            return Err(WorkbenchError::InvalidInput(format!(
                "Unsupported refinement settings version {}.",
                version.map_or_else(|| "(none)".into(), |version| version.to_string())
            )));
        }
    };
    settings.validate()?;
    Ok((settings, upgrade))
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
