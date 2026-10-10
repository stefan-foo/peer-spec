//! The reviewed compile-time definitions, read from `tools/sqlite-build/reviewed-options.txt`.
//!
//! That file is the single source of truth for this tool. Until a Mac session moves the macOS app
//! build onto it, `scripts/compile-sqlite.sh` keeps its own `flags=( ... )` copy; every build
//! compares the two and refuses on any difference, so they cannot drift silently.

use crate::failure::Failure;
use std::fs;
use std::path::{Path, PathBuf};

/// Repository-relative location of the reviewed definition list.
pub const OPTIONS_FILE: &str = "tools/sqlite-build/reviewed-options.txt";
/// Repository-relative location of the macOS build script that still holds a copy.
const MACOS_SCRIPT: &str = "scripts/compile-sqlite.sh";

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

/// Reads the reviewed definitions under `repo` and checks the macOS script's copy against them.
pub fn read(repo: &Path) -> Result<ReviewedOptions, Failure> {
    let path = repo.join(OPTIONS_FILE);
    let text = fs::read_to_string(&path).map_err(|error| Failure::io(&path, error))?;
    let defines = parse_options_file(&text).map_err(|reason| refusal(&path, reason))?;

    let script_path = repo.join(MACOS_SCRIPT);
    let script =
        fs::read_to_string(&script_path).map_err(|error| Failure::io(&script_path, error))?;
    let script_defines =
        parse_macos_flag_block(&script).map_err(|reason| refusal(&script_path, reason))?;
    if script_defines != defines {
        return Err(Failure::Refused(format!(
            "{MACOS_SCRIPT} and {OPTIONS_FILE} list different definitions \
             (script: {}; file: {}); update both together",
            script_defines.join(" "),
            defines.join(" ")
        )));
    }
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

/// Extracts the `-D` definitions from the macOS script's `flags=( ... )` block. Its target flags
/// (`-arch arm64`, `-O2`, `-fPIC`) are known; any other token is refused so a new reviewed
/// option there cannot be missed here.
fn parse_macos_flag_block(script: &str) -> Result<Vec<String>, String> {
    let mut lines = script.lines().map(str::trim);
    if !lines.any(|line| line == "flags=(") {
        return Err("no `flags=(` block".into());
    }
    let mut tokens = Vec::new();
    let mut closed = false;
    for line in lines {
        if line == ")" {
            closed = true;
            break;
        }
        tokens.extend(line.split_whitespace());
    }
    if !closed {
        return Err("the `flags=(` block is not closed".into());
    }
    let mut defines = Vec::new();
    let mut tokens = tokens.into_iter();
    while let Some(token) = tokens.next() {
        if let Some(define) = token.strip_prefix("-D") {
            if !is_definition(define) {
                return Err(format!("unsupported definition `{token}`"));
            }
            defines.push(define.to_string());
            continue;
        }
        match token {
            "-O2" | "-fPIC" => {}
            "-arch" => match tokens.next() {
                Some("arm64") => {}
                other => return Err(format!("unexpected `-arch {other:?}`")),
            },
            other => {
                return Err(format!(
                    "unrecognized flag `{other}`; add it to tools/sqlite-build if it is reviewed"
                ));
            }
        }
    }
    Ok(defines)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "# comment\nSQLITE_THREADSAFE=1\nSQLITE_DEFAULT_DEFENSIVE=1\n\nSQLITE_TRUSTED_SCHEMA=0\nSQLITE_OMIT_LOAD_EXTENSION=1\nHAVE_ISNAN\n";
    const SCRIPT: &str = "x\nflags=(\n  -arch arm64 -O2 -fPIC\n  -DSQLITE_THREADSAFE=1\n  -DSQLITE_DEFAULT_DEFENSIVE=1\n  -DSQLITE_TRUSTED_SCHEMA=0\n  -DSQLITE_OMIT_LOAD_EXTENSION=1\n  -DHAVE_ISNAN\n)\n";

    #[test]
    fn file_and_script_yield_the_same_definitions() {
        let file = parse_options_file(FILE).expect("file parses");
        assert_eq!(file, parse_macos_flag_block(SCRIPT).expect("script parses"));
        assert_eq!(file.last().map(String::as_str), Some("HAVE_ISNAN"));
    }

    #[test]
    fn refuses_a_missing_required_definition() {
        assert!(parse_options_file(&FILE.replace("SQLITE_OMIT_LOAD_EXTENSION=1\n", "")).is_err());
    }

    #[test]
    fn refuses_an_unknown_script_flag() {
        let script = SCRIPT.replace("-fPIC", "-fPIC -fno-strict-aliasing");
        assert!(parse_macos_flag_block(&script).is_err());
    }

    #[test]
    fn the_checked_in_list_matches_the_macos_script() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let options = read(&repo).expect("checked-in options agree");
        assert!(options.defines.len() >= REQUIRED_DEFINES.len());
    }
}
