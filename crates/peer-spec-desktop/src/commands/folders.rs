//! Native folder selection for Add project. The host opens the platform's own folder dialog
//! (`rfd`) instead of the Tauri dialog plugin, which would also bring in the file-system plugin and
//! its permissions; the interface receives only the chosen path.

use std::path::PathBuf;

use peer_spec_core::{WorkbenchError, WorkbenchFailure};
use serde::Serialize;
use tauri::{Runtime, WebviewWindow};

use super::failure;

/// A folder the user chose in the native dialog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct ChosenFolder {
    /// The absolute path, as the dialog returned it.
    pub path: String,
    /// The folder's own name, offered as the project name; `None` for a volume root.
    pub name: Option<String>,
}

/// Shows the native folder dialog, attached to the calling window, and returns the chosen folder,
/// or `None` when the user cancelled. `title` names the dialog (default: choosing a project
/// folder). Reads nothing in the folder.
#[tauri::command(rename_all = "snake_case")]
pub async fn choose_project_folder<R: Runtime>(
    window: WebviewWindow<R>,
    title: Option<String>,
) -> Result<Option<ChosenFolder>, WorkbenchFailure> {
    let chosen = rfd::AsyncFileDialog::new()
        .set_title(title.as_deref().unwrap_or("Choose a project folder"))
        .set_parent(&window)
        .pick_folder()
        .await;
    chosen
        .map(|folder| chosen_folder(folder.path().to_path_buf()))
        .transpose()
        .map_err(failure)
}

/// Shows the native file dialog, attached to the calling window, for a program: an agent
/// provider's executable (Settings > Agent > Choose…) or the editor that opens files (Settings >
/// General > Editor), and returns the chosen file's absolute path, or `None`
/// when the user cancelled. `title` names the dialog. Reads nothing in the file: the core checks
/// that the path is a native program when it uses it.
#[tauri::command(rename_all = "snake_case")]
pub async fn choose_program_file<R: Runtime>(
    window: WebviewWindow<R>,
    title: Option<String>,
) -> Result<Option<String>, WorkbenchFailure> {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title(title.as_deref().unwrap_or("Choose a program"))
        .set_parent(&window);
    if cfg!(windows) {
        dialog = dialog.add_filter("Programs", &["exe"]);
    }
    dialog
        .pick_file()
        .await
        .map(|file| chosen_file_path(&file))
        .transpose()
        .map_err(failure)
}

/// The absolute path of a file the user chose in a native dialog.
pub(super) fn chosen_file_path(file: &rfd::FileHandle) -> Result<String, WorkbenchError> {
    file.path()
        .to_path_buf()
        .into_os_string()
        .into_string()
        .map_err(|_| {
            WorkbenchError::InvalidInput(
                "The chosen file's path is not valid Unicode, so it cannot be used.".into(),
            )
        })
}

fn chosen_folder(path: PathBuf) -> Result<ChosenFolder, WorkbenchError> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    let path = path.into_os_string().into_string().map_err(|_| {
        WorkbenchError::InvalidInput(
            "The chosen folder's path is not valid Unicode, so it cannot be added.".into(),
        )
    })?;
    Ok(ChosenFolder { path, name })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_name_is_offered_as_the_project_name() {
        let base = std::env::temp_dir();
        let chosen = chosen_folder(base.join("Specs")).expect("a Unicode path is accepted");
        assert_eq!(chosen.name.as_deref(), Some("Specs"));
        assert!(chosen.path.ends_with("Specs"));
    }

    #[test]
    fn a_volume_root_has_no_name() {
        let root = std::env::temp_dir()
            .ancestors()
            .last()
            .expect("an absolute path has a root")
            .to_path_buf();
        assert_eq!(chosen_folder(root).expect("accepted").name, None);
    }
}
