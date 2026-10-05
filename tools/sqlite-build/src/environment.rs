//! The environment a built prefix provides to core tests and Tauri builds, printed as shell,
//! PowerShell or `$GITHUB_ENV` assignments on stdout.
//!
//! `libsqlite3-sys` links the prefix through `LIBSQLITE3_SYS_USE_PKG_CONFIG`, `SQLITE3_LIB_DIR`,
//! `SQLITE3_INCLUDE_DIR` and `SQLITE3_STATIC`; `storage/sqlite_build.rs` compiles in
//! `PEERSPEC_SQLITE_SOURCE_ID` and refuses storage in release builds when it is missing or differs.

use crate::digest::sha256_hex;
use crate::failure::Failure;
use crate::manifest::Manifest;
use crate::options::ReviewedOptions;
use crate::prefix::BUILD_MANIFEST;
use crate::target::Target;
use crate::toolchain::path_text;
use crate::vendored::VerifiedSources;
use std::fs;
use std::path::Path;

/// Each variable and the build-manifest key that holds its value, in output order.
const VARIABLES: [(&str, &str); 5] = [
    ("PEERSPEC_SQLITE_SOURCE_ID", "SQLITE_SOURCE_ID"),
    ("SQLITE3_LIB_DIR", "SQLITE3_LIB_DIR"),
    ("SQLITE3_INCLUDE_DIR", "SQLITE3_INCLUDE_DIR"),
    ("SQLITE3_STATIC", "SQLITE3_STATIC"),
    (
        "LIBSQLITE3_SYS_USE_PKG_CONFIG",
        "LIBSQLITE3_SYS_USE_PKG_CONFIG",
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// `export KEY='value'` for POSIX shells.
    Shell,
    /// `$env:KEY = 'value'` for PowerShell.
    PowerShell,
    /// `KEY=value` lines to append to `$GITHUB_ENV`.
    GithubEnv,
}

impl Format {
    pub fn parse(text: &str) -> Result<Self, Failure> {
        match text {
            "shell" => Ok(Self::Shell),
            "powershell" => Ok(Self::PowerShell),
            "github-env" => Ok(Self::GithubEnv),
            other => Err(Failure::Usage(format!("unknown format {other}"))),
        }
    }

    pub fn host_default() -> Self {
        if cfg!(windows) {
            Self::PowerShell
        } else {
            Self::Shell
        }
    }
}

/// Prints the prefix's environment after `checked_values` accepted it.
pub fn print(
    prefix: &Path,
    target: Target,
    format: Format,
    sources: &VerifiedSources,
    options: &ReviewedOptions,
) -> Result<(), Failure> {
    for (variable, value) in checked_values(prefix, target, sources, options)? {
        println!("{}", assignment(format, variable, &value)?);
    }
    Ok(())
}

/// The variable values of `prefix`, once it is proven to come from the current reviewed inputs:
/// built for `target` from the same source ID, `sqlite3.c` SHA3-256 and option list as the
/// verified vendored sources and `reviewed-options.txt`, laid out at `prefix` itself (the paths
/// printed come from `prefix` and must equal the recorded ones), and its archive still has the
/// recorded SHA-256. Any difference means the prefix is stale: rebuild it with `build`.
fn checked_values(
    prefix: &Path,
    target: Target,
    sources: &VerifiedSources,
    options: &ReviewedOptions,
) -> Result<Vec<(&'static str, String)>, Failure> {
    let manifest = Manifest::read(&prefix.join(BUILD_MANIFEST))?;
    let built_for = manifest.require("TARGET")?;
    if built_for != target.triple() {
        return Err(Failure::Refused(format!(
            "{} was built for {built_for}, not {}",
            prefix.display(),
            target.triple()
        )));
    }
    for (key, current) in [
        ("SQLITE_SOURCE_ID", sources.source_id.clone()),
        ("SQLITE3_C_SHA3_256", sources.c_sha3_256.clone()),
        ("SQLITE3_OPTIONS", options.defines.join(" ")),
    ] {
        let recorded = manifest.require(key)?;
        if recorded != current {
            return Err(Failure::Refused(format!(
                "{} records {key}={recorded}, but the vendored sources and reviewed options \
                 now give {current}; rebuild with `sqlite-build build`",
                prefix.display()
            )));
        }
    }
    let lib_dir = path_text(&prefix.join("lib"));
    let include_dir = path_text(&prefix.join("include"));
    for (key, actual) in [
        ("SQLITE3_LIB_DIR", &lib_dir),
        ("SQLITE3_INCLUDE_DIR", &include_dir),
    ] {
        let recorded = manifest.require(key)?;
        if recorded != actual {
            return Err(Failure::Refused(format!(
                "{} records {key}={recorded}, but the prefix is {}; rebuild with \
                 `sqlite-build build --out`",
                prefix.display(),
                prefix.display()
            )));
        }
    }
    let archive = prefix
        .join("lib")
        .join(manifest.require("SQLITE3_ARCHIVE")?);
    let bytes = fs::read(&archive).map_err(|error| Failure::io(&archive, error))?;
    let expected = manifest.require("SQLITE3_ARCHIVE_SHA256")?;
    let actual = sha256_hex(&bytes);
    if actual != expected {
        return Err(Failure::Refused(format!(
            "{} SHA-256 is {actual}, the build manifest records {expected}",
            archive.display()
        )));
    }
    VARIABLES
        .into_iter()
        .map(|(variable, key)| Ok((variable, manifest.require(key)?.to_string())))
        .collect()
}

fn assignment(format: Format, variable: &str, value: &str) -> Result<String, Failure> {
    if value.contains(['\n', '\r']) {
        return Err(Failure::Refused(format!(
            "{variable} contains a line break"
        )));
    }
    Ok(match format {
        Format::Shell => format!("export {variable}='{}'", value.replace('\'', "'\\''")),
        Format::PowerShell => format!("$env:{variable} = '{}'", value.replace('\'', "''")),
        Format::GithubEnv => format!("{variable}={value}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources() -> VerifiedSources {
        VerifiedSources {
            source: Vec::new(),
            header: Vec::new(),
            extension_header: Vec::new(),
            version: "3.0.0".into(),
            source_id: "current-id".into(),
            c_sha3_256: "current-sha3".into(),
        }
    }

    fn options() -> ReviewedOptions {
        ReviewedOptions {
            defines: vec!["A=1".into(), "B=0".into()],
        }
    }

    fn prefix_with(name: &str, source_id: &str, options: &str) -> std::path::PathBuf {
        let prefix =
            std::env::temp_dir().join(format!("sqlite-build-{name}-{}", std::process::id()));
        fs::create_dir_all(&prefix).expect("creates the prefix");
        let target = Target::host().expect("host target");
        Manifest::write(
            &prefix.join(BUILD_MANIFEST),
            &[
                ("TARGET", target.triple().to_string()),
                ("SQLITE_SOURCE_ID", source_id.to_string()),
                ("SQLITE3_C_SHA3_256", "current-sha3".to_string()),
                ("SQLITE3_OPTIONS", options.to_string()),
                ("SQLITE3_ARCHIVE", target.archive_name().to_string()),
                ("SQLITE3_LIB_DIR", path_text(&prefix.join("lib"))),
                ("SQLITE3_INCLUDE_DIR", path_text(&prefix.join("include"))),
            ],
        )
        .expect("writes the manifest");
        prefix
    }

    #[test]
    fn env_refuses_a_prefix_built_from_other_sources() {
        let target = Target::host().expect("host target");
        let stale = prefix_with("source-id", "old-id", "A=1 B=0");
        let error = checked_values(&stale, target, &sources(), &options())
            .expect_err("a different source ID is refused");
        assert!(error.to_string().contains("rebuild"), "{error}");

        let other_options = prefix_with("options", "current-id", "A=1");
        let error = checked_values(&other_options, target, &sources(), &options())
            .expect_err("different options are refused");
        assert!(error.to_string().contains("SQLITE3_OPTIONS"), "{error}");
    }

    #[test]
    fn env_refuses_recorded_directories_that_differ_from_the_prefix() {
        let target = Target::host().expect("host target");
        let prefix = prefix_with("moved", "current-id", "A=1 B=0");
        let moved = prefix.join("..").join(prefix.file_name().expect("name"));
        let error = checked_values(&moved, target, &sources(), &options())
            .expect_err("a differently spelled prefix is refused");
        assert!(error.to_string().contains("SQLITE3_LIB_DIR"), "{error}");
    }

    #[test]
    fn assignments_quote_for_each_shell() {
        let value = "2026-07-24 19:02:57 it's";
        assert_eq!(
            assignment(Format::Shell, "K", value).expect("renders"),
            "export K='2026-07-24 19:02:57 it'\\''s'"
        );
        assert_eq!(
            assignment(Format::PowerShell, "K", value).expect("renders"),
            "$env:K = '2026-07-24 19:02:57 it''s'"
        );
        assert_eq!(
            assignment(Format::GithubEnv, "K", value).expect("renders"),
            "K=2026-07-24 19:02:57 it's"
        );
        assert!(assignment(Format::GithubEnv, "K", "a\nb").is_err());
    }
}
