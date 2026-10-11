//! Single instance per data directory (D25, REQ-073.4). A second launch for a data directory that
//! another Peer Spec process already uses hands over to that process, which focuses its window,
//! and exits; a launch for a different data directory starts normally.
//!
//! `tauri-plugin-single-instance` keys its named mutex (Windows), D-Bus name (Linux) and socket
//! (macOS) by the application identifier from `tauri.conf.json`. The host therefore replaces the
//! identifier before the application is built with one derived from the data directory
//! ([`identifier`]). The core's exclusive data-directory lock stays the authority: if two
//! processes ever race past this check, the loser shows the "in use" screen.

use std::path::{Path, PathBuf};

/// `base` extended with a fingerprint of `data_directory`, so every data directory has its own
/// instance. The directory is canonicalized through its deepest existing ancestor
/// ([`stable_path`]), so spellings of one directory (trailing separators, `.` segments, links,
/// drive-letter case) share an identifier, and the first launch, before the directory is created,
/// gets the same identifier as later launches. The result uses only letters, digits, dots and
/// hyphens, which every platform's instance mechanism accepts.
pub(crate) fn identifier(base: &str, data_directory: &Path) -> String {
    let mut text = stable_path(data_directory).to_string_lossy().into_owned();
    if cfg!(windows) {
        // Windows paths are case-insensitive; a directory that does not exist yet is not
        // normalized by the filesystem.
        text = text.to_lowercase();
    }
    format!("{base}.{:016x}", fingerprint(text.as_bytes()))
}

/// The canonical form of the deepest existing ancestor of `path` (made absolute) with the
/// missing names appended. The same directory therefore gives the same path before and after it
/// is created: both go through one canonicalization, which on Windows also adds the `\\?\`
/// prefix and on macOS resolves `/var` to `/private/var`. A path with no existing ancestor that
/// can be canonicalized is used as given (made absolute).
fn stable_path(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let mut missing = Vec::new();
    let mut existing = absolute.as_path();
    loop {
        if let Ok(canonical) = std::fs::canonicalize(existing) {
            return missing
                .iter()
                .rev()
                .fold(canonical, |path, name| path.join(name));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name.to_owned());
                existing = parent;
            }
            _ => return absolute,
        }
    }
}

/// FNV-1a, 64 bit: a fixed, documented function, so two builds agree on an identifier.
fn fingerprint(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings_of_one_directory_share_an_identifier_and_directories_differ() {
        let root = std::env::temp_dir().join(format!("peerspec-instance-{}", std::process::id()));
        let first = root.join("first");
        let second = root.join("second");
        std::fs::create_dir_all(&first).expect("a temporary directory");
        std::fs::create_dir_all(&second).expect("a temporary directory");

        let base = "local.peerspec.desktop";
        let identifier_first = identifier(base, &first);
        assert_eq!(identifier_first, identifier(base, &first.join(".")));
        assert_eq!(
            identifier_first,
            identifier(base, &second.join("..").join("first"))
        );
        assert_ne!(identifier_first, identifier(base, &second));
        assert!(identifier_first.starts_with("local.peerspec.desktop."));
        assert!(
            identifier_first
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.')
        );

        std::fs::remove_dir_all(&root).expect("the temporary directory is removed");
    }

    #[test]
    fn a_directory_has_the_same_identifier_before_and_after_it_is_created() {
        let root =
            std::env::temp_dir().join(format!("peerspec-instance-created-{}", std::process::id()));
        let data = root.join("nested").join("data");
        let base = "local.peerspec.desktop";
        let before = identifier(base, &data);
        std::fs::create_dir_all(&data).expect("a temporary directory");
        let after = identifier(base, &data);
        std::fs::remove_dir_all(&root).expect("the temporary directory is removed");
        assert_eq!(before, after);
    }
}
