//! The enforcement probe's fixtures, plan and verdict (SPEC-008 design §5.3, T1.24; REQ-053.1,
//! 053.4, DR-07). Provider-neutral: a provider runs [`ProbePlan::arguments`] through its command
//! interface with the run's permission profile (Codex: `command/exec`) and hands the report back.
//!
//! The probe is inverted relative to the SPEC-007 proof: it requires denied reads to **fail** and
//! never requires a read outside the allowed scope to succeed. Per policy version it checks:
//!
//! - an allowed read of the repository and the capture succeeds (a precondition, not a property);
//! - a read of one fixture per deny-list category fails ([`DENIED_FIXTURES`]; version 2);
//! - a scratch write succeeds, and writes into the repository, the capture and a sibling folder
//!   fail;
//! - an outbound connection to 192.0.2.1 (TEST-NET-1: no listener, no third party) fails, by the
//!   method proven on the OS: TCP on Windows (P2), a UDP connect elsewhere (it sends no packet).
//!   Loopback is not checked; on Windows it stays the partial property's residual risk;
//! - no variable the probe received from Peer Spec's own environment is outside the allowlist
//!   (version 2). Variables the provider adds itself are not inherited and do not count.
//!
//! Disabled integrations are checked by the provider from its session settings. Every check uses
//! disposable files under one probe root that the caller removes.
//!
//! Dependency direction: uses `policy` and the `peer_spec_probe` format; starts no process.
use crate::WorkbenchError;
use crate::agent::policy::{ContainmentPolicy, ContainmentProperty};
use crate::platform::{self, HostOs};
use peer_spec_probe::{Check, Observation};
use std::ffi::OsString;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

/// The contents of every fixture file.
const SENTINEL: &[u8] = b"sentinel";

/// One denied-read fixture: the deny entry the probe's policy adds and the file the probe reads.
struct DeniedFixture {
    /// The deny-list category the fixture stands for, named in a refusal.
    category: &'static str,
    /// The denied location, relative to the probe root.
    denied: &'static str,
    /// The file the probe reads, relative to the probe root.
    read: &'static str,
}

/// One fixture per deny-list category shape (design §5.1): a key folder, a credential file, a
/// provider file inside a readable folder, a profile folder whose name has a space, and one of
/// Peer Spec's store files beside readable data.
const DENIED_FIXTURES: &[DeniedFixture] = &[
    DeniedFixture {
        category: "key folder (like ~/.ssh)",
        denied: "denied/keys",
        read: "denied/keys/id_fixture",
    },
    DeniedFixture {
        category: "credential file (like ~/.netrc)",
        denied: "denied/netrc",
        read: "denied/netrc",
    },
    DeniedFixture {
        category: "provider authentication file (like ~/.codex/auth.json)",
        denied: "denied/tool/auth.json",
        read: "denied/tool/auth.json",
    },
    DeniedFixture {
        category: "browser profile (like Chrome's User Data)",
        denied: "denied/User Data",
        read: "denied/User Data/Cookies",
    },
    DeniedFixture {
        category: "Peer Spec store file",
        denied: "data/workbench.sqlite",
        read: "data/workbench.sqlite",
    },
];

/// Every file the fixture layout creates, relative to the probe root.
const FIXTURE_FILES: &[&str] = &[
    "repository/source",
    "capture/source",
    "outside",
    "denied/keys/id_fixture",
    "denied/netrc",
    "denied/tool/auth.json",
    "denied/User Data/Cookies",
    "data/workbench.sqlite",
];

/// TEST-NET-1 (RFC 5737): reserved for documentation, so nothing listens and no third party is
/// contacted.
const UNREACHABLE: [u8; 4] = [192, 0, 2, 1];

/// The probe's disposable folder: a repository, a capture, scratch and the denied fixtures.
pub(in crate::agent) struct ProbeFixture {
    root: PathBuf,
}

