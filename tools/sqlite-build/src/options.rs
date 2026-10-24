//! The reviewed compile-time definitions, read from `tools/sqlite-build/reviewed-options.txt`.
//!
//! The macOS app script and every toolchain in this tool consume that same file.

use crate::failure::Failure;
use std::fs;
use std::path::{Path, PathBuf};

/// Repository-relative location of the reviewed definition list.
pub const OPTIONS_FILE: &str = "tools/sqlite-build/reviewed-options.txt";
/// Definitions the storage startup assertion depends on (`storage/sqlite_build.rs`).
const REQUIRED_DEFINES: [&str; 3] = [
    "SQLITE_OMIT_LOAD_EXTENSION=1",
    "SQLITE_DEFAULT_DEFENSIVE=1",
    "SQLITE_TRUSTED_SCHEMA=0",
];

/// The reviewed, target-independent preprocessor definitions (without `-D`), in file order.
pub struct ReviewedOptions {
    pub defines: Vec<String>,
}

/// Reads and validates the shared reviewed definitions under `repo`.
pub fn read(repo: &Path) -> Result<ReviewedOptions, Failure> {
    let path = repo.join(OPTIONS_FILE);
    let text = fs::read_to_string(&path).map_err(|error| Failure::io(&path, error))?;
    let defines = parse_options_file(&text).map_err(|reason| refusal(&path, reason))?;

    Ok(ReviewedOptions { defines })
}

fn refusal(path: &Path, reason: String) -> Failure {
    Failure::Refused(format!("{}: {reason}", PathBuf::from(path).display()))
}

fn parse_options_file(text: &str) -> Result<Vec<String>, String> {
    let mut defines = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !is_definition(line) {
            return Err(format!("`{line}` is not a NAME or NAME=VALUE definition"));
        }
        defines.push(line.to_string());
    }
    for required in REQUIRED_DEFINES {
        if !defines.iter().any(|define| define == required) {
            return Err(format!("`{required}` is missing"));
        }
    }
    Ok(defines)
}

fn is_definition(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '=')
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "# comment\nSQLITE_THREADSAFE=1\nSQLITE_DEFAULT_DEFENSIVE=1\n\nSQLITE_TRUSTED_SCHEMA=0\nSQLITE_OMIT_LOAD_EXTENSION=1\nHAVE_ISNAN\n";
    #[test]
    fn parses_reviewed_definitions_in_file_order() {
        let file = parse_options_file(FILE).expect("file parses");
        assert_eq!(file.last().map(String::as_str), Some("HAVE_ISNAN"));
    }

    #[test]
    fn refuses_a_missing_required_definition() {
        assert!(parse_options_file(&FILE.replace("SQLITE_OMIT_LOAD_EXTENSION=1\n", "")).is_err());
    }

    #[test]
    fn refuses_a_definition_with_compiler_arguments() {
        assert!(parse_options_file(&format!("{FILE}SQLITE_EXTRA -fno-strict-aliasing\n")).is_err());
    }

    #[test]
    fn the_checked_in_shared_list_is_valid() {
        let repo = Path::new(
            &std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets the manifest directory"),
        )
        .join("../..");
        let options = read(&repo).expect("checked-in options parse");
        assert!(options.defines.len() >= REQUIRED_DEFINES.len());
    }
}
