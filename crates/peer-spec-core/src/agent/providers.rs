//! The provider seam (REQ-062.3, D22, design §5.6).
//!
//! Providers are a closed [`ProviderKind`] enum, not a trait: Codex, plus a test-only fake that
//! proves the rest of `agent` is provider-neutral (SCN-235, SCN-252). Every place that needs
//! provider-specific behavior matches on the kind; everything Codex speaks (its JSON-RPC
//! protocol, process, discovery and policy translation) lives in [`codex`]. Runs, answers,
//! questions, steering, proposals, editing jobs and worker-context maintenance use the neutral
//! types of `agent`, so a second provider adds a variant and its module, not new interfaces.
//!
//! A model choice is a [`ModelRef`]: the provider and its model identifier. Before schema 12
//! models were bare Codex model strings; [`legacy_model`] reads those stored values explicitly.
pub(super) mod codex;
#[cfg(test)]
pub(super) mod fake;

use super::AgentModel;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A registered agent provider. Its wire and persisted form is the variant name (`"Codex"`); its
/// [`id`](Self::id) is the lowercase prefix of a provider message's stored author.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ProviderKind {
    Codex,
    /// A scripted in-process provider for core tests (SCN-235, SCN-252). It cannot compact
    /// context. Never part of a release build.
    #[cfg(test)]
    Fake,
}

/// Whether a provider can perform one worker-context maintenance action (REQ-062.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum Capability {
    /// The provider performs it and confirms it with a correlated success; an uncertain outcome
    /// blocks the request that needed it.
    Available,
    /// The provider cannot perform it; the action is refused before any provider starts.
    Unavailable,
}

impl ProviderKind {
    /// Every registered provider, in selector order.
    pub fn all() -> &'static [Self] {
        &[
            Self::Codex,
            #[cfg(test)]
            Self::Fake,
        ]
    }

    /// The stable identifier used in stored message authors (`codex:<model>`).
    pub fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            #[cfg(test)]
            Self::Fake => "fake",
        }
    }

    /// The registered provider with stored identifier `id`, if any.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::all().iter().copied().find(|kind| kind.id() == id)
    }

    /// The name shown to people.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            #[cfg(test)]
            Self::Fake => "Fake provider",
        }
    }

    /// Compact before next request (worker-context maintenance). Fresh context needs no provider
    /// action and is always available.
    pub fn compact_context(self) -> Capability {
        match self {
            Self::Codex => Capability::Available,
            #[cfg(test)]
            Self::Fake => Capability::Unavailable,
        }
    }
}

/// The models of providers that list them without discovery, for the shared selector. Codex
/// models come from its discovery (`codex::policy::discover`); release builds list none here.
pub(super) fn listed_models() -> Vec<AgentModel> {
    ProviderKind::all()
        .iter()
        .flat_map(|kind| match kind {
            ProviderKind::Codex => Vec::new(),
            #[cfg(test)]
            ProviderKind::Fake => fake::models(),
        })
        .collect()
}

/// One model of one provider: what a choice, a configuration, a run and a worker override name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ModelRef {
    pub provider: ProviderKind,
    pub model_id: String,
}

impl ModelRef {
    /// A Codex model.
    pub fn codex(model_id: impl Into<String>) -> Self {
        Self {
            provider: ProviderKind::Codex,
            model_id: model_id.into(),
        }
    }

    /// The stored author of a message this model produced (`<provider>:<model>`).
    pub(crate) fn author(&self) -> String {
        format!("{}:{}", self.provider.id(), self.model_id)
    }
}

/// Reads a model stored before schema 12 at `pointer` of `value`: a bare string there was a Codex
/// model identifier, because Codex was the only provider, and becomes its [`ModelRef`]. A value in
/// the current form, or `null`, is left unchanged; anything else fails the read that follows.
///
/// Used where stored records cannot be rewritten by the schema 12 upgrade: immutable admissions
/// (their digest covers the stored text) and personal JSON files beside the database.
pub(crate) fn legacy_model(value: &mut Value, pointer: &str) {
    if let Some(slot) = value.pointer_mut(pointer)
        && let Some(model) = slot.as_str()
    {
        *slot = serde_json::json!({"provider": "Codex", "model_id": model});
    }
}

/// Schema 11 → 12: every mutable stored record that named a bare model string names its Codex
/// [`ModelRef`] instead, so later reads need no legacy path: run snapshots (requested and
/// effective model), the legacy settings row, the Single worker's recorded configuration and its
/// override in the editing options, and the composer choice of discussions and drafts. Records
/// that cannot be rewritten are read with [`legacy_model`].
///
/// The worker configuration is compared as text to decide whether the worker context rotates
/// (`scheduling::context`); `json_set` keeps the member order of serde's output, so an unchanged
/// configuration still matches.
pub(super) fn upgrade_to_12(
    connection: &rusqlite::Connection,
) -> Result<(), crate::WorkbenchError> {
    for (table, column, path) in [
        ("agent_runs", "snapshot", "$.requested_model"),
        ("agent_runs", "snapshot", "$.effective_model"),
        ("agent_settings", "configuration", "$.model"),
        ("editing_specs", "worker_configuration", "$.model"),
        ("editing_defaults", "options", "$.worker_model"),
        ("editing_specs", "options", "$.worker_model"),
        ("conversations", "composer_preferences", "$.model.model"),
        ("drafts", "composer_preferences", "$.model.model"),
    ] {
        connection.execute(
            &format!(
                "UPDATE {table} SET {column}=json_set({column},'{path}',json_object('provider','Codex','model_id',json_extract({column},'{path}'))) WHERE json_type({column},'{path}')='text'"
            ),
            [],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn provider_ids_round_trip_and_unknown_ids_are_refused() {
        for kind in ProviderKind::all() {
            assert_eq!(ProviderKind::from_id(kind.id()), Some(*kind));
        }
        assert_eq!(ProviderKind::from_id("other"), None);
        assert_eq!(ProviderKind::from_id("Codex"), None);
    }

    #[test]
    fn model_refs_have_one_wire_form_and_legacy_strings_are_codex() {
        let model = ModelRef::codex("gpt-5.1-codex");
        assert_eq!(
            serde_json::to_value(&model).unwrap(),
            json!({"provider": "Codex", "model_id": "gpt-5.1-codex"})
        );
        assert!(serde_json::from_value::<ModelRef>(json!("gpt-5.1-codex")).is_err());
        let mut stored = json!({"configuration": {"model": "gpt-5.1-codex"}, "other": null});
        legacy_model(&mut stored, "/configuration/model");
        legacy_model(&mut stored, "/other");
        legacy_model(&mut stored, "/missing");
        assert_eq!(stored["configuration"]["model"], json!(model));
        assert_eq!(stored["other"], Value::Null);
        assert_eq!(model.author(), "codex:gpt-5.1-codex");
    }
}
