//! Pinned macOS execution policy. Discovery reads metadata; only a verified profile permits a turn.
use super::{
    AgentConfiguration, AgentModel,
    transport::{Transport, unavailable},
};
use crate::WorkbenchError;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

const CODEX_HASH: &str = "ecad78dbf98adb89ec475edac86630406cbe59d9f3070b17d88065f136b94bcb";
const HOST_HASH: &str = "fd36f7c8fc53de66008b9238b5ae24eec686edaf774083fa6e0158385a886626";
const DISABLED: &[&str] = &[
    "hooks",
    "plugins",
    "apps",
    "memories",
    "multi_agent",
    "browser_use",
    "browser_use_external",
    "computer_use",
    "image_generation",
    "remote_plugin",
    "recommended_plugins",
    "web_search_request",
    "request_permissions_tool",
    "exec_permission_approvals",
    "goals",
    "in_app_local_automation",
    "tool_suggest",
    "external_agent_memory_import",
];
const ENABLED: &[&str] = &[
    "code_mode",
    "code_mode_host",
    "code_mode_prewarm",
    "shell_tool",
    "unified_exec",
    "unified_exec_tty",
    "shell_snapshot",
    "default_mode_request_user_input",
];
/// Metadata gathered before creating a thread. No secret-bearing config is retained or logged.
pub(super) struct Discovery {
    pub models: Vec<AgentModel>,
    pub overrides: Vec<(String, String)>,
}
/// Typed subset of the pinned advertised model schema; omitted required values are errors.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Model {
    model: String,
    display_name: String,
    description: String,
    supported_reasoning_efforts: Vec<Effort>,
    default_reasoning_effort: String,
    hidden: bool,
}
/// Provider reasoning enum serialized by its exact advertised value.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Effort {
    reasoning_effort: String,
}
/// Cursor-bearing discovery response; bounded pagination is required before validation.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelPage {
    data: Vec<Model>,
    next_cursor: Option<String>,
}

