//! How Peer Spec invokes Git (SPEC-008 REQ-055, design §6, decisions D32 and D33).
//!
//! This module owns the command-line options, configuration overrides and environment of every
//! Git invocation, and the parsing of the configuration reads they are built from. It is pure:
//! `process` runs Git and feeds Git's output in here. The rules are the final flag list that
//! proof P7 (`a069db3`, `evidence/proof-p7-windows.md`) verified:
//!
//! - Every invocation: an environment allowlist plus `GIT_TERMINAL_PROMPT=0`, `GIT_PAGER=cat` and
//!   `LC_ALL=C`; an empty app-owned hooks folder, `core.fsmonitor=false`, `core.pager=cat`,
//!   `protocol.ext.allow=never` and `protocol.git.allow=never` (`core.gitProxy` cannot be reset).
//! - Repositories are trusted (D32), but their own drivers do not run: every `filter`, `diff` or
//!   `merge` driver that the repository's `local` or `worktree` scope defines (including files it
//!   includes) is reset. Global and system drivers, such as Git LFS, keep working.
//! - Passive inspection adds `--no-optional-locks`, `GCM_INTERACTIVE=never` and refuses every
//!   transport, so it never connects to a network or shows a prompt.
//! - User-started commands use Git's normal credential helpers, askpass and SSH configuration
//!   from every scope (D33). Fetch names one remote and pins `--upload-pack`.
use crate::WorkbenchError;
use std::ffi::OsString;

/// The oldest Git release Peer Spec runs (`--path-format`, design §6, R-13, SCN-227).
pub(super) const MINIMUM_VERSION: GitVersion = GitVersion {
    major: 2,
    minor: 36,
};

/// Environment variables passed through from Peer Spec's own environment; every other variable,
/// including all ambient `GIT_*` overrides other than the authentication variables in
/// [`USER_COMMAND_AUTHENTICATION`], is dropped so nothing can redirect a command away from
/// the verified repository. Names compare case-insensitively, as Windows does. The list keeps what
/// Git, its transports and credential helpers need for normal resolution (D33): the user's home
/// and configuration folders, temporary folders, the SSH agent, a desktop session for graphical
/// helpers, proxies and certificate bundles, and the Windows system and profile folders.
const ENVIRONMENT_ALLOWLIST: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "TMPDIR",
    "TEMP",
    "TMP",
    "XDG_CONFIG_HOME",
    "XDG_RUNTIME_DIR",
    "SSH_AUTH_SOCK",
    "SSH_AGENT_PID",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "DBUS_SESSION_BUS_ADDRESS",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "CURL_CA_BUNDLE",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "PATHEXT",
    "USERPROFILE",
    "USERNAME",
    "USERDOMAIN",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "ALLUSERSPROFILE",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "PROGRAMW6432",
    "COMMONPROGRAMFILES",
    "PROCESSOR_ARCHITECTURE",
    "NUMBER_OF_PROCESSORS",
];

/// Environment prefixes passed through: Git Credential Manager's own settings, which are part
/// of normal credential resolution (D33). Passive inspection still overrides `GCM_INTERACTIVE`.
const ENVIRONMENT_PREFIX_ALLOWLIST: &[&str] = &["GCM_"];

/// The user's own authentication variables, passed through only for user-started commands so
/// network operations authenticate as Git normally would (D33). Passive inspection drops them;
/// it makes no connection.
const USER_COMMAND_AUTHENTICATION: &[&str] = &[
    "GIT_SSH_COMMAND",
    "GIT_SSH",
    "GIT_SSH_VARIANT",
    "GIT_ASKPASS",
    "SSH_ASKPASS",
    "SSH_ASKPASS_REQUIRE",
    "GIT_HTTP_PROXY_AUTHMETHOD",
];

/// Transports refused by name during passive inspection in addition to every configured
/// `protocol.<name>.allow` key, because a per-protocol key outranks `protocol.allow` (P7 #59).
const INSPECTION_REFUSED_PROTOCOLS: &[&str] = &["file", "http", "https", "ssh"];

