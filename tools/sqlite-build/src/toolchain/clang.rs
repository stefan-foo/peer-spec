//! macOS targets: `clang -arch <arch> -O2 -fPIC`, then `ar rcs` and `ranlib`, as
//! `scripts/compile-sqlite.sh` does. `CC` and `AR` override the programs.

use super::{
    CompileRecord, CompileRequest, capture_stdout, first_line, path_text, program_from_env, render,
    run_step,
};
use crate::failure::Failure;
use crate::target::Arch;
use std::process::Command;

pub fn compile(arch: Arch, request: &CompileRequest<'_>) -> Result<CompileRecord, Failure> {
    let arch_name = match arch {
        Arch::X86_64 => "x86_64",
        Arch::Aarch64 => "arm64",
    };
    let clang = program_from_env("CC", "clang");
    let object = request.work_dir.join("sqlite3.o");

    let mut clang_args: Vec<String> = vec![
        "-arch".into(),
        arch_name.into(),
        "-O2".into(),
        "-fPIC".into(),
    ];
    clang_args.extend(request.defines.iter().map(|define| format!("-D{define}")));
    clang_args.extend([
        format!("-I{}", path_text(request.include_dir)),
        "-c".into(),
        path_text(request.source),
        "-o".into(),
        path_text(&object),
    ]);
    let compiler_identity = first_line(&capture_stdout(
        Command::new(&clang).arg("--version"),
        &clang,
    )?);
    let mut commands = vec![render(&clang, &clang_args)];
    run_step(
        Command::new(&clang).args(&clang_args),
        "clang",
        request.work_dir,
    )?;

    let ar = program_from_env("AR", "ar");
    let ar_args = vec!["rcs".into(), path_text(request.archive), path_text(&object)];
    commands.push(render(&ar, &ar_args));
    run_step(Command::new(&ar).args(&ar_args), "ar", request.work_dir)?;

    let ranlib_args = vec![path_text(request.archive)];
    commands.push(render("ranlib", &ranlib_args));
    run_step(
        Command::new("ranlib").args(&ranlib_args),
        "ranlib",
        request.work_dir,
    )?;

    Ok(CompileRecord {
        compiler_identity,
        commands,
    })
}
