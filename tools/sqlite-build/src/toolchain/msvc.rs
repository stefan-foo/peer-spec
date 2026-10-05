//! Windows targets: `cl.exe` and `lib.exe`.
//!
//! The developer environment is the active one when it already targets the wanted architecture
//! (`VSCMD_ARG_TGT_ARCH`); otherwise the newest Visual Studio with the matching C++ tools is found
//! through `vswhere.exe` and its `vcvarsall.bat` environment is captured and used for every step.

use super::{CompileRecord, CompileRequest, MsvcRuntime, first_line, path_text, render, run_step};
use crate::failure::Failure;
use crate::target::Arch;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn compile(arch: Arch, request: &CompileRequest<'_>) -> Result<CompileRecord, Failure> {
    let environment = Environment::for_target(arch)?;
    let cl = environment.find_program("cl.exe")?;
    let lib = environment.find_program("lib.exe")?;
    let object = request.work_dir.join("sqlite3.obj");

    let runtime = match request.runtime {
        MsvcRuntime::Dynamic => "/MD",
        MsvcRuntime::Static => "/MT",
    };
    let mut args: Vec<String> = ["/nologo", "/c", "/O2", runtime].map(String::from).to_vec();
    args.extend(request.defines.iter().map(|define| format!("/D{define}")));
    args.push(format!("/I{}", path_text(request.include_dir)));
    args.push(format!("/Fo{}", path_text(&object)));
    args.push(path_text(request.source));

    // `cl` with no arguments prints its version banner on stderr and exits non-zero.
    let banner = environment
        .command(&cl)
        .output()
        .map_err(|error| Failure::io(&cl, error))?;
    let compiler_identity = first_line(&String::from_utf8_lossy(&banner.stderr));

    let mut commands = vec![render(&path_text(&cl), &args)];
    run_step(environment.command(&cl).args(&args), "cl", request.work_dir)?;

    let lib_args = vec![
        "/nologo".to_string(),
        format!("/OUT:{}", path_text(request.archive)),
        path_text(&object),
    ];
    commands.push(render(&path_text(&lib), &lib_args));
    run_step(
        environment.command(&lib).args(&lib_args),
        "lib",
        request.work_dir,
    )?;
    Ok(CompileRecord {
        compiler_identity,
        commands,
    })
}

/// The MSVC developer environment for one target architecture.
struct Environment {
    /// `None` inherits the current process environment (an active developer prompt).
    variables: Option<Vec<(String, String)>>,
}

impl Environment {
    fn for_target(arch: Arch) -> Result<Self, Failure> {
        let inherited = Self { variables: None };
        let active_target = std::env::var("VSCMD_ARG_TGT_ARCH").ok();
        if active_target.as_deref() == Some(vs_arch(arch))
            && inherited.find_program("cl.exe").is_ok()
        {
            return Ok(inherited);
        }
        load_vcvars(arch)
    }

    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        if let Some(variables) = &self.variables {
            command
                .env_clear()
                .envs(variables.iter().map(|(key, value)| (key, value)));
        }
        command
    }

    fn find_program(&self, name: &str) -> Result<PathBuf, Failure> {
        let path = match &self.variables {
            Some(variables) => variables
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("PATH"))
                .map(|(_, value)| value.clone()),
            None => std::env::var("PATH").ok(),
        };
        path.and_then(|path| {
            std::env::split_paths(&path)
                .map(|dir| dir.join(name))
                .find(|candidate| candidate.is_file())
        })
        .ok_or_else(|| Failure::Toolchain(format!("{name} is not on the MSVC environment's PATH")))
    }
}

fn vs_arch(arch: Arch) -> &'static str {
    match arch {
        Arch::X86_64 => "x64",
        Arch::Aarch64 => "arm64",
    }
}

#[cfg(windows)]
fn load_vcvars(arch: Arch) -> Result<Environment, Failure> {
    use std::os::windows::process::CommandExt;

    let program_files = std::env::var("ProgramFiles(x86)")
        .map_err(|_| Failure::Toolchain("ProgramFiles(x86) is not set".into()))?;
    let vswhere = Path::new(&program_files)
        .join("Microsoft Visual Studio")
        .join("Installer")
        .join("vswhere.exe");
    let component = match arch {
        Arch::X86_64 => "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
        Arch::Aarch64 => "Microsoft.VisualStudio.Component.VC.Tools.ARM64",
    };
    let output = Command::new(&vswhere)
        .args(["-latest", "-products", "*", "-requires", component])
        .args(["-property", "installationPath"])
        .output()
        .map_err(|error| {
            Failure::Toolchain(format!("cannot run {}: {error}", vswhere.display()))
        })?;
    let installation = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !output.status.success() || installation.is_empty() {
        return Err(Failure::Toolchain(format!(
            "no Visual Studio installation with {component} was found"
        )));
    }
    let vcvarsall = Path::new(&installation)
        .join("VC")
        .join("Auxiliary")
        .join("Build")
        .join("vcvarsall.bat");
    if !vcvarsall.is_file() {
        return Err(Failure::Toolchain(format!(
            "{} is missing",
            vcvarsall.display()
        )));
    }
    let host = vs_arch(Arch::host()?);
    let wanted = vs_arch(arch);
    let argument = if host == wanted {
        wanted.to_string()
    } else {
        format!("{host}_{wanted}")
    };
    // `cmd /s /c "<line>"` strips only the outer quotes, so the quoted script path survives.
    // `/u` makes `cmd` write its built-in output (`set`) as UTF-16LE, so non-ASCII paths in the
    // environment survive the capture.
    let line = format!("\"\"{}\" {argument} >nul && set\"", vcvarsall.display());
    let output = Command::new("cmd.exe")
        .args(["/u", "/d", "/s", "/c"])
        .raw_arg(&line)
        .output()
        .map_err(|error| Failure::Toolchain(format!("cannot run vcvarsall.bat: {error}")))?;
    if !output.status.success() {
        return Err(Failure::Toolchain(format!(
            "vcvarsall.bat {argument} failed: {}",
            decode_utf16le(&output.stdout)?.trim()
        )));
    }
    let variables: Vec<(String, String)> = decode_utf16le(&output.stdout)?
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(key, _)| !key.is_empty())
        .map(|(key, value)| (key.to_string(), value.trim_end().to_string()))
        .collect();
    if !variables
        .iter()
        .any(|(key, value)| key == "VSCMD_ARG_TGT_ARCH" && value == wanted)
    {
        return Err(Failure::Toolchain(format!(
            "vcvarsall.bat {argument} did not set up a {wanted} environment"
        )));
    }
    Ok(Environment {
        variables: Some(variables),
    })
}

/// Decodes `cmd /u` output; unpaired surrogates are refused rather than replaced, because a
/// replaced character would put a wrong path into the compiler's environment.
#[cfg(windows)]
fn decode_utf16le(bytes: &[u8]) -> Result<String, Failure> {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    String::from_utf16(&units).map_err(|_| {
        Failure::Toolchain("the vcvarsall.bat environment is not valid UTF-16 text".into())
    })
}

#[cfg(not(windows))]
fn load_vcvars(_arch: Arch) -> Result<Environment, Failure> {
    Err(Failure::Toolchain(
        "MSVC targets are built on Windows, or from an active MSVC developer environment".into(),
    ))
}
