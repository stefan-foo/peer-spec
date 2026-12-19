//! Core-owned picker filtering, per-model toggle eligibility and default repair.
//! Provider discovery supplies the supported choices; preferences never start a provider.
use super::{InlineChatDefaults, MAX_SHOWN_CHOICES, ModelDefault};
use crate::agent::{AgentModel, ModelRef, ProviderKind};
use crate::{SettingsArea, Workbench, WorkbenchError};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[cfg(test)]
#[path = "model_visibility_tests.rs"]
mod tests;

/// Explicit reasoning visibility for one provider-qualified model. Unlisted models offer all
/// their supported levels; listed models always retain at least one level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ModelReasoningVisibility {
    pub model: ModelRef,
    pub shown_reasoning_efforts: Vec<String>,
}

/// Personal picker exceptions in `model-visibility.json`. New models are visible by default.
/// Hidden provider/model identities survive absence from the current catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ModelVisibility {
    pub hidden_models: Vec<ModelRef>,
    pub model_reasoning: Vec<ModelReasoningVisibility>,
}

/// One supported reasoning toggle, with eligibility decided by the core.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ReasoningVisibilityToggle {
    pub effort: String,
    pub shown: bool,
    pub can_toggle: bool,
}

/// A model row in Advanced, including hidden models and their supported levels.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ModelVisibilityRow {
    pub model: AgentModel,
    pub shown: bool,
    pub can_toggle: bool,
    pub reasoning: Vec<ReasoningVisibilityToggle>,
}

/// One provider's models in the Models table (SPEC-021 D4): how many the pickers show, how many it
/// lists, and whether hiding all of them is allowed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProviderModelGroup {
    pub provider: ProviderKind,
    pub shown: u32,
    pub total: u32,
    /// Hiding every model of the provider keeps another provider's model shown (or none of its
    /// models is shown); otherwise the core refuses it, as it refuses hiding the last model.
    pub can_hide_all: bool,
}

/// A consistent presentation snapshot: filtered picker models and Advanced's toggle rows.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ModelPickerState {
    pub models: Vec<AgentModel>,
    pub rows: Vec<ModelVisibilityRow>,
    /// The rows' providers, in the order their models are listed.
    pub groups: Vec<ProviderModelGroup>,
    /// No shown model is reported. Hidden choices stay hidden until the person shows one.
    pub unavailable: bool,
}

/// Earlier per-model preference format, which saved every shown model on the first hide.
#[derive(Deserialize)]
struct ShownVisibility {
    #[serde(deserialize_with = "crate::wire::required_option")]
    shown_models: Option<Vec<ModelRef>>,
    model_reasoning: Vec<ModelReasoningVisibility>,
}

/// Previous strict file shape. It is accepted only through this typed upgrade.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyVisibility {
    #[serde(deserialize_with = "crate::wire::required_option")]
    shown_models: Option<Vec<ModelRef>>,
    #[serde(deserialize_with = "crate::wire::required_option")]
    shown_reasoning_efforts: Option<Vec<String>>,
}

fn distinct<T: Eq + std::hash::Hash>(values: &[T]) -> bool {
    !values.is_empty()
        && values.len() <= MAX_SHOWN_CHOICES
        && values
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            == values.len()
}

