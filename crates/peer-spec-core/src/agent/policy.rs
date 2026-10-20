//! Provider-neutral containment policy (SPEC-008 design §5.1; D5, D14, D19–D21; REQ-053.2,
//! 053.3, 053.7, 053.9; SPEC-016 REQ-105): what the commands of an agent context may read and
//! write, the policy version every context records, and the per-run containment record.
//!
//! **Version 3** is the only policy this build runs: reads of everything the user can read
//! except a per-OS credential catalog (with the user's additions and the store's own files)
//! (D21, DR-05, DR-06); writes only to the context's workspace (the private specification copy,
//! SPEC-016 DD-08) and the run's scratch; no network for commands unless the provider's web
//! setting is on, which gives its commands the network too ([`RunContainment::new`]). Escalations
//! beyond this reach the person as approval requests (`agent::approvals`), or the provider's
//! reviewer with auto review on. A session without a workspace
//! (a project discussion, prompt refinement) writes only to scratch. Peer Spec does not filter
//! the environment: commands get what the provider builds from the user's own configuration;
//! only `TMPDIR`, `TEMP` and `TMP` point to the run's scratch.
//!
//! A context keeps the version it recorded. Versions 1 and 2 (scratch-only writes) are no longer
//! run: the schema 28 upgrade closed every context recorded under them (SPEC-016 D14), so one that
//! is still found is refused and the user starts a new agent context.
//!
//! The mechanism is whatever the installed provider supports on each OS (D14); Peer Spec sets
//! nothing up. Before a session opens, the enforcement probe (`agent::probe`, T1.24) checks each
//! property on this OS; the provider labels the result per tool class in the run's enforcement
//! matrix ([`RunContainment`]). Codex enforces the policy on Windows only in its elevated sandbox
//! mode (P2, `evidence/proof-p2-windows.md`), where loopback connections stay reachable: that
//! property is recorded as partial with its residual risk, not refused (D5). Linux has the same
//! policy shape and is unverified.
//!
//! **User extension.** `containment.json` in the data directory may add denied read locations:
//! `{"version": 1, "denied_reads": ["~/secrets", "D:\\keys"]}`.
//! The file is the user's own and only ever read; a malformed file refuses the turn rather than
//! being ignored. A changed extension changes a context's boundary, so its next turn asks for a
//! new context, like a changed integration setting.
//!
//! Dependency direction: uses `platform` (host OS and the user's folders) and `storage` (the
//! store's file names); `providers::codex::policy` translates a policy into Codex configuration.
//! Nothing here starts a process.
use crate::WorkbenchError;
use crate::agent::ProviderKind;
use crate::platform::{self, HostOs, OpenGuard, UserFolders};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The containment policy version a new agent context records (D20), and the only version this
/// build runs (SPEC-016 REQ-105.7).
pub(crate) const CONTAINMENT_POLICY_VERSION: i64 = 3;

/// The user's additions to the catalog, in the data directory.
const EXTENSION_FILE: &str = "containment.json";
/// Largest extension file that is read.
const EXTENSION_LIMIT: u64 = 64 * 1024;
/// Most entries in the extension file's list.
const EXTENSION_ENTRIES: usize = 256;

/// The containment policy (version 3) resolved for this host and data directory. See the module
/// documentation. Where commands may write is the session's (its workspace and scratch), not the
/// policy's: the policy is the same for every context on this host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agent) struct ContainmentPolicy {
    /// Absolute locations agent commands may not read, whether or not they exist now: the OS's
    /// credential catalog, the user's additions and the store's private files.
    pub denied_reads: Vec<PathBuf>,
}

impl ContainmentPolicy {
    /// The policy a new context records, resolved for this host and `data_directory`.
    pub(in crate::agent) fn current(data_directory: &Path) -> Result<Self, WorkbenchError> {
        Self::resolve(
            platform::HOST_OS,
            &platform::user_folders(),
            data_directory,
            &Extension::load(data_directory)?,
        )
    }

    /// The policy of a context that recorded `version`. Any version but the current one is
    /// refused rather than run under another policy: an older context was closed by the schema
    /// 28 upgrade, a newer one belongs to a newer build.
    pub(in crate::agent) fn for_version(
        version: i64,
        data_directory: &Path,
    ) -> Result<Self, WorkbenchError> {
        if version != CONTAINMENT_POLICY_VERSION {
            return Err(WorkbenchError::ContextRefused(format!(
                "This agent context records containment policy version {version}, which this version of Peer Spec does not run. Start a new agent context explicitly."
            )));
        }
        Self::current(data_directory)
    }

