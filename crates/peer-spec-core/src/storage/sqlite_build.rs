//! Startup assertion that the linked SQLite library is the reviewed build (REQ-072.2, design §2.6).
//!
//! The reviewed source ID is compiled in from `PEERSPEC_SQLITE_SOURCE_ID`, which `run-desktop.sh` and
//! `test-core.sh` (macOS) and `tools/sqlite-build` (Windows, Linux, CI) export from the vendored
//! SQLite build manifest. Release builds refuse storage on
//! any difference; debug builds report it as a warning so ad hoc development builds stay usable.

use crate::domain::{StoreRefusal, WorkbenchError};
use rusqlite::Connection;
use rusqlite::config::DbConfig;

/// The SQLite source ID reviewed for this build, if the build supplied one.
const REVIEWED_SOURCE_ID: Option<&str> = option_env!("PEERSPEC_SQLITE_SOURCE_ID");
/// Options SQLite reports through `PRAGMA compile_options`. `SQLITE_DEFAULT_DEFENSIVE` and
/// `SQLITE_TRUSTED_SCHEMA` are not reported there, so their effect is observed on a connection.
const REQUIRED_COMPILE_OPTIONS: [&str; 1] = ["OMIT_LOAD_EXTENSION"];

/// Observed properties of the linked library on a fresh connection, before any pragma is set.
#[derive(Clone, Debug)]
pub(crate) struct SqliteBuild {
    pub source_id: String,
    pub compile_options: Vec<String>,
    /// `SQLITE_DBCONFIG_DEFENSIVE` on a new connection (`SQLITE_DEFAULT_DEFENSIVE=1`).
    pub defensive: bool,
    /// `PRAGMA trusted_schema` on a new connection (`SQLITE_TRUSTED_SCHEMA=0` makes it false).
    pub trusted_schema: bool,
}

/// Lists every difference between `build` and the reviewed build; empty means it matches.
/// A missing reviewed ID is itself a difference, because the build cannot be verified.
pub(crate) fn differences(reviewed_source_id: Option<&str>, build: &SqliteBuild) -> Vec<String> {
    let mut differences = Vec::new();
    match reviewed_source_id {
        None => differences.push("no reviewed SQLite source ID was supplied at build time".into()),
        Some(reviewed) if reviewed != build.source_id => differences.push(format!(
            "source ID is \"{}\", reviewed \"{reviewed}\"",
            build.source_id
        )),
        Some(_) => {}
    }
    for option in REQUIRED_COMPILE_OPTIONS {
        if !build.compile_options.iter().any(|actual| actual == option) {
            differences.push(format!("compile option {option} is missing"));
        }
    }
    if !build.defensive {
        differences.push("defensive mode is not on by default".into());
    }
    if build.trusted_schema {
        differences.push("trusted schema is not off by default".into());
    }
    differences
}

fn observe() -> Result<SqliteBuild, WorkbenchError> {
    let connection = Connection::open_in_memory()?;
    let source_id = connection.query_row("SELECT sqlite_source_id()", [], |row| row.get(0))?;
    let mut query = connection.prepare("PRAGMA compile_options")?;
    let compile_options = query
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let defensive = connection.db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE)?;
    let trusted_schema = connection.pragma_query_value(None, "trusted_schema", |row| row.get(0))?;
    Ok(SqliteBuild {
        source_id,
        compile_options,
        defensive,
        trusted_schema,
    })
}

/// Refuses storage in release builds when the linked SQLite differs from the reviewed build;
/// debug builds print the difference as a warning and continue.
pub(crate) fn verify() -> Result<(), WorkbenchError> {
    let differences = differences(REVIEWED_SOURCE_ID, &observe()?);
    if differences.is_empty() {
        return Ok(());
    }
    let difference = differences.join("; ");
    if cfg!(debug_assertions) {
        crate::diagnostics_log::warning(
            "storage.sqlite",
            format_args!("unreviewed SQLite build: {difference}"),
        );
        return Ok(());
    }
    Err(WorkbenchError::StoreRefused(StoreRefusal::SqliteMismatch {
        difference,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reviewed_build() -> SqliteBuild {
        SqliteBuild {
            source_id: "2026-07-24 19:02:57 reviewed".into(),
            compile_options: vec![
                "DEFAULT_FOREIGN_KEYS".into(),
                "OMIT_LOAD_EXTENSION".into(),
                "THREADSAFE=1".into(),
            ],
            defensive: true,
            trusted_schema: false,
        }
    }

    #[test]
    fn reviewed_build_has_no_differences() {
        assert!(differences(Some("2026-07-24 19:02:57 reviewed"), &reviewed_build()).is_empty());
    }

    #[test]
    fn different_source_and_missing_option_are_each_named() {
        let mut build = reviewed_build();
        build.source_id = "2025-01-01 00:00:00 other".into();
        build
            .compile_options
            .retain(|option| option != "OMIT_LOAD_EXTENSION");
        build.defensive = false;
        build.trusted_schema = true;
        let found = differences(Some("2026-07-24 19:02:57 reviewed"), &build);
        assert_eq!(found.len(), 4, "{found:?}");
        assert!(found[0].contains("2025-01-01 00:00:00 other"));
        assert!(found[0].contains("2026-07-24 19:02:57 reviewed"));
        assert!(found[1].contains("OMIT_LOAD_EXTENSION"));
        assert!(found[2].contains("defensive"));
        assert!(found[3].contains("trusted schema"));
    }

    #[test]
    fn an_unsupplied_reviewed_identity_is_a_difference() {
        let found = differences(None, &reviewed_build());
        assert_eq!(found.len(), 1);
        assert!(found[0].contains("no reviewed SQLite source ID"));
    }
}