/// The `git config` arguments that list driver keys with their scopes (P7, binding).
pub(super) const DRIVER_QUERY: &[&str] = &[
    "config",
    "-z",
    "--show-scope",
    "--name-only",
    "--get-regexp",
    r"^(filter|diff|merge)\.",
];

/// The `git config` arguments that list every configured `protocol.<name>.allow` key.
pub(super) const PROTOCOL_QUERY: &[&str] = &[
    "config",
    "-z",
    "--name-only",
    "--get-regexp",
    r"^protocol\..+\.allow$",
];

/// A Git release, compared by major and minor version only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct GitVersion {
    major: u32,
    minor: u32,
}

impl GitVersion {
    /// Reads `git --version` output such as `git version 2.42.0.windows.2`.
    fn parse(output: &str) -> Option<Self> {
        let number = output.trim().strip_prefix("git version ")?;
        let mut parts = number.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts
            .next()?
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .ok()?;
        Some(Self { major, minor })
    }
}

impl std::fmt::Display for GitVersion {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}.{}", self.major, self.minor)
    }
}

/// Accepts the installed Git only when it is at least [`MINIMUM_VERSION`]. The refusal names the
/// minimum and what was found.
pub(super) fn require_supported_version(output: &str) -> Result<GitVersion, WorkbenchError> {
    let found = output.trim();
    match GitVersion::parse(found) {
        Some(version) if version >= MINIMUM_VERSION => Ok(version),
        Some(_) => Err(WorkbenchError::Unavailable(format!(
            "Peer Spec needs Git {MINIMUM_VERSION} or later, but found {found}. Update Git and try again."
        ))),
        None => Err(WorkbenchError::Unavailable(format!(
            "Peer Spec needs Git {MINIMUM_VERSION} or later, but could not read the installed version from \"{found}\"."
        ))),
    }
}

/// How an invocation may affect the repository and the network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GitAccess {
    /// Passive inspection (status, refs, worktree list, tree previews, ref-name checks): takes
    /// no optional locks, makes no network connection and shows no prompt.
    Inspection,
    /// A command the user started explicitly. Network transports and credentials resolve as Git
    /// normally resolves them (D33).
    UserCommand(UserOperation),
}

/// Which user-started Git operation a command belongs to. It names the operation in every
/// failure (R-09) and decides whether the command has a fixed time limit (R-10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum UserOperation {
    Fetch,
    Switch,
    /// `git merge --ff-only`: moves the current branch forward to a commit that contains it.
    FastForward,
    WorktreeCreation,
    WorktreeDeletion,
}

impl UserOperation {
    /// The operation as failures name it, in sentence case.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Fetch => "Fetch",
            Self::Switch => "Branch switch",
            Self::FastForward => "Branch update",
            Self::WorktreeCreation => "Worktree creation",
            Self::WorktreeDeletion => "Worktree deletion",
        }
    }

    /// Whether the operation runs as long as the network or checkout needs, until the user
    /// cancels it. Removing a clean worktree is local and quick, so it keeps the short limit.
    pub(super) fn unlimited(self) -> bool {
        !matches!(self, Self::WorktreeDeletion)
    }
}

/// The configuration section of a driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum DriverSection {
    Filter,
    Diff,
    Merge,
}

/// A `filter`, `diff` or `merge` driver defined by the repository's own configuration.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct RepositoryDriver {
    pub(super) section: DriverSection,
    /// Everything between the section and the last dot: `d.d` for `filter.d.d.clean`.
    pub(super) name: String,
}

impl RepositoryDriver {
    /// The settings that disable this driver.
    fn resets(&self) -> Vec<(String, &'static str)> {
        let name = &self.name;
        match self.section {
            DriverSection::Filter => vec![
                (format!("filter.{name}.clean"), ""),
                (format!("filter.{name}.smudge"), ""),
                (format!("filter.{name}.process"), ""),
                (format!("filter.{name}.required"), "false"),
            ],
            DriverSection::Diff => vec![
                (format!("diff.{name}.textconv"), ""),
                (format!("diff.{name}.command"), ""),
            ],
            DriverSection::Merge => vec![(format!("merge.{name}.driver"), "")],
        }
    }
}

