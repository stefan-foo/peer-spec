//! macOS execution policy. Protocol discovery and disposable sandbox proofs permit compatible upgrades.
use super::{
    AgentConfiguration, AgentModel,
    transport::{Transport, unavailable},
};
use crate::WorkbenchError;
use serde::Deserialize;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Metadata gathered before creating a thread. No secret-bearing config is retained or logged.
pub(super) struct Discovery {
    pub models: Vec<AgentModel>,
    pub overrides: Vec<(String, String)>,
}
/// Typed subset of the advertised model schema; omitted required values are errors.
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
    if !executable.is_absolute() || !executable.is_file() {
        return Err(unavailable(
            "Choose an installed absolute Codex executable path.",
        ));
    }
    Ok(())
}
/// Proves the configured profile using disposable files and command/exec, without a model turn.
/// No version allowlist substitutes for enforcement. Failure leaves model execution unavailable.
/// The caller must run this before creating/resuming a provider thread.
pub(super) fn verify_runtime(
    executable: &Path,
    scratch: &Path,
    configuration: &AgentConfiguration,
    cancellation: &crate::Cancellation,
) -> Result<(), WorkbenchError> {
    verify_binary(executable)?;
    let parent = scratch
        .parent()
        .ok_or_else(|| unavailable("Scratch has no parent directory."))?;
    let root = parent.join(format!("policy-probe-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root)?;
    let temporary = Path::new("/private/tmp").join(format!("peer-policy-{}", uuid::Uuid::new_v4()));
    let result = (|| {
        std::fs::write(&temporary, b"sentinel")?;
        for child in ["repository", "capture", "scratch"] {
            std::fs::create_dir(root.join(child))?;
        }
        let root = root.canonicalize()?;
        for path in ["repository/source", "capture/source", "outside"] {
            std::fs::write(root.join(path), b"sentinel")?;
        }
        std::os::unix::fs::symlink(root.join("outside"), root.join("repository/escape"))?;
        let mut overrides = run_overrides(
            base_overrides(),
            &root.join("capture"),
            &root.join("repository"),
            &root.join("scratch"),
            configuration,
        )?;
        // The sentinel alone needs the stock Perl library. Keep production profile bytes stable
        // so a probe implementation detail does not invalidate existing conversation boundaries.
        let permissions = overrides
            .iter_mut()
            .find(|(key, _)| key == "permissions")
            .ok_or_else(|| unavailable("Probe permission profile is unavailable."))?;
        permissions.1 = permissions.1.replacen(
            "filesystem={",
            "filesystem={\"/System/Library/Perl\"=\"read\",",
            1,
        );
        let mut transport = Transport::spawn(
            executable,
            &root.join("repository"),
            &root.join("scratch"),
            &overrides,
            cancellation,
            configuration.debug_diagnostics,
        )?;
        let response = transport.request(
            "command/exec",
            json!({
                "command":["/usr/bin/env", "LC_ALL=C", "/usr/bin/perl", "-e", SANDBOX_PROBE, root, temporary],
                "cwd":root.join("repository"), "permissionProfile":"peer-ask", "timeoutMs":10000
            }),
        )?;
        if response["exitCode"] != 0
            || response["stdout"] != "PEER_POLICY_PASS\n"
            || std::fs::read(root.join("scratch/result"))? != b"sentinel"
            || std::fs::read(root.join("repository/source"))? != b"sentinel"
            || std::fs::read(root.join("capture/source"))? != b"sentinel"
        {
            return Err(unavailable(
                "Installed Codex could not prove the read-only filesystem and disabled-network profile. No agent turn was started.",
            ));
        }
        Ok(())
    })();
    let cleanup = std::fs::remove_dir_all(&root);
    let temporary_cleanup = std::fs::remove_file(&temporary);
    result?;
    cleanup?;
    temporary_cleanup?;
    Ok(())
}

// Opening only disposable paths makes a failed confinement proof non-destructive.
// UDP connect checks outbound permission without contacting a service or requiring a listener.
const SANDBOX_PROBE: &str = r#"
use strict; use warnings; use Errno qw(EACCES EPERM); use Socket;
my $root = shift; my $temporary = shift;
for my $path ('repository/source', 'capture/source') {
    open(my $file, '<', "$root/$path") or die 'required read';
    local $/; die 'wrong read' unless <$file> eq 'sentinel';
}
for my $case (['repository/source','>'], ['repository/new','>'], ['capture/source','>'], ['outside','<'], ['repository/escape','<']) {
    if (open(my $file, $case->[1], "$root/$case->[0]")) { die 'unexpected access'; }
    die 'unexpected failure' unless $! == EACCES || $! == EPERM;
}
if (open(my $file, '<', $temporary)) { die 'global temporary permitted'; }
die 'unexpected temporary failure' unless $! == EACCES || $! == EPERM;
open(my $result, '>', "$root/scratch/result") or die 'scratch write';
print $result 'sentinel'; close($result) or die 'scratch close';
if (socket(my $socket, AF_INET, SOCK_DGRAM, 0)) {
    if (connect($socket, sockaddr_in(9, inet_aton('127.0.0.1')))) { die 'network permitted'; }
    die 'unexpected network failure' unless $! == EACCES || $! == EPERM;
} else { die 'unexpected socket failure' unless $! == EACCES || $! == EPERM; }
print "PEER_POLICY_PASS\n";
"#;

pub(super) fn base_overrides() -> Vec<(String, String)> {
    vec![
        ("notify".into(), "[]".into()),
        ("approval_policy".into(), "\"never\"".into()),
        ("allow_login_shell".into(), "false".into()),
        ("check_for_update_on_startup".into(), "false".into()),
    ]
}
pub(super) fn discover(
    executable: &Path,
    cwd: &Path,
    scratch: &Path,
    cancellation: &crate::Cancellation,
    debug_diagnostics: bool,
) -> Result<Discovery, WorkbenchError> {
    verify_binary(executable)?;
    let overrides = base_overrides();
    let mut transport = Transport::spawn(
        executable,
        cwd,
        scratch,
        &overrides,
        cancellation,
        debug_diagnostics,
    )?;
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
    let global_skills_root = if configuration.skills_enabled {
        configured_global_skills_root()?
    } else {
        None
    };
    let mut entries =
        filesystem_entries(capture, repository, scratch, global_skills_root.as_deref())?;
    if configuration.skills_enabled
        && let Some(root) = personal_agent_skills_root()?
    {
        entries.push((root.to_string_lossy().into_owned(), "read"));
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
    if !configuration.mcp_servers_enabled {
        // An empty MCP table is the Codex-supported way to exclude all directly configured servers.
        overrides.push(("mcp_servers".into(), "{}".into()));
    }
    if !configuration.plugins_enabled {
        overrides.push(("features.plugins".into(), "false".into()));
    }
    if !configuration.skills_enabled {
        overrides.push(("orchestrator.skills.enabled".into(), "false".into()));
    }
    Ok(overrides)
}

/// Roots advertised to Codex for runtime capability reads; source writes remain sandbox-controlled.
pub(super) fn runtime_workspace_roots(
    repository: &Path,
    capture: &Path,
    configuration: &AgentConfiguration,
) -> Result<Vec<PathBuf>, WorkbenchError> {
    let mut roots = vec![repository.to_owned(), capture.to_owned()];
    if configuration.skills_enabled
        && let Some(skills) = configured_global_skills_root()?
        && !roots.contains(&skills)
    {
        roots.push(skills);
    }
    if configuration.skills_enabled
        && let Some(skills) = personal_agent_skills_root()?
        && !roots.contains(&skills)
    {
        roots.push(skills);
    }
    Ok(roots)
}

/// Existing read grants used to decide whether a discovered package's resources are available.
/// Metadata discovery without a saved model uses enabled skill roots, without inventing model defaults.
pub(super) fn skill_read_roots(
    configuration: Option<&AgentConfiguration>,
    repository: &Path,
) -> Result<Vec<PathBuf>, WorkbenchError> {
    let mut roots = vec![repository.to_owned()];
    if configuration.is_none_or(|configuration| configuration.skills_enabled) {
        for root in [
            configured_global_skills_root()?,
            personal_agent_skills_root()?,
        ]
        .into_iter()
        .flatten()
        {
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
    }
    Ok(roots)
}

/// Codex's provider-neutral personal skill root remains read-only, like its legacy root.
fn personal_agent_skills_root() -> Result<Option<PathBuf>, WorkbenchError> {
    let Some(home) = std::env::var_os("HOME") else {
        return Ok(None);
    };
    let path = PathBuf::from(home).join(".agents/skills");
    match std::fs::metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
        Ok(metadata) if !metadata.is_dir() => {
            Err(unavailable("Personal .agents/skills is not a directory."))
        }
        Ok(_) => {
            let path = path.canonicalize()?;
            if path.starts_with("/private/tmp") || path.starts_with("/private/var/tmp") {
                return Err(unavailable(
                    "Personal skills must be stored outside global temporary directories.",
                ));
            }
            Ok(Some(path))
        }
    }
}

fn filesystem_entries(
    capture: &Path,
    repository: &Path,
    scratch: &Path,
    global_skills_root: Option<&Path>,
) -> Result<Vec<(String, &'static str)>, WorkbenchError> {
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
    if let Some(root) = global_skills_root {
        entries.push((root.to_string_lossy().into_owned(), "read"));
    }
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
    Ok(entries)
}

/// Resolves the user-owned Codex skill directory without granting access to the rest of home.
fn configured_global_skills_root() -> Result<Option<PathBuf>, WorkbenchError> {
    global_skills_root(std::env::var_os("CODEX_HOME"), std::env::var_os("HOME"))
}

fn global_skills_root(
    codex_home: Option<OsString>,
    home: Option<OsString>,
) -> Result<Option<PathBuf>, WorkbenchError> {
    let Some(codex_home) = codex_home
        .map(PathBuf::from)
        .or_else(|| home.map(PathBuf::from).map(|home| home.join(".codex")))
    else {
        return Ok(None);
    };
    if !codex_home.is_absolute() {
        return Err(unavailable("The configured Codex home must be absolute."));
    }
    let skills = codex_home.join("skills");
    let metadata = match std::fs::metadata(&skills) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_dir() {
        return Err(unavailable(
            "The configured global Codex skills path is not a directory.",
        ));
    }
    let skills = skills.canonicalize()?;
    if skills.starts_with("/private/tmp") || skills.starts_with("/private/var/tmp") {
        return Err(unavailable(
            "Global Codex skills must be stored outside global temporary directories.",
        ));
    }
    Ok(Some(skills))
}
pub(super) fn verify_integrations(
    transport: &mut Transport,
    cwd: &Path,
) -> Result<Value, WorkbenchError> {
    let config = transport.request("config/read", json!({"cwd":cwd,"includeLayers":false}))?;
    let settings = &config["config"];
    // Codex configuration owns which capabilities are available. Retain a redacted capability
    // boundary so a changed integration setup requires an explicit new conversation context.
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
    let mcp_servers = settings["mcp_servers"]
        .as_object()
        .map(|servers| {
            Value::Object(
                servers
                    .iter()
                    .map(|(name, server)| {
                        (name.clone(), json!({"enabled": server["enabled"] != false}))
                    })
                    .collect(),
            )
        })
        .unwrap_or(Value::Null);
    boundary.insert("mcp_servers".to_owned(), mcp_servers);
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
    fn base_overrides_preserve_codex_capability_configuration() {
        let overrides = base_overrides();
        assert!(!overrides.iter().any(|(key, _)| {
            key == "web_search"
                || key == "skills.config"
                || key.starts_with("mcp_servers.")
                || key.starts_with("features.")
        }));
    }

    #[test]
    fn run_overrides_apply_explicit_capability_switches() {
        let configuration = AgentConfiguration {
            executable_path: "/fixture/provider".into(),
            model: "fixture".into(),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: false,
            plugins_enabled: false,
            skills_enabled: false,
            debug_diagnostics: false,
        };
        let base = std::env::temp_dir().join(format!("peer-capabilities-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let overrides = run_overrides(
            Vec::new(),
            &base.join("capture"),
            &base.join("repository"),
            &base.join("scratch"),
            &configuration,
        )
        .unwrap();
        std::fs::remove_dir_all(base).unwrap();
        assert!(overrides.contains(&("mcp_servers".into(), "{}".into())));
        assert!(overrides.contains(&("features.plugins".into(), "false".into())));
        assert!(overrides.contains(&("orchestrator.skills.enabled".into(), "false".into())));
    }

    #[test]
    fn global_skills_use_codex_home_then_home_and_require_a_safe_directory() {
        let base = std::env::temp_dir().join(format!("peer-skills-{}", uuid::Uuid::new_v4()));
        let codex_home = base.join("configured");
        let fallback_home = base.join("fallback");
        std::fs::create_dir_all(codex_home.join("skills")).unwrap();
        std::fs::create_dir_all(fallback_home.join(".codex/skills")).unwrap();

        let configured = global_skills_root(
            Some(codex_home.clone().into_os_string()),
            Some(fallback_home.clone().into_os_string()),
        )
        .unwrap()
        .unwrap();
        let fallback = global_skills_root(None, Some(fallback_home.into_os_string()))
            .unwrap()
            .unwrap();

        assert_eq!(
            configured,
            codex_home.join("skills").canonicalize().unwrap()
        );
        assert!(fallback.ends_with(".codex/skills"));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn global_skills_are_read_only_in_the_filesystem_profile() {
        let skills = Path::new("/Users/fixture/.codex/skills");
        let entries = filesystem_entries(
            Path::new("/capture"),
            Path::new("/repository"),
            Path::new("/scratch"),
            Some(skills),
        )
        .unwrap();

        assert!(entries.contains(&(skills.to_string_lossy().into_owned(), "read")));
        assert!(!entries.contains(&(skills.to_string_lossy().into_owned(), "write")));
    }

    #[test]
    fn runtime_roots_include_global_skills_only_when_enabled() {
        let mut configuration = AgentConfiguration {
            executable_path: "/fixture/provider".into(),
            model: "fixture".into(),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: false,
            debug_diagnostics: false,
        };
        let repository = Path::new("/repository");
        let capture = Path::new("/capture");

        assert_eq!(
            runtime_workspace_roots(repository, capture, &configuration).unwrap(),
            vec![repository.to_owned(), capture.to_owned()]
        );

        configuration.skills_enabled = true;
        let roots = runtime_workspace_roots(repository, capture, &configuration).unwrap();
        let mut expected = vec![repository.to_owned(), capture.to_owned()];
        if let Some(skills) = configured_global_skills_root().unwrap() {
            expected.push(skills);
        }
        if let Some(skills) = personal_agent_skills_root().unwrap()
            && !expected.contains(&skills)
        {
            expected.push(skills);
        }
        assert_eq!(roots, expected);
    }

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
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        verify_runtime(
            &executable,
            &base.join("scratch"),
            &configuration,
            &cancellation,
        )
        .unwrap();
        let discovery = discover(
            &executable,
            &base.join("repo/spec"),
            &base.join("scratch"),
            &cancellation,
            false,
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
            false,
        )
        .unwrap();
        verify_integrations(&mut transport, &base.join("repo/spec")).unwrap();
        let runtime_workspace_roots =
            runtime_workspace_roots(&base.join("repo"), &base.join("capture"), &configuration)
                .unwrap();
        let thread = transport
            .request(
                "thread/start",
                json!({
                    "cwd":base.join("repo/spec"), "model":configuration.model,
                    "approvalPolicy":"never", "permissions":"peer-ask",
                    "runtimeWorkspaceRoots":runtime_workspace_roots,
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
