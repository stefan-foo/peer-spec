//! Native access to core-owned prompt template validation and file persistence.
use crate::{Workbench, WorkbenchError, dispatch};
use peer_spec_core::{Cancellation, agent::prompts as core};

/// Editable wording for explicit comment actions; application policy remains core-owned.
#[derive(uniffi::Record)]
pub struct AgentPromptTemplates {
    pub ask: String,
    pub request_edit: String,
    pub steer: String,
}

impl From<core::AgentPromptTemplates> for AgentPromptTemplates {
    fn from(value: core::AgentPromptTemplates) -> Self {
        Self {
            ask: value.ask,
            request_edit: value.request_edit,
            steer: value.steer,
        }
    }
}

/// Persisted templates, built-in defaults and their workbench-specific configuration path.
#[derive(uniffi::Record)]
pub struct AgentPromptSettings {
    pub templates: AgentPromptTemplates,
    pub defaults: AgentPromptTemplates,
    pub file_path: String,
}

#[uniffi::export]
impl Workbench {
    pub async fn agent_prompt_settings(&self) -> Result<AgentPromptSettings, WorkbenchError> {
        let inner = self.inner.clone();
        dispatch(Cancellation::new(), move |_| {
            let value = inner.agent_prompt_settings()?;
            Ok(AgentPromptSettings {
                templates: value.templates.into(),
                defaults: value.defaults.into(),
                file_path: value.file_path,
            })
        })?
        .await
    }

    pub async fn save_agent_prompt_templates(
        &self,
        templates: AgentPromptTemplates,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        dispatch(Cancellation::new(), move |_| {
            inner.save_agent_prompt_templates(core::AgentPromptTemplates {
                ask: templates.ask,
                request_edit: templates.request_edit,
                steer: templates.steer,
            })?;
            Ok(())
        })?
        .await
    }

    pub async fn preview_agent_prompt(
        &self,
        template: String,
        comment: String,
    ) -> Result<String, WorkbenchError> {
        let inner = self.inner.clone();
        dispatch(Cancellation::new(), move |_| {
            Ok(inner.preview_agent_prompt(template, comment)?)
        })?
        .await
    }
}