    /// The version this policy is.
    pub(in crate::agent) fn version(&self) -> i64 {
        CONTAINMENT_POLICY_VERSION
    }

    /// This policy with `paths` also denied, for the enforcement probe, which checks denied reads
    /// against its own fixtures.
    pub(in crate::agent) fn with_denied_reads(&self, paths: &[PathBuf]) -> Self {
        let mut policy = self.clone();
        policy.denied_reads.extend_from_slice(paths);
        policy
    }

    /// The containment properties of the policy, in matrix order.
    pub(in crate::agent) fn properties(&self) -> Vec<ContainmentProperty> {
        vec![
            ContainmentProperty::DeniedReads,
            ContainmentProperty::WorkspaceOnlyWrites,
            ContainmentProperty::NoNetwork,
            ContainmentProperty::DisabledIntegrations,
        ]
    }

    fn resolve(
        os: HostOs,
        folders: &UserFolders,
        data_directory: &Path,
        extension: &Extension,
    ) -> Result<Self, WorkbenchError> {
        let mut denied_reads = Vec::new();
        for (base, relative) in credential_locations(os) {
            let folder = match base {
                Base::Home => &folders.home,
                Base::RoamingAppData => &folders.roaming_app_data,
                Base::LocalAppData => &folders.local_app_data,
            }
            .as_ref()
            .ok_or_else(|| {
                WorkbenchError::Unavailable(format!(
                    "The containment policy needs the location of the user's {} folder, which is not known. No agent turn was started.",
                    base.name()
                ))
            })?;
            denied_reads.push(join_relative(folder, relative));
        }
        for entry in &extension.denied_reads {
            denied_reads.push(extension_path(entry, folders.home.as_deref())?);
        }
        for name in crate::storage::PRIVATE_STORE_FILES {
            denied_reads.push(data_directory.join(name));
        }
        denied_reads.dedup();
        Ok(Self { denied_reads })
    }
}

// Where a catalog location is relative to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Base {
    Home,
    /// Windows `APPDATA`.
    RoamingAppData,
    /// Windows `LOCALAPPDATA`.
    LocalAppData,
}

impl Base {
    fn name(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::RoamingAppData => "roaming application data",
            Self::LocalAppData => "local application data",
        }
    }
}

/// Credential locations under the home folder on every OS: SSH and GPG keys, cloud and container
/// credentials, Git credential stores, package-registry tokens, provider authentication files,
/// other agents' transcripts and shell histories (design §5.1, DR-06).
const HOME_CREDENTIALS: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".config/gcloud",
    ".kube",
    ".docker/config.json",
    ".netrc",
    ".git-credentials",
    ".config/git/credentials",
    ".config/gh",
    ".npmrc",
    ".yarnrc.yml",
    ".pypirc",
    ".cargo/credentials",
    ".cargo/credentials.toml",
    ".gem/credentials",
    ".m2/settings-security.xml",
    ".terraform.d/credentials.tfrc.json",
    ".codex/auth.json",
    ".codex/sessions",
    ".codex/history.jsonl",
    ".claude/.credentials.json",
    // Claude Code's own configuration, where its Console (API-key) login has kept the key it
    // created (`primaryApiKey`).
    ".claude.json",
    ".claude/projects",
    ".bash_history",
    ".zsh_history",
    ".python_history",
    ".node_repl_history",
    ".psql_history",
    ".mysql_history",
];

