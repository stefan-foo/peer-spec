//! Provider-neutral containment policy (SPEC-008 design §5.1; D5, D14, D19–D21; REQ-053.2,
//! 053.3, 053.7, 053.9): what the commands of an agent context may read and which environment
//! they receive, the policy version every context records, and the per-run containment record.
//!
//! **Versions.** A context keeps resuming under the version it recorded (D20, SCN-258); a new
//! context records [`CONTAINMENT_POLICY_VERSION`]. Each version is one [`ContainmentPolicy`]
//! variant, so an older version stays reproducible byte for byte: its provider overrides and
//! developer instructions are part of the context's continuity boundary.
//!
//! - **1, [`ContainmentPolicy::Initial`]:** broad reads with no deny entries and the inherited
//!   environment; writes only to the run's scratch and no network for commands. Every context
//!   created before schema 12 ran under it.
//! - **2, [`ContainmentPolicy::CredentialCatalog`]:** version 1 plus a per-OS credential catalog
//!   of denied reads (with the user's additions and the store's own files), and an explicit
//!   environment allowlist for agent commands without credential variables (D21, DR-05, DR-06).
//!
//! The mechanism is whatever the installed provider supports on each OS (D14); Peer Spec sets
//! nothing up. Before a session opens, the enforcement probe (`agent::probe`, T1.24) checks each
//! property of the context's version on this OS; the provider labels the result per tool class
//! in the run's enforcement matrix ([`RunContainment`]). Codex enforces version 2 on Windows only
//! in its elevated sandbox mode (P2, `evidence/proof-p2-windows.md`), where loopback connections
//! stay reachable: that property is recorded as partial with its residual risk, not refused (D5,
//! open for the user). Linux has the same policy shape and is unverified.
//!
//! **User extension.** `containment.json` in the data directory may add denied read locations
//! and environment variable names:
//! `{"version": 1, "denied_reads": ["~/secrets", "D:\\keys"], "environment": ["JAVA_HOME"]}`.
//! The file is the user's own and only ever read; a malformed file refuses the turn rather than
//! being ignored. Additions apply to version 2 contexts; a changed extension changes a context's
//! boundary, so its next turn asks for a new context, like a changed integration setting.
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

/// The containment policy version a new agent context records (D20).
pub(super) const CONTAINMENT_POLICY_VERSION: i64 = 2;

/// The user's additions to the catalog and the allowlist, in the data directory.
const EXTENSION_FILE: &str = "containment.json";
/// Largest extension file that is read.
const EXTENSION_LIMIT: u64 = 64 * 1024;
/// Most entries in each list of the extension file.
const EXTENSION_ENTRIES: usize = 256;

/// The containment policy one agent context runs under. See the module documentation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agent) enum ContainmentPolicy {
    /// Version 1, kept so contexts recorded under it resume unchanged.
    Initial,
    /// Version 2, the current policy.
    CredentialCatalog(CredentialCatalog),
}

/// The resolved rules of policy version 2 on this host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agent) struct CredentialCatalog {
    /// Absolute locations agent commands may not read, whether or not they exist now: the OS's
    /// credential catalog, the user's additions and the store's private files.
    pub denied_reads: Vec<PathBuf>,
    /// The environment variable names agent commands receive. The provider compares them
    /// case-insensitively and still drops names that look like credentials (Codex: names
    /// containing `KEY`, `SECRET` or `TOKEN`), whatever the list says.
    pub environment: Vec<String>,
}

impl ContainmentPolicy {
    /// The policy a new context records, resolved for this host and `data_directory`.
    pub(in crate::agent) fn current(data_directory: &Path) -> Result<Self, WorkbenchError> {
        Self::for_version(CONTAINMENT_POLICY_VERSION, data_directory)
    }

