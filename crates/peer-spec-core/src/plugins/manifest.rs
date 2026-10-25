//! The `plugin.toml` manifest of an extension (SPEC-022 design, "Package and manifest").
//!
//! Parsing refuses rather than guesses: an unknown key or contribution point is named, a schema
//! version other than 1 is named, and only the `view` kind is accepted. The checks here cover the
//! manifest text alone; whether each viewer's entry exists is the package's check
//! ([`super::package`]). Depends only on the error type and `toml`.
use crate::WorkbenchError;
use crate::spec_path::SpecPath;
use serde::Deserialize;

/// The largest `plugin.toml` read, in bytes.
pub(crate) const MANIFEST_LIMIT: u64 = 64 * 1024;

/// The manifest's file name at the package root and in the installed folder.
pub(crate) const MANIFEST_NAME: &str = "plugin.toml";

/// Suffixes the app opens itself; no extension may claim them.
pub(crate) const BUILT_IN_SUFFIXES: [&str; 7] =
    [".md", ".markdown", ".png", ".jpg", ".jpeg", ".gif", ".webp"];

const TOP_LEVEL_KEYS: [&str; 8] = [
    "schema_version",
    "id",
    "name",
    "version",
    "publisher",
    "description",
    "kind",
    "contributes",
];
const CONTRIBUTION_POINTS: [&str; 1] = ["viewers"];
const VIEWER_KEYS: [&str; 2] = ["suffix", "entry"];
const TEXT_LIMIT: usize = 128;
const DESCRIPTION_LIMIT: usize = 1024;
const SUFFIX_LIMIT: usize = 64;

/// A validated manifest of a view extension.
///
/// Invariant: `id` matches `^[a-z0-9][a-z0-9-]{0,63}$`, `version` is `major.minor.patch` without
/// leading zeros, there is at least one viewer, and no two viewers claim the same suffix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub description: Option<String>,
    pub viewers: Vec<ViewerContribution>,
}

impl Manifest {
    /// The suffixes its viewers claim, in manifest order.
    pub(crate) fn suffixes(&self) -> impl Iterator<Item = &str> {
        self.viewers.iter().map(|viewer| viewer.suffix.as_str())
    }
}

