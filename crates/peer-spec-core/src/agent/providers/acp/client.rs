//! Bounded ACP JSON-RPC over the shared process owner. Setup ignores history replay and refuses
//! unsolicited requests. Turn notifications are correlated by session; only prompt responses
//! complete a turn. Unknown request methods receive a JSON-RPC error. User-facing messages name
//! the provider of record; provider error details are never shown.
use crate::agent::{
    AgentModel, InputSupport, ProviderKind,
    extensions::{McpServer, McpTransport},
    unavailable,
};
use crate::json_process::JsonProcess;
use crate::{Cancellation, WorkbenchError};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::{RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

/// The `mcpServers` of `session/new` and `session/load`: each extension server as an ACP stdio
/// server (SPEC-031 §5), with bridge variables only for hosted sessions, and PeerSpec's own tools as an `http` server
/// with its bearer token (SPEC-035 D7); empty without either.
pub(in crate::agent) fn session_servers(servers: &[McpServer]) -> Value {
    Value::Array(
        servers
            .iter()
            .map(|server| match &server.transport {
                McpTransport::Stdio { command, args, host_url } => {
                    let mut env = Vec::new();
                    if let Some(url) = host_url {
                        env.push(json!({"name":"PEER_SPEC_TOOLS_URL","value":url}));
                        if let Some(token) = servers.iter().find_map(|s| match &s.transport { McpTransport::Http { token, .. } => Some(token), _ => None }) {
                            env.push(json!({"name":"PEER_SPEC_TOOLS_TOKEN","value":token}));
                        }
                    }
                    json!({"name":server.name,"command":command,"args":args,"env":env})
                }
                McpTransport::Http { url, token } => json!({"type":"http","name":server.name,
                    "url":url,"headers":[{"name":"Authorization","value":format!("Bearer {token}")}]}),
            })
            .collect(),
    )
}

/// The reasoning levels a provider prefers for one model identifier, most preferred first. An
/// empty preference keeps the agent's reported level.
pub(in crate::agent) type EffortPreference = fn(&str) -> &'static [&'static str];

/// One owned ACP child. Drop closes stdin and reaps its process tree with bounded waits.
pub(in crate::agent) struct Client {
    pub(super) process: JsonProcess<Value>,
    next_id: u64,
    provider: ProviderKind,
    /// Whether the agent takes image blocks in a prompt, as its `initialize` result said.
    images: InputSupport,
}

