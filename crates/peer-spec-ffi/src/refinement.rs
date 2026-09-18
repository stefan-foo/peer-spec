//! Global refinement settings and a dedicated bounded background executor for isolated draft rewrites.
use crate::{
    Dispatcher, Workbench, WorkbenchError, dispatch, dispatch_on, skills::OperationCancellation,
};
use peer_spec_core::{Cancellation, agent::refinement as core, preferences::InlineChatDefaults};
use std::sync::{Arc, OnceLock};

/// Global instructions and optional model setup, independent of every discussion's model selection.
#[derive(uniffi::Record)]
pub struct PromptRefinementSettings {
    pub instructions: String,
    pub model: Option<crate::preferences::InlineChatDefaults>,
}

#[uniffi::export]
impl Workbench {
    /// Settings can discover personal skills without an active discussion or specification.
    pub async fn discover_refinement_skills(
        &self,
        specification_id: Option<String>,
        cancellation: Arc<OperationCancellation>,
    ) -> Result<crate::skills::SkillCatalog, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(cancellation.inner.clone(), move |signal| {
            Ok(inner.discover_refinement_skills(specification_id.as_deref(), &signal)?)
        })?
        .await?
        .into())
    }

    pub async fn prompt_refinement_settings(
        &self,
    ) -> Result<PromptRefinementSettings, WorkbenchError> {
        let inner = self.inner.clone();
        dispatch(Cancellation::new(), move |_| {
            let value = inner.prompt_refinement_settings()?;
            Ok(PromptRefinementSettings {
                instructions: value.instructions,
                model: value
                    .model
                    .map(|model| crate::preferences::InlineChatDefaults {
                        model: model.model,
                        reasoning_effort: model.reasoning_effort,
                    }),
            })
        })?
        .await
    }

    pub async fn save_prompt_refinement_settings(
        &self,
        settings: PromptRefinementSettings,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        dispatch(Cancellation::new(), move |_| {
            inner.save_prompt_refinement_settings(core::PromptRefinementSettings {
                instructions: settings.instructions,
                model: settings.model.map(|model| InlineChatDefaults {
                    model: model.model,
                    reasoning_effort: model.reasoning_effort,
                }),
            })?;
            Ok(())
        })?
        .await
    }

    /// The cancellation token belongs to the unsent draft, never its active conversation agent.
    pub async fn refine_prompt(
        &self,
        specification_id: String,
        draft: String,
        cancellation: Arc<OperationCancellation>,
    ) -> Result<String, WorkbenchError> {
        static BACKGROUND: OnceLock<Result<Dispatcher, String>> = OnceLock::new();
        let dispatcher = BACKGROUND
            .get_or_init(Dispatcher::start)
            .as_ref()
            .map_err(|message| WorkbenchError::Unavailable {
                message: format!("Refinement worker unavailable: {message}"),
            })?;
        let inner = self.inner.clone();
        dispatch_on(dispatcher, cancellation.inner.clone(), move |signal| {
            Ok(inner.refine_prompt(&specification_id, &draft, &signal)?)
        })?
        .await
    }
}
