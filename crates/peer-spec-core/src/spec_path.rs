//! The one canonical representation of a specification-relative path (SPEC-008 REQ-048.3,
//! design §4.1).
//!
//! A [`SpecPath`] is a nonempty sequence of file names joined by `/`, on every operating system.
//! It is the value stored in SQLite, journals and settings, carried by interface DTOs and placed in
//! renderer references. Conversion to an operating-system path happens only at the filesystem
//! boundary in `files`. This module depends only on the error type and the platform layer's
//! neutral [`NameCase`].
//!
//! One rule decides what a name is, everywhere: a name is nonempty, is not `.` or `..`, and
//! contains no `/`, `\` or NUL. A backslash is never a separator and never part of a name, so a
//! value spelled with Windows separators is refused rather than read differently per OS.
use crate::WorkbenchError;
use crate::platform::NameCase;
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::UnicodeNormalization;

/// A validated specification-relative path: normalized names joined by `/`.
///
/// Invariant: the string is nonempty, has no leading, trailing or repeated `/`, and every name
/// satisfies the module's name rule. Equality and ordering compare that canonical string, so
/// they agree component by component.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct SpecPath(String);

impl SpecPath {
    /// Parses a stored, received or typed value. Redundant spellings that earlier builds accepted
    /// and stored (`a//b`, `a/./b`, a trailing `/`) are normalized; an absolute value, `..`, a
    /// backslash or NUL is refused.
    pub(crate) fn parse(value: &str) -> Result<Self, WorkbenchError> {
        if value.starts_with('/') {
            return Err(invalid());
        }
        let mut names = Vec::new();
        for name in value.split('/') {
            if name.is_empty() || name == "." {
                continue;
            }
            require_name(name)?;
            names.push(name);
        }
        if names.is_empty() {
            return Err(invalid());
        }
        Ok(Self(names.join("/")))
    }

    /// A path of one name.
    pub(crate) fn name(name: &str) -> Result<Self, WorkbenchError> {
        require_name(name)?;
        Ok(Self(name.to_owned()))
    }

    /// This path with one more name appended.
    pub(crate) fn join(&self, name: &str) -> Result<Self, WorkbenchError> {
        require_name(name)?;
        Ok(Self(format!("{}/{name}", self.0)))
    }

    /// This path with every name of `relative` appended.
    pub(crate) fn join_path(&self, relative: &SpecPath) -> Self {
        Self(format!("{}/{}", self.0, relative.0))
    }

    /// Resolves a relative reference written inside a document against the document's folder
    /// (`None` for the specification root). `.` names are skipped and `..` leaves one folder;
    /// leaving the specification root, an absolute value, a backslash or NUL is refused.
    pub(crate) fn resolve(
        folder: Option<&SpecPath>,
        reference: &str,
    ) -> Result<Self, WorkbenchError> {
        if reference.starts_with('/') {
            return Err(invalid());
        }
        let mut names: Vec<&str> = folder.map_or_else(Vec::new, |folder| folder.names().collect());
        for name in reference.split('/') {
            match name {
                "" | "." => {}
                ".." => {
                    if names.pop().is_none() {
                        return Err(WorkbenchError::InvalidInput(
                            "The reference leaves its specification.".into(),
                        ));
                    }
                }
                name => {
                    require_name(name)?;
                    names.push(name);
                }
            }
        }
        if names.is_empty() {
            return Err(invalid());
        }
        Ok(Self(names.join("/")))
    }

    /// The canonical `/`-separated text.
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// The canonical `/`-separated text, consuming the path.
    pub(crate) fn into_string(self) -> String {
        self.0
    }

    /// The names from the specification root to the final entry.
    pub(crate) fn names(&self) -> std::str::Split<'_, char> {
        self.0.split('/')
    }

    /// The number of names.
    pub(crate) fn depth(&self) -> usize {
        self.names().count()
    }

    /// The final name.
    pub(crate) fn file_name(&self) -> &str {
        self.0.rsplit_once('/').map_or(&self.0, |(_, name)| name)
    }

    /// The enclosing folder, or `None` for an entry directly in the root.
    pub(crate) fn parent(&self) -> Option<SpecPath> {
        self.0
            .rsplit_once('/')
            .map(|(parent, _)| Self(parent.to_owned()))
    }

    /// Whether `ancestor` is this path or one of its folders, compared name by name.
    pub(crate) fn starts_with(&self, ancestor: &SpecPath) -> bool {
        self.0 == ancestor.0
            || self
                .0
                .strip_prefix(ancestor.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
    }

    /// Whether this path and `other` name the same entry in folders that compare names as
    /// `case` says. Case-insensitive comparison uses Unicode case folding of NFC names.
    pub(crate) fn same_entry(&self, other: &SpecPath, case: NameCase) -> bool {
        match case {
            NameCase::Sensitive => self == other,
            NameCase::Insensitive => {
                self.depth() == other.depth()
                    && self
                        .names()
                        .zip(other.names())
                        .all(|(left, right)| folded_name(left) == folded_name(right))
            }
        }
    }
}

