//! The environment a built prefix provides to core tests and Tauri builds, printed as shell,
//! PowerShell or `$GITHUB_ENV` assignments on stdout.
//!
//! `libsqlite3-sys` links the prefix through `LIBSQLITE3_SYS_USE_PKG_CONFIG`, `SQLITE3_LIB_DIR`,
//! `SQLITE3_INCLUDE_DIR` and `SQLITE3_STATIC`; `storage/sqlite_build.rs` compiles in
//! `PEERSPEC_SQLITE_SOURCE_ID` and refuses storage in release builds when it is missing or differs.

use crate::digest::sha256_hex;
use crate::failure::Failure;
use crate::manifest::Manifest;
use crate::prefix::BUILD_MANIFEST;
use crate::target::Target;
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

/// Prints the prefix's environment after checking that it was built for `target` and that its
/// archive still has the recorded SHA-256.
pub fn print(prefix: &Path, target: Target, format: Format) -> Result<(), Failure> {
    let manifest = Manifest::read(&prefix.join(BUILD_MANIFEST))?;
    let built_for = manifest.require("TARGET")?;
    if built_for != target.triple() {
        return Err(Failure::Refused(format!(
            "{} was built for {built_for}, not {}",
            prefix.display(),
            target.triple()
        )));
    }
    let archive =
        Path::new(manifest.require("SQLITE3_LIB_DIR")?).join(manifest.require("SQLITE3_ARCHIVE")?);
    let bytes = fs::read(&archive).map_err(|error| Failure::io(&archive, error))?;
    let expected = manifest.require("SQLITE3_ARCHIVE_SHA256")?;
    let actual = sha256_hex(&bytes);
    if actual != expected {
        return Err(Failure::Refused(format!(
            "{} SHA-256 is {actual}, the build manifest records {expected}",
            archive.display()
        )));
    }
    for (variable, key) in VARIABLES {
        println!("{}", assignment(format, variable, manifest.require(key)?)?);
    }
    Ok(())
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
