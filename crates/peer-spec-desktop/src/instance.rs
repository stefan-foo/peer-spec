//! Single instance per data directory (D25, REQ-073.4). A second launch for a data directory that
//! another Peer Spec process already uses hands over to that process, which focuses its window,
//! and exits; a launch for a different data directory starts normally.
//!
//! `tauri-plugin-single-instance` keys its named mutex (Windows), D-Bus name (Linux) and socket
//! (macOS) by the application identifier from `tauri.conf.json`. The host therefore replaces the
//! identifier before the application is built with one derived from the data directory
//! ([`identifier`]). The core's exclusive data-directory lock stays the authority: if two
//! processes ever race past this check, the loser shows the "in use" screen.

use std::path::Path;

/// `base` extended with a fingerprint of `data_directory`, so every data directory has its own
/// instance. The directory is canonicalized when it exists, so spellings of one directory
/// (trailing separators, `.` segments, links, drive-letter case) share an identifier. The result
/// uses only letters, digits, dots and hyphens, which every platform's instance mechanism accepts.
pub(crate) fn identifier(base: &str, data_directory: &Path) -> String {
    let canonical =
        std::fs::canonicalize(data_directory).unwrap_or_else(|_| data_directory.to_owned());
    let mut text = canonical.to_string_lossy().into_owned();
    if cfg!(windows) {
        // Windows paths are case-insensitive; a directory that does not exist yet is not
        // normalized by the filesystem.
        text = text.to_lowercase();
    }
    format!("{base}.{:016x}", fingerprint(text.as_bytes()))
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
}
