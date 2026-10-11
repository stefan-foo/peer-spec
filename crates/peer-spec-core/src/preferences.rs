//! Personal presentation and agent edit approval live beside the database, owned by the core.
use crate::agent::ModelRef;
use crate::{SettingsArea, Workbench, WorkbenchError};
use serde::{Deserialize, Serialize};

/// Personal edit approval, captured at run admission; missing settings retain explicit review.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentEditPreferences {
    pub automatically_apply: bool,
}

pub(crate) fn agent_edit_preferences(
    store: &crate::storage::Store,
) -> Result<AgentEditPreferences, WorkbenchError> {
    let path = store.directory.join("agent-edits.json");
    if !path.try_exists()? {
        return Ok(AgentEditPreferences::default());
    }
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}

/// The person's name in shared specifications: what hosts and guests see in the Share dialog,
/// the people list and discussion authors. Absent until the person chooses one; interfaces
/// suggest a name (the operating-system user) rather than the core inventing it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CollaborationProfile {
    pub display_name: Option<String>,
}

impl CollaborationProfile {
    /// A saved name is a label of 1 to 128 bytes that is not only whitespace, as the peers
    /// of a share are shown it ([`MAX_LABEL_BYTES`](crate::collaboration::trust::MAX_LABEL_BYTES)).
    fn validate(&self) -> Result<(), WorkbenchError> {
        match &self.display_name {
            Some(name)
                if name.trim().is_empty()
                    || name.len() > crate::collaboration::trust::MAX_LABEL_BYTES =>
            {
                Err(WorkbenchError::InvalidInput(
                    "Enter a name of at most 128 bytes.".into(),
                ))
            }
            _ => Ok(()),
        }
    }
}

/// Model and effort used for initial defaults or an explicit discussion selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct InlineChatDefaults {
    pub model: ModelRef,
    pub reasoning_effort: String,
}

impl InlineChatDefaults {
    /// Reads a saved selection file. A file written before schema 12 names a bare Codex model,
    /// which is read as that Codex model ([`legacy_model`](crate::agent::legacy_model)).
    fn read_stored(path: &std::path::Path) -> Result<Self, WorkbenchError> {
        let mut value: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
        crate::agent::legacy_model(&mut value, "/model");
        Ok(serde_json::from_value(value)?)
    }

    pub(crate) fn validate(&self) -> Result<(), WorkbenchError> {
        if self.model.model_id.trim().is_empty() || self.reasoning_effort.trim().is_empty() {
            return Err(WorkbenchError::InvalidInput(
                "Inline chat defaults require a model and reasoning effort.".into(),
            ));
        }
        Ok(())
    }
}

/// Saved presentation choices; absence of the file selects the initial platform defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PresentationPreferences {
    pub appearance: String,
    pub external_application_path: String,
    #[serde(default = "default_inline_discussion_tab_layout")]
    pub inline_discussion_tab_layout: String,
    #[serde(default)]
    pub inline_chat_rail_docked: bool,
    #[serde(default)]
    pub inline_chat_rail_expanded: bool,
    #[serde(default = "default_project_sort")]
    pub project_sort: String,
    #[serde(default = "default_specification_sort")]
    pub specification_sort: String,
    #[serde(default)]
    pub manual_project_order: Vec<String>,
}
fn default_project_sort() -> String {
    "manual".into()
}
fn default_inline_discussion_tab_layout() -> String {
    "arrows".into()
}
fn default_specification_sort() -> String {
    "alphabetical_ascending".into()
}
impl Default for PresentationPreferences {
    fn default() -> Self {
        Self {
            appearance: "system".into(),
            external_application_path: String::new(),
            inline_discussion_tab_layout: default_inline_discussion_tab_layout(),
            inline_chat_rail_docked: false,
            inline_chat_rail_expanded: false,
            project_sort: default_project_sort(),
            specification_sort: default_specification_sort(),
            manual_project_order: Vec::new(),
        }
    }
}
impl PresentationPreferences {
    fn validate(&self) -> Result<(), WorkbenchError> {
        if !matches!(
            self.project_sort.as_str(),
            "manual" | "last_update" | "last_activity"
        ) || !matches!(
            self.specification_sort.as_str(),
            "last_update" | "last_activity" | "alphabetical_ascending" | "alphabetical_descending"
        ) || self.manual_project_order.len() > 100
            || self
                .manual_project_order
                .iter()
                .any(|id| uuid::Uuid::parse_str(id).is_err())
            || self
                .manual_project_order
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != self.manual_project_order.len()
        {
            return Err(WorkbenchError::InvalidInput(
                "Invalid catalog ordering preference.".into(),
            ));
        }
        if !matches!(self.appearance.as_str(), "system" | "light" | "dark") {
            return Err(WorkbenchError::InvalidInput(
                "Unknown appearance preference.".into(),
            ));
        }
        if !matches!(
            self.inline_discussion_tab_layout.as_str(),
            "arrows" | "wrap"
        ) {
            return Err(WorkbenchError::InvalidInput(
                "Unknown inline discussion tab layout.".into(),
            ));
        }
        if !self.external_application_path.is_empty()
            && !std::path::Path::new(&self.external_application_path).is_absolute()
        {
            return Err(WorkbenchError::InvalidInput(
                "The external application path must be absolute.".into(),
            ));
        }
        Ok(())
    }
}
impl Workbench {
    /// Reads approval independently of provider and presentation choices; corrupt settings fail.
    pub fn agent_edit_preferences(&self) -> Result<AgentEditPreferences, WorkbenchError> {
        agent_edit_preferences(&self.writer()?.store)
    }

