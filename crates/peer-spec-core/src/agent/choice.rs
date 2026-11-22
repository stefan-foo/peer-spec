//! Per-turn provider choices (REQ-054.2, A-03, SCN-165, design §5.1).
//!
//! Every admission resolves its own model, reasoning effort and integration switches and freezes
//! them in the admitted input; `settings.toml` only supplies defaults and is written only by the
//! Settings command (`Workbench::configure_agent`). Concurrent turns in different discussions
//! therefore never affect each other's choices.
//!
//! Model and effort precedence (formerly `providerSelection` in the native composer):
//!
//! 1. the explicit [`AgentChoice`] passed with the submission;
//! 2. otherwise the discussion's saved composer model (`ComposerPreferences::model`), which is the
//!    chat's own choice;
//! 3. otherwise, for a Single worker submission, the specification's worker override;
//! 4. otherwise the Settings defaults.
//!
//! Integration switches come from the explicit choice when it names them, else from Settings.
//! A Single worker job is resolved again at dispatch: when the specification has a worker override
//! then, it replaces model and effort (frozen at dispatch, not taken from the composer); see
//! `capture::FrozenInput::apply_worker_selection`.
//!
//! The resolved model and effort are validated against the models its provider advertises when
//! they are known without starting a process (the cached discovery result for the same program
//! and configuration: Codex's `ProviderCache`, Claude Code's `ClaudeModelCache`); otherwise the
//! turn validates them against a discovery it runs itself before any thread or session starts. A resolved effort the advertised model does not offer is replaced by
//! the model's default first ([`offered_effort`], SPEC-021 REQ-137.2); a model that is not
//! advertised is still refused. A model is a [`ModelRef`], so the same rules choose between models
//! of different providers (D22).
use super::{
    AgentConfiguration, AgentModel, ClaudeCodeSettings, CodexSettings, ModelRef, ProviderKind,
    persistence,
    providers::{claude, codex},
    unavailable,
};
use crate::{CoreState, WorkbenchError, preferences::InlineChatDefaults, wire::required_option};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Integration switches chosen for one turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentIntegrations {
    pub mcp_servers_enabled: bool,
    pub plugins_enabled: bool,
    pub skills_enabled: bool,
}

/// The provider choice an interface made for one turn. `integrations` absent uses the Settings
/// switches. On the interface wire `integrations` is required (`null` for absent) and unknown
/// fields are refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentChoice {
    pub model: ModelRef,
    pub reasoning_effort: String,
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<AgentIntegrations>))]
    pub integrations: Option<AgentIntegrations>,
}

impl AgentChoice {
    fn validate(&self) -> Result<(), WorkbenchError> {
        if self.model.model_id.trim().is_empty()
            || self.reasoning_effort.trim().is_empty()
            || self.model.model_id.len() > 256
            || self.reasoning_effort.len() > 64
        {
            return Err(WorkbenchError::InvalidInput(
                "Choose a model and reasoning effort of supported length.".into(),
            ));
        }
        Ok(())
    }
}

/// The inputs of choice resolution read before the admission transaction: the Settings defaults
/// (a file read) and the model lists known without starting a provider, per provider.
pub(super) struct PreparedChoice {
    defaults: Option<AgentConfiguration>,
    /// Codex's settings; a turned-off Codex refuses its models at admission.
    codex: CodexSettings,
    /// Claude Code's section; a turned-off Claude Code refuses its models at admission.
    claude: ClaudeCodeSettings,
    opencode: super::ProviderProgram,
    antigravity_enabled: bool,
    explicit: Option<AgentChoice>,
    advertised: Vec<(ProviderKind, Vec<AgentModel>)>,
}

impl PreparedChoice {
    /// Reads the defaults and looks up cached discovery for the turn's working directory.
    pub(super) fn prepare(
        core: &CoreState,
        explicit: Option<AgentChoice>,
        working_directory: Option<&Path>,
    ) -> Result<Self, WorkbenchError> {
        if let Some(choice) = &explicit {
            choice.validate()?;
        }
        let settings = persistence::settings_at(core.directory())?;
        let defaults = settings.configuration()?;
        let mut advertised = Vec::new();
        if let (Some(defaults), Some(cwd)) = (&defaults, working_directory) {
            let configuration = with_integrations(defaults.clone(), explicit.as_ref());
            for &provider in ProviderKind::all() {
                let models = match provider {
                    ProviderKind::Codex => settings
                        .codex
                        .enabled
                        .then(|| core.provider_cache().advertised_models(&configuration, cwd))
                        .flatten(),
                    ProviderKind::ClaudeCode => core
                        .claude_models()
                        .known(&settings.claude)
                        .map(|known| known.models()),
                    ProviderKind::OpenCode | ProviderKind::Antigravity => None,
                    #[cfg(test)]
                    ProviderKind::Fake => Some(super::providers::fake::models()),
                };
                if let Some(models) = models {
                    advertised.push((provider, models));
                }
            }
        }
        Ok(Self {
            defaults,
            codex: settings.codex,
            claude: settings.claude,
            opencode: settings.opencode,
            antigravity_enabled: settings.antigravity.enabled,
            explicit,
            advertised,
        })
    }