impl Client {
    /// Spawns the provider's launch `command` and requires ACP protocol version 1 with session
    /// loading before any session is opened.
    pub(in crate::agent) fn start(
        provider: ProviderKind,
        command: Command,
        directory: &Path,
        scratch: &Path,
        cancellation: &Cancellation,
    ) -> Result<(Self, Value), WorkbenchError> {
        let mut client = Self {
            process: JsonProcess::spawn(command, directory, scratch, provider.display_name())?,
            next_id: 0,
            provider,
            images: InputSupport::Unknown,
        };
        let initialized = client.request(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientInfo": {
                    "name": "Peer Spec",
                    "title": "PeerSpec",
                    "version": env!("CARGO_PKG_VERSION")
                },
                "clientCapabilities": {}
            }),
            cancellation,
        )?;
        if initialized["protocolVersion"] != 1
            || initialized["agentCapabilities"]["loadSession"] != true
        {
            return Err(unavailable(&format!(
                "{} did not advertise the required ACP session protocol.",
                provider.display_name()
            )));
        }
        client.images = prompt_images(&initialized);
        Ok((client, initialized))
    }

    /// Whether the agent takes image blocks in a prompt (`promptCapabilities.image` of its
    /// `initialize` result, which every client start reads before a session exists).
    pub(in crate::agent) fn images(&self) -> InputSupport {
        self.images
    }

    pub(in crate::agent) fn provider(&self) -> ProviderKind {
        self.provider
    }

    /// Whether this ACP process is alive and between requests. Any queued frame means the
    /// previous turn did not leave a clean boundary and the process must be replaced.
    pub(in crate::agent) fn usable(&mut self) -> bool {
        if !matches!(self.process.tree.child_mut().try_wait(), Ok(None)) {
            return false;
        }
        matches!(self.process.receiver.try_recv(), Err(TryRecvError::Empty))
    }

    /// Opens a session in `directory` with the extensions' `mcp_servers` (none for discovery).
    pub(in crate::agent) fn new_session(
        &mut self,
        directory: &Path,
        mcp_servers: &[McpServer],
        cancellation: &Cancellation,
    ) -> Result<Value, WorkbenchError> {
        let session = self.request(
            "session/new",
            json!({"cwd":directory,"mcpServers":session_servers(mcp_servers)}),
            cancellation,
        )?;
        required_text(self.provider, &session, "sessionId")?;
        Ok(session)
    }

    /// Writes one request and returns its id; the caller correlates the response.
    pub(in crate::agent) fn send(
        &mut self,
        method: &str,
        params: Value,
        cancellation: &Cancellation,
    ) -> Result<u64, WorkbenchError> {
        self.next_id += 1;
        self.process.send(
            &json!({"jsonrpc":"2.0","id":self.next_id,"method":method,"params":params}),
            cancellation,
        )?;
        Ok(self.next_id)
    }

    /// A setup request answered within 30 seconds; other frames meanwhile are refused.
    pub(in crate::agent) fn request(
        &mut self,
        method: &str,
        params: Value,
        cancellation: &Cancellation,
    ) -> Result<Value, WorkbenchError> {
        self.request_before(
            method,
            params,
            cancellation,
            Instant::now() + Duration::from_secs(30),
        )
    }

    fn request_before(
        &mut self,
        method: &str,
        params: Value,
        cancellation: &Cancellation,
        deadline: Instant,
    ) -> Result<Value, WorkbenchError> {
        cancellation.check()?;
        let name = self.provider.display_name();
        if Instant::now() >= deadline {
            return Err(unavailable(&format!(
                "{name}'s configuration read timed out."
            )));
        }
        let id = self.send(method, params, cancellation)?;
        loop {
            cancellation.check()?;
            if Instant::now() >= deadline {
                return Err(unavailable(&format!(
                    "{name} did not answer its setup request within 30 seconds."
                )));
            }
            match self
                .process
                .receiver
                .recv_timeout(Duration::from_millis(50))
            {
                Ok(Ok(frame)) if frame["id"] == id && frame.get("method").is_none() => {
                    if self.provider == ProviderKind::Antigravity
                        && method == "session/load"
                        && frame["error"]["code"].as_i64() == Some(-32002)
                    {
                        return Err(crate::agent::continuity::refused());
                    }
                    return response(self.provider, frame);
                }
                Ok(Ok(frame)) => self.reject_request(&frame)?,
                Ok(Err(reason)) => return Err(unavailable(&reason)),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(unavailable(&format!(
                        "{name} ended before answering its setup request."
                    )));
                }
            }
        }
    }

    /// Selects a setting and requires the agent to confirm it before any prompt can be sent.
    pub(in crate::agent) fn set_option(
        &mut self,
        session: &str,
        id: &str,
        value: &str,
        cancellation: &Cancellation,
    ) -> Result<Value, WorkbenchError> {
        let response = self.request(
            "session/set_config_option",
            json!({"sessionId":session,"configId":id,"value":value}),
            cancellation,
        )?;
        confirm_option(self.provider, &response, id, value)?;
        Ok(response)
    }

    /// Reads each model's effort selector in one disposable metadata session. ACP reports
    /// efforts only for the selected model; the entire catalog read has a shared 30-second bound.
    /// Selecting a model sends no prompt and does not alter any conversation's session.
    pub(in crate::agent) fn models(
        &mut self,
        session: &Value,
        preference: EffortPreference,
        cancellation: &Cancellation,
    ) -> Result<Vec<AgentModel>, WorkbenchError> {
        let session_id = required_text(self.provider, session, "sessionId")?;
        let options = model_options(self.provider, session)?;
        let mut models = Vec::with_capacity(options.len());
        let deadline = Instant::now() + Duration::from_secs(30);
        for (id, display_name) in options {
            let response = self.request_before(
                "session/set_config_option",
                json!({"sessionId":session_id,"configId":"model","value":id}),
                cancellation,
                deadline,
            )?;
            confirm_option(self.provider, &response, "model", &id)?;
            let (reasoning_efforts, default_reasoning_effort) =
                offered_efforts(self.provider, preference(&id), &response)?;
            models.push(AgentModel {
                provider: self.provider,
                id,
                display_name,
                description: format!("{}'s connected backend.", self.provider.display_name()),
                reasoning_efforts,
                default_reasoning_effort,
                image_input: self.images,
                resolved_id: None,
            });
        }
        Ok(models)
    }

    /// Unsupported client operations (filesystem writes and terminals included) never run.
    pub(super) fn reject_request(&mut self, frame: &Value) -> Result<(), WorkbenchError> {
        if frame.get("method").is_some()
            && let Some(id) = frame.get("id")
        {
            self.process.send(&json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"PeerSpec does not offer this client operation."}}), &Cancellation::new())?;
        }
        Ok(())
    }
}

