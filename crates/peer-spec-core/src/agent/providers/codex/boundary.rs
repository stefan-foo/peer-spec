//! The Codex continuity boundary: what a `thread/start` or `thread/resume` requested and what the
//! provider reported, recorded when a context binds its thread and compared on every resume.
//! Neutral continuity (`agent::continuity`) stores it opaquely with the context's provider.
use super::policy;
use crate::WorkbenchError;
use crate::agent::{
    AgentConfiguration,
    capture::Capture,
    continuity::{instructions, refused},
    policy::ContainmentPolicy,
    unavailable,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

/// Only per-action capture and scratch locators vary; all policy roles, instructions and identities remain fixed.
///
/// Records written before SPEC-008 T1.23 also hold digests of the provider-reported instruction
/// files. They were never compared and are no longer read or written (A-10, F-07); serde ignores
/// them in old records.
#[derive(Serialize, Deserialize, PartialEq)]
pub(in crate::agent) struct Boundary {
    requested: Value,
    #[serde(default)]
    pub input_version: u32,
    effective: Value,
    instruction_sources: Vec<String>,
}
/// The requested boundary of a thread under `policy`: its configuration, repository, stable
/// overrides and developer instructions. A context resumes only while these are unchanged.
pub(in crate::agent) fn requested(
    configuration: &AgentConfiguration,
    capture: &Capture,
    overrides: &[(String, String)],
    policy: &ContainmentPolicy,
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
        policy,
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
        "overrides":stable,"developerInstructions":instructions(policy)}),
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
        policy: &ContainmentPolicy,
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
            policy,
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
            instruction_sources: sources,
        })
    }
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
