//! The output prefix of one build, laid out like the macOS script's:
//! `include/sqlite3.h`, `include/sqlite3ext.h`, `lib/<archive>`, `lib/sqlite3.pc`,
//! `lib/pkgconfig/sqlite3.pc`, `obj/` (object and step logs), `BUILD-COMMAND.txt` and
//! `BUILD-MANIFEST.txt`. The manifest is written last, so it only ever describes a finished build.

use crate::digest::sha256_hex;
use crate::failure::Failure;
use crate::manifest::Manifest;
use crate::options::{OPTIONS_FILE, ReviewedOptions};
use crate::target::Target;
use crate::toolchain::{self, CompileRequest, MsvcRuntime, path_text};
use crate::vendored::{VerifiedSources, contains};
use std::fs;
use std::path::{Path, PathBuf};

pub const BUILD_MANIFEST: &str = "BUILD-MANIFEST.txt";

/// Symbols whose presence would mean loadable extensions were compiled in. The check is a byte
/// substring search of the whole archive, so it is stricter than an export check (a mention in a
/// string or debug record also fails) and fails closed.
const FORBIDDEN_SYMBOLS: [&str; 2] = ["sqlite3_load_extension", "sqlite3_enable_load_extension"];

/// Builds `sources` with `options` for `target` into `prefix`.
pub fn build(
    prefix: &Path,
    target: Target,
    runtime: MsvcRuntime,
    sources: &VerifiedSources,
    options: &ReviewedOptions,
) -> Result<(), Failure> {
    let include_dir = prefix.join("include");
    let lib_dir = prefix.join("lib");
    let work_dir = prefix.join("obj");
    for dir in [&include_dir, &lib_dir.join("pkgconfig"), &work_dir] {
        fs::create_dir_all(dir).map_err(|error| Failure::io(dir, error))?;
    }
    // pkg-config cannot quote a prefix with whitespace; refuse before touching the output.
    let pkg_config = pkg_config_file(prefix, &sources.version)?;
    let archive = lib_dir.join(target.archive_name());
    for stale in [prefix.join(BUILD_MANIFEST), archive.clone()] {
        remove_if_present(&stale)?;
    }

    // Compile the copies written here: they are the bytes `vendored::verify` hashed.
    let source = work_dir.join("sqlite3.c");
    for (path, bytes) in [
        (&source, &sources.source),
        (&include_dir.join("sqlite3.h"), &sources.header),
        (&include_dir.join("sqlite3ext.h"), &sources.extension_header),
    ] {
        fs::write(path, bytes).map_err(|error| Failure::io(path, error))?;
    }

    eprintln!(
        "Compiling SQLite {} for {} with {} reviewed definitions",
        sources.version,
        target.triple(),
        options.defines.len()
    );
    let record = toolchain::compile(&CompileRequest {
        target,
        runtime,
        defines: &options.defines,
        source: &source,
        include_dir: &include_dir,
        work_dir: &work_dir,
        archive: &archive,
    })?;

    let archive_bytes = fs::read(&archive).map_err(|error| Failure::io(&archive, error))?;
    for symbol in FORBIDDEN_SYMBOLS {
        if contains(&archive_bytes, symbol.as_bytes()) {
            return Err(Failure::Refused(format!(
                "{symbol} is present in {}; loadable extensions must be omitted",
                archive.display()
            )));
        }
    }
    // libsqlite3-sys probes `<SQLITE3_LIB_DIR>/pkgconfig` first, so the file there keeps a
    // system SQLite from winning that probe; `lib/sqlite3.pc` mirrors the macOS layout.
    for path in [
        lib_dir.join("sqlite3.pc"),
        lib_dir.join("pkgconfig").join("sqlite3.pc"),
    ] {
        fs::write(&path, &pkg_config).map_err(|error| Failure::io(&path, error))?;
    }
    let command_path = prefix.join("BUILD-COMMAND.txt");
    let command_text = format!(
        "# compiler: {}\n{}\n",
        record.compiler_identity,
        record.commands.join("\n")
    );
    fs::write(&command_path, command_text).map_err(|error| Failure::io(&command_path, error))?;

    let archive_sha256 = sha256_hex(&archive_bytes);
    Manifest::write(
        &prefix.join(BUILD_MANIFEST),
        &[
            ("TARGET", target.triple().to_string()),
            ("SQLITE_VERSION", sources.version.clone()),
            ("SQLITE_SOURCE_ID", sources.source_id.clone()),
            ("SQLITE3_C_SHA3_256", sources.c_sha3_256.clone()),
            ("SQLITE3_ARCHIVE", target.archive_name().to_string()),
            ("SQLITE3_ARCHIVE_SHA256", archive_sha256.clone()),
            ("SQLITE3_OPTIONS_SOURCE", OPTIONS_FILE.to_string()),
            ("SQLITE3_OPTIONS", options.defines.join(" ")),
            ("SQLITE3_COMPILER", record.compiler_identity),
            ("SQLITE3_LIB_DIR", path_text(&lib_dir)),
            ("SQLITE3_INCLUDE_DIR", path_text(&include_dir)),
            ("SQLITE3_STATIC", "1".to_string()),
            ("LIBSQLITE3_SYS_USE_PKG_CONFIG", "1".to_string()),
        ],
    )?;
    eprintln!(
        "SQLite {} prepared at {}\narchive_sha256={archive_sha256}",
        sources.version,
        prefix.display()
    );
    Ok(())
}

fn remove_if_present(path: &PathBuf) -> Result<(), Failure> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(Failure::io(path, error)),
    }
}

fn pkg_config_file(prefix: &Path, version: &str) -> Result<String, Failure> {
    let prefix = path_text(prefix).replace('\\', "/");
    if prefix.contains(char::is_whitespace) {
        return Err(Failure::Refused(format!(
            "the prefix {prefix} contains whitespace, which sqlite3.pc cannot express; \
             choose an --out without spaces"
        )));
    }
    Ok(format!(
        "prefix={prefix}\n\
         exec_prefix=${{prefix}}\n\
         libdir=${{prefix}}/lib\n\
         includedir=${{prefix}}/include\n\
         \n\
         Name: sqlite3\n\
         Description: SQLite {version} vendored static build for Peer Spec\n\
         Version: {version}\n\
         Libs: -L${{libdir}} -lsqlite3\n\
         Cflags: -I${{includedir}}\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkg_config_refuses_a_prefix_with_whitespace() {
        assert!(pkg_config_file(Path::new("/tmp/with space"), "3.0").is_err());
        let text = pkg_config_file(Path::new("/tmp/ok"), "3.0").expect("renders");
        assert!(text.starts_with("prefix=/tmp/ok\n"));
    }
}
