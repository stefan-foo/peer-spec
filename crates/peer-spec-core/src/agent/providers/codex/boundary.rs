//! The Codex continuity boundary: what a `thread/start` or `thread/resume` requested and what the
//! provider reported, recorded when a context binds its thread and compared on every resume.
//! Neutral continuity (`agent::continuity`) stores it opaquely with the context's provider.
use super::policy;
use crate::WorkbenchError;
use crate::agent::{
    AgentConfiguration, capture::SessionPlace, continuity::refused, policy::ContainmentPolicy,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

/// The `-c` overrides that follow each turn's auto review setting: neither recorded in nor
/// compared with the boundary, so changing auto review keeps the context.
const PER_TURN_OVERRIDES: [&str; 2] = ["approval_policy", "approvals_reviewer"];
/// The network of the recorded permission profile. A turn's network follows its web setting, so
/// the boundary records it as off and changing web access keeps the context.
const RECORDED_NETWORK: bool = false;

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
/// The requested boundary of a thread under `policy`: its configuration, repository, working
/// directory (the context's workspace when it has one, SPEC-016 DD-08) and stable overrides. A
/// context resumes only while these are unchanged. The developer instructions are not part of it:
/// a running context receives a changed text on its next turn (SPEC-026 D4). The capture, scratch
/// and workspace appear in the permission profile under the symbolic paths `/peer-capture`,
/// `/peer-scratch` and `/peer-workspace`; the workspace's real path is the recorded `cwd`. The
/// per-turn settings are not part of it either: the profile's network is recorded as
/// [`RECORDED_NETWORK`] and the [`PER_TURN_OVERRIDES`] are left out; each turn sets and verifies
/// them itself.
pub(in crate::agent) fn requested(
    configuration: &AgentConfiguration,
    place: &SessionPlace<'_>,
    overrides: &[(String, String)],
    policy: &ContainmentPolicy,
) -> Result<Value, WorkbenchError> {
    // Construct policy with symbolic per-action locations rather than rewriting arbitrary strings.
    let mut stable = overrides.to_vec();
    stable.retain(|(key, _)| key != "permissions" && !PER_TURN_OVERRIDES.contains(&key.as_str()));
    let normalized = policy::run_overrides(
        Vec::new(),
        Path::new("/peer-capture"),
        &place.repository.root,
        place.workspace.map(|_| Path::new("/peer-workspace")),
        place.new_specification,
        Path::new("/peer-scratch"),
        configuration,
        policy,
        RECORDED_NETWORK,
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
        json!({"version":2,"configuration":configuration,"repository":place.repository,
        "cwd":place.working_directory(),"overrides":stable}),
    )
}

impl Boundary {
    /// The effective boundary the provider reported: the model provider, the permission profile
    /// and the environment. The approvals reviewer is not part of it: it follows each turn's auto
    /// review setting, which [`policy::verify_thread`] checks.
    pub fn effective_boundary(&self) -> &Value {
        &self.effective
    }

    /// Requires that `requested` keeps the recorded security boundary.
    pub fn verify_requested(&self, requested: &Value) -> Result<(), WorkbenchError> {
        if security_request(&self.requested)? == security_request(requested)? {
            return Ok(());
        }
        Err(WorkbenchError::ContextRefused(
            "The repository or agent permission settings changed. Start a new agent context explicitly.".into(),
        ))
    }

    pub fn from_response(
        requested: Value,
        response: &Value,
        configuration: &AgentConfiguration,
        place: &SessionPlace<'_>,
        approvals: policy::Approvals,
    ) -> Result<Self, WorkbenchError> {
        let cwd = place.working_directory();
        policy::verify_thread(response, configuration, cwd, approvals)?;
        let runtime_workspace_roots = runtime_workspace_roots(place, configuration)?;
        let thread = &response["thread"];
        if thread["id"].as_str().is_none_or(str::is_empty)
            || thread["ephemeral"] != false
            || thread["cwd"] != json!(cwd)
            || response["runtimeWorkspaceRoots"] != json!(runtime_workspace_roots)
            || thread["environments"][0]["cwd"] != json!(cwd)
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
                "environmentId":thread["environments"][0]["environmentId"]}),
            instruction_sources: sources,
        })
    }
}

/// The `runtimeWorkspaceRoots` of a thread at `place`: the repository, the capture and the
/// context's writable folder.
pub(in crate::agent) fn runtime_workspace_roots(
    place: &SessionPlace<'_>,
    configuration: &AgentConfiguration,
) -> Result<Vec<std::path::PathBuf>, WorkbenchError> {
    policy::runtime_workspace_roots(
        &place.repository.root,
        place.capture,
        place.workspace.or(place.new_specification),
        configuration,
    )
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
    // The effort may change between turns; records written before the per-turn overrides were
    // left out still hold them.
    overrides.retain(|entry| {
        !entry[0]
            .as_str()
            .is_some_and(|key| key == "model_reasoning_effort" || PER_TURN_OVERRIDES.contains(&key))
    });
    Ok(value)
}
