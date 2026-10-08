//! The specification each window last showed (REQ-076.2), stored in `window-selection.json`
//! under the data directory beside the window geometry ([`crate::window_state`]), keyed by the
//! window's label.
//!
//! It is a presentation preference of the window, not domain state: the host keeps the id as an
//! opaque string and the interface decides, against the catalog, whether it can still be shown.
//! A missing, unreadable or unparsable file means no window remembers anything, so every window
//! opens on Home; the next save replaces it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const FILE_NAME: &str = "window-selection.json";

/// The longest id the file accepts; the core's identifiers are 36-character UUIDs.
pub(crate) const MAX_ID_LENGTH: usize = 64;

/// Serializes read-modify-write cycles of the file across windows.
static WRITING: Mutex<()> = Mutex::new(());

type Selections = BTreeMap<String, String>;

fn path(data_directory: &Path) -> PathBuf {
    data_directory.join(FILE_NAME)
}

fn read(data_directory: &Path) -> Selections {
    std::fs::read(path(data_directory))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// The specification id `window` last showed, or `None` when it showed none (Home) or nothing
/// is saved.
pub(crate) fn load(data_directory: &Path, window: &str) -> Option<String> {
    read(data_directory).remove(window)
}

/// Remembers that `window` shows `specification_id`, or Home when it is `None`.
pub(crate) fn save(
    data_directory: &Path,
    window: &str,
    specification_id: Option<&str>,
) -> std::io::Result<()> {
    let _writing = WRITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut selections = read(data_directory);
    match specification_id {
        Some(id) => selections.insert(window.to_owned(), id.to_owned()),
        None => selections.remove(window),
    };
    let target = path(data_directory);
    let staged = target.with_extension("json.tmp");
    std::fs::write(&staged, serde_json::to_vec_pretty(&selections)?)?;
    std::fs::rename(staged, target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "peerspec-window-selection-{name}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).expect("a temporary directory");
        directory
    }

    #[test]
    fn each_window_remembers_its_own_specification_and_home_forgets_it() {
        let directory = directory("windows");
        assert_eq!(load(&directory, "main"), None);
        save(&directory, "main", Some("spec-a")).expect("the selection saves");
        save(&directory, "discussion-1", Some("spec-b")).expect("the selection saves");
        assert_eq!(load(&directory, "main").as_deref(), Some("spec-a"));
        assert_eq!(load(&directory, "discussion-1").as_deref(), Some("spec-b"));
        save(&directory, "main", None).expect("Home saves");
        assert_eq!(load(&directory, "main"), None);
        assert_eq!(load(&directory, "discussion-1").as_deref(), Some("spec-b"));
        std::fs::remove_dir_all(&directory).expect("the temporary directory is removed");
    }

    #[test]
    fn a_damaged_file_remembers_nothing_and_the_next_save_replaces_it() {
        let directory = directory("damaged");
        std::fs::write(path(&directory), b"not json").expect("the file is writable");
        assert_eq!(load(&directory, "main"), None);
        save(&directory, "main", Some("spec-a")).expect("the selection saves");
        assert_eq!(load(&directory, "main").as_deref(), Some("spec-a"));
        std::fs::remove_dir_all(&directory).expect("the temporary directory is removed");
    }
}
