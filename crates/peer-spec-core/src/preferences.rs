//! Personal native presentation choices live beside the workbench database, owned by the core.
use crate::{Workbench, WorkbenchError};
use serde::{Deserialize, Serialize};

/// Model and effort used for initial defaults or an explicit discussion selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InlineChatDefaults {
    pub model: String,
    pub reasoning_effort: String,
}

impl InlineChatDefaults {
    pub(crate) fn validate(&self) -> Result<(), WorkbenchError> {
        if self.model.trim().is_empty() || self.reasoning_effort.trim().is_empty() {
            return Err(WorkbenchError::InvalidInput(
                "Inline chat defaults require a model and reasoning effort.".into(),
            ));
        }
        Ok(())
    }
}

/// Saved presentation choices; absence of the file selects the initial platform defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresentationPreferences {
    pub appearance: String,
    pub external_application_path: String,
    #[serde(default = "default_inline_discussion_tab_layout")]
    pub inline_discussion_tab_layout: String,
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
    /// Reads explicit chat defaults; a missing file means the provider supplies the initial choice.
    /// Invalid saved data is reported rather than silently replaced.
    pub fn inline_chat_defaults(&self) -> Result<Option<InlineChatDefaults>, WorkbenchError> {
        let state = self.state()?;
        let path = state.store.directory.join("inline-chat-defaults.json");
        if !path.try_exists()? {
            return Ok(None);
        }
        let defaults: InlineChatDefaults = serde_json::from_slice(&std::fs::read(path)?)?;
        defaults.validate()?;
        Ok(Some(defaults))
    }

    /// Atomically saves chat defaults independently of appearance and transient agent configuration.
    pub fn save_inline_chat_defaults(
        &self,
        defaults: InlineChatDefaults,
    ) -> Result<(), WorkbenchError> {
        defaults.validate()?;
        let state = self.state()?;
        crate::storage::write_personal_settings(
            &state.store.directory,
            "inline-chat-defaults.json",
            &serde_json::to_vec_pretty(&defaults)?,
            0o666,
        )
    }

    /// Reads saved choices. Invalid or unreadable data is reported rather than replaced with defaults.
    pub fn presentation_preferences(&self) -> Result<PresentationPreferences, WorkbenchError> {
        let state = self.state()?;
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
        let state = self.state()?;
        crate::storage::write_personal_settings(
            &state.store.directory,
            "presentation.json",
            &serde_json::to_vec_pretty(&preferences)?,
            0o666,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_chat_defaults_survive_restart_and_appearance_saves() {
        let root =
            std::env::temp_dir().join(format!("peer-chat-defaults-{}", uuid::Uuid::new_v4()));
        let defaults = InlineChatDefaults {
            model: "gpt-5.6-terra".into(),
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
                model: " ".into(),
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
        preferences.project_sort = "last_activity".into();
        preferences.specification_sort = "last_update".into();
        preferences.inline_discussion_tab_layout = "wrap".into();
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
    fn preferences_are_isolated_durable_and_reject_invalid_data() {
        let root = std::env::temp_dir().join(format!("peer-preferences-{}", uuid::Uuid::new_v4()));
        let first = root.join("first");
        let second = root.join("second");
        let preferences = PresentationPreferences {
            appearance: "dark".into(),
            external_application_path: "/Applications/TextEdit.app".into(),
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