impl ModelVisibility {
    /// Provider capabilities can change between launches. Keep saved restrictions intersected
    /// with the new catalog, retaining the first supported level if their intersection is empty.
    fn reconcile_supported(&mut self, models: &[AgentModel]) -> Result<bool, WorkbenchError> {
        let before = self.clone();
        for entry in &mut self.model_reasoning {
            if let Some(model) = models.iter().find(|model| model.is(&entry.model)) {
                entry
                    .shown_reasoning_efforts
                    .retain(|effort| model.reasoning_efforts.contains(effort));
                if entry.shown_reasoning_efforts.is_empty() {
                    entry.shown_reasoning_efforts.push(
                        model
                            .reasoning_efforts
                            .first()
                            .ok_or_else(|| {
                                WorkbenchError::InvalidInput(
                                    "A provider model has no reasoning levels.".into(),
                                )
                            })?
                            .clone(),
                    );
                }
            }
        }
        Ok(*self != before)
    }
    fn validate(&self) -> Result<(), WorkbenchError> {
        let valid_ref = |model: &ModelRef| !model.model_id.trim().is_empty();
        let mut hidden = HashSet::new();
        let mut restricted = HashSet::new();
        if !self
            .hidden_models
            .iter()
            .all(|model| valid_ref(model) && hidden.insert(model))
            || self.model_reasoning.iter().any(|entry| {
                !valid_ref(&entry.model)
                    || !distinct(&entry.shown_reasoning_efforts)
                    || entry
                        .shown_reasoning_efforts
                        .iter()
                        .any(|effort| effort.trim().is_empty())
                    || !restricted.insert(&entry.model)
            })
        {
            return Err(WorkbenchError::InvalidInput(
                "Show at least one model and one reasoning level per model, each listed once."
                    .into(),
            ));
        }
        Ok(())
    }

    fn hidden_ids(&self) -> HashSet<(ProviderKind, &str)> {
        self.hidden_models
            .iter()
            .map(|model| (model.provider, model.model_id.as_str()))
            .collect()
    }

    fn efforts(&self, model: &AgentModel) -> Vec<String> {
        let entry = self
            .model_reasoning
            .iter()
            .find(|entry| model.is(&entry.model));
        model
            .reasoning_efforts
            .iter()
            .filter(|effort| {
                entry.is_none_or(|entry| entry.shown_reasoning_efforts.contains(effort))
            })
            .cloned()
            .collect()
    }

