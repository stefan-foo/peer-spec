//! Global refinement settings and isolated draft rewrites. Rewrites run as cancellable core
//! operations on the external lane, so they never occupy interactive or mutation workers.
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{
    Lane,
    agent::refinement as core,
    conversations::DiscussionOwner,
    preferences::{InlineChatDefaults, ModelDefault},
};

/// Global instructions; an absent model follows the app's Discussions default.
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
        operation_id: String,
        specification_id: Option<String>,
    ) -> Result<crate::skills::SkillCatalog, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(self
            .run_operation(Lane::External, operation_id, move |signal| {
                inner.discover_refinement_skills(
                    specification_id
                        .map(DiscussionOwner::specification)
                        .as_ref(),
                    &signal,
                )
            })
            .await?
            .into())
    }

    pub async fn prompt_refinement_settings(
        &self,
    ) -> Result<PromptRefinementSettings, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Interactive, move |_| {
            let value = inner.prompt_refinement_settings()?;
            Ok(PromptRefinementSettings {
                instructions: value.instructions,
                model: match value.model {
                    ModelDefault::Inherit => None,
                    ModelDefault::Explicit { selection: model } => {
                        Some(crate::preferences::InlineChatDefaults {
                            model: model.model.into(),
                            reasoning_effort: model.reasoning_effort,
                        })
                    }
                },
            })
        })
        .await
    }

    pub async fn save_prompt_refinement_settings(
        &self,
        settings: PromptRefinementSettings,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.save_prompt_refinement_settings(core::PromptRefinementSettings {
                instructions: settings.instructions,
                model: settings.model.map_or(ModelDefault::Inherit, |model| {
                    ModelDefault::Explicit {
                        selection: InlineChatDefaults {
                            model: model.model.into(),
                            reasoning_effort: model.reasoning_effort,
                        },
                    }
                }),
            })?;
            Ok(())
        })
        .await
    }

    /// The operation belongs to the unsent draft, never its active conversation agent.
    pub async fn refine_prompt(
        &self,
        operation_id: String,
        specification_id: String,
        draft: String,
    ) -> Result<String, WorkbenchError> {
        let inner = self.inner.clone();
        self.run_operation(Lane::External, operation_id, move |signal| {
            inner.refine_prompt(
                &DiscussionOwner::specification(specification_id),
                &draft,
                &signal,
            )
        })
        .await
    }
}
