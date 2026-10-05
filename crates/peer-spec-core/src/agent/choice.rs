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
//! The resolved model and effort are validated against the cached discovery result for the same
//! executable and configuration when one exists (no provider process starts during admission);
//! otherwise the turn's own session opening validates them before any thread starts.
use super::{AgentConfiguration, AgentModel, persistence, policy, transport::unavailable};
use crate::{CoreState, WorkbenchError, preferences::InlineChatDefaults, wire::required_option};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Integration switches chosen for one turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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
pub struct AgentChoice {
    pub model: String,
    pub reasoning_effort: String,
    #[serde(deserialize_with = "required_option")]
    pub integrations: Option<AgentIntegrations>,
}

impl AgentChoice {
    fn validate(&self) -> Result<(), WorkbenchError> {
        if self.model.trim().is_empty()
            || self.reasoning_effort.trim().is_empty()
            || self.model.len() > 256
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
/// (a file read) and the cached model list.
pub(super) struct PreparedChoice {
    defaults: Option<AgentConfiguration>,
    explicit: Option<AgentChoice>,
    advertised: Option<Vec<AgentModel>>,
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
        let defaults = persistence::configuration_at(core.directory(), || core.reads())?;
        let advertised = match (&defaults, working_directory) {
            (Some(defaults), Some(cwd)) => core
                .provider_cache()
                .advertised_models(&with_integrations(defaults.clone(), explicit.as_ref()), cwd),
            _ => None,
        };
        Ok(Self {
            defaults,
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
        worker: Option<(&str, &str)>,
    ) -> Result<AgentConfiguration, WorkbenchError> {
        let defaults = self.defaults.clone().ok_or_else(|| {
            unavailable(
                "Configure Codex in Settings and select a model before starting an agent turn.",
            )
        })?;
        let mut configuration = with_integrations(defaults, self.explicit.as_ref());
        let (model, effort) = select_model(self.explicit.as_ref(), saved, worker, &configuration);
        configuration.model = model;
        configuration.reasoning_effort = effort;
        if let Some(models) = &self.advertised {
            policy::validate_selection(&configuration, models)?;
        }
        Ok(configuration)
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
    worker: Option<(&str, &str)>,
    defaults: &AgentConfiguration,
) -> (String, String) {
    match (explicit, saved, worker) {
        (Some(choice), _, _) => (choice.model.clone(), choice.reasoning_effort.clone()),
        (None, Some(saved), _) => (saved.model.clone(), saved.reasoning_effort.clone()),
        (None, None, Some((model, effort))) => (model.to_owned(), effort.to_owned()),
        (None, None, None) => (defaults.model.clone(), defaults.reasoning_effort.clone()),
    }
}
