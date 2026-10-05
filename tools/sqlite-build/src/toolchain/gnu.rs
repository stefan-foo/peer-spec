//! Linux targets: `gcc -O2 -fPIC`, then `ar rcs`. `CC` and `AR` override the programs;
//! cross-compiling requires them, because the default `gcc` builds for the host only.

use super::{
    CompileRecord, CompileRequest, capture_stdout, first_line, path_text, program_from_env, render,
    run_step,
};
use crate::failure::Failure;
use crate::target::Arch;
use std::process::Command;

pub fn compile(arch: Arch, request: &CompileRequest<'_>) -> Result<CompileRecord, Failure> {
    if std::env::var_os("CC").is_none() && arch != Arch::host()? {
        return Err(Failure::Toolchain(format!(
            "cross-compiling to {} needs CC and AR set to that target's GCC tools",
            request.target.triple()
        )));
    }
    let gcc = program_from_env("CC", "gcc");
    let object = request.work_dir.join("sqlite3.o");

    let mut gcc_args: Vec<String> = vec!["-O2".into(), "-fPIC".into()];
    gcc_args.extend(request.defines.iter().map(|define| format!("-D{define}")));
    gcc_args.extend([
        format!("-I{}", path_text(request.include_dir)),
        "-c".into(),
        path_text(request.source),
        "-o".into(),
        path_text(&object),
    ]);
    let compiler_identity = first_line(&capture_stdout(Command::new(&gcc).arg("--version"), &gcc)?);
    let mut commands = vec![render(&gcc, &gcc_args)];
    run_step(Command::new(&gcc).args(&gcc_args), "gcc", request.work_dir)?;

    let ar = program_from_env("AR", "ar");
    let ar_args = vec!["rcs".into(), path_text(request.archive), path_text(&object)];
    commands.push(render(&ar, &ar_args));
    run_step(Command::new(&ar).args(&ar_args), "ar", request.work_dir)?;

    Ok(CompileRecord {
        compiler_identity,
        commands,
    })
}
