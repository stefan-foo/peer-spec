//! The models an OpenCode 2.x server offers (`GET /api/model`): the enabled models of the
//! backends OpenCode is connected to, read without a model request.
//!
//! A model is offered as `<providerID>/<id>` (the form OpenCode 1.x used over ACP, so a saved
//! choice keeps its meaning). Its reasoning levels are its `variants`; a model without variants
//! offers the no-override level `default`. Its image input follows `capabilities.input`.
use super::Server;
use crate::agent::{AgentModel, InputSupport, ProviderKind, unavailable};
use crate::{Cancellation, WorkbenchError};
use serde_json::Value;
use std::time::{Duration, Instant};

/// One offered model with its context window, which usage readings are measured against.
#[derive(Clone, Debug)]
pub(in crate::agent) struct CatalogModel {
    pub model: AgentModel,
    pub context_window: Option<u64>,
    /// OpenCode's backend and model identifiers, as a session's model reference names them.
    pub provider_id: String,
    pub model_id: String,
}

/// Reads a fresh snapshot. A cold server can offer built-in models before connected backends
/// activate. Discovery waits for the first plugin inventory like OpenCode's one-shot client;
/// a turn waits for its specific model. Polling ends five seconds after the first catalog read.
/// Later plugin updates can still change the catalog. A warm discovery reads just the models.
pub(in crate::agent) fn models(
    server: &Server,
    selected: Option<&str>,
    cancellation: &Cancellation,
) -> Result<Vec<CatalogModel>, WorkbenchError> {
    const WINDOW: Duration = Duration::from_secs(5);
    const POLL: Duration = Duration::from_millis(100);
    const HINT_TIMEOUT: Duration = Duration::from_millis(500);
    let now = Instant::now();
    let cold_until = *server.catalog_started.get_or_init(|| now) + WINDOW;
    let deadline = now + WINDOW;
    // Leave time for the authoritative catalog even if the optional plugin inventory stays empty.
    let hint_until = cold_until - Duration::from_secs(1);
    if selected.is_none() {
        loop {
            cancellation.check()?;
            let remaining = hint_until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let hint = server.http().get_with_timeout(
                "/api/plugin",
                "its plugin inventory",
                remaining.min(HINT_TIMEOUT),
            );
            if !hint.is_ok_and(|inventory| inventory["data"].as_array().is_some_and(Vec::is_empty))
            {
                break;
            }
            std::thread::sleep(POLL.min(hint_until.saturating_duration_since(Instant::now())));
        }
    }
    loop {
        cancellation.check()?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(unavailable(
                "OpenCode did not return its model list in time.",
            ));
        }
        let listing = server
            .http()
            .get_with_timeout("/api/model", "its model list", remaining);
        cancellation.check()?;
        let models = parse(&listing?)?;
        let ready = match selected {
            Some(id) => models.iter().any(|entry| entry.model.id == id),
            None => !models.is_empty(),
        };
        let remaining = cold_until.saturating_duration_since(Instant::now());
        if ready || remaining <= POLL {
            return Ok(models);
        }
        std::thread::sleep(POLL);
    }
}

/// A friendly name still identifies the connection used. Some servers supply that prefix already.
fn model_label(provider: &str, model: &str, name: Option<&str>) -> String {
    let label = name
        .filter(|name| name.len() <= 256)
        .map(str::trim)
        .map(|name| match name.split_once('/') {
            Some((prefix, label)) if prefix.eq_ignore_ascii_case(provider) => label,
            _ => name,
        })
        .filter(|name| !name.is_empty())
        .unwrap_or(model);
    format!("{provider}/{label}")
}

fn parse(listing: &Value) -> Result<Vec<CatalogModel>, WorkbenchError> {
    let invalid = || unavailable("OpenCode sent an invalid model list.");
    let entries = listing["data"].as_array().ok_or_else(invalid)?;
    if entries.len() > 4096 {
        return Err(unavailable("OpenCode listed more than 4096 models."));
    }
    let mut models: Vec<CatalogModel> = Vec::new();
    for entry in entries {
        if entry["enabled"] != true {
            continue;
        }
        let text = |key: &str| {
            entry[key]
                .as_str()
                .filter(|text| !text.trim().is_empty() && text.len() <= 256)
                .ok_or_else(invalid)
        };
        // The backend has no `/`, so the first `/` of an offered id separates the two again.
        let provider_id = text("providerID")?;
        if provider_id.contains('/') {
            return Err(invalid());
        }
        let model_id = text("id")?;
        let id = format!("{provider_id}/{model_id}");
        if models.iter().any(|known| known.model.id == id) {
            return Err(unavailable("OpenCode listed a duplicate model."));
        }
        let mut efforts = Vec::new();
        for variant in entry["variants"].as_array().ok_or_else(invalid)? {
            let level = variant["id"]
                .as_str()
                .filter(|level| !level.is_empty() && level.len() <= 64)
                .ok_or_else(invalid)?;
            if efforts.iter().any(|known| known == level) {
                return Err(unavailable("OpenCode listed a duplicate reasoning level."));
            }
            efforts.push(level.to_owned());
        }
        if efforts.len() > 64 {
            return Err(invalid());
        }
        let default = default_effort(&id, &efforts);
        if efforts.is_empty() {
            efforts.push("default".into());
        }
        let images = match entry["capabilities"]["input"].as_array() {
            Some(inputs) if inputs.iter().any(|input| input == "image") => InputSupport::Supported,
            Some(_) => InputSupport::Unsupported,
            None => InputSupport::Unknown,
        };
        models.push(CatalogModel {
            model: AgentModel {
                provider: ProviderKind::OpenCode,
                display_name: model_label(provider_id, model_id, entry["name"].as_str()),
                id,
                description: "OpenCode's connected backend.".into(),
                reasoning_efforts: efforts,
                default_reasoning_effort: default,
                image_input: images,
                resolved_id: None,
            },
            context_window: entry["limit"]["context"]
                .as_u64()
                .filter(|window| *window > 0),
            provider_id: provider_id.to_owned(),
            model_id: model_id.to_owned(),
        });
    }
    Ok(models)
}

