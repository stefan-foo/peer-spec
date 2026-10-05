//! `sqlite-build`: builds the vendored, reviewed SQLite for one target and prints the environment
//! that makes `libsqlite3-sys` link it and the core's startup assertion recognize it
//! (SPEC-008 T1.3). See `README.md`.
//!
//! This file is the command line only. Flow: `vendored` verifies the sources, `options` reads the
//! reviewed definitions, `prefix` drives `toolchain` and writes the output, `environment` prints
//! the variables. Diagnostics go to stderr and the environment to stdout.

mod digest;
mod environment;
mod failure;
mod manifest;
mod options;
mod prefix;
mod target;
mod toolchain;
mod vendored;

use environment::Format;
use failure::Failure;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use target::Target;
use toolchain::MsvcRuntime;

const USAGE: &str = "\
usage:
  sqlite-build build  [--target <triple>] [--out <dir>] [--repo <dir>] [--crt-static] [--format <format>]
  sqlite-build env    [--target <triple>] [--out <dir>] [--repo <dir>] [--format <format>]
  sqlite-build verify [--repo <dir>]

  build   verify the vendored sources, compile them with the reviewed options, print the env
  env     re-check the sources, options, archive digest and provenance of a build, print its env
  verify  verify the vendored sources and the reviewed option list only

  --target  x86_64-pc-windows-msvc, aarch64-pc-windows-msvc, x86_64-unknown-linux-gnu,
            aarch64-unknown-linux-gnu, x86_64-apple-darwin, aarch64-apple-darwin (default: host)
  --out     output prefix (default: <repo>/.build/sqlite/<target>)
  --repo    repository root (default: the checkout this tool was built from)
  --crt-static  MSVC only: link the static C runtime (/MT) for +crt-static Rust builds
  --format  shell | powershell | github-env (default: powershell on Windows, shell elsewhere)";

enum Command {
    Build,
    Env,
    Verify,
}

struct Arguments {
    command: Command,
    target: Target,
    repo: PathBuf,
    out: Option<PathBuf>,
    runtime: MsvcRuntime,
    format: Format,
}

fn parse(arguments: Vec<String>) -> Result<Arguments, Failure> {
    let mut arguments = arguments.into_iter();
    let command = match arguments.next().as_deref() {
        Some("build") => Command::Build,
        Some("env") => Command::Env,
        Some("verify") => Command::Verify,
        Some(other) => return Err(Failure::Usage(format!("unknown command {other}"))),
        None => return Err(Failure::Usage("missing command".into())),
    };
    let mut parsed = Arguments {
        command,
        target: Target::host()?,
        repo: default_repo(),
        out: None,
        runtime: MsvcRuntime::Dynamic,
        format: Format::host_default(),
    };
    while let Some(flag) = arguments.next() {
        let mut value = || {
            arguments
                .next()
                .ok_or_else(|| Failure::Usage(format!("{flag} needs a value")))
        };
        match flag.as_str() {
            "--target" => parsed.target = Target::parse(&value()?)?,
            "--repo" => parsed.repo = absolute(Path::new(&value()?))?,
            "--out" => parsed.out = Some(absolute(Path::new(&value()?))?),
            "--crt-static" => parsed.runtime = MsvcRuntime::Static,
            "--format" => parsed.format = Format::parse(&value()?)?,
            other => return Err(Failure::Usage(format!("unknown argument {other}"))),
        }
    }
    Ok(parsed)
}

/// The checkout this tool belongs to: `tools/sqlite-build` is two levels below the root.
fn default_repo() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .and_then(Path::parent)
        .unwrap_or(manifest_dir)
        .to_path_buf()
}

fn absolute(path: &Path) -> Result<PathBuf, Failure> {
    std::path::absolute(path).map_err(|error| Failure::io(path, error))
}

fn run(arguments: Arguments) -> Result<(), Failure> {
    let prefix = arguments.out.clone().unwrap_or_else(|| {
        arguments
            .repo
            .join(".build")
            .join("sqlite")
            .join(arguments.target.triple())
    });
    match arguments.command {
        Command::Verify => {
            let sources = vendored::verify(&arguments.repo)?;
            let options = options::read(&arguments.repo)?;
            eprintln!(
                "Vendored SQLite {} and {} reviewed definitions verified",
                sources.version,
                options.defines.len()
            );
            Ok(())
        }
        Command::Build => {
            let sources = vendored::verify(&arguments.repo)?;
            let options = options::read(&arguments.repo)?;
            prefix::build(
                &prefix,
                arguments.target,
                arguments.runtime,
                &sources,
                &options,
            )?;
            environment::print(
                &prefix,
                arguments.target,
                arguments.format,
                &sources,
                &options,
            )
        }
        Command::Env => {
            let sources = vendored::verify(&arguments.repo)?;
            let options = options::read(&arguments.repo)?;
            environment::print(
                &prefix,
                arguments.target,
                arguments.format,
                &sources,
                &options,
            )
        }
    }
}

fn main() -> ExitCode {
    match parse(std::env::args().skip(1).collect()).and_then(run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("sqlite-build: {failure}");
            ExitCode::from(2)
        }
    }
}