/// Whether the agent takes images in a prompt. ACP defines every prompt capability as `false`
/// unless the agent says otherwise, so an `initialize` result without `promptCapabilities.image`
/// is `Unsupported`; a value that is not a boolean is `Unknown`.
fn prompt_images(initialized: &Value) -> InputSupport {
    match &initialized["agentCapabilities"]["promptCapabilities"]["image"] {
        Value::Bool(true) => InputSupport::Supported,
        Value::Bool(false) | Value::Null => InputSupport::Unsupported,
        _ => InputSupport::Unknown,
    }
}

/// ACP adds a no-override sentinel to every effort selector. Offer concrete levels when present,
/// choosing the first `preferred` level the model offers, else its reported concrete selection,
/// else its first advertised level.
fn offered_efforts(
    provider: ProviderKind,
    preferred: &[&str],
    configuration: &Value,
) -> Result<(Vec<String>, String), WorkbenchError> {
    let mut levels = efforts(provider, configuration)?;
    levels.retain(|level| level != "default");
    if levels.is_empty() {
        // Internal no-override value for models with no reasoning setting; interfaces hide it.
        return Ok((vec!["default".into()], "default".into()));
    }
    let current = configuration["configOptions"]
        .as_array()
        .and_then(|options| options.iter().find(|option| is_effort(provider, option)))
        .and_then(|option| option["currentValue"].as_str());
    let selected = preferred
        .iter()
        .copied()
        .find(|level| levels.iter().any(|value| value == level))
        .or_else(|| current.filter(|current| levels.iter().any(|level| level == current)))
        .unwrap_or(&levels[0])
        .to_owned();
    Ok((levels, selected))
}

/// ACP's `auth_required` error code: the agent needs its sign-in before it takes the request.
const AUTH_REQUIRED: i64 = -32000;

/// The setup failure of a request the agent refused with ACP's `auth_required` error; `None`
/// for any other response. Its details stay private, as for every refusal.
pub(super) fn sign_in_required(provider: ProviderKind, frame: &Value) -> Option<WorkbenchError> {
    let name = provider.display_name();
    (frame["error"]["code"].as_i64() == Some(AUTH_REQUIRED)).then(|| {
        crate::agent::turn_failure(
            crate::TurnFailureKind::ProviderSetup,
            &format!(
                "{name} asks you to sign in to its model backend. Sign in, then check {name} in Settings → Providers."
            ),
        )
    })
}

/// The result of a correlated response; an error response is refused without its details.
pub(super) fn response(provider: ProviderKind, frame: Value) -> Result<Value, WorkbenchError> {
    let name = provider.display_name();
    if frame.get("error").is_some() {
        if let Some(failure) = sign_in_required(provider, &frame) {
            return Err(failure);
        }
        // Provider errors may include source, credentials or arbitrary tool output.
        return Err(unavailable(&format!(
            "{name} refused the ACP request. Check its sign-in and the selected model in Settings → Providers."
        )));
    }
    frame
        .get("result")
        .cloned()
        .ok_or_else(|| unavailable(&format!("{name} sent a response without a result.")))
}

pub(in crate::agent) fn required_text<'a>(
    provider: ProviderKind,
    value: &'a Value,
    key: &str,
) -> Result<&'a str, WorkbenchError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|v| !v.trim().is_empty() && v.len() <= 256)
        .ok_or_else(|| {
            unavailable(&format!(
                "{} sent missing or invalid ACP metadata.",
                provider.display_name()
            ))
        })
}

/// The model `id` a session selected, with the reasoning levels its selection `response`
/// (`session/set_config_option`) offers, as a discovery lists it; the turn's own session reads
/// it instead of a separate discovery.
pub(in crate::agent) fn selected_model(
    client: &Client,
    id: &str,
    preference: EffortPreference,
    response: &Value,
) -> Result<AgentModel, WorkbenchError> {
    let (reasoning_efforts, default_reasoning_effort) =
        offered_efforts(client.provider, preference(id), response)?;
    Ok(AgentModel {
        provider: client.provider,
        id: id.to_owned(),
        display_name: id.to_owned(),
        description: format!("{}'s connected backend.", client.provider.display_name()),
        reasoning_efforts,
        default_reasoning_effort,
        image_input: client.images,
        resolved_id: None,
    })
}

/// Validated model IDs and names from connected backends. These become offered models only
/// after `Client::models` has read their individual effort selectors successfully.
pub(in crate::agent) fn model_options(
    provider: ProviderKind,
    session: &Value,
) -> Result<Vec<(String, String)>, WorkbenchError> {
    let name = provider.display_name();
    let config = session["configOptions"]
        .as_array()
        .ok_or_else(|| unavailable(&format!("{name} did not report its model configuration.")))?;
    let mut selectors = config.iter().filter(|option| option["id"] == "model");
    let model = selectors
        .next()
        .filter(|option| option["type"] == "select" && selectors.next().is_none())
        .ok_or_else(|| unavailable(&format!("{name} did not report a unique model selector.")))?;
    let values = select_values(provider, model, 4096)?;
    let mut models = Vec::with_capacity(values.len());
    for option in values {
        let id = required_text(provider, option, "value")?;
        if (provider == ProviderKind::OpenCode && !id.contains('/'))
            || models
                .iter()
                .any(|(value, _): &(String, String)| value == id)
        {
            return Err(unavailable(&format!(
                "{name} listed an invalid or duplicate model identifier."
            )));
        }
        models.push((id.into(), required_text(provider, option, "name")?.into()));
    }
    Ok(models)
}