/// The backend's preferred level when the model offers it (as over ACP), else Medium, else High,
/// else the first; `default` for a model without levels.
fn default_effort(model: &str, efforts: &[String]) -> String {
    super::super::preferred_efforts(model)
        .iter()
        .chain(&["medium", "high"])
        .find(|level| efforts.iter().any(|effort| effort == *level))
        .map(|level| (*level).to_owned())
        .or_else(|| efforts.first().cloned())
        .unwrap_or_else(|| "default".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(provider: &str, id: &str, variants: &[&str]) -> Value {
        json!({"id":id,"providerID":provider,"name":format!("{id} name"),"enabled":true,
            "capabilities":{"tools":true,"input":["text","image"],"output":["text"]},
            "variants":variants.iter().map(|v| json!({"id":v})).collect::<Vec<_>>(),
            "limit":{"context":262144,"output":65536},"cost":[],"status":"active","time":{"released":0}})
    }

    #[test]
    fn models_are_provider_slash_id_with_their_variants_as_levels() {
        let mut disabled = entry("other", "off", &[]);
        disabled["enabled"] = json!(false);
        let mut text_only = entry("opencode", "plain", &[]);
        text_only["capabilities"]["input"] = json!(["text"]);
        let listing = json!({"data":[entry("anthropic","claude-x",&["low","medium","high"]), entry("opencode","free",&["none","low","high","max"]), text_only, disabled]});
        let models = parse(&listing).unwrap();
        assert_eq!(models.len(), 3);
        assert_eq!(models[0].model.id, "anthropic/claude-x");
        assert_eq!(models[0].model.reasoning_efforts, ["low", "medium", "high"]);
        // Anthropic prefers High, as over ACP.
        assert_eq!(models[0].model.default_reasoning_effort, "high");
        assert_eq!(models[0].context_window, Some(262144));
        assert_eq!(models[0].model.image_input, InputSupport::Supported);
        assert_eq!(
            (models[0].provider_id.as_str(), models[0].model_id.as_str()),
            ("anthropic", "claude-x")
        );
        assert_eq!(models[1].model.default_reasoning_effort, "high");
        assert_eq!(models[2].model.reasoning_efforts, ["default"]);
        assert_eq!(models[2].model.default_reasoning_effort, "default");
        assert_eq!(models[2].model.image_input, InputSupport::Unsupported);
    }

    #[test]
    fn model_labels_identify_the_backend_once_and_keep_the_opaque_id() {
        let models = parse(&json!({"data": [
            {"enabled":true,"providerID":"google","id":"flash","name":"Gemini Flash","variants":[]},
            {"enabled":true,"providerID":"opencode","id":"flash","name":"Gemini Flash","variants":[]},
            {"enabled":true,"providerID":"google","id":"pro","name":"Google/Gemini Pro","variants":[]},
            {"enabled":true,"providerID":"gateway","id":"google/pro","variants":[]}
        ]})).unwrap();
        let labels: Vec<_> = models
            .iter()
            .map(|entry| (entry.model.id.as_str(), entry.model.display_name.as_str()))
            .collect();
        assert_eq!(
            labels,
            [
                ("google/flash", "google/Gemini Flash"),
                ("opencode/flash", "opencode/Gemini Flash"),
                ("google/pro", "google/Gemini Pro"),
                ("gateway/google/pro", "gateway/google/pro")
            ]
        );
    }

    #[test]
    fn malformed_lists_are_refused_not_shortened() {
        for listing in [
            json!({}),
            json!({"data":[entry("a","m",&["low","low"])]}),
            json!({"data":[entry("a","m",&[]), entry("a","m",&[])]}),
            json!({"data":[entry("a/b","m",&[])]}),
            json!({"data":[entry("a","",&[])]}),
        ] {
            assert!(parse(&listing).is_err(), "{listing}");
        }
    }
}