/// The credential catalog of `os` (D21): [`HOME_CREDENTIALS`] plus the OS's credential stores,
/// browser profiles and tool folders.
fn credential_locations(os: HostOs) -> Vec<(Base, &'static str)> {
    let mut locations: Vec<(Base, &'static str)> = HOME_CREDENTIALS
        .iter()
        .map(|path| (Base::Home, *path))
        .collect();
    let specific: &[(Base, &str)] = match os {
        HostOs::Macos => &[
            (Base::Home, "Library/Keychains"),
            (Base::Home, "Library/Cookies"),
            (Base::Home, "Library/Safari"),
            (Base::Home, "Library/Application Support/Google/Chrome"),
            (Base::Home, "Library/Application Support/Chromium"),
            (Base::Home, "Library/Application Support/Microsoft Edge"),
            (Base::Home, "Library/Application Support/BraveSoftware"),
            (Base::Home, "Library/Application Support/Firefox"),
            (Base::Home, "Library/Application Support/Arc"),
            (Base::Home, ".local/share/fish/fish_history"),
        ],
        HostOs::Linux => &[
            (Base::Home, ".local/share/keyrings"),
            (Base::Home, ".password-store"),
            (Base::Home, ".mozilla"),
            (Base::Home, ".config/google-chrome"),
            (Base::Home, ".config/chromium"),
            (Base::Home, ".config/microsoft-edge"),
            (Base::Home, ".config/BraveSoftware"),
            (Base::Home, ".local/share/fish/fish_history"),
        ],
        HostOs::Windows => &[
            (Base::RoamingAppData, "Microsoft/Credentials"),
            (Base::RoamingAppData, "Microsoft/Protect"),
            (Base::RoamingAppData, "Microsoft/Crypto"),
            (Base::RoamingAppData, "Microsoft/SystemCertificates"),
            (Base::LocalAppData, "Microsoft/Credentials"),
            (Base::LocalAppData, "Microsoft/Vault"),
            (Base::RoamingAppData, "GitHub CLI"),
            (Base::RoamingAppData, "gcloud"),
            (Base::RoamingAppData, "Docker"),
            (Base::RoamingAppData, "npm/etc/npmrc"),
            (
                Base::RoamingAppData,
                "Microsoft/Windows/PowerShell/PSReadLine",
            ),
            (Base::RoamingAppData, "Mozilla/Firefox/Profiles"),
            (Base::LocalAppData, "Google/Chrome/User Data"),
            (Base::LocalAppData, "Chromium/User Data"),
            (Base::LocalAppData, "Microsoft/Edge/User Data"),
            (Base::LocalAppData, "BraveSoftware/Brave-Browser/User Data"),
            (Base::LocalAppData, "Mozilla/Firefox/Profiles"),
            (
                Base::LocalAppData,
                "Packages/TheBrowserCompany.Arc_ttt1ap7aakyb4",
            ),
        ],
    };
    locations.extend_from_slice(specific);
    locations
}

/// `relative` (with `/` separators) below `folder`, one component at a time, so the result has
/// the OS's own separators.
fn join_relative(folder: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(folder.to_owned(), |path, component| path.join(component))
}

/// An extension entry: an absolute path, or `~/…` (or `~\…`) below the home folder.
fn extension_path(entry: &str, home: Option<&Path>) -> Result<PathBuf, WorkbenchError> {
    let invalid = || {
        WorkbenchError::InvalidInput(format!(
            "{EXTENSION_FILE} names {entry:?}; denied reads must be absolute paths or start with ~/."
        ))
    };
    if entry.contains('\0') {
        return Err(invalid());
    }
    if let Some(rest) = entry
        .strip_prefix("~/")
        .or_else(|| entry.strip_prefix("~\\"))
    {
        let home = home.ok_or_else(|| {
            WorkbenchError::Unavailable(format!(
                "{EXTENSION_FILE} names {entry:?}, but the home folder is not known."
            ))
        })?;
        if rest.is_empty() || rest.split(['/', '\\']).any(|part| part == "..") {
            return Err(invalid());
        }
        return Ok(join_relative(home, &rest.replace('\\', "/")));
    }
    let path = PathBuf::from(entry);
    if !path.is_absolute() {
        return Err(invalid());
    }
    Ok(path)
}

/// The parsed user extension; empty when the file does not exist.
#[derive(Debug, Default)]
struct Extension {
    denied_reads: Vec<String>,
}

/// The extension file's format, version 1.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtensionFile {
    version: u32,
    #[serde(default)]
    denied_reads: Vec<String>,
}

impl Extension {
    fn load(data_directory: &Path) -> Result<Self, WorkbenchError> {
        let file = match platform::open_guarded(
            std::fs::OpenOptions::new().read(true),
            &data_directory.join(EXTENSION_FILE),
            OpenGuard::NoFollowNonBlocking,
        ) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(error.into()),
        };
        if !file.metadata()?.is_file() {
            return Err(WorkbenchError::InvalidInput(format!(
                "{EXTENSION_FILE} must be a regular file."
            )));
        }
        let mut bytes = Vec::new();
        file.take(EXTENSION_LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > EXTENSION_LIMIT {
            return Err(WorkbenchError::Limit(format!(
                "{EXTENSION_FILE} exceeds 64 KiB."
            )));
        }
        Self::parse(&bytes)
    }

