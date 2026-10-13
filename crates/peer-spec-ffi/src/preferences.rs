//! Native snapshots for core-owned personal preferences and agent edit approval.
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{Lane, preferences as core};

/// Saved app-wide approval for automatic application of completed agent edit requests.
#[derive(uniffi::Record)]
pub struct AgentEditPreferences {
    pub automatically_apply: bool,
}

/// Saved initial inline-chat selection, independent of current-session choices.
#[derive(uniffi::Record)]
pub struct InlineChatDefaults {
    pub model: crate::agent::ModelRef,
    pub reasoning_effort: String,
}

/// Personal presentation choices scoped to the selected workbench data directory.
#[derive(uniffi::Record)]
pub struct PresentationPreferences {
    pub appearance: String,
    pub external_application_path: String,
    pub inline_discussion_tab_layout: String,
    pub inline_chat_rail_docked: bool,
    pub inline_chat_rail_expanded: bool,
    pub project_sort: String,
    pub specification_sort: String,
    pub manual_project_order: Vec<String>,
}

#[uniffi::export]
impl Workbench {
    pub async fn agent_edit_preferences(&self) -> Result<AgentEditPreferences, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Interactive, move |_| {
            Ok(AgentEditPreferences {
                automatically_apply: inner.agent_edit_preferences()?.automatically_apply,
            })
        })
        .await
    }

    pub async fn save_agent_edit_preferences(
        &self,
        preferences: AgentEditPreferences,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.save_agent_edit_preferences(core::AgentEditPreferences {
                automatically_apply: preferences.automatically_apply,
            })
        })
        .await
    }

    /// Effective repair choice resolved by the core immediately before the native repair action.
    pub async fn diagram_repair_defaults(
        &self,
    ) -> Result<Option<InlineChatDefaults>, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Interactive, move |_| {
            Ok(inner
                .effective_diagram_repair_defaults()?
                .map(|value| InlineChatDefaults {
                    model: value.model.into(),
                    reasoning_effort: value.reasoning_effort,
                }))
        })
        .await
    }

    pub async fn save_diagram_repair_defaults(
        &self,
        defaults: InlineChatDefaults,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.save_diagram_repair_defaults(core::ModelDefault::Explicit {
                selection: core::InlineChatDefaults {
                    model: defaults.model.into(),
                    reasoning_effort: defaults.reasoning_effort,
                },
            })
        })
        .await
    }

    pub async fn inline_chat_defaults(&self) -> Result<Option<InlineChatDefaults>, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Interactive, move |_| {
            Ok(inner
                .inline_chat_defaults()?
                .map(|value| InlineChatDefaults {
                    model: value.model.into(),
                    reasoning_effort: value.reasoning_effort,
                }))
        })
        .await
    }

    pub async fn save_inline_chat_defaults(
        &self,
        defaults: InlineChatDefaults,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.save_inline_chat_defaults(core::InlineChatDefaults {
                model: defaults.model.into(),
                reasoning_effort: defaults.reasoning_effort,
            })
        })
        .await
    }

    pub async fn presentation_preferences(
        &self,
    ) -> Result<PresentationPreferences, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Interactive, move |_| {
            let value = inner.presentation_preferences()?;
            Ok(PresentationPreferences {
                appearance: value.appearance,
                external_application_path: value.external_application_path,
                inline_discussion_tab_layout: value.inline_discussion_tab_layout,
                inline_chat_rail_docked: value.inline_chat_rail_docked,
                inline_chat_rail_expanded: value.inline_chat_rail_expanded,
                project_sort: value.project_sort,
                specification_sort: value.specification_sort,
                manual_project_order: value.manual_project_order,
            })
        })
        .await
    }

    pub async fn save_presentation_preferences(
        &self,
        preferences: PresentationPreferences,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            // The native app does not present the SPEC-015 layout and reading fields; they keep
            // their saved values.
            let saved = inner.presentation_preferences()?;
            inner.save_presentation_preferences(core::PresentationPreferences {
                appearance: preferences.appearance,
                external_application_path: preferences.external_application_path,
                inline_discussion_tab_layout: preferences.inline_discussion_tab_layout,
                inline_chat_rail_docked: preferences.inline_chat_rail_docked,
                inline_chat_rail_expanded: preferences.inline_chat_rail_expanded,
                project_sort: preferences.project_sort,
                specification_sort: preferences.specification_sort,
                manual_project_order: preferences.manual_project_order,
                ..saved
            })
        })
        .await
    }
}