    /// Resolves the turn's configuration with the module's precedence. `saved` is the
    /// discussion's composer model; `worker` the specification's worker override, given only for
    /// Single worker submissions.
    pub(super) fn resolve(
        &self,
        saved: Option<&InlineChatDefaults>,
        worker: Option<(&ModelRef, &str)>,
    ) -> Result<AgentConfiguration, WorkbenchError> {
        let defaults = self.defaults.clone().ok_or_else(|| {
            unavailable("Choose a default model in Settings before starting an agent turn.")
        })?;
        let mut configuration = with_integrations(defaults, self.explicit.as_ref());
        let (model, effort) = select_model(self.explicit.as_ref(), saved, worker, &configuration);
        configuration.model = model;
        configuration.reasoning_effort = effort;
        if configuration.model.provider == ProviderKind::Codex {
            codex::executable::require_enabled(&self.codex)?;
        }
        if configuration.model.provider == ProviderKind::ClaudeCode && !self.claude.enabled {
            return Err(claude::executable::refusal(
                &crate::agent::InstallState::Disabled,
            ));
        }
        if configuration.model.provider == ProviderKind::OpenCode && !self.opencode.enabled {
            return Err(unavailable(
                "OpenCode is turned off. Turn it on in Settings, or choose another model. No agent turn was started.",
            ));
        }
        if configuration.model.provider == ProviderKind::Antigravity && !self.antigravity_enabled {
            return Err(unavailable(
                "Google Antigravity is turned off. Turn it on in Settings or choose another model.",
            ));
        }
        match self
            .advertised
            .iter()
            .find(|(provider, _)| *provider == configuration.model.provider)
        {
            Some((_, models)) => with_offered_effort(configuration, models),
            None => Ok(configuration),
        }
    }
}

/// `configuration` with the explicit choice's integration switches, when it names them.
fn with_integrations(
    mut configuration: AgentConfiguration,
    explicit: Option<&AgentChoice>,
) -> AgentConfiguration {
    if let Some(integrations) = explicit.and_then(|choice| choice.integrations) {
        configuration.mcp_servers_enabled = integrations.mcp_servers_enabled;
        configuration.plugins_enabled = integrations.plugins_enabled;
        configuration.skills_enabled = integrations.skills_enabled;
    }
    configuration
}

/// The model and reasoning effort of a turn by the module's precedence: the explicit choice, the
/// discussion's saved composer model, the Single worker override (given only for a worker
/// submission), then the Settings defaults in `defaults`. The composer state resolves the same
/// selection to decide whether a send is possible, so both always agree.
pub(super) fn select_model(
    explicit: Option<&AgentChoice>,
    saved: Option<&InlineChatDefaults>,
    worker: Option<(&ModelRef, &str)>,
    defaults: &AgentConfiguration,
) -> (ModelRef, String) {
    match (explicit, saved, worker) {
        (Some(choice), _, _) => (choice.model.clone(), choice.reasoning_effort.clone()),
        (None, Some(saved), _) => (saved.model.clone(), saved.reasoning_effort.clone()),
        (None, None, Some((model, effort))) => (model.clone(), effort.to_owned()),
        (None, None, None) => (defaults.model.clone(), defaults.reasoning_effort.clone()),
    }
}

/// The reasoning effort a turn uses with `model` (SPEC-021 REQ-137.2): `reasoning_effort` when
/// the advertised model offers it, else that model's default, so a saved level the model no
/// longer offers does not refuse the turn. A model missing from `models` keeps `reasoning_effort`
/// for [`validate_selection`] to refuse.
pub(crate) fn offered_effort(
    model: &ModelRef,
    reasoning_effort: String,
    models: &[AgentModel],
) -> String {
    match models.iter().find(|m| m.is(model)) {
        Some(advertised) if !advertised.reasoning_efforts.contains(&reasoning_effort) => {
            advertised.default_reasoning_effort.clone()
        }
        _ => reasoning_effort,
    }
}