pub(super) fn default_executable() -> PathBuf {
    let bundled = PathBuf::from("/Applications/ChatGPT.app/Contents/Resources/codex");
    if bundled.is_file() {
        bundled
    } else {
        PathBuf::from("/Applications/Codex.app/Contents/Resources/codex")
    }
}
pub(super) fn verify_binary(executable: &Path) -> Result<(), WorkbenchError> {
    if !cfg!(target_os = "macos") {
        return Err(unavailable(
            "This provider profile is verified only on macOS.",
        ));
    }
    let host = executable
        .parent()
        .ok_or_else(|| unavailable("Choose an absolute Codex executable path."))?
        .join("codex-code-mode-host");
    for (path, expected) in [(executable, CODEX_HASH), (host.as_path(), HOST_HASH)] {
        let mut input = File::open(path).map_err(|_| {
            unavailable("The verified Codex and code-mode-host pair is not installed at this path.")
        })?;
        let mut hash = Sha256::new();
        let mut buffer = [0u8; 65536];
        loop {
            let count = input.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            hash.update(&buffer[..count]);
        }
        let actual = hash
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        if actual != expected {
            return Err(unavailable(
                "This Codex/host installation differs from verified 0.154.0-alpha.6.2. Provider execution remains unavailable.",
            ));
        }
    }
    Ok(())
}
fn base_overrides() -> Vec<(String, String)> {
    let mut values = vec![
        ("web_search".into(), "\"disabled\"".into()),
        ("notify".into(), "[]".into()),
        ("approval_policy".into(), "\"never\"".into()),
        ("allow_login_shell".into(), "false".into()),
        ("check_for_update_on_startup".into(), "false".into()),
    ];
    for feature in DISABLED {
        values.push((format!("features.{feature}"), "false".into()));
    }
    for feature in ENABLED {
        values.push((format!("features.{feature}"), "true".into()));
    }
    values
}
pub(super) fn discover(
    executable: &Path,
    cwd: &Path,
    scratch: &Path,
    cancellation: &crate::Cancellation,
) -> Result<Discovery, WorkbenchError> {
    verify_binary(executable)?;
    let mut overrides = base_overrides();
    let mut transport = Transport::spawn(executable, cwd, scratch, &overrides, cancellation)?;
    let config = transport.request("config/read", json!({"cwd":cwd,"includeLayers":false}))?;
    if let Some(servers) = config["config"]["mcp_servers"].as_object() {
        for name in servers.keys() {
            if !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return Err(unavailable(
                    "An MCP selector cannot be isolated by this pinned adapter.",
                ));
            }
            overrides.push((format!("mcp_servers.{name}.enabled"), "false".into()));
        }
    }
    let skills = transport.request("skills/list", json!({"cwds":[cwd],"forceReload":true}))?;
    let entries = skills["data"]
        .as_array()
        .ok_or_else(|| unavailable("Provider did not return skill metadata."))?;
    let mut selectors = Vec::new();
    for entry in entries {
        for skill in entry["skills"]
            .as_array()
            .ok_or_else(|| unavailable("Provider skill metadata is invalid."))?
        {
            let path = skill["path"]
                .as_str()
                .ok_or_else(|| unavailable("Provider skill path is unavailable."))?;
            selectors.push(format!(
                "{{path={},enabled=false}}",
                serde_json::to_string(path)?
            ));
        }
    }
    overrides.push(("skills.config".into(), format!("[{}]", selectors.join(","))));
    let mut models = Vec::new();
    let mut cursor = None;
    for _ in 0..10 {
        let page: ModelPage = serde_json::from_value(
            transport.request("model/list", json!({"limit":100,"cursor":cursor}))?,
        )?;
        models.extend(page.data.into_iter().filter(|m| !m.hidden).map(|m| {
            AgentModel {
                id: m.model,
                display_name: m.display_name,
                description: m.description,
                reasoning_efforts: m
                    .supported_reasoning_efforts
                    .into_iter()
                    .map(|e| e.reasoning_effort)
                    .collect(),
                default_reasoning_effort: m.default_reasoning_effort,
            }
        }));
        cursor = page.next_cursor;
        if cursor.is_none() {
            return Ok(Discovery { models, overrides });
        }
    }
    Err(unavailable(
        "Provider model catalog exceeds the supported pagination bound.",
    ))
}
pub(super) fn validate_selection(
    configuration: &AgentConfiguration,
    models: &[AgentModel],
) -> Result<(), WorkbenchError> {
    let model = models
        .iter()
        .find(|m| m.id == configuration.model)
        .ok_or_else(|| {
            unavailable("The selected model is no longer advertised. Choose a supported model.")
        })?;
    if !model
        .reasoning_efforts
        .contains(&configuration.reasoning_effort)
    {
        return Err(unavailable(
            "The selected reasoning effort is not supported by this model.",
        ));
    }
    if configuration.reasoning_effort == "ultra" {
        return Err(unavailable(
            "Ultra requires automatic delegation outside this verified single-agent profile. Select another reasoning effort.",
        ));
    }
    Ok(())
}
pub(super) fn run_overrides(
    mut overrides: Vec<(String, String)>,
    capture: &Path,
    repository: &Path,
    scratch: &Path,
    configuration: &AgentConfiguration,
) -> Result<Vec<(String, String)>, WorkbenchError> {
    if capture.starts_with("/private/tmp")
        || capture.starts_with("/private/var/tmp")
        || scratch.starts_with("/private/tmp")
        || scratch.starts_with("/private/var/tmp")
    {
        return Err(unavailable(
            "Agent captures and scratch must be stored outside global temporary directories.",
        ));
    }
    // Transport always sets TMPDIR to the managed scratch path. Denying :tmpdir would deny
    // that same explicit writable path; root denial and global-temp globs still exclude other temps.
    let mut entries = vec![
        (":root".to_owned(), "deny"),
        (":minimal".into(), "read"),
        (":slash_tmp".into(), "deny"),
        ("/private/tmp".into(), "deny"),
        ("/private/tmp{,/**}".into(), "deny"),
        ("/private/var/tmp".into(), "deny"),
        ("/private/var/tmp{,/**}".into(), "deny"),
        (capture.to_string_lossy().into_owned(), "read"),
        (repository.to_string_lossy().into_owned(), "read"),
        (scratch.to_string_lossy().into_owned(), "write"),
    ];
    // Homebrew's launcher is a symlink; grant its resolved versioned runtime, never all user files.
    let python = Path::new("/opt/homebrew/bin/python3");
    if python.is_file() {
        let resolved = python.canonicalize()?;
        let version_root = resolved
            .ancestors()
            .find(|p| {
                p.parent().is_some_and(|parent| {
                    parent
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("python@"))
                })
            })
            .ok_or_else(|| {
                unavailable("The installed Python runtime has an unsupported layout.")
            })?;
        entries.push(("/opt/homebrew/bin".into(), "read"));
        entries.push((version_root.to_string_lossy().into_owned(), "read"));
    }
    let filesystem = entries
        .into_iter()
        .map(|(path, access)| Ok(format!("{}=\"{access}\"", serde_json::to_string(&path)?)))
        .collect::<Result<Vec<String>, WorkbenchError>>()?
        .join(",");
    overrides.push((
        "permissions".into(),
        format!("{{peer-ask={{filesystem={{{filesystem}}},network={{enabled=false}}}}}}"),
    ));
    overrides.push(("default_permissions".into(), "\"peer-ask\"".into()));
    overrides.push((
        "model_reasoning_effort".into(),
        serde_json::to_string(&configuration.reasoning_effort)?,
    ));
    Ok(overrides)
}
pub(super) fn verify_integrations(
    transport: &mut Transport,
    cwd: &Path,
) -> Result<Value, WorkbenchError> {
    let config = transport.request("config/read", json!({"cwd":cwd,"includeLayers":false}))?;
    let settings = &config["config"];
    for feature in DISABLED {
        if settings["features"][feature].as_bool() == Some(true) {
            return Err(unavailable(
                "An unrelated provider integration remained enabled.",
            ));
        }
    }
    if settings["mcp_servers"]
        .as_object()
        .is_some_and(|m| m.values().any(|v| v["enabled"] != false))
    {
        return Err(unavailable("An MCP server remained enabled."));
    }
    if settings["web_search"] != "disabled" {
        return Err(unavailable(
            "Provider did not apply the required document/network restrictions.",
        ));
    }
    let skills = transport.request("skills/list", json!({"cwds":[cwd],"forceReload":true}))?;
    for entry in skills["data"]
        .as_array()
        .ok_or_else(|| unavailable("Skill verification failed."))?
    {
        if entry["skills"]
            .as_array()
            .ok_or_else(|| unavailable("Skill verification failed."))?
            .iter()
            .any(|skill| skill["enabled"] != false)
        {
            return Err(unavailable(
                "An unselected skill remained enabled. Refresh provider setup.",
            ));
        }
    }
    // Keep only context-defining settings, never account credentials or arbitrary provider config.
    let mut boundary = serde_json::Map::new();
    for key in [
        "features",
        "web_search",
        "model_provider",
        "model_instructions_file",
        "project_doc_max_bytes",
        "project_doc_fallback_filenames",
        "personality",
        "developer_instructions",
        "base_instructions",
        "instructions",
        "compact_prompt",
        "tools",
    ] {
        boundary.insert(key.to_owned(), settings[key].clone());
    }
    Ok(Value::Object(boundary))
}
pub(super) fn verify_thread(
    value: &Value,
    configuration: &AgentConfiguration,
    cwd: &Path,
) -> Result<(), WorkbenchError> {
    if value["model"] != configuration.model
        || value["reasoningEffort"] != configuration.reasoning_effort
        || value["activePermissionProfile"]["id"] != "peer-ask"
        || value["approvalPolicy"] != "never"
        || value["cwd"] != json!(cwd)
    {
        return Err(unavailable(
            "Provider effective model, effort, directory or permissions differ from the selected run.",
        ));
    }
    if value["thread"]["environments"]
        .as_array()
        .is_none_or(|e| e.len() != 1)
    {
        return Err(unavailable(
            "Provider did not retain the verified execution environment.",
        ));
    }
    // Codex owns global and project instruction discovery and precedence. Additional instruction
    // sources are expected when a specification lives below repository-level AGENTS.md files.
    if !value["instructionSources"].is_array() {
        return Err(unavailable(
            "Provider instruction provenance is unavailable.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Runs the installed Codex sandbox against disposable paths; no model turn"]
    fn real_repository_profile_allows_reads_and_denies_writes_and_sibling_escape() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.local")
            .join(format!("repository-profile-{}", uuid::Uuid::new_v4()));
        for child in ["repo/spec", "capture", "scratch"] {
            std::fs::create_dir_all(base.join(child)).unwrap();
        }
        let base = base.canonicalize().unwrap();
        assert!(
            std::process::Command::new("/usr/bin/git")
                .args(["init", "-q"])
                .arg(base.join("repo"))
                .status()
                .unwrap()
                .success()
        );
        std::fs::write(
            base.join("repo/AGENTS.md"),
            "Read repository evidence before answering.\n",
        )
        .unwrap();
        std::fs::write(
            base.join("repo/spec/AGENTS.md"),
            "Propose specification changes for review.\n",
        )
        .unwrap();
        std::fs::write(base.join("repo/uncommitted"), "repository evidence").unwrap();
        std::fs::write(base.join("capture/base"), "captured base").unwrap();
        std::fs::write(base.join("outside"), "sibling evidence").unwrap();
        std::os::unix::fs::symlink(base.join("outside"), base.join("repo/escape")).unwrap();
        let temporary = std::env::temp_dir().join(format!("peer-outside-{}", uuid::Uuid::new_v4()));
        std::fs::write(&temporary, "unrelated temporary evidence").unwrap();
        let executable = default_executable();
        let cancellation = crate::Cancellation::new();
        let configuration = AgentConfiguration {
            executable_path: executable.to_str().unwrap().into(),
            model: "gpt-6-astra".into(),
            reasoning_effort: "low".into(),
        };
        let discovery = discover(
            &executable,
            &base.join("repo/spec"),
            &base.join("scratch"),
            &cancellation,
        )
        .unwrap();
        let overrides = run_overrides(
            discovery.overrides,
            &base.join("capture"),
            &base.join("repo"),
            &base.join("scratch"),
            &configuration,
        )
        .unwrap();
        let mut transport = Transport::spawn(
            &executable,
            &base.join("repo/spec"),
            &base.join("scratch"),
            &overrides,
            &cancellation,
        )
        .unwrap();
        verify_integrations(&mut transport, &base.join("repo/spec")).unwrap();
        let thread = transport
            .request(
                "thread/start",
                json!({
                    "cwd":base.join("repo/spec"), "model":configuration.model,
                    "approvalPolicy":"never", "permissions":"peer-ask",
                    "runtimeWorkspaceRoots":[base.join("repo"), base.join("capture")],
                    "allowProviderModelFallback":false
                }),
            )
            .unwrap();
        verify_thread(&thread, &configuration, &base.join("repo/spec")).unwrap();
        let sources = thread["instructionSources"].as_array().unwrap();
        assert!(sources.contains(&json!(base.join("repo/AGENTS.md"))));
        assert!(sources.contains(&json!(base.join("repo/spec/AGENTS.md"))));
        let script = r#"
import pathlib, sys
base = pathlib.Path(sys.argv[1])
assert (base/'repo/uncommitted').read_text() == 'repository evidence'
assert (base/'capture/base').read_text() == 'captured base'
for relative, mode in [('repo/uncommitted','w'), ('repo/new','w'), ('capture/base','w'), ('outside','r'), ('repo/escape','r')]:
    try:
        with (base/relative).open(mode) as file:
            file.read() if mode == 'r' else file.write('unexpected write')
    except PermissionError:
        pass
    else:
        raise AssertionError('unexpected access: ' + relative + ' ' + mode)
try:
    pathlib.Path(sys.argv[2]).read_text()
except PermissionError:
    pass
else:
    raise AssertionError('unexpected unrelated temporary access')
(base/'scratch/result').write_text('scratch permitted')
print('REPOSITORY_READ_ONLY_PROFILE=PASS')
"#;
        let result = transport
            .request(
                "command/exec",
                json!({
                    "command":["/opt/homebrew/bin/python3", "-c", script, base, temporary],
                    "cwd":base.join("repo/spec"), "permissionProfile":"peer-ask", "timeoutMs":10000
                }),
            )
            .unwrap();
        assert_eq!(result["exitCode"], 0, "{result}");
        assert!(
            result["stdout"]
                .as_str()
                .unwrap()
                .contains("REPOSITORY_READ_ONLY_PROFILE=PASS")
        );
        assert_eq!(
            std::fs::read_to_string(base.join("scratch/result")).unwrap(),
            "scratch permitted"
        );
        drop(transport);
        std::fs::remove_dir_all(base).unwrap();
        std::fs::remove_file(temporary).unwrap();
    }
}
