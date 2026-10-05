//! `KEY=value` manifests: the reviewed `vendor/sqlite/SOURCE-MANIFEST.txt` and the
//! `BUILD-MANIFEST.txt` this tool writes into each output prefix.

use crate::failure::Failure;
use std::fs;
use std::path::{Path, PathBuf};

/// Key/value records read from a manifest; blank lines and `#` lines are skipped.
pub struct Manifest {
    path: PathBuf,
    entries: Vec<(String, String)>,
}

impl Manifest {
    pub fn read(path: &Path) -> Result<Self, Failure> {
        let text = fs::read_to_string(path).map_err(|error| Failure::io(path, error))?;
        let mut entries = Vec::new();
        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(Failure::Refused(format!(
                    "{} has a line without '=': {line}",
                    path.display()
                )));
            };
            entries.push((key.to_string(), value.to_string()));
        }
        Ok(Self {
            path: path.to_path_buf(),
            entries,
        })
    }

    /// The value for `key`; a missing or empty value is refused, never defaulted.
    pub fn require(&self, key: &str) -> Result<&str, Failure> {
        match self.entries.iter().find(|(candidate, _)| candidate == key) {
            Some((_, value)) if !value.is_empty() => Ok(value),
            _ => Err(Failure::Refused(format!(
                "{} has no {key}",
                self.path.display()
            ))),
        }
    }

    /// Writes `entries` as `KEY=value` lines.
    pub fn write(path: &Path, entries: &[(&str, String)]) -> Result<(), Failure> {
        let text: String = entries
            .iter()
            .map(|(key, value)| format!("{key}={value}\n"))
            .collect();
        fs::write(path, text).map_err(|error| Failure::io(path, error))
    }
}