/// `configuration` with the level its model offers ([`offered_effort`]), after refusing a model
/// that `models` does not advertise ([`validate_selection`]). Admission applies it with a cached
/// discovery; each provider's session start applies it again with its own discovery, so a level
/// the model no longer offers runs at the model's default also without a cache (SCN-405).
pub(super) fn with_offered_effort(
    mut configuration: AgentConfiguration,
    models: &[AgentModel],
) -> Result<AgentConfiguration, WorkbenchError> {
    configuration.reasoning_effort =
        offered_effort(&configuration.model, configuration.reasoning_effort, models);
    validate_selection(
        &configuration.model,
        &configuration.reasoning_effort,
        models,
    )?;
    Ok(configuration)
}

/// Refuses `model` when its provider no longer advertises it in `models`, or `reasoning_effort`
/// when that model does not support it.
pub(super) fn validate_selection(
    model: &ModelRef,
    reasoning_effort: &str,
    models: &[AgentModel],
) -> Result<(), WorkbenchError> {
    let model = models.iter().find(|m| m.is(model)).ok_or_else(|| {
        unavailable("The selected model is no longer advertised. Choose a supported model.")
    })?;
    if !model
        .reasoning_efforts
        .iter()
        .any(|effort| effort == reasoning_effort)
    {
        return Err(unavailable(
            "The selected reasoning effort is not supported by this model.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, efforts: &[&str], default: &str) -> AgentModel {
        AgentModel {
            provider: ProviderKind::Codex,
            id: id.into(),
            display_name: id.into(),
            description: String::new(),
            reasoning_efforts: efforts.iter().map(|effort| (*effort).to_owned()).collect(),
            default_reasoning_effort: default.into(),
            image_input: crate::agent::InputSupport::Unknown,
            resolved_id: None,
        }
    }

    fn prepared() -> PreparedChoice {
        PreparedChoice {
            defaults: Some(AgentConfiguration {
                executable_path: "/usr/bin/codex".into(),
                model: ModelRef::codex("three-levels"),
                reasoning_effort: "medium".into(),
                mcp_servers_enabled: true,
                plugins_enabled: true,
                skills_enabled: true,
                debug_diagnostics: false,
            }),
            codex: CodexSettings::default(),
            claude: ClaudeCodeSettings::default(),
            antigravity_enabled: false,
            opencode: super::super::ProviderProgram {
                enabled: false,
                executable_path: None,
            },
            explicit: None,
            advertised: vec![(
                ProviderKind::Codex,
                vec![model("three-levels", &["low", "medium", "high"], "medium")],
            )],
        }
    }

    fn saved(model_id: &str, effort: &str) -> InlineChatDefaults {
        InlineChatDefaults {
            model: ModelRef::codex(model_id),
            reasoning_effort: effort.into(),
        }
    }

    /// SPEC-021 REQ-137.2, SCN-405: a discussion saved with a level its model no longer offers
    /// runs with that model's default; an offered level is kept.
    #[test]
    fn a_saved_level_the_model_does_not_offer_resolves_to_its_default() {
        let choice = prepared();
        let resolved = choice
            .resolve(Some(&saved("three-levels", "xhigh")), None)
            .unwrap();
        assert_eq!(resolved.model, ModelRef::codex("three-levels"));
        assert_eq!(resolved.reasoning_effort, "medium");
        let kept = choice
            .resolve(Some(&saved("three-levels", "high")), None)
            .unwrap();
        assert_eq!(kept.reasoning_effort, "high");
    }

    /// SPEC-021 SCN-405 without a cached discovery at admission: a session start (Codex's
    /// opening, a Claude Code turn) validates against its own discovery with the same rule, so a
    /// saved level the model no longer offers runs at the model's default instead of refusing the
    /// turn; an offered level is kept.
    #[test]
    fn a_session_start_runs_a_level_the_model_no_longer_offers_at_its_default() {
        let models = [model("three-levels", &["low", "medium", "high"], "medium")];
        let mut configuration = prepared().defaults.unwrap();
        configuration.reasoning_effort = "xhigh".into();
        let opened = with_offered_effort(configuration.clone(), &models).unwrap();
        assert_eq!(opened.reasoning_effort, "medium");
        assert_eq!(opened.model, ModelRef::codex("three-levels"));
        configuration.reasoning_effort = "high".into();
        assert_eq!(
            with_offered_effort(configuration.clone(), &models)
                .unwrap()
                .reasoning_effort,
            "high"
        );
        configuration.model = ModelRef::codex("retired");
        assert!(with_offered_effort(configuration, &models).is_err());
    }

    /// A model its provider no longer advertises is still refused, whatever its level.
    #[test]
    fn a_model_that_is_not_advertised_is_still_refused() {
        let error = prepared()
            .resolve(Some(&saved("retired", "medium")), None)
            .unwrap_err();
        assert!(
            matches!(&error, WorkbenchError::Unavailable(message) if message.contains("no longer advertised")),
            "{error:?}"
        );
    }
}