    fn validate_supported(&self, models: &[AgentModel]) -> Result<(), WorkbenchError> {
        self.validate()?;
        let hidden = self.hidden_ids();
        let shown = |model: &AgentModel| !hidden.contains(&(model.provider, model.id.as_str()));
        if models.is_empty() {
            return Err(WorkbenchError::Unavailable(
                "Refresh models before changing visibility.".into(),
            ));
        }
        if !models.iter().any(shown)
            || models
                .iter()
                .any(|model| shown(model) && self.efforts(model).is_empty())
        {
            return Err(WorkbenchError::InvalidInput(
                "Keep at least one model shown and a supported reasoning level for every shown model.".into(),
            ));
        }
        for entry in &self.model_reasoning {
            if let Some(model) = models.iter().find(|model| model.is(&entry.model)) {
                if entry
                    .shown_reasoning_efforts
                    .iter()
                    .any(|effort| !model.reasoning_efforts.contains(effort))
                {
                    return Err(WorkbenchError::InvalidInput(
                        "Unknown reasoning level for this model.".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Edits just the named models. Other exceptions remain even while their provider is absent.
    fn set_models_shown(&mut self, targets: &[ModelRef], shown: bool) {
        if shown {
            let targets: HashSet<_> = targets.iter().collect();
            self.hidden_models.retain(|model| !targets.contains(model));
        } else {
            let hidden: HashSet<_> = self.hidden_models.iter().collect();
            let additions: Vec<_> = targets
                .iter()
                .filter(|model| !hidden.contains(*model))
                .cloned()
                .collect();
            self.hidden_models.extend(additions);
        }
    }

    fn picker_state(&self, models: &[AgentModel]) -> ModelPickerState {
        let hidden = self.hidden_ids();
        let shown = |model: &AgentModel| !hidden.contains(&(model.provider, model.id.as_str()));
        let narrowed: Vec<_> = models
            .iter()
            .filter(|model| shown(model))
            .filter_map(|model| {
                let efforts = self.efforts(model);
                let first = efforts.first()?;
                let mut model = model.clone();
                if !efforts.contains(&model.default_reasoning_effort) {
                    model.default_reasoning_effort = first.clone();
                }
                model.reasoning_efforts = efforts;
                Some(model)
            })
            .collect();
        let unavailable = narrowed.is_empty() && !models.is_empty();
        let rows = models
            .iter()
            .map(|model| {
                let shown = shown(model);
                let efforts = self.efforts(model);
                ModelVisibilityRow {
                    model: model.clone(),
                    shown,
                    can_toggle: !shown || narrowed.len() > 1,
                    reasoning: model
                        .reasoning_efforts
                        .iter()
                        .map(|effort| ReasoningVisibilityToggle {
                            effort: effort.clone(),
                            shown: efforts.contains(effort),
                            can_toggle: shown && (!efforts.contains(effort) || efforts.len() > 1),
                        })
                        .collect(),
                }
            })
            .collect();
        let mut groups: Vec<ProviderModelGroup> = Vec::new();
        for model in models {
            if groups.iter().all(|group| group.provider != model.provider) {
                let own = || models.iter().filter(|each| each.provider == model.provider);
                let shown = own().filter(|each| shown(each)).count();
                groups.push(ProviderModelGroup {
                    provider: model.provider,
                    shown: u32::try_from(shown).unwrap_or(u32::MAX),
                    total: u32::try_from(own().count()).unwrap_or(u32::MAX),
                    can_hide_all: shown == 0
                        || narrowed.iter().any(|each| each.provider != model.provider),
                });
            }
        }
        ModelPickerState {
            models: narrowed,
            rows,
            groups,
            unavailable,
        }
    }
}

impl ShownVisibility {
    fn upgrade(self, models: &[AgentModel]) -> Result<ModelVisibility, WorkbenchError> {
        let mut visibility = ModelVisibility {
            hidden_models: Vec::new(),
            model_reasoning: self.model_reasoning,
        };
        visibility.validate()?;
        if let Some(shown) = self.shown_models {
            if !distinct(&shown) || shown.iter().any(|model| model.model_id.trim().is_empty()) {
                return Err(WorkbenchError::InvalidInput(
                    "Invalid saved model visibility.".into(),
                ));
            }
            if models.is_empty() {
                return Err(WorkbenchError::Unavailable(
                    "Model visibility will update when a provider reports its models.".into(),
                ));
            }
            let shown: HashSet<_> = shown
                .iter()
                .map(|model| (model.provider, model.model_id.as_str()))
                .collect();
            visibility.hidden_models = models
                .iter()
                .filter(|model| !shown.contains(&(model.provider, model.id.as_str())))
                .map(|model| ModelRef {
                    provider: model.provider,
                    model_id: model.id.clone(),
                })
                .collect();
        }
        Ok(visibility)
    }
}

impl LegacyVisibility {
    fn upgrade(self, models: &[AgentModel]) -> Result<ModelVisibility, WorkbenchError> {
        let mut previous = ShownVisibility {
            shown_models: self.shown_models,
            model_reasoning: Vec::new(),
        };
        if let Some(global) = self.shown_reasoning_efforts {
            if !distinct(&global) || global.iter().any(|effort| effort.trim().is_empty()) {
                return Err(WorkbenchError::InvalidInput(
                    "Invalid legacy reasoning visibility.".into(),
                ));
            }
            if models.is_empty() {
                return Err(WorkbenchError::Unavailable(
                    "Refresh models to upgrade reasoning visibility.".into(),
                ));
            }
            for model in models {
                previous.model_reasoning.push(ModelReasoningVisibility {
                    model: ModelRef {
                        provider: model.provider,
                        model_id: model.id.clone(),
                    },
                    shown_reasoning_efforts: global.clone(),
                });
            }
            // Keep restrictions on unavailable saved models; intersect them when they return.
            for model in previous.shown_models.as_deref().unwrap_or_default() {
                if !models.iter().any(|candidate| candidate.is(model)) {
                    previous.model_reasoning.push(ModelReasoningVisibility {
                        model: model.clone(),
                        shown_reasoning_efforts: global.clone(),
                    });
                }
            }
        }
        previous.upgrade(models)
    }
}

impl Workbench {
    /// Reads strict preferences and atomically upgrades the global legacy list against the latest
    /// provider metadata. A legacy restricted file waits for discovery rather than inventing levels.
    pub fn model_visibility(&self) -> Result<ModelVisibility, WorkbenchError> {
        let models = self.discovered_models();
        let state = self.writer()?;
        read_visibility(&state, &models)
    }

    /// Picker and table state from the core's latest discovery; reads settings without starting it.
    pub fn model_picker_state(&self) -> Result<ModelPickerState, WorkbenchError> {
        let models = self.discovered_models();
        let state = self.writer()?;
        Ok(read_visibility(&state, &models)?.picker_state(&models))
    }

    /// The current picker choices without upgrading visibility or repairing saved defaults.
    /// Network reads use this path so opening a phone picker cannot change desktop settings.
    pub(crate) fn model_picker_state_read_only(&self) -> Result<ModelPickerState, WorkbenchError> {
        let state = self.writer()?;
        self.model_picker_state_read_only_in_writer(&state)
    }

    /// Rechecks the picker while the caller owns the writer through its submission commit.
    pub(crate) fn model_picker_state_read_only_in_writer(
        &self,
        state: &crate::WriterSection<'_>,
    ) -> Result<ModelPickerState, WorkbenchError> {
        let models = self.discovered_models();
        Ok(read_visibility_with_repair(state, &models, false)?.picker_state(&models))
    }

    /// Changes one table toggle and applies the same invariants and default repair as a full save.
    pub fn toggle_model_visibility(
        &self,
        model: ModelRef,
        effort: Option<String>,
        shown: bool,
    ) -> Result<(), WorkbenchError> {
        let models = self.discovered_models();
        let writer = self.writer()?;
        let mut visibility = read_visibility(&writer, &models)?;
        let state = visibility.picker_state(&models);
        let row = state
            .rows
            .iter()
            .find(|row| row.model.is(&model))
            .ok_or_else(|| {
                WorkbenchError::InvalidInput("Unknown model visibility toggle.".into())
            })?;
        if let Some(effort) = effort {
            let toggle = row
                .reasoning
                .iter()
                .find(|toggle| toggle.effort == effort)
                .ok_or_else(|| {
                    WorkbenchError::InvalidInput("Unknown reasoning visibility toggle.".into())
                })?;
            if !toggle.can_toggle && toggle.shown != shown {
                return Err(WorkbenchError::InvalidInput(
                    "Keep one supported reasoning level shown.".into(),
                ));
            }
            let efforts: Vec<_> = row
                .reasoning
                .iter()
                .filter(|toggle| {
                    if toggle.effort == effort {
                        shown
                    } else {
                        toggle.shown
                    }
                })
                .map(|toggle| toggle.effort.clone())
                .collect();
            visibility
                .model_reasoning
                .retain(|entry| entry.model != model);
            if efforts.len() != row.model.reasoning_efforts.len() {
                visibility.model_reasoning.push(ModelReasoningVisibility {
                    model,
                    shown_reasoning_efforts: efforts,
                });
            }
        } else {
            // A table edit changes only its target, rather than replacing the person's list with
            // the current discovery.
            visibility.set_models_shown(&[model], shown);
        }
        save_visibility(&writer, &visibility, &models)
    }

    /// Shows or hides every listed model of `provider` in one write (the Models table's group
    /// toggle), with the invariants and default repair of [`Self::toggle_model_visibility`].
    /// `InvalidInput` when the provider lists no models, or when hiding them would leave no model
    /// shown ([`ProviderModelGroup::can_hide_all`]).
    pub fn set_provider_models_shown(
        &self,
        provider: ProviderKind,
        shown: bool,
    ) -> Result<(), WorkbenchError> {
        let models = self.discovered_models();
        let writer = self.writer()?;
        let mut visibility = read_visibility(&writer, &models)?;
        let group = visibility
            .picker_state(&models)
            .groups
            .into_iter()
            .find(|group| group.provider == provider)
            .ok_or_else(|| {
                WorkbenchError::InvalidInput(format!(
                    "{} lists no models to show or hide.",
                    provider.display_name()
                ))
            })?;
        if !shown && !group.can_hide_all {
            return Err(WorkbenchError::InvalidInput(
                "Keep at least one model shown.".into(),
            ));
        }
        let targets: Vec<ModelRef> = models
            .iter()
            .filter(|model| model.provider == provider)
            .map(|model| ModelRef {
                provider,
                model_id: model.id.clone(),
            })
            .collect();
        visibility.set_models_shown(&targets, shown);
        save_visibility(&writer, &visibility, &models)
    }

    /// Validates supported choices, moves hidden explicit defaults, then publishes visibility.
    /// All files are owned by the serialized writer. Visibility is written last: a failed default
    /// write never publishes hidden choices; already completed writes remain explicit on retry.
    pub fn save_model_visibility(&self, visibility: ModelVisibility) -> Result<(), WorkbenchError> {
        let models = self.discovered_models();
        let state = self.writer()?;
        save_visibility(&state, &visibility, &models)
    }
}

fn read_visibility(
    state: &crate::WriterSection<'_>,
    models: &[AgentModel],
) -> Result<ModelVisibility, WorkbenchError> {
    read_visibility_with_repair(state, models, true)
}

fn read_visibility_with_repair(
    state: &crate::WriterSection<'_>,
    models: &[AgentModel],
    repair: bool,
) -> Result<ModelVisibility, WorkbenchError> {
    validate_model_levels(models)?;
    let path = state.store.directory.join("model-visibility.json");
    if !path.try_exists()? {
        let visibility = ModelVisibility::default();
        if repair {
            repair_defaults(state, &visibility, models)?;
        }
        return Ok(visibility);
    }
    let invalid = |error: serde_json::Error| {
        WorkbenchError::InvalidInput(format!("Invalid model-visibility.json: {error}"))
    };
    let bytes = std::fs::read(path)?;
    let stored: serde_json::Value = serde_json::from_slice(&bytes).map_err(invalid)?;
    // A present but malformed field must not fall through to an older, less restrictive format.
    let (mut visibility, upgrade) = if stored.get("hidden_models").is_some() {
        (
            serde_json::from_slice::<ModelVisibility>(&bytes).map_err(invalid)?,
            false,
        )
    } else if stored.get("model_reasoning").is_some() {
        (
            serde_json::from_slice::<ShownVisibility>(&bytes)
                .map_err(invalid)?
                .upgrade(models)?,
            true,
        )
    } else {
        (
            serde_json::from_slice::<LegacyVisibility>(&bytes)
                .map_err(invalid)?
                .upgrade(models)?,
            true,
        )
    };
    visibility.validate()?;
    let reconciled = visibility.reconcile_supported(models)?;
    // Metadata can arrive after an unrestricted upgrade or change without modifying a saved
    // restriction. Repair defaults independently of whether the visibility file needs a write.
    if repair {
        repair_defaults(state, &visibility, models)?;
    }
    if repair && (upgrade || reconciled) {
        state.save_personal_settings(
            "model-visibility.json",
            &serde_json::to_vec_pretty(&visibility)?,
            SettingsArea::Agent,
        )?;
    }
    Ok(visibility)
}

fn save_visibility(
    state: &crate::WriterSection<'_>,
    visibility: &ModelVisibility,
    models: &[AgentModel],
) -> Result<(), WorkbenchError> {
    validate_model_levels(models)?;
    visibility.validate_supported(models)?;
    repair_defaults(state, visibility, models)?;
    state.save_personal_settings(
        "model-visibility.json",
        &serde_json::to_vec_pretty(visibility)?,
        SettingsArea::Agent,
    )
}

/// Repairs only affected defaults when discovery supplies a shown choice. Repeating a snapshot
/// read writes nothing once those defaults are repaired; unavailable choices stay explicit.
fn repair_defaults(
    state: &crate::WriterSection<'_>,
    visibility: &ModelVisibility,
    models: &[AgentModel],
) -> Result<(), WorkbenchError> {
    // Default repair needs only the first visible choice and the handful of saved selections.
    // Building all picker rows here duplicates the catalog work of reading Settings.
    let hidden_models = visibility.hidden_ids();
    let fallback = models.iter().find_map(|model| {
        if hidden_models.contains(&(model.provider, model.id.as_str())) {
            return None;
        }
        Some(InlineChatDefaults {
            reasoning_effort: visibility.efforts(model).into_iter().next()?,
            model: ModelRef {
                provider: model.provider,
                model_id: model.id.clone(),
            },
        })
    });
    let Some(fallback) = fallback else {
        return Ok(());
    };
    let hidden = |selection: &InlineChatDefaults| {
        if selection.model.provider.unavailable_reason().is_some() {
            return false;
        }
        if hidden_models.contains(&(selection.model.provider, selection.model.model_id.as_str())) {
            return true;
        }
        if let Some(model) = models.iter().find(|model| model.is(&selection.model)) {
            return !visibility
                .efforts(model)
                .contains(&selection.reasoning_effort);
        }
        // Discovery absence alone keeps the saved choice. A saved level restriction still applies.
        visibility.model_reasoning.iter().any(|entry| {
            entry.model == selection.model
                && !entry
                    .shown_reasoning_efforts
                    .contains(&selection.reasoning_effort)
        })
    };
    // Read and validate every snapshot under the writer before replacing any file.
    let discussions = super::discussion_defaults_at(&state.store)?;
    let provider_default = crate::agent::saved_default_model(&state.store)?;
    let (mut refiner, upgrade_refiner) =
        crate::agent::refinement::load_stored(&state.store.directory)?;
    let (mut diagram, upgrade_diagram) = super::diagram_defaults_at(&state.store.directory)?;
    let move_refiner =
        matches!(&refiner.model, ModelDefault::Explicit { selection } if hidden(selection));
    let move_diagram =
        matches!(&diagram, ModelDefault::Explicit { selection } if hidden(selection));
    if move_refiner {
        refiner.model = ModelDefault::Explicit {
            selection: fallback.clone(),
        };
    }
    if move_diagram {
        diagram = ModelDefault::Explicit {
            selection: fallback.clone(),
        };
    }
    if provider_default.as_ref().is_some_and(hidden) {
        crate::agent::repair_default_model(&state.store, &fallback)?;
        state.publish_settings_changed(SettingsArea::Agent)?;
    }
    if discussions.as_ref().is_some_and(hidden) {
        state.save_personal_settings(
            "inline-chat-defaults.json",
            &serde_json::to_vec_pretty(&fallback)?,
            SettingsArea::InlineChatDefaults,
        )?;
    }
    if move_refiner || upgrade_refiner {
        state.save_personal_settings(
            "prompt-refinement.json",
            &crate::agent::refinement::settings_bytes(refiner)?,
            SettingsArea::PromptRefinement,
        )?;
    }
    if move_diagram || upgrade_diagram {
        state.save_personal_settings(
            "diagram-repair-defaults.json",
            &serde_json::to_vec_pretty(&diagram)?,
            SettingsArea::DiagramRepairDefaults,
        )?;
    }
    Ok(())
}

/// A reported model without levels cannot satisfy the visibility contract. Refuse its metadata
/// before filtering or upgrading preferences instead of silently dropping the model.
fn validate_model_levels(models: &[AgentModel]) -> Result<(), WorkbenchError> {
    if let Some(model) = models
        .iter()
        .find(|model| model.reasoning_efforts.is_empty())
    {
        return Err(WorkbenchError::Unavailable(format!(
            "Provider model {} reports no reasoning levels. Refresh models before changing visibility.",
            model.id
        )));
    }
    Ok(())
}