    /// The policy of a context that recorded `version`. A version this build does not know (a
    /// newer build's) is refused rather than run under another policy.
    pub(in crate::agent) fn for_version(
        version: i64,
        data_directory: &Path,
    ) -> Result<Self, WorkbenchError> {
        match version {
            1 => Ok(Self::Initial),
            2 => Ok(Self::CredentialCatalog(CredentialCatalog::resolve(
                platform::HOST_OS,
                &platform::user_folders(),
                data_directory,
                &Extension::load(data_directory)?,
            )?)),
            _ => Err(WorkbenchError::Unavailable(format!(
                "This agent context records containment policy version {version}, which this version of Peer Spec does not know. Start a new agent context explicitly."
            ))),
        }
    }

    /// The version this policy is.
    pub(in crate::agent) fn version(&self) -> i64 {
        match self {
            Self::Initial => 1,
            Self::CredentialCatalog(_) => 2,
        }
    }

    /// This policy with `paths` also denied, for the enforcement probe, which checks denied reads
    /// against its own fixtures. Version 1 has no denied reads and is returned unchanged.
    pub(in crate::agent) fn with_denied_reads(&self, paths: &[PathBuf]) -> Self {
        match self {
            Self::Initial => Self::Initial,
            Self::CredentialCatalog(catalog) => {
                let mut catalog = catalog.clone();
                catalog.denied_reads.extend_from_slice(paths);
                Self::CredentialCatalog(catalog)
            }
        }
    }

    /// Whether this version denies reads of a credential catalog and passes agent commands only
    /// an environment allowlist ([`ContainmentProperty::DeniedReads`] and
    /// [`ContainmentProperty::EnvironmentAllowlist`]). Every version keeps writes in scratch,
    /// has no network for commands and keeps disabled integrations unavailable.
    pub(in crate::agent) fn has(&self, property: ContainmentProperty) -> bool {
        match property {
            ContainmentProperty::DeniedReads | ContainmentProperty::EnvironmentAllowlist => {
                matches!(self, Self::CredentialCatalog(_))
            }
            ContainmentProperty::ScratchOnlyWrites
            | ContainmentProperty::NoNetwork
            | ContainmentProperty::DisabledIntegrations => true,
        }
    }

    /// The containment properties of this version, in matrix order.
    pub(in crate::agent) fn properties(&self) -> Vec<ContainmentProperty> {
        [
            ContainmentProperty::DeniedReads,
            ContainmentProperty::ScratchOnlyWrites,
            ContainmentProperty::NoNetwork,
            ContainmentProperty::EnvironmentAllowlist,
            ContainmentProperty::DisabledIntegrations,
        ]
        .into_iter()
        .filter(|property| self.has(*property))
        .collect()
    }
}

impl CredentialCatalog {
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
        let mut environment: Vec<String> = ENVIRONMENT_ALLOWLIST
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        for name in &extension.environment {
            if !is_environment_name(name) {
                return Err(WorkbenchError::InvalidInput(format!(
                    "{EXTENSION_FILE} names an invalid environment variable {name:?}; use a plain variable name without wildcards."
                )));
            }
            if !environment
                .iter()
                .any(|known| known.eq_ignore_ascii_case(name))
            {
                environment.push(name.clone());
            }
        }
        Ok(Self {
            denied_reads,
            environment,
        })
    }
}

/// Where a catalog location is relative to.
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

/// Environment variable names agent commands receive (D21). What ordinary commands and
/// toolchains need to run: the search path, the user's folders and identity, locale, temporary
/// folders (scratch) and the Windows system folders. Proxies, agent sockets and every other
/// variable are dropped; names compare case-insensitively.
const ENVIRONMENT_ALLOWLIST: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TERM",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TZ",
    "TMPDIR",
    "TEMP",
    "TMP",
    "XDG_CONFIG_HOME",
    "XDG_CACHE_HOME",
    "XDG_DATA_HOME",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "JAVA_HOME",
    "GOPATH",
    "GOROOT",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "PATHEXT",
    "PSMODULEPATH",
    "USERPROFILE",
    "USERNAME",
    "USERDOMAIN",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "ALLUSERSPROFILE",
    "PUBLIC",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "PROGRAMW6432",
    "COMMONPROGRAMFILES",
    "COMMONPROGRAMFILES(X86)",
    "COMMONPROGRAMW6432",
    "PROCESSOR_ARCHITECTURE",
    "PROCESSOR_IDENTIFIER",
    "NUMBER_OF_PROCESSORS",
    "OS",
];

