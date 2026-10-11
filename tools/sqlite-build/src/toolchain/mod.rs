//! Compiles the verified amalgamation into a static library with the target's own toolchain,
//! invoked directly (no `cc` crate): `msvc` (cl.exe/lib.exe), `gnu` (gcc/ar), `clang`
//! (clang/ar/ranlib). Each toolchain module spells out its own commands in full; this module
//! owns only the request and record types, the dispatch, and running one logged step.

mod clang;
mod gnu;
mod msvc;

use crate::failure::Failure;
use crate::target::Target;
use std::path::{Path, PathBuf};
use std::process::Command;

/// How the MSVC C runtime is linked; it must match the Rust target's `crt-static` setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MsvcRuntime {
    /// `/MD`, the Rust default for `*-pc-windows-msvc`.
    Dynamic,
    /// `/MT`, for builds with `-C target-feature=+crt-static`.
    Static,
}

/// One compilation of `source` into `archive`; intermediate files and logs go to `work_dir`.
pub struct CompileRequest<'a> {
    pub target: Target,
    pub runtime: MsvcRuntime,
    pub defines: &'a [String],
    pub source: &'a Path,
    /// Directory holding the verified `sqlite3.h`/`sqlite3ext.h` copies, added to the include path.
    pub include_dir: &'a Path,
    pub work_dir: &'a Path,
    pub archive: &'a Path,
}

/// What produced the archive, recorded in `BUILD-COMMAND.txt` and `BUILD-MANIFEST.txt`.
pub struct CompileRecord {
    pub compiler_identity: String,
    pub commands: Vec<String>,
}

pub fn compile(request: &CompileRequest<'_>) -> Result<CompileRecord, Failure> {
    match request.target {
        Target::WindowsMsvc(arch) => msvc::compile(arch, request),
        Target::LinuxGnu(arch) => gnu::compile(arch, request),
        Target::AppleDarwin(arch) => clang::compile(arch, request),
    }
}

/// `CC`/`AR`-style override, or the toolchain's default program.
fn program_from_env(variable: &str, default: &str) -> String {
    std::env::var(variable)
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| default.to_string())
}

pub fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("unknown")
        .to_string()
}

/// A readable rendering of a command for `BUILD-COMMAND.txt`.
fn render(program: &str, args: &[String]) -> String {
    std::iter::once(program)
        .chain(args.iter().map(String::as_str))
        .map(|part| {
            if part.contains([' ', '"', '\'']) {
                format!("\"{}\"", part.replace('"', "\\\""))
            } else {
                part.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn capture_stdout(command: &mut Command, name: &str) -> Result<String, Failure> {
    let output = command
        .output()
        .map_err(|error| Failure::Toolchain(format!("cannot run {name}: {error}")))?;
    if !output.status.success() {
        return Err(Failure::Toolchain(format!(
            "{name} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Runs a build step; its combined output is kept in `work_dir/<step>.log` and shown on failure.
fn run_step(command: &mut Command, step: &str, work_dir: &Path) -> Result<(), Failure> {
    let output = command
        .output()
        .map_err(|error| Failure::Toolchain(format!("cannot run {step}: {error}")))?;
    let mut log = output.stdout;
    log.extend_from_slice(&output.stderr);
    let log_path: PathBuf = work_dir.join(format!("{step}.log"));
    std::fs::write(&log_path, &log).map_err(|error| Failure::io(&log_path, error))?;
    if !output.status.success() {
        return Err(Failure::Toolchain(format!(
            "{step} failed ({}):\n{}",
            output.status,
            String::from_utf8_lossy(&log).trim()
        )));
    }
    Ok(())
}
