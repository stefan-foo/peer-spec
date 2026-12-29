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
    AgentConfiguration, AgentModel, CodexSettings, ModelRef, ProviderKind, persistence,
    providers::{claude, codex},
    unavailable,
};
use crate::{CoreState, WorkbenchError, preferences::InlineChatDefaults, wire::required_option};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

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
    settings: persistence::ProviderSettings,
    codex_path: PathBuf,
    codex_unavailable: Option<String>,
    explicit: Option<AgentChoice>,
    advertised: Vec<(ProviderKind, Vec<AgentModel>)>,
}

impl PreparedChoice {
    /// Whether this was prepared for `choice` rather than for another one or a default.
    pub(super) fn is(&self, choice: &AgentChoice) -> bool {
        self.explicit.as_ref() == Some(choice)
    }

    /// Reads the defaults and looks up cached discovery for the turn's working directory.
    pub(super) fn prepare(
        core: &CoreState,
        explicit: Option<AgentChoice>,
        working_directory: Option<&Path>,
    ) -> Result<Self, WorkbenchError> {
        if let Some(choice) = &explicit {
            choice.validate()?;
        }
        let mut settings = persistence::settings_at(core.directory())?;
        if let Some(switches) = explicit.as_ref().and_then(|choice| choice.integrations) {
            settings.codex.mcp_servers_enabled = switches.mcp_servers_enabled;
            settings.codex.plugins_enabled = switches.plugins_enabled;
            settings.codex.skills_enabled = switches.skills_enabled;
        }
        let (codex_path, codex_unavailable) = codex_path(&settings.codex)?;
        let mut advertised = Vec::new();
        if let Some(cwd) = working_directory {
            for &provider in ProviderKind::all() {
                let models = match provider {
                    ProviderKind::Codex => settings
                        .codex
                        .enabled
                        .then(|| {
                            core.provider_cache().advertised_models(
                                &codex_path,
                                &settings.session_switches(),
                                cwd,
                            )
                        })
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
            settings,
            codex_path,
            codex_unavailable,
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
        let selection = select_model(
            self.explicit.as_ref(),
            saved,
            worker,
            self.settings.default_model.as_ref(),
        )
        .ok_or_else(|| {
            unavailable("Choose a model for this discussion or set a default model in Settings.")
        })?;
        selection.model.provider.require_available()?;
        match selection.model.provider {
            ProviderKind::Codex => {
                codex::executable::require_enabled(&self.settings.codex)?;
                if let Some(reason) = &self.codex_unavailable {
                    return Err(unavailable(reason));
                }
            }
            ProviderKind::ClaudeCode if !self.settings.claude.enabled => {
                return Err(claude::executable::refusal(
                    &crate::agent::InstallState::Disabled,
                ));
            }
            ProviderKind::OpenCode if !self.settings.opencode.enabled => {
                return Err(unavailable(
                    "OpenCode is turned off. Turn it on in Settings, or choose another model. No agent turn was started.",
                ));
            }
            ProviderKind::Antigravity if !self.settings.antigravity.enabled => {
                return Err(unavailable(
                    "Google Antigravity is turned off. Turn it on in Settings or choose another model.",
                ));
            }
            _ => {}
        }
        let configuration = self
            .settings
            .configuration_with(&selection, self.codex_path.to_string_lossy().into_owned());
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

/// Codex's path is part of every stored configuration. A failure to resolve it is a
/// refusal for Codex alone; it cannot prevent a different enabled provider from running.
pub(super) fn codex_path(
    codex: &CodexSettings,
) -> Result<(PathBuf, Option<String>), WorkbenchError> {
    resolved_path(
        codex
            .executable_path
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_default(),
        || persistence::codex_executable(codex),
    )
}

pub(super) fn resolved_path(
    saved: PathBuf,
    resolve: impl FnOnce() -> Result<PathBuf, WorkbenchError>,
) -> Result<(PathBuf, Option<String>), WorkbenchError> {
    match resolve() {
        Ok(path) => Ok((path, None)),
        Err(WorkbenchError::Unavailable(detail)) => Ok((saved, Some(detail))),
        Err(error) => Err(error),
    }
}

/// The same precedence decides what the composer displays and what admission freezes.
/// A missing Settings default is a valid first-run state.
pub(super) fn select_model(
    explicit: Option<&AgentChoice>,
    saved: Option<&InlineChatDefaults>,
    worker: Option<(&ModelRef, &str)>,
    default: Option<&InlineChatDefaults>,
) -> Option<InlineChatDefaults> {
    let (model, effort) = explicit
        .map(|choice| (&choice.model, choice.reasoning_effort.as_str()))
        .or_else(|| saved.map(|choice| (&choice.model, choice.reasoning_effort.as_str())))
        .or(worker)
        .or_else(|| default.map(|choice| (&choice.model, choice.reasoning_effort.as_str())))?;
    Some(InlineChatDefaults {
        model: model.clone(),
        reasoning_effort: effort.to_owned(),
    })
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
            settings: persistence::ProviderSettings {
                default_model: Some(saved("three-levels", "medium")),
                ..Default::default()
            },
            codex_path: "/usr/bin/codex".into(),
            codex_unavailable: None,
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
        let mut configuration = prepared().resolve(None, None).unwrap();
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