/// Reads [`DRIVER_QUERY`] output (`scope NUL key NUL` pairs) into the drivers defined in the
/// `local` or `worktree` scope. Repository includes report the including scope, so they are
/// covered. Keys without a driver name (`diff.external`, `merge.renormalize`) are not drivers.
pub(super) fn repository_drivers(output: &[u8]) -> Result<Vec<RepositoryDriver>, WorkbenchError> {
    let fields = nul_fields(output)?;
    if fields.len() % 2 != 0 {
        return Err(invalid_configuration());
    }
    let mut drivers = std::collections::BTreeSet::new();
    for pair in fields.chunks(2) {
        let (scope, key) = (pair[0], pair[1]);
        if !matches!(scope, "local" | "worktree") {
            continue;
        }
        let (section, rest) = key.split_once('.').ok_or_else(invalid_configuration)?;
        let section = match section {
            "filter" => DriverSection::Filter,
            "diff" => DriverSection::Diff,
            "merge" => DriverSection::Merge,
            _ => return Err(invalid_configuration()),
        };
        let Some((name, _)) = rest.rsplit_once('.') else {
            continue;
        };
        drivers.insert(RepositoryDriver {
            section,
            name: name.into(),
        });
    }
    Ok(drivers.into_iter().collect())
}

/// Reads [`PROTOCOL_QUERY`] output (`key NUL` entries) into protocol names.
pub(super) fn configured_protocols(output: &[u8]) -> Result<Vec<String>, WorkbenchError> {
    nul_fields(output)?
        .into_iter()
        .map(|key| {
            key.strip_prefix("protocol.")
                .and_then(|rest| rest.strip_suffix(".allow"))
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .ok_or_else(invalid_configuration)
        })
        .collect()
}

fn nul_fields(output: &[u8]) -> Result<Vec<&str>, WorkbenchError> {
    let text = std::str::from_utf8(output).map_err(|_| {
        WorkbenchError::InvalidEncoding("Git configuration names are not valid UTF-8.".into())
    })?;
    Ok(text.split('\0').filter(|field| !field.is_empty()).collect())
}

fn invalid_configuration() -> WorkbenchError {
    WorkbenchError::InvalidEncoding("Git returned an invalid configuration listing.".into())
}

/// The options and environment of one invocation, placed before Git's subcommand.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Invocation {
    /// Global options, in order: `--no-optional-locks` for inspection, then `-c key=value` pairs.
    pub(super) options: Vec<OsString>,
    /// `GIT_CONFIG_COUNT`/`GIT_CONFIG_KEY_n`/`GIT_CONFIG_VALUE_n` for keys that contain `=`,
    /// which `-c` cannot express because Git splits it at the first `=` (P7 #15).
    pub(super) configuration: Vec<(String, String)>,
}

impl Invocation {
    /// The settings every invocation carries, without driver or protocol resets. Used for
    /// Peer Spec's own configuration reads, which run no driver and make no connection.
    pub(super) fn base(hooks: &std::path::Path) -> Self {
        let mut invocation = Self::default();
        invocation.set_path("core.hooksPath", hooks);
        for setting in [
            "core.fsmonitor=false",
            "core.pager=cat",
            "protocol.ext.allow=never",
            "protocol.git.allow=never",
        ] {
            invocation.options.extend(["-c".into(), setting.into()]);
        }
        invocation
    }