/// ACP select options can be grouped. OpenCode's verified selector has a flat list.
fn select_values<'a>(
    provider: ProviderKind,
    selector: &'a Value,
    limit: usize,
) -> Result<Vec<&'a Value>, WorkbenchError> {
    let invalid = || {
        unavailable(&format!(
            "{} sent an invalid or oversized selector.",
            provider.display_name()
        ))
    };
    let entries = selector["options"]
        .as_array()
        .filter(|entries| entries.len() <= limit)
        .ok_or_else(invalid)?;
    let mut values = Vec::new();
    for entry in entries {
        if provider == ProviderKind::Antigravity && entry.get("options").is_some() {
            let group = entry["options"]
                .as_array()
                .filter(|group| !group.is_empty() && group.len() <= limit - values.len())
                .ok_or_else(invalid)?;
            if entry.get("value").is_some() {
                return Err(invalid());
            }
            values.extend(group);
        } else {
            if values.len() == limit {
                return Err(invalid());
            }
            values.push(entry);
        }
    }
    Ok(values)
}

/// Antigravity names the thinking selector by category and supplies its configId at runtime.
fn is_effort(provider: ProviderKind, option: &Value) -> bool {
    if provider == ProviderKind::Antigravity {
        option["category"] == "thought_level"
    } else {
        option["id"] == "effort"
    }
}

pub(super) fn effort_id(
    provider: ProviderKind,
    configuration: &Value,
) -> Result<&str, WorkbenchError> {
    let selector = configuration["configOptions"]
        .as_array()
        .and_then(|options| options.iter().find(|option| is_effort(provider, option)))
        .ok_or_else(|| {
            unavailable(&format!(
                "{} did not report a reasoning selector.",
                provider.display_name()
            ))
        })?;
    required_text(provider, selector, "id")
}

fn confirm_option(
    provider: ProviderKind,
    response: &Value,
    id: &str,
    value: &str,
) -> Result<(), WorkbenchError> {
    if !response["configOptions"].as_array().is_some_and(|options| {
        let mut matches = options.iter().filter(|option| option["id"] == id);
        matches
            .next()
            .is_some_and(|option| option["currentValue"] == value)
            && matches.next().is_none()
    }) {
        return Err(unavailable(&format!(
            "{} did not confirm the requested agent, model or reasoning level. No prompt was sent.",
            provider.display_name()
        )));
    }
    Ok(())
}

/// An absent effort selector means the model offers no override. A present but malformed
/// selector is an error, never a reason to silently use Default. Default means no variant override.
pub(super) fn efforts(
    provider: ProviderKind,
    configuration: &Value,
) -> Result<Vec<String>, WorkbenchError> {
    let name = provider.display_name();
    let options = configuration["configOptions"]
        .as_array()
        .ok_or_else(|| unavailable(&format!("{name} did not report its model configuration.")))?;
    let selectors: Vec<_> = options
        .iter()
        .filter(|option| is_effort(provider, option))
        .collect();
    let Some(selector) = selectors.first() else {
        return Ok(vec!["default".into()]);
    };
    let id = required_text(provider, selector, "id")?;
    if selectors.len() != 1 || selector["type"] != "select" || matches!(id, "model" | "mode") {
        return Err(unavailable(&format!(
            "{name} sent an invalid reasoning selector."
        )));
    }
    let values = select_values(provider, selector, 64)?;
    if values.is_empty() {
        return Err(unavailable(&format!(
            "{name} sent invalid reasoning levels."
        )));
    }
    let mut efforts = Vec::new();
    for option in values {
        let value = required_text(provider, option, "value")?;
        if value.len() > 64 || efforts.iter().any(|effort| effort == value) {
            return Err(unavailable(&format!(
                "{name} listed invalid or duplicate reasoning levels."
            )));
        }
        efforts.push(value.into());
    }
    let current = required_text(provider, selector, "currentValue")?;
    if !efforts.iter().any(|effort| effort == current)
        || (provider != ProviderKind::Antigravity
            && !efforts.iter().any(|effort| effort == "default"))
    {
        return Err(unavailable(&format!(
            "{name} sent an invalid default reasoning level."
        )));
    }
    Ok(efforts)
}