    fn parse(bytes: &[u8]) -> Result<Self, WorkbenchError> {
        let file: ExtensionFile = serde_json::from_slice(bytes).map_err(|error| {
            WorkbenchError::InvalidInput(format!("Invalid {EXTENSION_FILE}: {error}"))
        })?;
        if file.version != 1 {
            return Err(WorkbenchError::InvalidInput(format!(
                "Unsupported {EXTENSION_FILE} version {}.",
                file.version
            )));
        }
        if file.denied_reads.len() > EXTENSION_ENTRIES {
            return Err(WorkbenchError::Limit(format!(
                "{EXTENSION_FILE} lists more than {EXTENSION_ENTRIES} entries."
            )));
        }
        Ok(Self {
            denied_reads: file.denied_reads,
        })
    }
}

/// A property of the containment policy (design §5.1, §5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ContainmentProperty {
    /// Reads of the credential catalog fail.
    DeniedReads,
    /// Writes outside the run's scratch fail. Recorded by runs under policy versions 1 and 2; kept
    /// so their records stay readable.
    ScratchOnlyWrites,
    /// Writes outside the context's workspace and the run's scratch fail (SPEC-016 REQ-105.7).
    WorkspaceOnlyWrites,
    /// Commands cannot open network connections.
    NoNetwork,
    /// Integrations the user disabled are absent from the provider session.
    DisabledIntegrations,
}

impl ContainmentProperty {
    /// The property's name in a refusal (REQ-053.4).
    pub(in crate::agent) fn name(self) -> &'static str {
        match self {
            Self::DeniedReads => "denied reads",
            Self::ScratchOnlyWrites => "writes only to scratch",
            Self::WorkspaceOnlyWrites => "writes only to its workspace",
            Self::NoNetwork => "no network",
            Self::DisabledIntegrations => "disabled integrations unavailable",
        }
    }
}

/// A class of provider tools whose enforcement can differ (T0.9, design §5.2): the matrix has
/// one row per tool class and property.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ToolClass {
    /// Commands the provider runs: Codex shell and unified exec in its command sandbox, and
    /// Claude Code's Bash when the user lets it run commands, sandboxed where the OS allows.
    ShellCommands,
    /// File reads and writes the provider performs itself (Codex `apply_patch`, `view_image`).
    FileTools,
    /// MCP servers, plugins, apps and hosted tools, governed by the provider's configuration.
    Integrations,
}

/// What enforces a property or an integration (design §5.2). Ordered from strongest to weakest
/// by [`Enforcement::strength`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum Enforcement {
    /// An OS mechanism configured by the provider enforces it.
    OsEnforced,
    /// Only the provider's own checks or configuration enforce it.
    ProviderEnforced,
    /// An OS mechanism enforces it with a named gap ([`ResidualRisk`]).
    Partial,
    /// Not verified on this OS yet.
    Unverified,
    /// Runs outside any sandbox: an enabled integration, or Claude Code's commands on an OS
    /// without its command sandbox (Windows).
    NotSandboxed,
}

impl Enforcement {
    /// Higher is stronger: an OS mechanism, then an OS mechanism with a named gap, then the
    /// provider's own checks, then nothing verified, then nothing at all.
    fn strength(self) -> u8 {
        match self {
            Self::OsEnforced => 4,
            Self::Partial => 3,
            Self::ProviderEnforced => 2,
            Self::Unverified => 1,
            Self::NotSandboxed => 0,
        }
    }
}

/// The operating system a run's matrix applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum OperatingSystem {
    Macos,
    Linux,
    Windows,
}

impl From<HostOs> for OperatingSystem {
    fn from(os: HostOs) -> Self {
        match os {
            HostOs::Macos => Self::Macos,
            HostOs::Linux => Self::Linux,
            HostOs::Windows => Self::Windows,
        }
    }
}

/// A documented gap of a [`Enforcement::Partial`] property.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ResidualRisk {
    /// Codex's elevated Windows sandbox refuses non-loopback connections but lets commands
    /// reach services listening on 127.0.0.1 (P2).
    LoopbackReachable,
}