impl std::fmt::Display for SpecPath {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The shared comparison key for names that differ only in Unicode normalization or case.
pub(crate) fn folded_name(name: &str) -> String {
    name.nfc().collect::<String>().case_fold().collect()
}

/// The name rule shared by every constructor.
fn require_name(name: &str) -> Result<(), WorkbenchError> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
        return Err(invalid());
    }
    Ok(())
}

fn invalid() -> WorkbenchError {
    WorkbenchError::InvalidInput(
        "Use a nonempty relative path with / separators, without .. components or backslashes."
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_rule_parses_on_every_target() {
        assert_eq!(
            SpecPath::parse("specs/A/README.md").unwrap().as_str(),
            "specs/A/README.md"
        );
        // Spellings that earlier builds stored are normalized, not refused.
        assert_eq!(SpecPath::parse("specs/").unwrap().as_str(), "specs");
        assert_eq!(SpecPath::parse("a//./b").unwrap().as_str(), "a/b");
        for refused in [
            "",
            "/",
            ".",
            "/abs",
            "a/../b",
            "..",
            r"a\b",
            r"specs\A\README.md",
            "a\0b",
        ] {
            assert!(
                matches!(
                    SpecPath::parse(refused),
                    Err(WorkbenchError::InvalidInput(_))
                ),
                "{refused:?}"
            );
        }
        assert!(SpecPath::name("a/b").is_err());
        assert!(SpecPath::name(r"a\b").is_err());
        assert!(SpecPath::parse("a").unwrap().join(r"b\c").is_err());
    }

    #[test]
    fn references_resolve_against_the_document_folder() {
        let folder = SpecPath::parse("docs/guide").unwrap();
        assert_eq!(
            SpecPath::resolve(Some(&folder), "../images/./a.png")
                .unwrap()
                .as_str(),
            "docs/images/a.png"
        );
        assert_eq!(SpecPath::resolve(None, "a.md").unwrap().as_str(), "a.md");
        assert!(SpecPath::resolve(Some(&folder), "../../../x.md").is_err());
        assert!(SpecPath::resolve(Some(&folder), r"..\images\a.png").is_err());
        assert!(SpecPath::resolve(None, "/etc/passwd").is_err());
    }

    #[test]
    fn nesting_compares_names_not_string_prefixes() {
        let root = SpecPath::parse("specs/A").unwrap();
        assert!(
            SpecPath::parse("specs/A/README.md")
                .unwrap()
                .starts_with(&root)
        );
        assert!(SpecPath::parse("specs/A").unwrap().starts_with(&root));
        assert!(
            !SpecPath::parse("specs/AB/README.md")
                .unwrap()
                .starts_with(&root)
        );
        assert_eq!(
            SpecPath::parse("specs/A/README.md").unwrap().parent(),
            Some(root)
        );
        assert_eq!(SpecPath::parse("README.md").unwrap().parent(), None);
        assert_eq!(SpecPath::parse("a/b.md").unwrap().file_name(), "b.md");
    }

    #[test]
    fn entries_match_by_the_folder_case_rule() {
        let stored = SpecPath::parse("Docs/README.md").unwrap();
        let typed = SpecPath::parse("docs/readme.md").unwrap();
        assert!(!stored.same_entry(&typed, NameCase::Sensitive));
        assert!(stored.same_entry(&typed, NameCase::Insensitive));
        // Composed and decomposed spellings of one name fold together.
        let composed = SpecPath::parse("caf\u{e9}.md").unwrap();
        let decomposed = SpecPath::parse("CAFE\u{301}.md").unwrap();
        assert!(composed.same_entry(&decomposed, NameCase::Insensitive));
        assert!(!stored.same_entry(
            &SpecPath::parse("Docs/README.md/x").unwrap(),
            NameCase::Insensitive
        ));
    }
}