/// A plain variable name: letters, digits, `_` and the parentheses of `ProgramFiles(x86)`. No
/// wildcard, so an addition cannot widen the allowlist to everything.
fn is_environment_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '(' | ')'))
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
    environment: Vec<String>,
}

/// The extension file's format, version 1.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtensionFile {
    version: u32,
    #[serde(default)]
    denied_reads: Vec<String>,
    #[serde(default)]
    environment: Vec<String>,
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
        if file.denied_reads.len() > EXTENSION_ENTRIES || file.environment.len() > EXTENSION_ENTRIES
        {
            return Err(WorkbenchError::Limit(format!(
                "{EXTENSION_FILE} lists more than {EXTENSION_ENTRIES} entries."
            )));
        }
        Ok(Self {
            denied_reads: file.denied_reads,
            environment: file.environment,
        })
    }
}

/// A property of the containment policy (design §5.1, §5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ContainmentProperty {
    /// Reads of the credential catalog fail.
    DeniedReads,
    /// Writes outside the run's scratch fail.
    ScratchOnlyWrites,
    /// Commands cannot open network connections.
    NoNetwork,
    /// Commands receive only the environment allowlist.
    EnvironmentAllowlist,
    /// Integrations the user disabled are absent from the provider session.
    DisabledIntegrations,
}

impl ContainmentProperty {
    /// The property's name in a refusal (REQ-053.4).
    pub(in crate::agent) fn name(self) -> &'static str {
        match self {
            Self::DeniedReads => "denied reads",
            Self::ScratchOnlyWrites => "writes only to scratch",
            Self::NoNetwork => "no network",
            Self::EnvironmentAllowlist => "environment allowlist",
            Self::DisabledIntegrations => "disabled integrations unavailable",
        }
    }
}