/// One row of the enforcement matrix: a property of one tool class and its label.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PropertyRecord {
    pub tool_class: ToolClass,
    pub property: ContainmentProperty,
    pub enforcement: Enforcement,
    pub residual_risk: Option<ResidualRisk>,
    /// Whether the enforcement probe checked this row before the session opened. A row that is
    /// not probed (Codex file tools, T0.9) carries the label its provider documents.
    pub probed: bool,
}

/// An integration that runs outside the command sandbox (T0.9): MCP servers are child
/// processes started without the sandbox; the others are hosted or remote.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum Integration {
    McpServers,
    Plugins,
    Apps,
    WebSearch,
    ImageGeneration,
}

/// An integration's effective state as the provider reported it for the run's session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum IntegrationState {
    Enabled,
    Disabled,
    /// The provider did not report it, so its own default applies.
    NotReported,
}

/// One integration of a run (D19, REQ-053.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IntegrationRecord {
    pub integration: Integration,
    pub state: IntegrationState,
    /// [`Enforcement::NotSandboxed`] unless the provider's configuration disabled it
    /// ([`Enforcement::ProviderEnforced`]).
    pub enforcement: Enforcement,
}

impl IntegrationRecord {
    /// The record of `integration` in `state`: anything not disabled runs outside the command
    /// sandbox.
    pub(in crate::agent) fn new(integration: Integration, state: IntegrationState) -> Self {
        Self {
            integration,
            state,
            enforcement: if state == IntegrationState::Disabled {
                Enforcement::ProviderEnforced
            } else {
                Enforcement::NotSandboxed
            },
        }
    }
}

/// What contained one run, recorded when its provider session opened (D19, REQ-053.8): the
/// provider, OS, policy and probe versions, the enforcement matrix that passed the probe and the
/// integrations the provider reported. The same value shape serves a run's details and, later,
/// an app-level status read; [`Self::weakest_label`] is the label the run header shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RunContainment {
    pub provider: ProviderKind,
    pub operating_system: OperatingSystem,
    pub policy_version: i64,
    /// The [`peer_spec_probe::PROBE_VERSION`] whose checks passed.
    pub probe_version: u32,
    /// The enforcement matrix: one row per tool class and property.
    pub properties: Vec<PropertyRecord>,
    pub integrations: Vec<IntegrationRecord>,
}

impl RunContainment {
    /// The record of a `provider` session on this host under `policy`, with the matrix that
    /// passed the probe and the integrations the provider reported. When `command_network` is
    /// set (the provider's web setting is on), the run's commands may open network connections,
    /// so the matrix's [`ContainmentProperty::NoNetwork`] rows are left out: the record never
    /// claims a property the run does not have. The enforcement probe still checks that property,
    /// with network off, because it proves the sandbox the other properties rely on.
    pub(in crate::agent) fn new(
        provider: ProviderKind,
        policy: &ContainmentPolicy,
        mut properties: Vec<PropertyRecord>,
        integrations: Vec<IntegrationRecord>,
        command_network: bool,
    ) -> Self {
        if command_network {
            properties.retain(|row| row.property != ContainmentProperty::NoNetwork);
        }
        Self {
            provider,
            operating_system: platform::HOST_OS.into(),
            policy_version: policy.version(),
            probe_version: peer_spec_probe::PROBE_VERSION,
            properties,
            integrations,
        }
    }

    /// The weakest label of the matrix and the integrations (REQ-053.8). `None` only for an
    /// empty record.
    pub fn weakest_label(&self) -> Option<Enforcement> {
        self.properties
            .iter()
            .map(|row| row.enforcement)
            .chain(self.integrations.iter().map(|record| record.enforcement))
            .min_by_key(|enforcement| enforcement.strength())
    }
}

/// Whether the provider's own sandbox is set up for Peer Spec's policy (D14). Peer Spec never
/// runs that setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SandboxState {
    /// Codex's elevated Windows sandbox is set up.
    Elevated,
    /// Codex's Windows sandbox is not in elevated mode; agent turns are refused until it is set
    /// up in Codex ([`WorkbenchError::ProviderSetupRequired`]).
    NotElevated,
    /// This OS needs no setup the provider reports.
    NotApplicable,
}

