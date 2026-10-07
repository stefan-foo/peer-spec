//! OS-generated metadata names shared by source exclusion, store admission and creation recovery.
//! The catalog applies on every host: a copied tree can retain another OS's metadata.

/// Metadata that browsing a folder may create; never user content or application state.
pub(crate) const OS_METADATA_NAMES: &[&str] = &[".DS_Store", "Thumbs.db", "desktop.ini"];

/// Whether a name is OS metadata, using Windows' case-insensitive spelling for its two names.
pub(crate) fn is_os_metadata(name: &str) -> bool {
    OS_METADATA_NAMES.iter().any(|metadata| {
        if metadata.starts_with('.') {
            name == *metadata
        } else {
            name.eq_ignore_ascii_case(metadata)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_names_keep_their_os_spelling_rules() {
        for name in [
            ".DS_Store",
            "Thumbs.db",
            "THUMBS.DB",
            "desktop.ini",
            "Desktop.INI",
        ] {
            assert!(is_os_metadata(name), "{name}");
        }
        for name in [".ds_store", "Thumbs.db.md", "my-desktop.ini", "README.md"] {
            assert!(!is_os_metadata(name), "{name}");
        }
    }
}