    /// Atomically saves approval for future edit requests without changing already admitted runs.
    pub fn save_agent_edit_preferences(
        &self,
        preferences: AgentEditPreferences,
    ) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        state.save_personal_settings(
            "agent-edits.json",
            &serde_json::to_vec_pretty(&preferences)?,
            SettingsArea::AgentEdits,
        )
    }

    /// Reads the explicit model for one-click Mermaid repair; absence leaves the action unconfigured.
    pub fn diagram_repair_defaults(&self) -> Result<Option<InlineChatDefaults>, WorkbenchError> {
        let state = self.writer()?;
        let path = state.store.directory.join("diagram-repair-defaults.json");
        if !path.try_exists()? {
            return Ok(None);
        }
        let defaults = InlineChatDefaults::read_stored(&path)?;
        defaults.validate()?;
        Ok(Some(defaults))
    }

    /// Saves the repair choice independently of discussion and prompt-refinement defaults.
    pub fn save_diagram_repair_defaults(
        &self,
        defaults: InlineChatDefaults,
    ) -> Result<(), WorkbenchError> {
        defaults.validate()?;
        let state = self.writer()?;
        state.save_personal_settings(
            "diagram-repair-defaults.json",
            &serde_json::to_vec_pretty(&defaults)?,
            SettingsArea::DiagramRepairDefaults,
        )
    }

    /// Reads explicit chat defaults; a missing file means the provider supplies the initial choice.
    /// Invalid saved data is reported rather than silently replaced.
    pub fn inline_chat_defaults(&self) -> Result<Option<InlineChatDefaults>, WorkbenchError> {
        let state = self.writer()?;
        let path = state.store.directory.join("inline-chat-defaults.json");
        if !path.try_exists()? {
            return Ok(None);
        }
        let defaults = InlineChatDefaults::read_stored(&path)?;
        defaults.validate()?;
        Ok(Some(defaults))
    }

    /// Atomically saves chat defaults independently of appearance and transient agent configuration.
    pub fn save_inline_chat_defaults(
        &self,
        defaults: InlineChatDefaults,
    ) -> Result<(), WorkbenchError> {
        defaults.validate()?;
        let state = self.writer()?;
        state.save_personal_settings(
            "inline-chat-defaults.json",
            &serde_json::to_vec_pretty(&defaults)?,
            SettingsArea::InlineChatDefaults,
        )
    }

    /// Reads the person's name for shared specifications; none is saved until they choose one.
    pub fn collaboration_profile(&self) -> Result<CollaborationProfile, WorkbenchError> {
        let state = self.writer()?;
        let path = state.store.directory.join("collaboration-profile.json");
        if !path.try_exists()? {
            return Ok(CollaborationProfile::default());
        }
        let profile: CollaborationProfile = serde_json::from_slice(&std::fs::read(path)?)?;
        profile.validate()?;
        Ok(profile)
    }

    /// Atomically replaces the name used in shared specifications. Names already given to hosts
    /// of joined specifications are not changed; the next share or join uses the new one.
    pub fn save_collaboration_profile(
        &self,
        profile: CollaborationProfile,
    ) -> Result<(), WorkbenchError> {
        profile.validate()?;
        let state = self.writer()?;
        state.save_personal_settings(
            "collaboration-profile.json",
            &serde_json::to_vec_pretty(&profile)?,
            SettingsArea::Collaboration,
        )
    }

    /// Reads saved choices. Invalid or unreadable data is reported rather than replaced with defaults.
    pub fn presentation_preferences(&self) -> Result<PresentationPreferences, WorkbenchError> {
        let state = self.writer()?;
        let path = state.store.directory.join("presentation.json");
        if !path.try_exists()? {
            return Ok(PresentationPreferences::default());
        }
        let preferences: PresentationPreferences = serde_json::from_slice(&std::fs::read(path)?)?;
        preferences.validate()?;
        Ok(preferences)
    }

    /// Atomically replaces the complete preference snapshot under the serialized storage owner.
    pub fn save_presentation_preferences(
        &self,
        preferences: PresentationPreferences,
    ) -> Result<(), WorkbenchError> {
        preferences.validate()?;
        let state = self.writer()?;
        state.save_personal_settings(
            "presentation.json",
            &serde_json::to_vec_pretty(&preferences)?,
            SettingsArea::Presentation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_edit_approval_survives_restart_and_other_settings_saves() {
        let root =
            std::env::temp_dir().join(format!("peer-edit-approval-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert!(!app.agent_edit_preferences().unwrap().automatically_apply);
        let approval = AgentEditPreferences {
            automatically_apply: true,
        };
        app.save_agent_edit_preferences(approval.clone()).unwrap();
        app.save_presentation_preferences(PresentationPreferences::default())
            .unwrap();
        app.save_inline_chat_defaults(InlineChatDefaults {
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
        })
        .unwrap();
        drop(app);
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.agent_edit_preferences().unwrap(), approval);
        app.save_agent_edit_preferences(AgentEditPreferences::default())
            .unwrap();
        assert!(!app.agent_edit_preferences().unwrap().automatically_apply);
        for invalid in [
            r#"{}"#,
            r#"{"automatically_apply":"true"}"#,
            r#"{"automatically_apply":true,"unknown":true}"#,
        ] {
            std::fs::write(root.join("agent-edits.json"), invalid).unwrap();
            assert!(app.agent_edit_preferences().is_err());
        }
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn collaboration_name_is_absent_until_saved_and_validated() {
        let root = std::env::temp_dir().join(format!("peer-profile-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.collaboration_profile().unwrap().display_name, None);
        for invalid in ["", "   ", &"x".repeat(129)] {
            assert!(
                app.save_collaboration_profile(CollaborationProfile {
                    display_name: Some(invalid.into()),
                })
                .is_err()
            );
        }
        let profile = CollaborationProfile {
            display_name: Some("Alex".into()),
        };
        app.save_collaboration_profile(profile.clone()).unwrap();
        drop(app);
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.collaboration_profile().unwrap(), profile);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn inline_chat_defaults_survive_restart_and_appearance_saves() {
        let root =
            std::env::temp_dir().join(format!("peer-chat-defaults-{}", uuid::Uuid::new_v4()));
        let defaults = InlineChatDefaults {
            model: crate::agent::ModelRef::codex("gpt-5.6-terra"),
            reasoning_effort: "high".into(),
        };
        {
            let app = Workbench::new(root.to_str().unwrap()).unwrap();
            assert_eq!(app.inline_chat_defaults().unwrap(), None);
            app.save_inline_chat_defaults(defaults.clone()).unwrap();
            app.save_presentation_preferences(PresentationPreferences::default())
                .unwrap();
        }
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.inline_chat_defaults().unwrap(), Some(defaults.clone()));
        assert!(
            app.save_inline_chat_defaults(InlineChatDefaults {
                model: crate::agent::ModelRef::codex(" "),
                ..defaults.clone()
            })
            .is_err()
        );
        assert!(
            app.save_inline_chat_defaults(InlineChatDefaults {
                reasoning_effort: String::new(),
                ..defaults.clone()
            })
            .is_err()
        );
        assert_eq!(app.inline_chat_defaults().unwrap(), Some(defaults));
        // A file saved before schema 12 names a bare Codex model.
        std::fs::write(
            root.join("inline-chat-defaults.json"),
            b"{\"model\":\"gpt-5.6-terra\",\"reasoning_effort\":\"high\"}",
        )
        .unwrap();
        assert_eq!(
            app.inline_chat_defaults().unwrap().unwrap().model,
            crate::agent::ModelRef::codex("gpt-5.6-terra")
        );
        std::fs::write(
            root.join("inline-chat-defaults.json"),
            b"{\"model\":\"model\"}",
        )
        .unwrap();
        assert!(app.inline_chat_defaults().is_err());
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn diagram_repair_selection_is_independent_and_rejects_invalid_saved_data() {
        let root =
            std::env::temp_dir().join(format!("peer-diagram-repair-{}", uuid::Uuid::new_v4()));
        let selection = InlineChatDefaults {
            model: crate::agent::ModelRef::codex("repair-model"),
            reasoning_effort: "high".into(),
        };
        {
            let app = Workbench::new(root.to_str().unwrap()).unwrap();
            assert_eq!(app.diagram_repair_defaults().unwrap(), None);
            app.save_diagram_repair_defaults(selection.clone()).unwrap();
            app.save_inline_chat_defaults(InlineChatDefaults {
                model: crate::agent::ModelRef::codex("chat-model"),
                reasoning_effort: "low".into(),
            })
            .unwrap();
            assert_eq!(
                app.diagram_repair_defaults().unwrap(),
                Some(selection.clone())
            );
        }
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.diagram_repair_defaults().unwrap(), Some(selection));
        std::fs::write(
            root.join("diagram-repair-defaults.json"),
            b"{\"model\":\"repair-model\"}",
        )
        .unwrap();
        assert!(app.diagram_repair_defaults().is_err());
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_preferences_gain_order_defaults_and_new_orders_survive_restart() {
        let root = std::env::temp_dir().join(format!("peer-order-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        std::fs::write(
            root.join("presentation.json"),
            br#"{"appearance":"dark","external_application_path":""}"#,
        )
        .unwrap();
        let mut preferences = app.presentation_preferences().unwrap();
        assert_eq!(preferences.project_sort, "manual");
        assert_eq!(preferences.specification_sort, "alphabetical_ascending");
        assert_eq!(preferences.inline_discussion_tab_layout, "arrows");
        assert!(!preferences.inline_chat_rail_docked);
        assert!(!preferences.inline_chat_rail_expanded);
        preferences.project_sort = "last_activity".into();
        preferences.specification_sort = "last_update".into();
        preferences.inline_discussion_tab_layout = "wrap".into();
        preferences.inline_chat_rail_docked = true;
        preferences.inline_chat_rail_expanded = true;
        preferences.manual_project_order = vec![
            uuid::Uuid::new_v4().to_string(),
            uuid::Uuid::new_v4().to_string(),
        ];
        app.save_presentation_preferences(preferences.clone())
            .unwrap();
        drop(app);
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.presentation_preferences().unwrap(), preferences);
        let mut invalid = preferences.clone();
        invalid
            .manual_project_order
            .push(invalid.manual_project_order[0].clone());
        assert!(app.save_presentation_preferences(invalid).is_err());
        let mut invalid = preferences.clone();
        invalid.specification_sort = "unknown".into();
        assert!(app.save_presentation_preferences(invalid).is_err());
        let mut invalid = preferences.clone();
        invalid.inline_discussion_tab_layout = "unknown".into();
        assert!(app.save_presentation_preferences(invalid).is_err());
        assert_eq!(app.presentation_preferences().unwrap(), preferences);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn inline_chat_disclosure_survives_restart_and_rejects_invalid_saved_data() {
        let root =
            std::env::temp_dir().join(format!("peer-chat-disclosure-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        let mut preferences = app.presentation_preferences().unwrap();
        preferences.inline_chat_rail_expanded = true;
        preferences.inline_chat_rail_docked = true;
        app.save_presentation_preferences(preferences).unwrap();
        drop(app);

        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        let mut preferences = app.presentation_preferences().unwrap();
        assert!(preferences.inline_chat_rail_expanded);
        preferences.inline_chat_rail_expanded = false;
        preferences.appearance = "dark".into();
        app.save_presentation_preferences(preferences.clone())
            .unwrap();
        drop(app);

        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        assert_eq!(app.presentation_preferences().unwrap(), preferences);
        let mut invalid = serde_json::to_value(&preferences).unwrap();
        invalid["inline_chat_rail_expanded"] = serde_json::json!("true");
        std::fs::write(
            root.join("presentation.json"),
            serde_json::to_vec(&invalid).unwrap(),
        )
        .unwrap();
        assert!(app.presentation_preferences().is_err());
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn preferences_are_isolated_durable_and_reject_invalid_data() {
        let a = crate::test_support::absolute;
        let root = std::env::temp_dir().join(format!("peer-preferences-{}", uuid::Uuid::new_v4()));
        let first = root.join("first");
        let second = root.join("second");
        let preferences = PresentationPreferences {
            appearance: "dark".into(),
            external_application_path: a("/Applications/TextEdit.app"),
            ..PresentationPreferences::default()
        };
        {
            let app = Workbench::new(first.to_str().unwrap()).unwrap();
            assert_eq!(
                app.presentation_preferences().unwrap(),
                PresentationPreferences::default()
            );
            app.save_presentation_preferences(preferences.clone())
                .unwrap();
        }
        let reopened = Workbench::new(first.to_str().unwrap()).unwrap();
        assert_eq!(reopened.presentation_preferences().unwrap(), preferences);
        let isolated = Workbench::new(second.to_str().unwrap()).unwrap();
        assert_eq!(
            isolated.presentation_preferences().unwrap(),
            PresentationPreferences::default()
        );
        let invalid = PresentationPreferences {
            appearance: "invalid".into(),
            ..preferences.clone()
        };
        assert!(reopened.save_presentation_preferences(invalid).is_err());
        assert_eq!(reopened.presentation_preferences().unwrap(), preferences);
        std::fs::write(first.join("presentation.json"), b"invalid").unwrap();
        assert!(reopened.presentation_preferences().is_err());
        drop(reopened);
        drop(isolated);
        std::fs::remove_dir_all(root).unwrap();
    }
}
