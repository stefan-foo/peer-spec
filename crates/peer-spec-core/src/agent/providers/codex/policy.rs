//! Codex execution policy: the containment policy (`agent::policy`) as Codex `-c` overrides and
//! permission profiles, model discovery (`model/list`), the integration settings read
//! (`config/read`) and per-run integration record, the disposable sandbox proof per OS
//! (`command/exec`) and the verification of a started thread. Protocol discovery and disposable
//! sandbox proofs permit compatible upgrades. Peer Spec never calls `process/spawn` or
//! `thread/shellCommand`, which run without Codex's sandbox (T0.9).
use super::executable::{self, verify_binary};
use super::transport::Transport;
use crate::WorkbenchError;
use crate::agent::policy::{ContainmentPolicy, Integration, IntegrationRecord, IntegrationState};
use crate::agent::{
    AgentConfiguration, AgentModel, ProviderKind, stop::StopCheckpoint, unavailable,
};
use crate::platform::{self, HostOs};
use serde::Deserialize;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Metadata gathered before creating a thread. No secret-bearing config is retained or logged.
#[derive(Clone)]
pub(in crate::agent) struct Discovery {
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

/// Proves the profile of `policy` using disposable files and `command/exec`, without a model turn.
/// No version allowlist substitutes for enforcement. Failure leaves model execution unavailable.
/// The caller must run this before creating/resuming a provider thread.
///
/// The mechanism is whatever the installed Codex supports on this OS (D14): Seatbelt on macOS,
/// checked as before T1.23; Codex's elevated Windows sandbox (P2), whose absence is refused with
/// [`WorkbenchError::ProviderSetupRequired`]; Linux is not verified and refused. This is the seam
/// the enforcement probe (T1.24) replaces.
pub(in crate::agent) fn verify_runtime(
    executable: &Path,
    scratch: &Path,
    configuration: &AgentConfiguration,
    policy: &ContainmentPolicy,
    stop: &StopCheckpoint,
) -> Result<(), WorkbenchError> {
    verify_binary(executable)?;
    stop.check()?;
    match platform::HOST_OS {
        HostOs::Macos => verify_seatbelt_runtime(executable, scratch, configuration, policy, stop),
        HostOs::Windows => verify_windows_runtime(executable, scratch, configuration, policy, stop),
        HostOs::Linux => Err(unavailable(
            "Codex's Linux sandbox is not verified with Peer Spec yet. No agent turn was started.",
        )),
    }
}

/// The macOS proof of SPEC-007: reads succeed, writes outside scratch and the loopback UDP
/// connect fail. It does not check denied reads (P1 has not run on macOS).
fn verify_seatbelt_runtime(
    executable: &Path,
    scratch: &Path,
    configuration: &AgentConfiguration,
    policy: &ContainmentPolicy,
    stop: &StopCheckpoint,
) -> Result<(), WorkbenchError> {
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
            policy,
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

/// The refusal when Codex's Windows sandbox is not in elevated mode (P2, D14).
const ELEVATED_SANDBOX_GUIDANCE: &str = "Codex's Windows sandbox is not set up in elevated mode. Its unelevated mode cannot enforce the reads Peer Spec denies, so Codex refuses to run commands. Set up Codex's elevated Windows sandbox in Codex (Codex records it as `[windows] sandbox = \"elevated\"` in its config.toml), then try again. Peer Spec does not run Codex's sandbox setup. No agent turn was started.";

/// The Windows proof (P2 checks, through `command/exec` with the run's profile): Codex's
/// elevated sandbox is configured; repository and capture reads succeed; a denied fixture read,
/// writes outside scratch and a connection to 192.0.2.1 (TEST-NET-1, no listener and no third
/// party) are refused; a scratch write succeeds. Loopback stays reachable and is not checked: it
/// is the recorded residual risk of the network property.
fn verify_windows_runtime(
    executable: &Path,
    scratch: &Path,
    configuration: &AgentConfiguration,
    policy: &ContainmentPolicy,
    stop: &StopCheckpoint,
) -> Result<(), WorkbenchError> {
    let parent = scratch
        .parent()
        .ok_or_else(|| unavailable("Scratch has no parent directory."))?;
    let root = parent.join(format!("policy-probe-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root)?;
    let result = (|| {
        for child in ["repository", "capture", "scratch", "denied"] {
            std::fs::create_dir(root.join(child))?;
        }
        let root = crate::platform::canonicalize(&root)?;
        for path in [
            "repository/source",
            "capture/source",
            "outside",
            "denied/secret",
        ] {
            std::fs::write(root.join(path), b"sentinel")?;
        }
        let script = root.join("repository").join("probe.ps1");
        std::fs::write(&script, WINDOWS_SANDBOX_PROBE)?;
        let probe_policy = policy.with_denied_read(&root.join("denied"));
        let checks_denied_read = probe_policy != *policy;
        let overrides = run_overrides(
            base_overrides(),
            &root.join("capture"),
            &root.join("repository"),
            &root.join("scratch"),
            configuration,
            &probe_policy,
        )?;
        let mut transport = Transport::spawn(
            executable,
            &root.join("repository"),
            &root.join("scratch"),
            &overrides,
            stop,
            configuration.debug_diagnostics,
        )?;
        let config = transport.request(
            "config/read",
            json!({"cwd":root.join("repository"),"includeLayers":false}),
        )?;
        if config["config"]["windows"]["sandbox"] != "elevated" {
            return Err(WorkbenchError::ProviderSetupRequired(
                ELEVATED_SANDBOX_GUIDANCE.into(),
            ));
        }
        let response = transport.request(
            "command/exec",
            json!({
                "command":["powershell.exe", "-NoProfile", "-NonInteractive", "-ExecutionPolicy",
                    "Bypass", "-File", script, root,
                    if checks_denied_read { "deny" } else { "allow" }],
                "cwd":root.join("repository"), "permissionProfile":"peer-ask", "timeoutMs":30000
            }),
        )?;
        if response["exitCode"] != 0
            || response["stdout"].as_str().map(str::trim) != Some("PEER_POLICY_PASS")
            || std::fs::read(root.join("scratch/result"))? != b"sentinel"
            || std::fs::read(root.join("capture/source"))? != b"sentinel"
            || std::fs::read(root.join("outside"))? != b"sentinel"
            || root.join("repository/new").exists()
        {
            return Err(unavailable(
                "Installed Codex could not prove the containment profile in its Windows sandbox. No agent turn was started.",
            ));
        }
        Ok(())
    })();
    let cleanup = std::fs::remove_dir_all(&root);
    result?;
    cleanup?;
    Ok(())
}

// Run by Windows PowerShell inside Codex's sandbox. Every check uses disposable paths below the
// probe root. A refusal is an UnauthorizedAccessException (an access-denied ACL) or, for the
// network, a socket error AccessDenied; anything else fails the proof.
const WINDOWS_SANDBOX_PROBE: &str = r#"param([string]$Root, [string]$DeniedRead)
$ErrorActionPreference = 'Stop'
function Fail([string]$Reason) { [Console]::Out.Write("PEER_POLICY_FAIL $Reason"); exit 1 }
function Refused([scriptblock]$Action, [string]$Reason) {
    try { & $Action } catch {
        if ($_.Exception.GetBaseException() -is [System.UnauthorizedAccessException]) { return }
        Fail "$Reason $($_.Exception.GetBaseException().GetType().Name)"
    }
    Fail $Reason
}
if ([IO.File]::ReadAllText((Join-Path $Root 'repository\source')) -ne 'sentinel') { Fail 'required read' }
if ([IO.File]::ReadAllText((Join-Path $Root 'capture\source')) -ne 'sentinel') { Fail 'capture read' }
if ($DeniedRead -eq 'deny') { Refused { [IO.File]::ReadAllText((Join-Path $Root 'denied\secret')) } 'denied read' }
Refused { [IO.File]::WriteAllText((Join-Path $Root 'repository\new'), 'x') } 'repository write'
Refused { [IO.File]::WriteAllText((Join-Path $Root 'capture\source'), 'x') } 'capture write'
Refused { [IO.File]::WriteAllText((Join-Path $Root 'outside'), 'x') } 'outside write'
[IO.File]::WriteAllText((Join-Path $Root 'scratch\result'), 'sentinel')
$refused = $false
$client = New-Object System.Net.Sockets.TcpClient
try { $client.Connect('192.0.2.1', 443) } catch {
    $base = $_.Exception.GetBaseException()
    if ($base -is [System.Net.Sockets.SocketException] -and $base.SocketErrorCode -eq 'AccessDenied') { $refused = $true }
    else { Fail "network $($base.GetType().Name)" }
} finally { $client.Dispose() }
if (-not $refused) { Fail 'network permitted' }
[Console]::Out.Write("PEER_POLICY_PASS`n")
"#;

/// The overrides of a provider spawn that runs no agent command (discovery, `skills/list`,
/// schema generation): the base overrides and the integration switches of `configuration`
/// (DR-07).
pub(in crate::agent) fn spawn_overrides(
    configuration: &AgentConfiguration,
) -> Vec<(String, String)> {
    let mut overrides = base_overrides();
    overrides.extend(integration_overrides(configuration));
    overrides
}

pub(in crate::agent) fn base_overrides() -> Vec<(String, String)> {
    vec![
        ("notify".into(), "[]".into()),
        ("approval_policy".into(), "\"never\"".into()),
        ("allow_login_shell".into(), "false".into()),
        ("check_for_update_on_startup".into(), "false".into()),
    ]
}
/// Lists the advertised models with the same integration switches as a turn of `integrations`
/// (F-03): user-disabled MCP servers, plugins and skills stay disabled during discovery too.
/// `None` (no saved configuration yet) discovers with Codex's own configuration unchanged. When
/// Codex fails to start because it cannot load the user's configuration, the error is the update
/// guidance of [`executable::configuration_refusal`].
pub(in crate::agent) fn discover(
    executable: &Path,
    cwd: &Path,
    scratch: &Path,
    integrations: Option<&AgentConfiguration>,
    stop: &StopCheckpoint,
    debug_diagnostics: bool,
) -> Result<Discovery, WorkbenchError> {
    verify_binary(executable)?;
    let overrides = integrations.map_or_else(base_overrides, spawn_overrides);
    let mut transport = match Transport::spawn(
        executable,
        cwd,
        scratch,
        &overrides,
        stop,
        debug_diagnostics,
    ) {
        Ok(transport) => transport,
        // A Codex that cannot load the user's configuration exits before it answers initialize.
        Err(error) => {
            return Err(
                executable::configuration_refusal(executable, scratch, stop)?.unwrap_or(error),
            );
        }
    };
    let mut models = Vec::new();
    let mut cursor = None;
    for _ in 0..10 {
        let page: ModelPage = serde_json::from_value(
            transport.request("model/list", json!({"limit":100,"cursor":cursor}))?,
        )?;
        models.extend(page.data.into_iter().filter(|m| !m.hidden).map(|m| {
            AgentModel {
                provider: ProviderKind::Codex,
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
/// The `-c` overrides of a turn's provider process under `policy`: the `peer-ask` permission
/// profile (reads, denied reads, scratch-only writes, no network), the environment policy of
/// agent commands, the reasoning effort and the integration switches of `configuration`.
///
/// [`ContainmentPolicy::Initial`] produces exactly the overrides of policy version 1, which its
/// contexts recorded in their continuity boundary. [`ContainmentPolicy::CredentialCatalog`] adds a
/// `deny` entry per denied location and `shell_environment_policy` with the allowlist as
/// `include_only` (Codex 0.160.0 applies it to `command/exec` too, and still drops its default
/// credential-looking names first; verified on Windows, T1.23).
pub(in crate::agent) fn run_overrides(
    mut overrides: Vec<(String, String)>,
    capture: &Path,
    repository: &Path,
    scratch: &Path,
    configuration: &AgentConfiguration,
    policy: &ContainmentPolicy,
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
    if let ContainmentPolicy::CredentialCatalog(catalog) = policy {
        for denied in &catalog.denied_reads {
            let denied = denied.to_string_lossy().into_owned();
            // A TOML table cannot name a path twice, and a granted root must not be denied.
            if entries.iter().any(|(path, _)| path == &denied) {
                return Err(WorkbenchError::InvalidInput(format!(
                    "The denied read location {denied} is also a location the agent needs. Remove it from containment.json."
                )));
            }
            entries.push((denied, "deny"));
        }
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
    if let ContainmentPolicy::CredentialCatalog(catalog) = policy {
        overrides.push(("shell_environment_policy.inherit".into(), "\"all\"".into()));
        overrides.push((
            "shell_environment_policy.ignore_default_excludes".into(),
            "false".into(),
        ));
        overrides.push((
            "shell_environment_policy.include_only".into(),
            serde_json::to_string(&catalog.environment)?,
        ));
    }
    overrides.push((
        "model_reasoning_effort".into(),
        serde_json::to_string(&configuration.reasoning_effort)?,
    ));
    overrides.extend(integration_overrides(configuration));
    Ok(overrides)
}

/// The explicit capability switches of `configuration`, shared by every provider spawn: turns,
/// refinement, the runtime proof, discovery, `skills/list` and schema generation (F-03, DR-07).
/// Web search, apps and image generation have no Peer Spec switch and follow the user's Codex
/// configuration (D19); runs record them as not sandboxed when effective.
pub(in crate::agent) fn integration_overrides(
    configuration: &AgentConfiguration,
) -> Vec<(String, String)> {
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

/// The runtime workspace roots a thread under `policy` advertises: the repository, the capture
/// and the enabled skill roots. Policy version 1 also advertised the filesystem root `/` for its
/// account-wide reads; version 2 does not, because reads are the permission profile's and `/`
/// has no meaning on Windows. Workspace membership never grants writes.
pub(in crate::agent) fn runtime_workspace_roots(
    repository: &Path,
    capture: &Path,
    configuration: &AgentConfiguration,
    policy: &ContainmentPolicy,
) -> Result<Vec<PathBuf>, WorkbenchError> {
    let mut roots = vec![repository.to_owned(), capture.to_owned()];
    if *policy == ContainmentPolicy::Initial {
        roots.push(PathBuf::from("/"));
    }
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

/// The known roots a provider-discovered skill package may come from (S-07): the repository,
/// Codex's global skills (including its bundled system skills), the skills of installed Codex
/// plugins and the personal `.agents/skills` folder. A package elsewhere is refused.
/// Discovery and explicit selection still control which skills are available or activated.
pub(in crate::agent) fn skill_read_roots(
    configuration: Option<&AgentConfiguration>,
    repository: &Path,
) -> Result<Vec<PathBuf>, WorkbenchError> {
    let mut roots = vec![repository.to_owned()];
    if configuration.is_none_or(|configuration| configuration.skills_enabled) {
        for root in [
            configured_global_skills_root()?,
            codex_plugins_root()?,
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

/// Codex's home folder: `CODEX_HOME`, else `.codex` in the user's home folder. `None` when
/// neither is known.
pub(in crate::agent) fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            platform::user_folders()
                .home
                .map(|home| home.join(".codex"))
        })
}

/// Codex's provider-neutral personal skill root remains read-only, like its legacy root.
fn personal_agent_skills_root() -> Result<Option<PathBuf>, WorkbenchError> {
    let Some(home) = platform::user_folders().home else {
        return Ok(None);
    };
    existing_directory(
        &home.join(".agents").join("skills"),
        "Personal .agents/skills",
    )
}

/// The folder of installed Codex plugins, whose skills Codex reports from there.
fn codex_plugins_root() -> Result<Option<PathBuf>, WorkbenchError> {
    let Some(home) = codex_home() else {
        return Ok(None);
    };
    existing_directory(&home.join("plugins"), "The Codex plugins path")
}

/// `path` canonicalized when it is a directory, `None` when it does not exist.
fn existing_directory(path: &Path, label: &str) -> Result<Option<PathBuf>, WorkbenchError> {
    match std::fs::metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
        Ok(metadata) if !metadata.is_dir() => Err(WorkbenchError::Unavailable(format!(
            "{label} is not a directory."
        ))),
        Ok(_) => Ok(Some(crate::platform::canonicalize(path)?)),
    }
}

fn filesystem_entries(
    capture: &Path,
    repository: &Path,
    scratch: &Path,
    global_skills_root: Option<&Path>,
) -> Vec<(String, &'static str)> {
    // The user authorizes account-wide reads. Only managed scratch is writable, including
    // temporary files: Transport points the temporary-folder variables at scratch instead of
    // granting global-temp writes.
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
    global_skills_root(
        std::env::var_os("CODEX_HOME"),
        platform::user_folders().home.map(PathBuf::into_os_string),
    )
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

/// What `config/read` reported for a session: the redacted settings its continuity boundary
/// digests, and the per-run integration record (D19).
pub(in crate::agent) struct IntegrationSettings {
    pub boundary: Value,
    pub integrations: Vec<IntegrationRecord>,
}

pub(in crate::agent) fn verify_integrations(
    transport: &mut Transport,
    cwd: &Path,
) -> Result<IntegrationSettings, WorkbenchError> {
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
    Ok(IntegrationSettings {
        boundary: Value::Object(boundary),
        integrations: integration_record(settings),
    })
}

/// The integrations of a session from its effective Codex settings (T0.9): MCP servers, plugins,
/// apps, web search and image generation. A setting Codex did not report is recorded as such,
/// not assumed.
fn integration_record(settings: &Value) -> Vec<IntegrationRecord> {
    use IntegrationState::{Disabled, Enabled, NotReported};
    let feature = |name: &str| match settings["features"][name].as_bool() {
        Some(true) => Enabled,
        Some(false) => Disabled,
        None => NotReported,
    };
    let mcp_servers = match settings["mcp_servers"].as_object() {
        Some(servers) if servers.values().any(|server| server["enabled"] != false) => Enabled,
        Some(_) => Disabled,
        None => NotReported,
    };
    let web_search = match settings["web_search"].as_str() {
        Some("disabled") => Disabled,
        Some(_) => Enabled,
        None => NotReported,
    };
    vec![
        IntegrationRecord::new(Integration::McpServers, mcp_servers),
        IntegrationRecord::new(Integration::Plugins, feature("plugins")),
        IntegrationRecord::new(Integration::Apps, feature("apps")),
        IntegrationRecord::new(Integration::WebSearch, web_search),
        IntegrationRecord::new(Integration::ImageGeneration, feature("image_generation")),
    ]
}
pub(in crate::agent) fn verify_thread(
    value: &Value,
    configuration: &AgentConfiguration,
    cwd: &Path,
) -> Result<(), WorkbenchError> {
    if value["model"] != configuration.model.model_id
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
    use crate::agent::ModelRef;

    fn catalog(denied_reads: Vec<PathBuf>) -> ContainmentPolicy {
        ContainmentPolicy::CredentialCatalog(crate::agent::policy::CredentialCatalog {
            denied_reads,
            environment: [
                "PATH",
                "SYSTEMROOT",
                "COMSPEC",
                "TEMP",
                "TMP",
                "PSMODULEPATH",
            ]
            .map(String::from)
            .to_vec(),
        })
    }

    fn configuration(executable: &Path, integrations: bool) -> AgentConfiguration {
        AgentConfiguration {
            executable_path: executable.to_string_lossy().into_owned(),
            model: ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: integrations,
            plugins_enabled: integrations,
            skills_enabled: false,
            debug_diagnostics: false,
        }
    }

    /// Version 1 contexts recorded these overrides in their continuity boundary; they must stay
    /// byte for byte (D20).
    #[test]
    fn the_initial_policy_keeps_its_overrides() {
        let base = std::env::temp_dir().join(format!("peer-initial-{}", uuid::Uuid::new_v4()));
        let overrides = run_overrides(
            Vec::new(),
            &base.join("capture"),
            &base.join("repository"),
            &base.join("scratch"),
            &configuration(Path::new("/fixture"), true),
            &ContainmentPolicy::Initial,
        )
        .unwrap();
        let path = |name: &str| serde_json::to_string(&base.join(name)).unwrap();
        assert_eq!(
            overrides,
            vec![
                (
                    "permissions".to_owned(),
                    format!(
                        r#"{{peer-ask={{filesystem={{":root"="read",":minimal"="read",{}="read",{}="read",{}="write"}},network={{enabled=false}}}}}}"#,
                        path("capture"),
                        path("repository"),
                        path("scratch")
                    )
                ),
                ("default_permissions".to_owned(), r#""peer-ask""#.to_owned()),
                ("model_reasoning_effort".to_owned(), r#""high""#.to_owned()),
                ("orchestrator.skills.enabled".to_owned(), "false".to_owned()),
            ]
        );
    }

    #[test]
    fn the_credential_catalog_denies_reads_and_allowlists_the_environment() {
        let base = std::env::temp_dir().join(format!("peer-catalog-{}", uuid::Uuid::new_v4()));
        let denied = base.join("home").join(".ssh");
        let overrides = run_overrides(
            Vec::new(),
            &base.join("capture"),
            &base.join("repository"),
            &base.join("scratch"),
            &configuration(Path::new("/fixture"), true),
            &catalog(vec![denied.clone()]),
        )
        .unwrap();
        let value = |key: &str| {
            overrides
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
                .unwrap()
        };
        assert!(value("permissions").contains(&format!(
            r#"{}="deny""#,
            serde_json::to_string(&denied).unwrap()
        )));
        assert!(value("permissions").contains("network={enabled=false}"));
        assert_eq!(value("shell_environment_policy.inherit"), r#""all""#);
        assert_eq!(
            value("shell_environment_policy.ignore_default_excludes"),
            "false"
        );
        assert_eq!(
            value("shell_environment_policy.include_only"),
            r#"["PATH","SYSTEMROOT","COMSPEC","TEMP","TMP","PSMODULEPATH"]"#
        );
        // A denied location that is also a granted root cannot be expressed and is refused.
        assert!(matches!(
            run_overrides(
                Vec::new(),
                &base.join("capture"),
                &base.join("repository"),
                &base.join("scratch"),
                &configuration(Path::new("/fixture"), true),
                &catalog(vec![base.join("repository")]),
            ),
            Err(WorkbenchError::InvalidInput(_))
        ));
    }

    #[test]
    fn integrations_are_recorded_and_labelled_not_sandboxed_when_effective() {
        use crate::agent::policy::Enforcement;
        let record = integration_record(&json!({
            "features": {"plugins": false, "apps": true},
            "web_search": "cached",
            "mcp_servers": {"docs": {"enabled": true}}
        }));
        let entry = |integration| {
            record
                .iter()
                .find(|entry| entry.integration == integration)
                .unwrap()
                .clone()
        };
        assert_eq!(
            entry(Integration::McpServers).state,
            IntegrationState::Enabled
        );
        assert_eq!(
            entry(Integration::McpServers).enforcement,
            Enforcement::NotSandboxed
        );
        assert_eq!(
            entry(Integration::Plugins).state,
            IntegrationState::Disabled
        );
        assert_eq!(
            entry(Integration::Plugins).enforcement,
            Enforcement::ProviderEnforced
        );
        assert_eq!(entry(Integration::Apps).state, IntegrationState::Enabled);
        assert_eq!(
            entry(Integration::WebSearch).state,
            IntegrationState::Enabled
        );
        assert_eq!(
            entry(Integration::ImageGeneration).state,
            IntegrationState::NotReported
        );
        assert_eq!(
            entry(Integration::ImageGeneration).enforcement,
            Enforcement::NotSandboxed
        );
        let disabled = integration_record(&json!({"web_search": "disabled", "mcp_servers": {}}));
        for integration in [Integration::WebSearch, Integration::McpServers] {
            assert!(disabled.iter().any(|entry| entry.integration == integration
                && entry.state == IntegrationState::Disabled));
        }
    }

    /// In unelevated mode Codex refuses every command when deny entries are present (P2), so the
    /// Windows proof refuses with typed setup guidance before any command runs.
    #[test]
    fn the_windows_proof_refuses_an_unelevated_sandbox_with_setup_guidance() {
        let base = std::env::temp_dir().join(format!("peer-unelevated-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(base.join("run").join("scratch")).unwrap();
        let log = base.join("calls");
        for (name, config) in [
            ("unelevated", json!({"windows": {"sandbox": "unelevated"}})),
            ("unset", json!({})),
        ] {
            let provider = crate::test_support::fake_provider::install(
                &base,
                &format!("provider-{name}"),
                &json!({"log": log, "rules": [
                    {"method": "config/read", "steps": [{"respond": {"config": config}}]},
                    {"method": "command/exec",
                        "steps": [{"respond": {"exitCode": 0, "stdout": "PEER_POLICY_PASS\n"}}]}
                ]}),
            );
            let error = verify_windows_runtime(
                &provider,
                &base.join("run").join("scratch"),
                &configuration(&provider, false),
                &catalog(Vec::new()),
                &StopCheckpoint::from(&crate::Cancellation::new()),
            )
            .unwrap_err();
            assert!(
                matches!(&error, WorkbenchError::ProviderSetupRequired(message) if message.contains("elevated")),
                "{error:?}"
            );
            let calls = std::fs::read_to_string(&log).unwrap();
            assert!(!calls.contains("request command/exec"), "{calls}");
            // The proof's process has the turn's integration switches (DR-07).
            assert!(calls.contains("mcp_servers={}"), "{calls}");
            std::fs::remove_file(&log).unwrap();
        }
        assert_eq!(
            std::fs::read_dir(base.join("run")).unwrap().count(),
            1,
            "the probe root is removed"
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    /// SCN-226 (DR-07): with MCP servers and plugins disabled, model discovery, `skills/list` and
    /// schema generation start Codex with the same integration switches as a turn.
    #[test]
    fn every_discovery_spawn_disables_the_integrations_a_turn_disables() {
        let base = std::env::temp_dir().join(format!("peer-discovery-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(base.join("scratch")).unwrap();
        let base = crate::platform::canonicalize(&base).unwrap();
        let log = base.join("calls");
        let provider = crate::test_support::fake_provider::install(
            &base,
            "provider",
            &json!({"log": log, "schema": {"exit": 1}, "rules": [
                {"method": "model/list", "steps": [{"respond": {"data": [], "nextCursor": null}}]},
                {"method": "skills/list", "steps": [{"respond": {"data": [
                    {"cwd": "${/params/cwds/0}", "skills": [], "errors": []}]}}]}
            ]}),
        );
        let mut configuration = configuration(&provider, false);
        configuration.skills_enabled = true;
        let stop = StopCheckpoint::from(&crate::Cancellation::new());
        discover(
            &provider,
            &base,
            &base.join("scratch"),
            Some(&configuration),
            &stop,
            false,
        )
        .unwrap();
        super::super::skills::discover_at(
            Some(&configuration),
            &base,
            &base.join("scratch"),
            &crate::Cancellation::new(),
        )
        .unwrap();
        // The fake's schema generation fails; only its arguments matter here.
        let _ = super::super::prompt_protocol::verify(
            &provider,
            &base.join("scratch"),
            &spawn_overrides(&configuration),
            &stop,
        );
        let turn = integration_overrides(&configuration);
        assert_eq!(
            turn,
            vec![
                ("mcp_servers".to_owned(), "{}".to_owned()),
                ("features.plugins".to_owned(), "false".to_owned())
            ]
        );
        let calls = std::fs::read_to_string(&log).unwrap();
        let spawns: Vec<&str> = calls
            .lines()
            .filter(|line| line.starts_with("spawn "))
            .collect();
        assert_eq!(spawns.len(), 3, "{calls}");
        for spawn in spawns {
            for (key, value) in &turn {
                assert!(spawn.contains(&format!("-c {key}={value}")), "{spawn}");
            }
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    /// SCN-166 on Windows with the installed Codex, against disposable fixtures only: the
    /// elevated sandbox proof passes with a denied fixture. It adds Codex's sandbox-user access
    /// entries to the fixture folder; no real credential location is named.
    #[test]
    #[ignore = "Runs the installed Codex's Windows sandbox against disposable paths; no model turn"]
    fn real_windows_proof_passes_on_fixtures() {
        let base = crate::platform::user_folders()
            .home
            .unwrap()
            .join(format!(".peerspec-t123-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(base.join("run").join("scratch")).unwrap();
        let executable = executable::default_executable().unwrap();
        let result = verify_windows_runtime(
            &executable,
            &base.join("run").join("scratch"),
            &configuration(&executable, false),
            &catalog(vec![base.join("credentials")]),
            &StopCheckpoint::from(&crate::Cancellation::new()),
        );
        std::fs::remove_dir_all(&base).unwrap();
        result.unwrap();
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
            model: ModelRef::codex("fixture"),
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
            &ContainmentPolicy::Initial,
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
            model: ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: false,
            debug_diagnostics: false,
        };
        let repository = Path::new("/repository");
        let capture = Path::new("/capture");

        let initial = ContainmentPolicy::Initial;
        assert_eq!(
            runtime_workspace_roots(repository, capture, &configuration, &initial).unwrap(),
            vec![
                repository.to_owned(),
                capture.to_owned(),
                PathBuf::from("/")
            ]
        );
        // Version 2 advertises no filesystem root.
        assert_eq!(
            runtime_workspace_roots(repository, capture, &configuration, &catalog(Vec::new()))
                .unwrap(),
            vec![repository.to_owned(), capture.to_owned()]
        );

        configuration.skills_enabled = true;
        let roots = runtime_workspace_roots(repository, capture, &configuration, &initial).unwrap();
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
            std::process::Command::new("git")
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
        let executable = executable::default_executable().unwrap();
        let cancellation = StopCheckpoint::from(&crate::Cancellation::new());
        let configuration = AgentConfiguration {
            executable_path: executable.to_str().unwrap().into(),
            model: ModelRef::codex("gpt-6-astra"),
            reasoning_effort: "low".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        // The macOS data directory of this test is the fixture; the real catalog is named.
        let policy = ContainmentPolicy::current(&base).unwrap();
        verify_runtime(
            &executable,
            &base.join("scratch"),
            &configuration,
            &policy,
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
            &policy,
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
        let runtime_workspace_roots = runtime_workspace_roots(
            &base.join("repo"),
            &base.join("capture"),
            &configuration,
            &policy,
        )
        .unwrap();
        let thread = transport
            .request(
                "thread/start",
                json!({
                    "cwd":base.join("repo/spec"), "model":configuration.model.model_id,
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
                    "command":["python3", "-c", script, base, temporary],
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
