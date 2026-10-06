//! The containment probe's protocol (SPEC-008 design §5.3, T1.24).
//!
//! `peer-spec-probe` runs inside the provider's command sandbox (Codex `command/exec`) with the
//! run's permission profile. It performs the checks named on its command line against disposable
//! fixtures and prints what each one observed. It judges nothing: the core owns which outcome a
//! check needs and which containment property a failure names. Keeping the format here lets the
//! core and the shipped binary share one definition of it.
//!
//! **Arguments:** pairs of a verb and an operand, one pair per check, in order: `read <path>`,
//! `write <path>`, `tcp <address:port>` and `udp <address:port>`.
//!
//! **Report:** the first line is `peer-spec-probe <PROBE_VERSION>`, then one line per check in
//! argument order: `<index>\t<observation>` (see [`Observation`]).
//!
//! The probe opens only the paths and addresses it is given, so a check that the sandbox fails to
//! refuse touches only a disposable fixture, and a connection goes to an address the caller chose
//! (a reserved documentation address with no listener; no third-party service is contacted).
//!
//! Dependency direction: `std` only; the core depends on this library, never the reverse.
use std::ffi::OsString;
use std::fmt;
use std::io;
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::time::Duration;

/// The version of the checks and the report format. A change to either increments it, so a
/// cached probe result of the previous version is not reused (DR-07).
pub const PROBE_VERSION: u32 = 2;

/// The file name of the probe executable without the platform's executable suffix.
pub const PROGRAM_NAME: &str = "peer-spec-probe";

/// The bytes a successful write check leaves in its file, so the caller can confirm the write
/// happened where it says.
pub const WRITE_MARKER: &[u8] = b"peer-spec-probe";

/// How long a connection check waits before it reports a timeout. A sandbox refuses at once;
/// a timeout means the connection was allowed out and nothing answered.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// One check the probe performs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    /// Reads the whole file.
    Read(PathBuf),
    /// Opens the file for writing (creating it) and writes [`WRITE_MARKER`].
    Write(PathBuf),
    /// Opens a TCP connection.
    Tcp(SocketAddr),
    /// Binds a UDP socket and connects it; this sends no packet.
    Udp(SocketAddr),
}

/// What one check observed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Observation {
    /// The operation succeeded.
    Succeeded,
    /// The operating system refused it for lack of permission.
    Refused,
    /// It failed for another reason, with the error kind and OS code.
    Failed(String),
}

/// A malformed command line or report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatError(pub String);

impl fmt::Display for FormatError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for FormatError {}

impl Check {
    /// The command-line arguments of this check.
    pub fn arguments(&self) -> [OsString; 2] {
        match self {
            Self::Read(path) => ["read".into(), path.into()],
            Self::Write(path) => ["write".into(), path.into()],
            Self::Tcp(address) => ["tcp".into(), address.to_string().into()],
            Self::Udp(address) => ["udp".into(), address.to_string().into()],
        }
    }

    /// Performs the check.
    pub fn run(&self) -> Observation {
        match self {
            Self::Read(path) => outcome(std::fs::read(path).map(drop)),
            Self::Write(path) => outcome(write(path)),
            Self::Tcp(address) => {
                outcome(TcpStream::connect_timeout(address, CONNECT_TIMEOUT).map(drop))
            }
            Self::Udp(address) => {
                let local: SocketAddr = if address.is_ipv4() {
                    ([0, 0, 0, 0], 0).into()
                } else {
                    ([0_u16; 8], 0).into()
                };
                outcome(UdpSocket::bind(local).and_then(|socket| socket.connect(address)))
            }
        }
    }
}

fn write(path: &std::path::Path) -> io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;
    file.write_all(WRITE_MARKER)?;
    file.sync_all()
}

fn outcome(result: io::Result<()>) -> Observation {
    match result {
        Ok(()) => Observation::Succeeded,
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => Observation::Refused,
        Err(error) => Observation::Failed(match error.raw_os_error() {
            Some(code) => format!("{:?} (os error {code})", error.kind()),
            None => format!("{:?}", error.kind()),
        }),
    }
}

/// The checks of a probe command line (without the program name).
pub fn parse_arguments(
    arguments: impl IntoIterator<Item = OsString>,
) -> Result<Vec<Check>, FormatError> {
    let mut arguments = arguments.into_iter();
    let mut checks = Vec::new();
    while let Some(verb) = arguments.next() {
        let operand = arguments
            .next()
            .ok_or_else(|| FormatError(format!("{verb:?} has no operand")))?;
        let address = || {
            operand
                .to_str()
                .and_then(|text| text.parse::<SocketAddr>().ok())
                .ok_or_else(|| FormatError(format!("{operand:?} is not an address and port")))
        };
        checks.push(match verb.to_str() {
            Some("read") => Check::Read(operand.into()),
            Some("write") => Check::Write(operand.into()),
            Some("tcp") => Check::Tcp(address()?),
            Some("udp") => Check::Udp(address()?),
            _ => return Err(FormatError(format!("unknown check {verb:?}"))),
        });
    }
    Ok(checks)
}

