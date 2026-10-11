//! `peer-spec-probe`: performs the checks on its command line and prints what each observed
//! (see the library documentation). Exit status 0 means the report was printed, whatever it says;
//! 2 means the command line was malformed and nothing was checked.
use std::io::Write;

fn main() {
    let checks = match peer_spec_probe::parse_arguments(std::env::args_os().skip(1)) {
        Ok(checks) => checks,
        Err(error) => {
            eprintln!("{}: {error}", peer_spec_probe::PROGRAM_NAME);
            std::process::exit(2);
        }
    };
    let observations: Vec<_> = checks.iter().map(peer_spec_probe::Check::run).collect();
    let report = peer_spec_probe::format_report(&observations);
    let mut stdout = std::io::stdout().lock();
    if stdout
        .write_all(report.as_bytes())
        .and_then(|()| stdout.flush())
        .is_err()
    {
        std::process::exit(1);
    }
}