/// One `[[contributes.viewers]]` entry: files whose name ends with `suffix` are drawn by the
/// package's `entry` page.
///
/// Invariant: `suffix` starts with `.`, is lowercase and is not built in; `entry` is a normalized
/// package-relative path ending in `.html`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ViewerContribution {
    pub suffix: String,
    pub entry: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    id: String,
    name: String,
    version: String,
    publisher: String,
    description: Option<String>,
    kind: String,
    #[serde(default)]
    contributes: RawContributes,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawContributes {
    #[serde(default)]
    viewers: Vec<RawViewer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawViewer {
    suffix: String,
    entry: String,
}

/// Parses and validates `plugin.toml` text.
///
/// Errors are [`WorkbenchError::InvalidInput`] naming the refused key, version, kind or value.
pub(crate) fn parse(text: &str) -> Result<Manifest, WorkbenchError> {
    let mut table: toml::Table = toml::from_str(text).map_err(|error| invalid(error.message()))?;
    match table.get("schema_version") {
        None => return Err(invalid("schema_version is missing.")),
        Some(toml::Value::Integer(1)) => {}
        Some(toml::Value::Integer(other)) => {
            return Err(invalid(&format!(
                "Schema version {other} is not supported; this version of Peer Spec reads schema version 1."
            )));
        }
        Some(_) => return Err(invalid("schema_version must be a whole number.")),
    }
    for key in table.keys() {
        if !TOP_LEVEL_KEYS.contains(&key.as_str()) {
            return Err(invalid(&format!("Unknown key `{key}`.")));
        }
    }
    if let Some(contributes) = table.get("contributes") {
        let toml::Value::Table(points) = contributes else {
            return Err(invalid("contributes must be a table."));
        };
        for point in points.keys() {
            if !CONTRIBUTION_POINTS.contains(&point.as_str()) {
                return Err(invalid(&format!("Unknown contribution point `{point}`.")));
            }
        }
        if let Some(toml::Value::Array(viewers)) = points.get("viewers") {
            for viewer in viewers {
                if let toml::Value::Table(viewer) = viewer {
                    for key in viewer.keys() {
                        if !VIEWER_KEYS.contains(&key.as_str()) {
                            return Err(invalid(&format!(
                                "Unknown key `{key}` in contributes.viewers."
                            )));
                        }
                    }
                }
            }
        }
    }
    // Checked above; the typed form holds only what the version-1 schema describes.
    table.remove("schema_version");
    let raw: RawManifest = table
        .try_into()
        .map_err(|error: toml::de::Error| invalid(error.message()))?;
    match raw.kind.as_str() {
        "view" => {}
        "program" => {
            return Err(invalid(
                "Program extensions are not supported yet; only view extensions can be installed.",
            ));
        }
        other => return Err(invalid(&format!("Unknown extension kind `{other}`."))),
    }
    require_id(&raw.id)?;
    require_version(&raw.version)?;
    let name = require_text("name", raw.name, TEXT_LIMIT)?;
    let publisher = require_text("publisher", raw.publisher, TEXT_LIMIT)?;
    let description = raw
        .description
        .map(|description| require_text("description", description, DESCRIPTION_LIMIT))
        .transpose()?;
    if raw.contributes.viewers.is_empty() {
        return Err(invalid(
            "A view extension needs at least one [[contributes.viewers]] entry.",
        ));
    }
    let mut viewers: Vec<ViewerContribution> = Vec::new();
    for viewer in raw.contributes.viewers {
        require_suffix(&viewer.suffix)?;
        if viewers.iter().any(|known| known.suffix == viewer.suffix) {
            return Err(invalid(&format!(
                "The suffix {} is claimed twice.",
                viewer.suffix
            )));
        }
        viewers.push(ViewerContribution {
            suffix: viewer.suffix,
            entry: require_entry(&viewer.entry)?,
        });
    }
    Ok(Manifest {
        id: raw.id,
        name,
        version: raw.version,
        publisher,
        description,
        viewers,
    })
}

/// Refuses an extension id outside `^[a-z0-9][a-z0-9-]{0,63}$`.
pub(crate) fn require_id(id: &str) -> Result<(), WorkbenchError> {
    let mut characters = id.chars();
    let valid = characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && id.len() <= 64
        && characters.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if valid {
        Ok(())
    } else {
        Err(invalid(&format!(
            "The id `{id}` is not valid: use 1 to 64 lowercase letters, digits and hyphens, starting with a letter or digit."
        )))
    }
}

fn require_version(version: &str) -> Result<(), WorkbenchError> {
    let parts: Vec<&str> = version.split('.').collect();
    let valid = parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.len() <= 9
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0'))
        });
    if valid {
        Ok(())
    } else {
        Err(invalid(&format!(
            "The version `{version}` is not valid: use major.minor.patch, such as 1.0.0."
        )))
    }
}

fn require_text(field: &str, value: String, limit: usize) -> Result<String, WorkbenchError> {
    if value.trim().is_empty() {
        return Err(invalid(&format!("{field} is empty.")));
    }
    if value.chars().count() > limit {
        return Err(invalid(&format!(
            "{field} is longer than {limit} characters."
        )));
    }
    if value.chars().any(char::is_control) {
        return Err(invalid(&format!("{field} contains control characters.")));
    }
    Ok(value)
}

fn require_suffix(suffix: &str) -> Result<(), WorkbenchError> {
    let rest = suffix.strip_prefix('.').unwrap_or_default();
    let valid = suffix.starts_with('.')
        && !rest.is_empty()
        && suffix.len() <= SUFFIX_LIMIT
        && !rest.ends_with('.')
        && rest
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_'));
    if !valid {
        return Err(invalid(&format!(
            "The suffix `{suffix}` is not valid: it starts with a dot and uses lowercase letters, digits, dots, hyphens and underscores."
        )));
    }
    if BUILT_IN_SUFFIXES.contains(&suffix) {
        return Err(invalid(&format!(
            "The suffix {suffix} is opened by Peer Spec itself and cannot be claimed."
        )));
    }
    Ok(())
}

fn require_entry(entry: &str) -> Result<String, WorkbenchError> {
    super::package::require_entry_name(entry)?;
    if !entry.to_ascii_lowercase().ends_with(".html") {
        return Err(invalid(&format!(
            "The viewer entry {entry} is not an .html file."
        )));
    }
    // The package rule is stricter than the specification path rule; both agree on the result.
    SpecPath::parse(entry)?;
    Ok(entry.to_owned())
}

fn invalid(detail: &str) -> WorkbenchError {
    WorkbenchError::InvalidInput(format!("plugin.toml: {}", detail.trim_end()))
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;