/// What the provider reported when the status was read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ProviderState {
    /// The provider answered `config/read`; the integrations are in
    /// [`ContainmentStatus::expected`].
    Read { sandbox: SandboxState },
    /// The provider could not be asked (not installed, cannot start, cancelled). `reason` is the
    /// core's text; the expected labels are still those of this OS.
    Unavailable { reason: String },
}

/// The protection a new agent context gets on this computer, as Settings shows it (REQ-053.8):
/// what a run's record will say once its enforcement probe passes, plus what the provider reports
/// about its sandbox and integrations. Reading it starts no agent turn and runs no probe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ContainmentStatus {
    /// The current policy version and this OS's expected matrix, shaped as a run's record.
    /// `probe_version` is the probe a turn will run; `integrations` is empty while the provider
    /// was not read.
    pub expected: RunContainment,
    pub provider: ProviderState,
}

/// Shown on an existing agent context that runs under an older policy version than new contexts
/// get (D20, SCN-258). Starting a new agent context applies the current version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ContainmentPolicyNotice {
    /// The version the context recorded and keeps resuming under.
    pub context_version: i64,
    /// The version a new context records.
    pub current_version: i64,
}

impl ContainmentPolicyNotice {
    /// The notice for a context that recorded `version`, when newer protection exists.
    pub(in crate::agent) fn for_context(version: i64) -> Option<Self> {
        (version < CONTAINMENT_POLICY_VERSION).then_some(Self {
            context_version: version,
            current_version: CONTAINMENT_POLICY_VERSION,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders() -> UserFolders {
        UserFolders {
            home: Some(PathBuf::from("/home/fixture")),
            roaming_app_data: Some(PathBuf::from("/appdata/roaming")),
            local_app_data: Some(PathBuf::from("/appdata/local")),
        }
    }

    #[test]
    fn every_os_catalog_denies_the_required_credential_categories() {
        for os in [HostOs::Macos, HostOs::Linux, HostOs::Windows] {
            let catalog = ContainmentPolicy::resolve(
                os,
                &folders(),
                Path::new("/data"),
                &Extension::default(),
            )
            .unwrap();
            let home = Path::new("/home/fixture");
            for required in [
                ".ssh",
                ".gnupg",
                ".aws",
                ".azure",
                ".kube",
                ".netrc",
                ".git-credentials",
                ".npmrc",
                ".codex/auth.json",
                ".claude/.credentials.json",
                ".claude.json",
            ] {
                assert!(
                    catalog
                        .denied_reads
                        .contains(&join_relative(home, required)),
                    "{os:?} {required}"
                );
            }
            assert!(
                catalog
                    .denied_reads
                    .contains(&Path::new("/data").join("workbench.sqlite"))
            );
            assert!(
                catalog
                    .denied_reads
                    .iter()
                    .all(|path| !Path::new("/data/agent-runs").starts_with(path)),
                "the run's own capture stays readable"
            );
            let os_store = match os {
                HostOs::Macos => join_relative(home, "Library/Keychains"),
                HostOs::Linux => join_relative(home, ".local/share/keyrings"),
                HostOs::Windows => {
                    join_relative(Path::new("/appdata/roaming"), "Microsoft/Protect")
                }
            };
            assert!(catalog.denied_reads.contains(&os_store), "{os:?}");
        }
    }

    #[test]
    fn a_missing_user_folder_refuses_the_policy() {
        let mut missing = folders();
        missing.local_app_data = None;
        assert!(matches!(
            ContainmentPolicy::resolve(
                HostOs::Windows,
                &missing,
                Path::new("/data"),
                &Extension::default()
            ),
            Err(WorkbenchError::Unavailable(_))
        ));
        // macOS and Linux name no application-data folder.
        ContainmentPolicy::resolve(
            HostOs::Macos,
            &missing,
            Path::new("/data"),
            &Extension::default(),
        )
        .unwrap();
    }

    #[test]
    fn the_user_extension_adds_locations_and_refuses_unusable_ones() {
        let absolute = std::env::temp_dir().join("keys");
        let extension = Extension::parse(
            serde_json::json!({"version": 1, "denied_reads": ["~/secrets/vault", absolute]})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
        let catalog =
            ContainmentPolicy::resolve(HostOs::Linux, &folders(), Path::new("/data"), &extension)
                .unwrap();
        assert!(
            catalog
                .denied_reads
                .contains(&join_relative(Path::new("/home/fixture"), "secrets/vault"))
        );
        assert!(catalog.denied_reads.contains(&absolute));
        for invalid in [
            br#"{"version":1,"denied_reads":["relative/path"]}"#.as_slice(),
            br#"{"version":1,"denied_reads":["~/../escape"]}"#,
        ] {
            let extension = Extension::parse(invalid).unwrap();
            assert!(
                ContainmentPolicy::resolve(HostOs::Linux, &folders(), Path::new("/d"), &extension)
                    .is_err()
            );
        }
        assert!(Extension::parse(br#"{"version":2}"#).is_err());
        assert!(Extension::parse(br#"{"version":1,"unknown":[]}"#).is_err());
        assert!(Extension::parse(b"not json").is_err());
    }

    #[test]
    fn the_extension_file_is_optional_and_a_malformed_one_refuses() {
        let directory =
            std::env::temp_dir().join(format!("peer-containment-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        assert!(Extension::load(&directory).unwrap().denied_reads.is_empty());
        std::fs::write(directory.join(EXTENSION_FILE), "{").unwrap();
        assert!(matches!(
            ContainmentPolicy::current(&directory),
            Err(WorkbenchError::InvalidInput(_))
        ));
        std::fs::remove_dir_all(directory).unwrap();
    }

    /// SPEC-016 REQ-105.7: only version 3 runs; a context recorded under an older version (closed
    /// by the schema 28 upgrade) or a newer one is refused, and the policy writes only to its
    /// workspace.
    #[test]
    fn only_the_workspace_policy_runs() {
        use ContainmentProperty::*;
        let directory = std::env::temp_dir();
        let current = ContainmentPolicy::current(&directory).unwrap();
        assert_eq!(current.version(), 3);
        assert_eq!(
            ContainmentPolicy::for_version(3, &directory).unwrap(),
            current
        );
        for version in [0, 1, 2, 4] {
            assert!(
                ContainmentPolicy::for_version(version, &directory).is_err(),
                "{version}"
            );
        }
        assert_eq!(
            current.properties(),
            vec![
                DeniedReads,
                WorkspaceOnlyWrites,
                NoNetwork,
                DisabledIntegrations
            ]
        );
        assert_eq!(WorkspaceOnlyWrites.name(), "writes only to its workspace");
        assert_eq!(
            ContainmentPolicyNotice::for_context(2),
            Some(ContainmentPolicyNotice {
                context_version: 2,
                current_version: 3
            })
        );
        assert_eq!(ContainmentPolicyNotice::for_context(3), None);
    }

    /// REQ-053.8: the run shows the weakest label of its matrix and its integrations.
    #[test]
    fn the_weakest_label_covers_the_matrix_and_the_integrations() {
        let row = |enforcement| PropertyRecord {
            tool_class: ToolClass::ShellCommands,
            property: ContainmentProperty::NoNetwork,
            enforcement,
            residual_risk: None,
            probed: true,
        };
        let mut record = RunContainment::new(
            ProviderKind::Codex,
            &ContainmentPolicy {
                denied_reads: Vec::new(),
            },
            vec![row(Enforcement::OsEnforced), row(Enforcement::Partial)],
            vec![IntegrationRecord::new(
                Integration::McpServers,
                IntegrationState::Disabled,
            )],
            false,
        );
        // Commands with the network: the record claims no no-network row.
        let networked = RunContainment::new(
            ProviderKind::Codex,
            &ContainmentPolicy {
                denied_reads: Vec::new(),
            },
            record.properties.clone(),
            Vec::new(),
            true,
        );
        assert!(networked.properties.is_empty());
        assert_eq!(record.policy_version, 3);
        assert_eq!(record.probe_version, peer_spec_probe::PROBE_VERSION);
        assert_eq!(record.weakest_label(), Some(Enforcement::ProviderEnforced));
        record.integrations = Vec::new();
        assert_eq!(record.weakest_label(), Some(Enforcement::Partial));
        record.integrations = vec![IntegrationRecord::new(
            Integration::WebSearch,
            IntegrationState::Enabled,
        )];
        assert_eq!(record.weakest_label(), Some(Enforcement::NotSandboxed));
        record.properties.clear();
        record.integrations.clear();
        assert_eq!(record.weakest_label(), None);
    }
}
