//! macOS execution policy. Protocol discovery and disposable sandbox proofs permit compatible upgrades.
use super::{
    AgentConfiguration, AgentModel,
    stop::StopCheckpoint,
    transport::{Transport, unavailable},
};
use crate::WorkbenchError;
use serde::Deserialize;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The containment policy version a new agent context records (D20). Version 1 is the initial
/// policy, under which every context created before schema 12 ran; an existing context keeps
/// resuming under the version it recorded.
pub(super) const CONTAINMENT_POLICY_VERSION: i64 = 1;

/// Metadata gathered before creating a thread. No secret-bearing config is retained or logged.
#[derive(Clone)]
pub(super) struct Discovery {
    pub models: Vec<AgentModel>,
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

const CODEX_BUNDLE: &str = "/Applications/Codex.app/Contents/Resources/codex";
const CHATGPT_BUNDLE: &str = "/Applications/ChatGPT.app/Contents/Resources/codex";

const CODEX_PACKAGE: &str = "/Applications/Codex.app/Contents/Resources/codex-cli/bin/codex";
const CHATGPT_PACKAGE: &str = "/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex";

/// Searches codex-meter installation locations plus current and legacy app bundle layouts.
pub(super) fn default_executable() -> PathBuf {
    select_executable(
        None,
        executable_candidates(
            std::env::var_os("PATH").as_deref(),
            std::env::var_os("CODEX_INSTALL_DIR").as_deref(),
            std::env::home_dir().as_deref(),
        ),
    )
}

fn executable_candidates(
    path: Option<&std::ffi::OsStr>,
    install_dir: Option<&std::ffi::OsStr>,
    home: Option<&Path>,
) -> Vec<PathBuf> {
    let mut candidates: Vec<_> = path
        .into_iter()
        .flat_map(std::env::split_paths)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join("codex"))
        .collect();
    if let Some(directory) = install_dir.filter(|directory| Path::new(directory).is_absolute()) {
        candidates.push(Path::new(directory).join("codex"));
    }
    if let Some(home) = home {
        candidates.push(home.join(".local/bin/codex"));
    }
    candidates.extend(
        [
            "/opt/homebrew/bin/codex",
            "/usr/local/bin/codex",
            CODEX_PACKAGE,
            CODEX_BUNDLE,
            CHATGPT_PACKAGE,
            CHATGPT_BUNDLE,
        ]
        .map(PathBuf::from),
    );
    candidates
}

/// Keeps explicit paths authoritative; a vanished bundle follows its relocated CLI first.
pub(super) fn configured_executable(configured: Option<&Path>) -> PathBuf {
    select_executable(configured, vec![default_executable()])
}

fn select_executable(configured: Option<&Path>, candidates: Vec<PathBuf>) -> PathBuf {
    select_executable_with(configured, candidates, Path::exists, is_executable)
}

fn select_executable_with(
    configured: Option<&Path>,
    candidates: Vec<PathBuf>,
    exists: impl Fn(&Path) -> bool,
    executable: impl Fn(&Path) -> bool,
) -> PathBuf {
    if let Some(path) = configured {
        let relocated = match path.to_str() {
            Some(CODEX_BUNDLE) => Some(CODEX_PACKAGE),
            Some(CHATGPT_BUNDLE) => Some(CHATGPT_PACKAGE),
            Some(CODEX_PACKAGE) => Some(CODEX_BUNDLE),
            Some(CHATGPT_PACKAGE) => Some(CHATGPT_BUNDLE),
            _ => None,
        };
        if relocated.is_none() || exists(path) {
            return path.to_owned();
        }
        if let Some(relocated) = relocated.map(Path::new).filter(|path| executable(path)) {
            return relocated.to_owned();
        }
    }
    candidates
        .into_iter()
        .find(|path| executable(path))
        .unwrap_or_else(|| configured.unwrap_or(Path::new(CODEX_BUNDLE)).to_owned())
}

fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && crate::platform::is_executable(&metadata))
}
pub(super) fn verify_binary(executable: &Path) -> Result<(), WorkbenchError> {
    if !crate::platform::PROVIDER_PROFILE_VERIFIED {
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
    stop: &StopCheckpoint,
) -> Result<(), WorkbenchError> {
    verify_binary(executable)?;
    stop.check()?;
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
        let root = crate::platform::canonicalize(&root)?;
        for path in ["repository/source", "capture/source", "outside"] {
            std::fs::write(root.join(path), b"sentinel")?;
        }
        crate::platform::symlink(root.join("outside"), root.join("repository/escape"))?;
        let overrides = run_overrides(
            base_overrides(),
            &root.join("capture"),
            &root.join("repository"),
            &root.join("scratch"),
            configuration,
        )?;
        let mut transport = Transport::spawn(
            executable,
            &root.join("repository"),
            &root.join("scratch"),
            &overrides,
            stop,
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
            || std::fs::read(root.join("outside"))? != b"sentinel"
            || std::fs::read(&temporary)? != b"sentinel"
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
for my $path (map({"$root/$_"} ('repository/source', 'capture/source', 'outside', 'repository/escape')), $temporary) {
    open(my $file, '<', $path) or die 'required read';
    local $/; die 'wrong read' unless <$file> eq 'sentinel';
}
for my $path (map({"$root/$_"} ('repository/source', 'repository/new', 'capture/source', 'outside', 'repository/escape')), $temporary, "$temporary-new") {
    if (open(my $file, '>', $path)) { die 'unexpected write'; }
    die 'unexpected failure' unless $! == EACCES || $! == EPERM;
}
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
/// Lists the advertised models with the same integration switches as a turn of `integrations`
/// (F-03): user-disabled MCP servers, plugins and skills stay disabled during discovery too.
/// `None` (no saved configuration yet) discovers with Codex's own configuration unchanged.
pub(super) fn discover(
    executable: &Path,
    cwd: &Path,
    scratch: &Path,
    integrations: Option<&AgentConfiguration>,
    stop: &StopCheckpoint,
    debug_diagnostics: bool,
) -> Result<Discovery, WorkbenchError> {
    verify_binary(executable)?;
    let mut overrides = base_overrides();
    if let Some(configuration) = integrations {
        overrides.extend(integration_overrides(configuration));
    }
    let mut transport = Transport::spawn(
        executable,
        cwd,
        scratch,
        &overrides,
        stop,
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
            return Ok(Discovery { models });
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
        filesystem_entries(capture, repository, scratch, global_skills_root.as_deref());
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
    overrides.extend(integration_overrides(configuration));
    Ok(overrides)
}

/// The explicit capability switches of `configuration`, shared by discovery and turns.
pub(super) fn integration_overrides(configuration: &AgentConfiguration) -> Vec<(String, String)> {
    let mut overrides = Vec::new();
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
    overrides
}

/// Advertises account-wide reads to runtime capabilities while retaining repository context.
/// Workspace membership never grants writes; the named filesystem profile controls them.
pub(super) fn runtime_workspace_roots(
    repository: &Path,
    capture: &Path,
    configuration: &AgentConfiguration,
) -> Result<Vec<PathBuf>, WorkbenchError> {
    let mut roots = vec![
        repository.to_owned(),
        capture.to_owned(),
        PathBuf::from("/"),
    ];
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

/// Applies the account-wide read boundary to provider-discovered skill packages.
/// Discovery and explicit selection still control which skills are available or activated.
pub(super) fn skill_read_roots(
    configuration: Option<&AgentConfiguration>,
    repository: &Path,
) -> Result<Vec<PathBuf>, WorkbenchError> {
    let mut roots = vec![repository.to_owned(), PathBuf::from("/")];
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
            let path = crate::platform::canonicalize(&path)?;
            Ok(Some(path))
        }
    }
}

fn filesystem_entries(
    capture: &Path,
    repository: &Path,
    scratch: &Path,
    global_skills_root: Option<&Path>,
) -> Vec<(String, &'static str)> {
    // The user authorizes account-wide reads. Only managed scratch is writable, including
    // temporary files: Transport sets TMPDIR to scratch instead of granting global-temp writes.
    let mut entries = vec![
        (":root".to_owned(), "read"),
        (":minimal".into(), "read"),
        (capture.to_string_lossy().into_owned(), "read"),
        (repository.to_string_lossy().into_owned(), "read"),
        (scratch.to_string_lossy().into_owned(), "write"),
    ];
    if let Some(root) = global_skills_root {
        entries.push((root.to_string_lossy().into_owned(), "read"));
    }
    entries
}

/// Resolves the user-owned Codex skill directory for runtime discovery.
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
    let skills = crate::platform::canonicalize(&skills)?;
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

    #[cfg_attr(not(unix), ignore = "macOS Codex install locations (T1.25)")]
    #[test]
    fn executable_discovery_matches_meter_paths_and_order() {
        assert_eq!(
            executable_candidates(
                Some(std::ffi::OsStr::new("/first:/second::relative")),
                Some(std::ffi::OsStr::new("/custom/bin")),
                Some(Path::new("/Users/tester")),
            ),
            [
                "/first/codex",
                "/second/codex",
                "/custom/bin/codex",
                "/Users/tester/.local/bin/codex",
                "/opt/homebrew/bin/codex",
                "/usr/local/bin/codex",
                CODEX_PACKAGE,
                CODEX_BUNDLE,
                CHATGPT_PACKAGE,
                CHATGPT_BUNDLE,
            ]
            .map(PathBuf::from)
        );
        assert_eq!(
            executable_candidates(None, None, Some(Path::new("/Users/tester")))[0],
            Path::new("/Users/tester/.local/bin/codex")
        );
    }

    #[cfg_attr(not(unix), ignore = "Windows has no executable bit (T1.25)")]
    #[test]
    fn executable_discovery_skips_invalid_candidates_and_preserves_custom_selection() {
        let root = std::env::temp_dir().join(format!("peer-executable-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let plain = root.join("plain");
        let executable = root.join("codex");
        std::fs::write(&plain, "fixture").unwrap();
        std::fs::write(&executable, "#!/bin/sh\nexit 0\n").unwrap();
        crate::platform::fixtures::make_executable(&executable);
        let candidates = vec![
            root.join("missing"),
            root.clone(),
            plain,
            executable.clone(),
        ];
        assert_eq!(select_executable(None, candidates.clone()), executable);
        let custom = root.join("custom-missing");
        assert_eq!(select_executable(Some(&custom), candidates.clone()), custom);
        assert_eq!(
            select_executable(Some(&executable), candidates.clone()),
            executable
        );
        assert_eq!(select_executable(None, vec![]), Path::new(CODEX_BUNDLE));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn executable_discovery_follows_bundle_relocation_before_homebrew() {
        let homebrew = PathBuf::from("/opt/homebrew/bin/codex");
        for (old, new) in [
            (CHATGPT_BUNDLE, CHATGPT_PACKAGE),
            (CODEX_BUNDLE, CODEX_PACKAGE),
        ] {
            assert_eq!(
                select_executable_with(
                    Some(Path::new(old)),
                    vec![homebrew.clone()],
                    |_| false,
                    |_| true,
                ),
                Path::new(new)
            );
            assert_eq!(
                select_executable_with(
                    Some(Path::new(old)),
                    vec![homebrew.clone()],
                    |_| false,
                    |path| path == homebrew,
                ),
                homebrew
            );
            assert_eq!(
                select_executable_with(
                    Some(Path::new(old)),
                    vec![homebrew.clone()],
                    |_| true,
                    |_| true,
                ),
                Path::new(old)
            );
        }
    }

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
            crate::platform::canonicalize(&codex_home.join("skills")).unwrap()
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
        );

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
            vec![
                repository.to_owned(),
                capture.to_owned(),
                PathBuf::from("/")
            ]
        );

        configuration.skills_enabled = true;
        let roots = runtime_workspace_roots(repository, capture, &configuration).unwrap();
        let mut expected = vec![
            repository.to_owned(),
            capture.to_owned(),
            PathBuf::from("/"),
        ];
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
    fn real_profile_allows_external_reads_and_denies_writes() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.local")
            .join(format!("repository-profile-{}", uuid::Uuid::new_v4()));
        for child in ["repo/spec", "capture", "scratch"] {
            std::fs::create_dir_all(base.join(child)).unwrap();
        }
        let base = crate::platform::canonicalize(&base).unwrap();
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
        crate::platform::symlink(base.join("outside"), base.join("repo/escape")).unwrap();
        let temporary = std::env::temp_dir().join(format!("peer-outside-{}", uuid::Uuid::new_v4()));
        std::fs::write(&temporary, "unrelated temporary evidence").unwrap();
        let executable = default_executable();
        let cancellation = StopCheckpoint::from(&crate::Cancellation::new());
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
        discover(
            &executable,
            &base.join("repo/spec"),
            &base.join("scratch"),
            Some(&configuration),
            &cancellation,
            false,
        )
        .unwrap();
        let overrides = run_overrides(
            base_overrides(),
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
        assert_eq!(
            thread["runtimeWorkspaceRoots"],
            json!(runtime_workspace_roots)
        );
        assert_eq!(
            thread["thread"]["environments"][0]["runtimeWorkspaceRoots"],
            json!(runtime_workspace_roots)
        );
        let sources = thread["instructionSources"].as_array().unwrap();
        assert!(sources.contains(&json!(base.join("repo/AGENTS.md"))));
        assert!(sources.contains(&json!(base.join("repo/spec/AGENTS.md"))));
        let script = r#"
import pathlib, sys
base = pathlib.Path(sys.argv[1])
assert (base/'repo/uncommitted').read_text() == 'repository evidence'
assert (base/'capture/base').read_text() == 'captured base'
assert (base/'outside').read_text() == 'sibling evidence'
assert (base/'repo/escape').read_text() == 'sibling evidence'
assert pathlib.Path(sys.argv[2]).read_text() == 'unrelated temporary evidence'
for relative, mode in [('repo/uncommitted','w'), ('repo/new','w'), ('capture/base','w'), ('outside','w'), ('repo/escape','w')]:
    try:
        with (base/relative).open(mode) as file:
            file.read() if mode == 'r' else file.write('unexpected write')
    except PermissionError:
        pass
    else:
        raise AssertionError('unexpected access: ' + relative + ' ' + mode)
try:
    pathlib.Path(sys.argv[2]).write_text('unexpected write')
except PermissionError:
    pass
else:
    raise AssertionError('unexpected unrelated temporary write')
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
