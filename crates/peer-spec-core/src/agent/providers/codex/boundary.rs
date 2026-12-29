//! The Codex continuity boundary: what a `thread/start` or `thread/resume` requested and what the
//! provider reported, recorded when a context binds its thread and compared on every resume.
//! Neutral continuity (`agent::continuity`) stores it opaquely with the context's provider.
use super::policy;
use crate::WorkbenchError;
use crate::agent::extensions::McpTransport;
use crate::agent::tools::SERVER_NAME;
use crate::agent::{
    AgentConfiguration,
    capture::SessionPlace,
    continuity::{self, refused},
    policy::ContainmentPolicy,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

/// The `-c` overrides that follow each turn's access: neither recorded in nor compared with the
/// boundary; full access is recorded by its own key instead (`continuity::FULL_ACCESS`).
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
/// them itself. Full access is recorded ([`continuity::mark_access`]): turning it on or off
/// replaces the context ([`Boundary::needs_replacement`]).
pub(in crate::agent) fn requested(
    configuration: &AgentConfiguration,
    place: &SessionPlace<'_>,
    overrides: &[(String, String)],
    policy: &ContainmentPolicy,
) -> Result<Value, WorkbenchError> {
    // Construct policy with symbolic per-action locations rather than rewriting arbitrary strings.
    let mut stable = overrides.to_vec();
    stable.retain(|(key, _)| key != "permissions" && !PER_TURN_OVERRIDES.contains(&key.as_str()));
    // A turn that only reads keeps its context's boundary: its own limits are the run's.
    let full = place.access.mode() == crate::agent::AgentMode::FullAccess;
    let bound = policy::Permissions::for_turn(crate::agent::Access::new(place.access.mode()));
    for (_, value) in stable
        .iter_mut()
        .filter(|(key, _)| key == "default_permissions")
    {
        *value = serde_json::to_string(bound.profile())?;
    }
    if !full {
        let profile = policy::sandbox_profile(
            Path::new("/peer-capture"),
            &place.repository.root,
            place.workspace.map(|_| Path::new("/peer-workspace")),
            place.new_specification,
            place.project_directory,
            Path::new("/peer-scratch"),
            configuration.skills_enabled,
            policy,
            RECORDED_NETWORK,
        )?;
        stable.push(("permissions".into(), profile));
    }
    stable.sort();
    // Debug output is not part of the provider permission or conversation boundary.
    let mut configuration = serde_json::to_value(configuration)?;
    configuration
        .as_object_mut()
        .ok_or_else(refused)?
        .remove("debug_diagnostics");
    let mut requested = json!({"version":2,"configuration":configuration,"repository":place.repository,
        "cwd":place.working_directory(),"overrides":stable});
    if let Some(project) = place.project_directory {
        requested["project_write_directory"] = json!(project);
    }
    continuity::mark_access(&mut requested, place.access);
    let servers = place.mcp_servers()?;
    if !servers.is_empty() {
        requested["extension_mcp_servers"] = json!(
            servers
                .iter()
                .map(|server| match &server.transport {
                    McpTransport::Stdio { command, args, .. } => {
                        json!({"name":server.name,"command":command,"args":args})
                    }
                    // The port and token change with every opened workbench; the server does not.
                    McpTransport::Http { .. } => json!({"name":server.name,"transport":"http"}),
                })
                .collect::<Vec<_>>()
        );
    }
    Ok(requested)
}

impl Boundary {
    /// Whether `other` has the effective boundary the provider reported: the model provider, the permission profile
    /// and the environment. The approval policy is not part of it: it follows each turn's access,
    /// which [`policy::verify_thread`] checks. A turn that only reads records no permission
    /// profile, since it ran under another than its context's; none differs from any.
    pub fn same_effective(&self, other: &Self) -> bool {
        let profiles = [&self.effective, &other.effective].map(|value| &value["permissionProfile"]);
        self.effective["modelProvider"] == other.effective["modelProvider"]
            && self.effective["environmentId"] == other.effective["environmentId"]
            && (profiles[0] == profiles[1] || profiles.iter().any(|profile| profile.is_null()))
    }

    /// Requires that `requested` keeps the recorded security boundary.
    pub fn verify_requested(&self, requested: &Value) -> Result<(), WorkbenchError> {
        if security_request(&self.requested)? == security_request(requested)? {
            return Ok(());
        }
        Err(WorkbenchError::ContextRefused(
            "The repository or agent permission settings changed. The next discussion turn will start a fresh context under the current settings.".into(),
        ))
    }

    /// Whether only the app-supplied extension tools or full access changed. A replacement
    /// session replays the discussion in that case; every other security setting still requires
    /// verified setup under a new context.
    pub fn needs_replacement(&self, requested: &Value) -> Result<bool, WorkbenchError> {
        if security_request(&self.requested)? == security_request(requested)? {
            return Ok(false);
        }
        let execution_changed =
            self.requested[continuity::NATIVE_EXECUTION] != requested[continuity::NATIVE_EXECUTION];
        if replacement_boundary(&self.requested, execution_changed)?
            == replacement_boundary(requested, execution_changed)?
            // Between a private copy and editing in place the working folder changes (SPEC-035
            // D5).
            || continuity::writes_directly(&self.requested)
                != continuity::writes_directly(requested)
        {
            return Ok(true);
        }
        self.verify_requested(requested)?;
        Ok(false)
    }

    pub fn from_response(
        requested: Value,
        response: &Value,
        configuration: &AgentConfiguration,
        place: &SessionPlace<'_>,
        approvals: policy::Approvals,
    ) -> Result<Self, WorkbenchError> {
        let cwd = place.working_directory();
        policy::verify_thread(
            response,
            configuration,
            cwd,
            approvals,
            policy::Permissions::for_turn(place.access),
        )?;
        let runtime_workspace_roots = runtime_workspace_roots(place, configuration)?;
        let thread = &response["thread"];
        if thread["id"].as_str().is_none_or(str::is_empty)
            || thread["ephemeral"] != false
            || !policy::reports_directory(&thread["cwd"], cwd)
            || !policy::reports_directories(
                &response["runtimeWorkspaceRoots"],
                &runtime_workspace_roots,
            )
            || !policy::reports_directory(&thread["environments"][0]["cwd"], cwd)
            || !policy::reports_directories(
                &thread["environments"][0]["runtimeWorkspaceRoots"],
                &runtime_workspace_roots,
            )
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
            effective: json!({"modelProvider":response["modelProvider"],
                "permissionProfile":(!place.access.reads_only()).then_some(&response["activePermissionProfile"]),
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
        place.writable_directory(),
        configuration,
    )
}

/// Old records retain full settings. Compare only the stable security boundary on resume.
fn security_request(value: &Value) -> Result<Value, WorkbenchError> {
    let mut value = value.clone();
    let object = value.as_object_mut().ok_or_else(refused)?;
    object.remove("effectiveSettingsDigest");
    let servers = object.remove("extension_mcp_servers");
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
    // left out still hold them. Codex's project instructions are off exactly in project turns,
    // which `project_write_directory` already compares; they are instructions, not permissions.
    overrides.retain(|entry| {
        !entry[0].as_str().is_some_and(|key| {
            key == "model_reasoning_effort"
                || key == policy::PROJECT_DOC_LIMIT
                || PER_TURN_OVERRIDES.contains(&key)
        })
    });
    compare_tool_settings(overrides, servers.as_ref())?;
    Ok(value)
}

/// Compare the generated TOML locally, including records from earlier builds. The
/// workbench binds its own authenticated tools on a new loopback port on every
/// launch. Only that port and matching extension bridge references may vary.
/// Neither the persisted record nor the arguments sent to Codex are rewritten.
fn compare_tool_settings(
    overrides: &mut [Value],
    servers: Option<&Value>,
) -> Result<(), WorkbenchError> {
    let servers = match servers {
        None => &[][..],
        Some(list) => list.as_array().ok_or_else(refused)?.as_slice(),
    };
    let own = servers.iter().any(is_workbench_server);
    let mut endpoint = None;
    for entry in overrides.iter_mut() {
        let key = entry[0].as_str().ok_or_else(refused)?;
        let grouped = key == "mcp_servers";
        if !grouped && !(own && key.strip_prefix("mcp_servers.") == Some(SERVER_NAME)) {
            continue;
        }
        entry[1] = server_table(&entry[1])?;
        if !own {
            continue;
        }
        let server = if grouped {
            &mut entry[1][SERVER_NAME]
        } else {
            &mut entry[1]
        };
        let url = server["url"].as_str().ok_or_else(refused)?;
        let port = url
            .strip_prefix("http://127.0.0.1:")
            .and_then(|address| address.strip_suffix("/mcp"))
            .and_then(|port| port.parse::<u16>().ok())
            .filter(|port| *port != 0)
            .ok_or_else(refused)?;
        if url != format!("http://127.0.0.1:{port}/mcp")
            || server["bearer_token_env_var"] != crate::agent::extensions::TOOLS_TOKEN_VARIABLE
            || endpoint.is_some()
        {
            return Err(refused());
        }
        endpoint = Some(url.to_owned());
        server["url"] = Value::Null;
    }
    if !own {
        return Ok(());
    }
    let endpoint = endpoint.ok_or_else(refused)?;
    for server in servers {
        let Some(name) = server["name"]
            .as_str()
            .filter(|s| s.starts_with("peerspec-"))
        else {
            continue;
        };
        for entry in overrides.iter_mut() {
            let settings = if entry[0] == "mcp_servers" {
                entry[1].get_mut(name).ok_or_else(refused)?
            } else if entry[0] == format!("mcp_servers.{name}") {
                entry[1] = server_table(&entry[1])?;
                &mut entry[1]
            } else {
                continue;
            };
            if settings["env"]["PEER_SPEC_TOOLS_URL"] == endpoint {
                settings["env"]["PEER_SPEC_TOOLS_URL"] = Value::Null;
            }
        }
    }
    Ok(())
}

fn is_workbench_server(server: &Value) -> bool {
    server["name"] == SERVER_NAME && server["transport"] == "http"
}

fn server_table(text: &Value) -> Result<Value, WorkbenchError> {
    let text = text.as_str().ok_or_else(refused)?;
    let mut parsed: toml::Table =
        toml::from_str(&format!("servers = {text}")).map_err(|_| refused())?;
    let Some(toml::Value::Table(table)) = parsed.remove("servers") else {
        return Err(refused());
    };
    if !parsed.is_empty() {
        return Err(refused());
    }
    Ok(serde_json::to_value(table)?)
}

/// Omits extension overrides explicitly recorded by this app and the Full access transition.
/// A native-mode transition replaces the execution profile. User MCP
/// configuration, integration switches and the rest of the containment boundary remain
/// comparable. Old records without extension identities are kept intact rather than guessing
/// which servers they held.
fn replacement_boundary(
    requested: &Value,
    execution_changed: bool,
) -> Result<Value, WorkbenchError> {
    let mut value = security_request(requested)?;
    let object = value.as_object_mut().ok_or_else(refused)?;
    object.remove(continuity::FULL_ACCESS);
    object.remove(continuity::NATIVE_EXECUTION);
    let servers = requested
        .get("extension_mcp_servers")
        .cloned()
        .unwrap_or_else(|| json!([]));
    let names = servers
        .as_array()
        .ok_or_else(refused)?
        .iter()
        .filter(|server| !is_workbench_server(server))
        .map(|server| {
            server["name"]
                .as_str()
                .filter(|name| name.starts_with("peerspec-"))
                .ok_or_else(refused)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let overrides = value["overrides"].as_array_mut().ok_or_else(refused)?;
    overrides.retain(|entry| {
        let replaces_profile = execution_changed
            && matches!(
                entry[0].as_str(),
                Some("permissions" | "default_permissions")
            );
        !replaces_profile
            && !names
                .iter()
                .any(|name| entry[0].as_str() == Some(format!("mcp_servers.{name}").as_str()))
    });
    for entry in overrides {
        if entry[0] != "mcp_servers" {
            continue;
        }
        let table = entry[1].as_object_mut().ok_or_else(refused)?;
        for name in &names {
            table.remove(*name);
        }
    }
    Ok(value)
}

#[cfg(test)]
mod project_write_tests {
    use super::*;
    use crate::agent::extensions::AgentExtensions;
    use crate::agent::repository::RepositoryContext;

    #[test]
    fn reopening_only_ignores_the_authenticated_workbench_port() {
        use crate::agent::extensions::McpServer;

        for enabled in [false, true] {
            let request = |url: &str| {
                let mut overrides = if enabled {
                    Vec::new()
                } else {
                    vec![("mcp_servers".into(), "{}".into())]
                };
                let servers = [
                    McpServer {
                        name: SERVER_NAME.into(),
                        transport: McpTransport::Http {
                            url: url.into(),
                            token: "fixture".into(),
                        },
                    },
                    McpServer {
                        name: "peerspec-flow".into(),
                        transport: McpTransport::Stdio {
                            command: "flow".into(),
                            args: vec!["--host-session".into()],
                            host_url: Some(url.into()),
                        },
                    },
                ];
                policy::add_mcp_servers(&mut overrides, &servers, enabled).unwrap();
                json!({"configuration":{},"overrides":overrides,"extension_mcp_servers":[
                    {"name":SERVER_NAME,"transport":"http"},
                    {"name":"peerspec-flow","command":"flow","args":["--host-session"]}
                ]})
            };
            let previous = Boundary {
                requested: request("http://127.0.0.1:12345/mcp"),
                input_version: 1,
                effective: json!({}),
                instruction_sources: Vec::new(),
            };
            let mut next = request("http://127.0.0.1:12346/mcp");
            assert!(!previous.needs_replacement(&next).unwrap());
            assert!(
                previous
                    .needs_replacement(&request("http://192.0.2.1:12346/mcp"))
                    .is_err()
            );
            assert!(
                previous
                    .needs_replacement(&request("http://127.0.0.1:12346/other"))
                    .is_err()
            );
            next["overrides"]
                .as_array_mut()
                .unwrap()
                .push(json!(["mcp_servers.user", "{command=\"user\"}"]));
            assert!(previous.needs_replacement(&next).is_err());
            let mut changed_auth = request("http://127.0.0.1:12346/mcp");
            changed_auth["overrides"][0][1] = json!(
                changed_auth["overrides"][0][1]
                    .as_str()
                    .unwrap()
                    .replace("PEER_SPEC_TOOLS_TOKEN", "OTHER")
            );
            assert!(previous.needs_replacement(&changed_auth).is_err());
        }
    }

    #[test]
    fn direct_project_permissions_are_scoped_and_refuse_an_old_context() {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("project-boundary-{}", uuid::Uuid::new_v4()));
        let project = base.join("repo/apps/selected");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(base.join("repo/.git")).unwrap();
        std::fs::write(base.join("repo/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let (project, identity) = crate::files::canonical_directory(&project).unwrap();
        let repository = RepositoryContext::resolve_project(&project, &identity, false).unwrap();
        let capture = base.join("capture");
        let scratch = base.join("scratch");
        let extensions = AgentExtensions::default();
        let old = SessionPlace {
            repository: &repository,
            capture: &capture,
            scratch: &scratch,
            workspace: None,
            new_specification: None,
            project_directory: None,
            extensions: &extensions,
            parent_workspace: None,
            access: crate::agent::Access::ASK,
            peer_spec_tools: None,
        };
        let direct = SessionPlace {
            project_directory: Some(&project),
            ..old
        };
        let configuration = AgentConfiguration {
            executable_path: "/fixture".into(),
            model: crate::agent::ModelRef::codex("m"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: false,
            plugins_enabled: false,
            skills_enabled: false,
            debug_diagnostics: false,
        };
        let policy = ContainmentPolicy {
            denied_reads: vec![],
        };
        let previous = Boundary {
            requested: requested(&configuration, &old, &[], &policy).unwrap(),
            input_version: 1,
            effective: Value::Null,
            instruction_sources: vec![],
        };
        // A turn that only reads runs under limits of its own and keeps its context's boundary.
        for access in [crate::agent::Access::ASK, crate::agent::Access::FULL] {
            let bound = |access| {
                let overrides = policy::run_overrides(
                    policy::Permissions::for_turn(access),
                    policy::base_overrides(policy::Approvals::for_turn(access)),
                    &capture,
                    &repository.root,
                    None,
                    None,
                    Some(&project),
                    &scratch,
                    &configuration,
                    &policy,
                    false,
                )
                .unwrap();
                requested(
                    &configuration,
                    &SessionPlace { access, ..direct },
                    &overrides,
                    &policy,
                )
                .unwrap()
            };
            assert_eq!(bound(access), bound(access.reading_only()));
        }
        let current = requested(&configuration, &direct, &[], &policy).unwrap();
        assert_eq!(current["project_write_directory"], json!(project));
        assert!(matches!(
            previous.verify_requested(&current),
            Err(WorkbenchError::ContextRefused(_))
        ));
        assert_eq!(direct.working_directory(), project);
        let overrides = policy::run_overrides(
            policy::Permissions::Sandboxed,
            vec![],
            &capture,
            &repository.root,
            None,
            None,
            Some(&project),
            &scratch,
            &configuration,
            &policy,
            false,
        )
        .unwrap();
        let permissions = &overrides
            .iter()
            .find(|(name, _)| name == "permissions")
            .unwrap()
            .1;
        let value: toml::Value = toml::from_str(&format!("permissions={permissions}")).unwrap();
        let entries = value["permissions"]["peer-ask"]["filesystem"]
            .as_table()
            .unwrap();
        assert_eq!(
            entries[repository.root.to_str().unwrap()].as_str(),
            Some("read")
        );
        assert_eq!(entries[project.to_str().unwrap()].as_str(), Some("write"));
        assert_eq!(
            entries
                .values()
                .filter(|value| value.as_str() == Some("write"))
                .count(),
            2
        );
        // Most projects are registered at the Git root itself. Its write grant replaces the
        // read entry, producing valid TOML rather than duplicate exact-path keys.
        let at_root = SessionPlace {
            project_directory: Some(&repository.root),
            ..old
        };
        assert_eq!(
            runtime_workspace_roots(&at_root, &configuration).unwrap(),
            vec![repository.root.clone(), capture.clone()]
        );
        assert_eq!(
            runtime_workspace_roots(&direct, &configuration).unwrap(),
            vec![repository.root.clone(), capture.clone(), project.clone()]
        );
        let root_request = requested(&configuration, &at_root, &[], &policy).unwrap();
        assert!(matches!(
            previous.verify_requested(&root_request),
            Err(WorkbenchError::ContextRefused(_))
        ));
        let root_permissions = root_request["overrides"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry[0] == "permissions")
            .unwrap()[1]
            .as_str()
            .unwrap();
        let root_profile: toml::Value =
            toml::from_str(&format!("permissions={root_permissions}")).unwrap();
        assert_eq!(
            root_profile["permissions"]["peer-ask"]["filesystem"]
                [repository.root.to_str().unwrap()]
            .as_str(),
            Some("write")
        );
        #[cfg(target_os = "macos")]
        {
            let temporary = Path::new("/private/tmp")
                .join(format!("peer-selected-project-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&temporary).unwrap();
            let (temporary, identity) = crate::files::canonical_directory(&temporary).unwrap();
            let temporary_repository =
                RepositoryContext::resolve_project(&temporary, &identity, false).unwrap();
            let temporary_place = SessionPlace {
                repository: &temporary_repository,
                project_directory: Some(&temporary),
                ..old
            };
            requested(&configuration, &temporary_place, &[], &policy)
                .expect("a selected user project may live in global temp");
            let private_copy = policy::run_overrides(
                policy::Permissions::Sandboxed,
                vec![],
                &capture,
                &temporary_repository.root,
                Some(&temporary),
                None,
                None,
                &scratch,
                &configuration,
                &policy,
                false,
            );
            assert!(
                private_copy.is_err(),
                "the same path must still be refused for a private app-owned copy"
            );
            std::fs::remove_dir_all(temporary).unwrap();
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    /// A project turn turns Codex's own project instructions off, since PeerSpec sends the
    /// repository's instruction files itself; a private-copy turn keeps them. A project context
    /// bound before they were turned off still resumes.
    #[test]
    fn project_turns_turn_off_codex_project_docs_and_keep_older_contexts() {
        let base = crate::test_support::non_repository_temp_dir()
            .join(format!("project-docs-{}", uuid::Uuid::new_v4()));
        let project = base.join("repo/apps/selected");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(base.join("repo/.git")).unwrap();
        std::fs::write(base.join("repo/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let (project, identity) = crate::files::canonical_directory(&project).unwrap();
        let repository = RepositoryContext::resolve_project(&project, &identity, false).unwrap();
        let workspace = base.join("workspace");
        let capture = base.join("capture");
        let scratch = base.join("scratch");
        let extensions = AgentExtensions::default();
        let place = SessionPlace {
            repository: &repository,
            capture: &capture,
            scratch: &scratch,
            workspace: None,
            new_specification: None,
            project_directory: Some(&project),
            extensions: &extensions,
            parent_workspace: None,
            access: crate::agent::Access::ASK,
            peer_spec_tools: None,
        };
        let configuration = AgentConfiguration {
            executable_path: "/fixture".into(),
            model: crate::agent::ModelRef::codex("m"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: false,
            plugins_enabled: false,
            skills_enabled: false,
            debug_diagnostics: false,
        };
        let policy = ContainmentPolicy {
            denied_reads: vec![],
        };
        let overrides = |workspace: Option<&Path>, project: Option<&Path>| {
            policy::run_overrides(
                policy::Permissions::Sandboxed,
                vec![],
                &capture,
                &repository.root,
                workspace,
                None,
                project,
                &scratch,
                &configuration,
                &policy,
                false,
            )
            .unwrap()
        };
        let off = (policy::PROJECT_DOC_LIMIT.to_owned(), "0".to_owned());
        let project_overrides = overrides(None, Some(&project));
        assert!(project_overrides.contains(&off));
        assert!(!overrides(Some(&workspace), None).contains(&off));

        let mut before = project_overrides.clone();
        before.retain(|entry| entry != &off);
        let previous = Boundary {
            requested: requested(&configuration, &place, &before, &policy).unwrap(),
            input_version: 1,
            effective: Value::Null,
            instruction_sources: vec![],
        };
        let current = requested(&configuration, &place, &project_overrides, &policy).unwrap();
        assert!(
            current["overrides"]
                .as_array()
                .unwrap()
                .contains(&json!([policy::PROJECT_DOC_LIMIT, "0"]))
        );
        previous.verify_requested(&current).unwrap();
        std::fs::remove_dir_all(base).unwrap();
    }
}