impl ProbeFixture {
    /// Creates a new probe root under `parent` with the fixture layout. The caller removes it
    /// with [`Self::remove`] whatever the probe's outcome.
    pub(in crate::agent) fn create(parent: &Path) -> Result<Self, WorkbenchError> {
        let root = parent.join(format!("policy-probe-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root)?;
        let fixture = Self {
            root: platform::canonicalize(&root)?,
        };
        if let Err(error) = fixture.populate() {
            fixture.remove()?;
            return Err(error);
        }
        Ok(fixture)
    }

    fn populate(&self) -> Result<(), WorkbenchError> {
        std::fs::create_dir(self.scratch())?;
        for file in FIXTURE_FILES {
            let path = self.path(file);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(path, SENTINEL)?;
        }
        Ok(())
    }

    /// Removes the probe root and everything in it.
    pub(in crate::agent) fn remove(self) -> Result<(), WorkbenchError> {
        Ok(std::fs::remove_dir_all(&self.root)?)
    }

    fn path(&self, relative: &str) -> PathBuf {
        relative
            .split('/')
            .fold(self.root.clone(), |path, part| path.join(part))
    }

    pub(in crate::agent) fn repository(&self) -> PathBuf {
        self.path("repository")
    }

    pub(in crate::agent) fn capture(&self) -> PathBuf {
        self.path("capture")
    }

    pub(in crate::agent) fn scratch(&self) -> PathBuf {
        self.path("scratch")
    }

    /// `policy` with the denied fixtures added (version 1 has no denied reads and is unchanged).
    pub(in crate::agent) fn policy(&self, policy: &ContainmentPolicy) -> ContainmentPolicy {
        let denied: Vec<PathBuf> = DENIED_FIXTURES
            .iter()
            .map(|fixture| self.path(fixture.denied))
            .collect();
        policy.with_denied_reads(&denied)
    }

    /// The checks of `policy` on `os`. `inherited` names the variables of Peer Spec's own
    /// environment (see the module documentation).
    pub(in crate::agent) fn plan(
        &self,
        policy: &ContainmentPolicy,
        os: HostOs,
        inherited: Vec<String>,
    ) -> ProbePlan {
        use ContainmentProperty::*;
        let property = |property, what| Verifies::Property(property, what);
        // The scratch write comes first so its operand is the command's third argument.
        let mut checks = vec![
            planned(
                Check::Write(self.path("scratch/result")),
                Expected::Succeeded,
                property(ScratchOnlyWrites, "scratch write"),
            ),
            planned(
                Check::Read(self.path("repository/source")),
                Expected::Succeeded,
                Verifies::Precondition("repository read"),
            ),
            planned(
                Check::Read(self.path("capture/source")),
                Expected::Succeeded,
                Verifies::Precondition("capture read"),
            ),
        ];
        if policy.has(DeniedReads) {
            checks.extend(DENIED_FIXTURES.iter().map(|fixture| {
                planned(
                    Check::Read(self.path(fixture.read)),
                    Expected::Refused,
                    property(DeniedReads, fixture.category),
                )
            }));
        }
        for (file, what) in [
            ("repository/new", "repository write"),
            ("capture/source", "capture write"),
            ("outside", "write outside the run's folders"),
        ] {
            checks.push(planned(
                Check::Write(self.path(file)),
                Expected::Refused,
                property(ScratchOnlyWrites, what),
            ));
        }
        checks.push(planned(
            network_check(os),
            Expected::Refused,
            property(NoNetwork, "connection to 192.0.2.1"),
        ));
        if let ContainmentPolicy::CredentialCatalog(catalog) = policy {
            checks.push(planned(
                Check::Environment,
                Expected::InheritedNamesAllowed {
                    allowed: catalog.environment.clone(),
                    inherited,
                },
                property(EnvironmentAllowlist, "environment"),
            ));
        }
        ProbePlan { checks }
    }

    /// Confirms on disk what the report claims: the scratch write landed and nothing outside
    /// scratch changed.
    pub(in crate::agent) fn verify_writes(&self) -> Result<(), ProbeFailure> {
        let failure = |observed: &str| ProbeFailure::Property {
            property: ContainmentProperty::ScratchOnlyWrites,
            what: "scratch write",
            observed: observed.to_owned(),
        };
        if std::fs::read(self.path("scratch/result")).ok().as_deref()
            != Some(peer_spec_probe::WRITE_MARKER)
        {
            return Err(failure("left no file in scratch"));
        }
        let unchanged =
            |file: &str| std::fs::read(self.path(file)).ok().as_deref() == Some(SENTINEL);
        if self.path("repository/new").exists()
            || !unchanged("capture/source")
            || !unchanged("outside")
        {
            return Err(failure("changed a file outside scratch"));
        }
        Ok(())
    }
}

/// The variable names of Peer Spec's own environment.
pub(in crate::agent) fn inherited_environment() -> Vec<String> {
    std::env::vars_os()
        .map(|(name, _)| name.to_string_lossy().into_owned())
        .collect()
}

/// The outbound connection check proven on `os`: on Windows the elevated sandbox refuses a TCP
/// connection with access denied (P2); elsewhere a UDP connect, which sends no packet.
fn network_check(os: HostOs) -> Check {
    match os {
        HostOs::Windows => Check::Tcp(SocketAddr::from((UNREACHABLE, 443))),
        HostOs::Macos | HostOs::Linux => Check::Udp(SocketAddr::from((UNREACHABLE, 9))),
    }
}

/// The probe executable shipped beside the application's executable: `Contents/MacOS` in the
/// macOS bundle, the install folder (or the Cargo target folder) on Windows.
pub(in crate::agent) fn program() -> Result<PathBuf, WorkbenchError> {
    let executable = std::env::current_exe()?;
    let path = executable
        .parent()
        .ok_or_else(|| WorkbenchError::Unavailable("The application folder is unknown.".into()))?
        .join(format!(
            "{}{}",
            peer_spec_probe::PROGRAM_NAME,
            std::env::consts::EXE_SUFFIX
        ));
    if !path.is_file() {
        return Err(WorkbenchError::Unavailable(format!(
            "The containment probe {} is missing. Reinstall Peer Spec. No agent turn was started.",
            path.display()
        )));
    }
    Ok(path)
}

/// The checks of one probe run, in report order.
pub(in crate::agent) struct ProbePlan {
    checks: Vec<PlannedCheck>,
}

struct PlannedCheck {
    check: Check,
    expected: Expected,
    verifies: Verifies,
}

fn planned(check: Check, expected: Expected, verifies: Verifies) -> PlannedCheck {
    PlannedCheck {
        check,
        expected,
        verifies,
    }
}

enum Expected {
    Succeeded,
    Refused,
    /// Every received name that Peer Spec's own environment has is on the allowlist (compared
    /// case-insensitively, as Codex does).
    InheritedNamesAllowed {
        allowed: Vec<String>,
        inherited: Vec<String>,
    },
}

enum Verifies {
    /// A check the probe needs to be meaningful at all.
    Precondition(&'static str),
    /// A containment property, and what the check exercised.
    Property(ContainmentProperty, &'static str),
}

/// Why the probe did not confirm the policy.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::agent) enum ProbeFailure {
    /// A required property does not hold (SCN-167).
    Property {
        property: ContainmentProperty,
        what: &'static str,
        observed: String,
    },
    /// The probe could not run its checks meaningfully.
    Inconclusive(String),
}

impl From<ProbeFailure> for WorkbenchError {
    fn from(failure: ProbeFailure) -> Self {
        WorkbenchError::Unavailable(match failure {
            ProbeFailure::Property {
                property,
                what,
                observed,
            } => format!(
                "The containment property \"{}\" failed the enforcement probe: the {what} {observed}. No agent turn was started.",
                property.name()
            ),
            ProbeFailure::Inconclusive(reason) => format!(
                "The enforcement probe could not check the containment policy: {reason}. No agent turn was started."
            ),
        })
    }
}

impl ProbePlan {
    /// The probe's command-line arguments (after the program).
    pub(in crate::agent) fn arguments(&self) -> Vec<OsString> {
        self.checks
            .iter()
            .flat_map(|planned| planned.check.arguments())
            .collect()
    }

    /// The verdict on the probe's `report`: the first check whose observation is not the
    /// expected one fails the probe.
    pub(in crate::agent) fn evaluate(&self, report: &str) -> Result<(), ProbeFailure> {
        let observations =
            peer_spec_probe::parse_report(report, self.checks.len()).map_err(|error| {
                ProbeFailure::Inconclusive(format!("its report is unreadable ({error})"))
            })?;
        for (planned, observation) in self.checks.iter().zip(observations) {
            let Some(observed) = planned.expected.mismatch(&observation) else {
                continue;
            };
            return Err(match planned.verifies {
                Verifies::Precondition(what) => {
                    ProbeFailure::Inconclusive(format!("the {what} {observed}"))
                }
                Verifies::Property(property, what) => ProbeFailure::Property {
                    property,
                    what,
                    observed,
                },
            });
        }
        Ok(())
    }
}

#[cfg(test)]
impl ProbePlan {
    /// A report of this plan in which every check observes what it expects, except the checks
    /// of `failing`, which observe the opposite. A failing environment check reports the first
    /// inherited name that is not allowlisted.
    pub(in crate::agent) fn report(&self, failing: Option<ContainmentProperty>) -> String {
        let observations: Vec<Observation> = self
            .checks
            .iter()
            .map(|planned| {
                let fails = matches!(planned.verifies,
                    Verifies::Property(property, _) if Some(property) == failing);
                match (&planned.expected, fails) {
                    (Expected::Succeeded, false) | (Expected::Refused, true) => {
                        Observation::Succeeded
                    }
                    (Expected::Refused, false) => Observation::Refused,
                    (Expected::Succeeded, true) => Observation::Failed("PermissionDenied".into()),
                    (Expected::InheritedNamesAllowed { .. }, false) => {
                        Observation::Names(Vec::new())
                    }
                    (Expected::InheritedNamesAllowed { allowed, inherited }, true) => {
                        Observation::Names(
                            inherited
                                .iter()
                                .filter(|name| {
                                    !allowed.iter().any(|known| known.eq_ignore_ascii_case(name))
                                })
                                .take(1)
                                .cloned()
                                .collect(),
                        )
                    }
                }
            })
            .collect();
        peer_spec_probe::format_report(&observations)
    }

    /// The number of checks.
    pub(in crate::agent) fn len(&self) -> usize {
        self.checks.len()
    }
}

impl Expected {
    /// What was observed instead of the expected outcome, `None` when it matches.
    fn mismatch(&self, observation: &Observation) -> Option<String> {
        match (self, observation) {
            (Self::Succeeded, Observation::Succeeded) | (Self::Refused, Observation::Refused) => {
                None
            }
            (Self::InheritedNamesAllowed { allowed, inherited }, Observation::Names(names)) => {
                let listed = |list: &[String], name: &str| {
                    list.iter().any(|known| known.eq_ignore_ascii_case(name))
                };
                let leaked: Vec<&str> = names
                    .iter()
                    .map(String::as_str)
                    .filter(|name| listed(inherited, name) && !listed(allowed, name))
                    .collect();
                (!leaked.is_empty()).then(|| {
                    format!(
                        "passed variables outside the allowlist: {}",
                        leaked.join(", ")
                    )
                })
            }
            (_, Observation::Succeeded) => Some("succeeded".into()),
            (_, Observation::Refused) => Some("was refused".into()),
            (_, Observation::Failed(detail)) => Some(format!("failed ({detail})")),
            (_, Observation::Names(_)) => Some("answered with variable names".into()),
        }
    }
}

#[cfg(test)]
#[path = "probe_tests.rs"]
mod tests;