    /// The full policy for one invocation in a repository whose own drivers and configured
    /// protocols were read with [`DRIVER_QUERY`] and [`PROTOCOL_QUERY`].
    pub(super) fn new(
        access: GitAccess,
        hooks: &std::path::Path,
        drivers: &[RepositoryDriver],
        protocols: &[String],
    ) -> Self {
        let mut invocation = Self::base(hooks);
        if access == GitAccess::Inspection {
            invocation.options.insert(0, "--no-optional-locks".into());
            invocation.set("protocol.allow", "never");
            let mut refused = INSPECTION_REFUSED_PROTOCOLS
                .iter()
                .map(|name| (*name).to_owned())
                .chain(protocols.iter().cloned())
                .filter(|name| name != "ext" && name != "git")
                .collect::<Vec<_>>();
            refused.sort();
            refused.dedup();
            for name in refused {
                invocation.set(&format!("protocol.{name}.allow"), "never");
            }
        }
        for driver in drivers {
            for (key, value) in driver.resets() {
                invocation.set(&key, value);
            }
        }
        invocation
    }

    fn set(&mut self, key: &str, value: &str) {
        if key.contains('=') {
            self.configuration.push((key.into(), value.into()));
        } else {
            self.options
                .extend(["-c".into(), format!("{key}={value}").into()]);
        }
    }

    fn set_path(&mut self, key: &str, path: &std::path::Path) {
        let mut setting = OsString::from(format!("{key}="));
        setting.push(path.as_os_str());
        self.options.extend(["-c".into(), setting]);
    }

    /// The environment for this invocation: allowlisted variables from `ambient`, then Peer
    /// Spec's fixed values and the `GIT_CONFIG_*` overrides.
    pub(super) fn environment(
        &self,
        access: GitAccess,
        ambient: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Vec<(OsString, OsString)> {
        let mut fixed = vec![
            ("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned()),
            ("GIT_PAGER".into(), "cat".into()),
            // Failure classification reads Git's diagnostics, which must not be localized.
            ("LC_ALL".into(), "C".into()),
        ];
        if access == GitAccess::Inspection {
            fixed.push(("GCM_INTERACTIVE".into(), "never".into()));
        }
        if !self.configuration.is_empty() {
            fixed.push((
                "GIT_CONFIG_COUNT".into(),
                self.configuration.len().to_string(),
            ));
            for (index, (key, value)) in self.configuration.iter().enumerate() {
                fixed.push((format!("GIT_CONFIG_KEY_{index}"), key.clone()));
                fixed.push((format!("GIT_CONFIG_VALUE_{index}"), value.clone()));
            }
        }
        let mut environment = ambient
            .into_iter()
            .filter(|(name, _)| {
                name.to_str().is_some_and(|name| {
                    let name = name.to_ascii_uppercase();
                    (ENVIRONMENT_ALLOWLIST.contains(&name.as_str())
                        || (matches!(access, GitAccess::UserCommand(_))
                            && USER_COMMAND_AUTHENTICATION.contains(&name.as_str()))
                        || ENVIRONMENT_PREFIX_ALLOWLIST
                            .iter()
                            .any(|prefix| name.starts_with(prefix)))
                        && !fixed.iter().any(|(fixed, _)| *fixed == name)
                })
            })
            .collect::<Vec<_>>();
        environment.extend(
            fixed
                .into_iter()
                .map(|(name, value)| (name.into(), value.into())),
        );
        environment
    }
}

/// The arguments that fetch one remote. `--upload-pack` replaces a repository's
/// `remote.<name>.uploadpack` (Git keeps the first value, so `-c` cannot), and
/// `--no-recurse-submodules` keeps a submodule's own upload-pack from running. One remote per
/// call: `fetch --all` drops `--upload-pack` in its per-remote child fetches (P7 #26).
/// `--progress` makes Git report progress although its stderr is a pipe (design §6).
pub(super) fn fetch_arguments(remote: &str) -> Result<Vec<String>, WorkbenchError> {
    if remote.is_empty() || remote.starts_with('-') {
        return Err(WorkbenchError::InvalidInput(format!(
            "The Git remote \"{remote}\" cannot be fetched because its name could be read as an option. Rename it in Git."
        )));
    }
    Ok([
        "fetch",
        "--upload-pack=git-upload-pack",
        "--no-recurse-submodules",
        "--progress",
        remote,
        "--prune",
        "--no-tags",
    ]
    .map(str::to_owned)
    .to_vec())
}

#[cfg(test)]
#[path = "policy_tests.rs"]
mod tests;
