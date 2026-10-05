//! The Codex continuity boundary: what a `thread/start` or `thread/resume` requested and what the
//! provider reported, recorded when a context binds its thread and compared on every resume.
//! Neutral continuity (`agent::continuity`) stores it opaquely with the context's provider.
use super::policy;
use crate::WorkbenchError;
use crate::agent::{
    AgentConfiguration,
    capture::Capture,
    continuity::{INSTRUCTIONS, refused},
    unavailable,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

/// Only per-action capture and scratch locators vary; all policy roles, instructions and identities remain fixed.
#[derive(Serialize, Deserialize, PartialEq)]
pub(in crate::agent) struct Boundary {
    requested: Value,
    #[serde(default)]
    pub input_version: u32,
    effective: Value,
    instruction_sources: Vec<String>,
    instructions: BTreeMap<String, String>,
}
pub(in crate::agent) fn requested(
    configuration: &AgentConfiguration,
    capture: &Capture,
    overrides: &[(String, String)],
) -> Result<Value, WorkbenchError> {
    // Construct policy with symbolic per-action locations rather than rewriting arbitrary strings.
    let mut stable = overrides.to_vec();
    stable.retain(|(key, _)| key != "permissions");
    let normalized = policy::run_overrides(
        Vec::new(),
        Path::new("/peer-capture"),
        &capture.repository.root,
        Path::new("/peer-scratch"),
        configuration,
    )?;
    stable.extend(
        normalized
            .into_iter()
            .filter(|(key, _)| key == "permissions"),
    );
    stable.sort();
    // Debug output is not part of the provider permission or conversation boundary.
    let mut configuration = serde_json::to_value(configuration)?;
    configuration
        .as_object_mut()
        .ok_or_else(refused)?
        .remove("debug_diagnostics");
    Ok(
        json!({"version":1,"configuration":configuration,"repository":capture.repository,
        "overrides":stable,"developerInstructions":INSTRUCTIONS}),
    )
}

impl Boundary {
    pub fn effective_boundary(&self) -> &Value {
        &self.effective
    }

    pub fn verify_requested(&self, requested: &Value) -> Result<(), WorkbenchError> {
        if security_request(&self.requested)? != security_request(requested)? {
            return Err(unavailable(
                "The repository or agent permission settings changed. Start a new agent context explicitly.",
            ));
        }
        Ok(())
    }

    pub fn from_response(
        requested: Value,
        response: &Value,
        configuration: &AgentConfiguration,
        capture: &Capture,
    ) -> Result<Self, WorkbenchError> {
        policy::verify_thread(
            response,
            configuration,
            &capture.repository.working_directory,
        )?;
        let runtime_workspace_roots = policy::runtime_workspace_roots(
            &capture.repository.root,
            &capture.directory,
            configuration,
        )?;
        let thread = &response["thread"];
        if thread["id"].as_str().is_none_or(str::is_empty)
            || thread["ephemeral"] != false
            || thread["cwd"] != json!(capture.repository.working_directory)
            || response["runtimeWorkspaceRoots"] != json!(runtime_workspace_roots)
            || thread["environments"][0]["cwd"] != json!(capture.repository.working_directory)
            || thread["environments"][0]["runtimeWorkspaceRoots"] != json!(runtime_workspace_roots)
            || thread["environments"][0]["environmentId"]
                .as_str()
                .is_none_or(str::is_empty)
            || response["modelProvider"].as_str().is_none_or(str::is_empty)
            || !response["activePermissionProfile"]["extends"].is_null()
        {
            return Err(refused());
        }
        let sources: Vec<String> = serde_json::from_value(response["instructionSources"].clone())?;
        if sources.len() > 128 {
            return Err(refused());
        }
        Ok(Self {
            requested,
            input_version: 1,
            effective: json!({"modelProvider":response["modelProvider"],"permissionProfile":response["activePermissionProfile"],
                "approvalsReviewer":response["approvalsReviewer"],"environmentId":thread["environments"][0]["environmentId"]}),
            instructions: instruction_digests(sources.iter().map(String::as_str))?,
            instruction_sources: sources,
        })
    }
}

/// Hash only provider-reported instruction sources; discovery/merging and precedence remain provider-owned.
fn instruction_digests<'a>(
    paths: impl Iterator<Item = &'a str>,
) -> Result<BTreeMap<String, String>, WorkbenchError> {
    let mut result = BTreeMap::new();
    for path in paths {
        if result.len() >= 128 || !Path::new(path).is_absolute() {
            return Err(refused());
        }
        // A replaced instruction source must not block setup by becoming a FIFO or device.
        use crate::platform::{self, OpenGuard};
        let file = platform::open_guarded(
            std::fs::OpenOptions::new().read(true),
            Path::new(path),
            OpenGuard::NonBlocking,
        )?;
        if !file.metadata()?.is_file() || result.contains_key(path) {
            return Err(refused());
        }
        use std::io::Read;
        let mut bytes = Vec::new();
        file.take(2 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > 2 * 1024 * 1024 {
            return Err(refused());
        }
        result.insert(path.to_owned(), crate::files::digest(&bytes));
    }
    Ok(result)
}

/// Old records retain full settings. Compare only the stable security boundary on resume.
fn security_request(value: &Value) -> Result<Value, WorkbenchError> {
    let mut value = value.clone();
    let object = value.as_object_mut().ok_or_else(refused)?;
    object.remove("effectiveSettingsDigest");
    let config = object
        .get_mut("configuration")
        .and_then(Value::as_object_mut)
        .ok_or_else(refused)?;
    for key in [
        "model",
        "reasoning_effort",
        "executable_path",
        "debug_diagnostics",
    ] {
        config.remove(key);
    }
    let overrides = object
        .get_mut("overrides")
        .and_then(Value::as_array_mut)
        .ok_or_else(refused)?;
    overrides.retain(|entry| entry[0] != "model_reasoning_effort");
    Ok(value)
}