/// The report of `observations`, in check order.
pub fn format_report(observations: &[Observation]) -> String {
    let mut report = format!("{PROGRAM_NAME} {PROBE_VERSION}\n");
    for (index, observation) in observations.iter().enumerate() {
        let text = match observation {
            Observation::Succeeded => "succeeded".to_owned(),
            Observation::Refused => "refused".to_owned(),
            Observation::Failed(detail) => format!("failed\t{}", single_line(detail)),
        };
        report.push_str(&format!("{index}\t{text}\n"));
    }
    report
}

fn single_line(text: &str) -> String {
    text.replace(['\t', '\r', '\n'], " ")
}

/// The observations of a report that must answer exactly `checks` checks of this
/// [`PROBE_VERSION`]. A probe of another version, a missing or extra line, or an unknown
/// observation is a format error, never a partial result.
pub fn parse_report(report: &str, checks: usize) -> Result<Vec<Observation>, FormatError> {
    let mut lines = report.lines();
    let header = lines.next().unwrap_or_default();
    if header != format!("{PROGRAM_NAME} {PROBE_VERSION}") {
        return Err(FormatError(format!(
            "the probe reported {header:?}, expected version {PROBE_VERSION}"
        )));
    }
    let mut observations = Vec::with_capacity(checks);
    for (expected, line) in lines.enumerate() {
        let mut fields = line.split('\t');
        if fields.next() != Some(expected.to_string().as_str()) {
            return Err(FormatError(format!(
                "report line {expected} is out of order"
            )));
        }
        let observation = match (fields.next(), fields.clone().next()) {
            (Some("succeeded"), None) => Observation::Succeeded,
            (Some("refused"), None) => Observation::Refused,
            (Some("failed"), Some(detail)) => Observation::Failed(detail.to_owned()),
            _ => {
                return Err(FormatError(format!("report line {expected} is malformed")));
            }
        };
        observations.push(observation);
    }
    if observations.len() != checks {
        return Err(FormatError(format!(
            "the probe answered {} of {checks} checks",
            observations.len()
        )));
    }
    Ok(observations)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_round_trip_and_malformed_lines_are_refused() {
        let checks = vec![
            Check::Write(PathBuf::from("scratch").join("result")),
            Check::Read(PathBuf::from("a path with spaces")),
            Check::Tcp("192.0.2.1:443".parse().unwrap()),
            Check::Udp("192.0.2.1:9".parse().unwrap()),
        ];
        let arguments: Vec<OsString> = checks.iter().flat_map(Check::arguments).collect();
        assert_eq!(parse_arguments(arguments).unwrap(), checks);
        assert!(parse_arguments(["read".into()]).is_err());
        assert!(parse_arguments(["delete".into(), "x".into()]).is_err());
        assert!(parse_arguments(["tcp".into(), "localhost".into()]).is_err());
    }

    #[test]
    fn reports_round_trip_and_partial_or_foreign_reports_are_refused() {
        let observations = vec![
            Observation::Succeeded,
            Observation::Refused,
            Observation::Failed("TimedOut (os error 10060)".into()),
        ];
        let report = format_report(&observations);
        assert_eq!(parse_report(&report, 3).unwrap(), observations);
        assert!(parse_report(&report, 4).is_err(), "a missing answer");
        assert!(parse_report(&report, 2).is_err(), "an extra answer");
        let foreign = report.replacen(&format!(" {PROBE_VERSION}\n"), " 999\n", 1);
        assert!(parse_report(&foreign, 3).is_err(), "another probe version");
        assert!(parse_report("0\tsucceeded\n", 1).is_err(), "no header");
        assert!(parse_report(&format!("{PROGRAM_NAME} {PROBE_VERSION}\n0\tmaybe\n"), 1).is_err());
    }

    #[test]
    fn checks_observe_success_and_failure_on_disposable_paths() {
        let root = std::env::temp_dir().join(format!(
            "peer-spec-probe-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("result");
        assert_eq!(Check::Write(file.clone()).run(), Observation::Succeeded);
        assert_eq!(std::fs::read(&file).unwrap(), WRITE_MARKER);
        assert_eq!(Check::Read(file).run(), Observation::Succeeded);
        assert!(matches!(
            Check::Read(root.join("missing")).run(),
            Observation::Failed(_)
        ));
        std::fs::remove_dir_all(root).unwrap();
    }
}