/// A class of provider tools whose enforcement can differ (T0.9, design §5.2): the matrix has
/// one row per tool class and property.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ToolClass {
    /// Commands the provider runs in its command sandbox (Codex shell and unified exec).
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
    /// An enabled integration that runs outside the command sandbox.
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
    /// passed the probe and the integrations the provider reported.
    pub(in crate::agent) fn new(
        provider: ProviderKind,
        policy: &ContainmentPolicy,
        properties: Vec<PropertyRecord>,
        integrations: Vec<IntegrationRecord>,
    ) -> Self {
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
            let catalog = CredentialCatalog::resolve(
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
            CredentialCatalog::resolve(
                HostOs::Windows,
                &missing,
                Path::new("/data"),
                &Extension::default()
            ),
            Err(WorkbenchError::Unavailable(_))
        ));
        // macOS and Linux name no application-data folder.
        CredentialCatalog::resolve(
            HostOs::Macos,
            &missing,
            Path::new("/data"),
            &Extension::default(),
        )
        .unwrap();
    }

    #[test]
    fn the_environment_allowlist_has_no_credential_variables() {
        for name in ENVIRONMENT_ALLOWLIST {
            assert!(is_environment_name(name), "{name}");
            let upper = name.to_ascii_uppercase();
            for credential in [
                "TOKEN", "SECRET", "KEY", "PASSWORD", "AUTH", "SSH_", "AWS", "GITHUB", "OPENAI",
                "PROXY",
            ] {
                assert!(!upper.contains(credential), "{name}");
            }
        }
        for required in ["PATH", "HOME", "SYSTEMROOT", "COMSPEC", "TEMP", "TMPDIR"] {
            assert!(ENVIRONMENT_ALLOWLIST.contains(&required), "{required}");
        }
    }

    #[test]
    fn the_user_extension_adds_locations_and_names_and_refuses_wildcards() {
        let absolute = std::env::temp_dir().join("keys");
        let extension = Extension::parse(
            serde_json::json!({"version": 1, "denied_reads": ["~/secrets/vault", absolute],
                "environment": ["JAVA_OPTS", "path"]})
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        let catalog =
            CredentialCatalog::resolve(HostOs::Linux, &folders(), Path::new("/data"), &extension)
                .unwrap();
        assert!(
            catalog
                .denied_reads
                .contains(&join_relative(Path::new("/home/fixture"), "secrets/vault"))
        );
        assert!(catalog.denied_reads.contains(&absolute));
        assert!(catalog.environment.contains(&"JAVA_OPTS".to_owned()));
        assert_eq!(
            catalog
                .environment
                .iter()
                .filter(|name| name.eq_ignore_ascii_case("PATH"))
                .count(),
            1
        );
        for invalid in [
            br#"{"version":1,"environment":["*"]}"#.as_slice(),
            br#"{"version":1,"environment":["GIT_*"]}"#,
        ] {
            let extension = Extension::parse(invalid).unwrap();
            assert!(matches!(
                CredentialCatalog::resolve(HostOs::Linux, &folders(), Path::new("/d"), &extension),
                Err(WorkbenchError::InvalidInput(_))
            ));
        }
        for invalid in [
            br#"{"version":1,"denied_reads":["relative/path"]}"#.as_slice(),
            br#"{"version":1,"denied_reads":["~/../escape"]}"#,
        ] {
            let extension = Extension::parse(invalid).unwrap();
            assert!(
                CredentialCatalog::resolve(HostOs::Linux, &folders(), Path::new("/d"), &extension)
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

    #[test]
    fn versions_resolve_and_an_unknown_version_is_refused() {
        let directory = std::env::temp_dir();
        assert_eq!(
            ContainmentPolicy::for_version(1, &directory).unwrap(),
            ContainmentPolicy::Initial
        );
        assert_eq!(
            ContainmentPolicy::current(&directory).unwrap().version(),
            CONTAINMENT_POLICY_VERSION
        );
        assert!(
            ContainmentPolicy::for_version(CONTAINMENT_POLICY_VERSION + 1, &directory).is_err()
        );
        assert!(ContainmentPolicy::for_version(0, &directory).is_err());
        assert_eq!(
            ContainmentPolicyNotice::for_context(1),
            Some(ContainmentPolicyNotice {
                context_version: 1,
                current_version: CONTAINMENT_POLICY_VERSION
            })
        );
        assert_eq!(
            ContainmentPolicyNotice::for_context(CONTAINMENT_POLICY_VERSION),
            None
        );
    }

    #[test]
    fn each_version_has_its_properties() {
        use ContainmentProperty::*;
        let catalog = ContainmentPolicy::CredentialCatalog(CredentialCatalog {
            denied_reads: Vec::new(),
            environment: Vec::new(),
        });
        assert_eq!(
            ContainmentPolicy::Initial.properties(),
            vec![ScratchOnlyWrites, NoNetwork, DisabledIntegrations]
        );
        assert_eq!(
            catalog.properties(),
            vec![
                DeniedReads,
                ScratchOnlyWrites,
                NoNetwork,
                EnvironmentAllowlist,
                DisabledIntegrations
            ]
        );
        let fixture = PathBuf::from("/fixture/denied");
        assert_eq!(
            ContainmentPolicy::Initial.with_denied_reads(std::slice::from_ref(&fixture)),
            ContainmentPolicy::Initial
        );
        assert!(matches!(
            catalog.with_denied_reads(std::slice::from_ref(&fixture)),
            ContainmentPolicy::CredentialCatalog(probed) if probed.denied_reads == vec![fixture]
        ));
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
            &ContainmentPolicy::Initial,
            vec![row(Enforcement::OsEnforced), row(Enforcement::Partial)],
            vec![IntegrationRecord::new(
                Integration::McpServers,
                IntegrationState::Disabled,
            )],
        );
        assert_eq!(record.policy_version, 1);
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
