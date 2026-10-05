//! Application windows and their labels. Capabilities (`capabilities/main.json`) grant commands
//! by label, so every application window is created here with a label they name: the main window
//! and detached discussion windows (`discussion-<id>`, T2.7). The content frame (T2.4) is not a
//! window and is never named.

use tauri::{App, WebviewUrl, WebviewWindowBuilder};

/// Label of the main window.
pub(crate) const MAIN: &str = "main";

/// Creates the main window showing the packaged interface.
pub(crate) fn create_main(app: &App) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("Peer Spec")
        .inner_size(1200.0, 800.0)
        .min_inner_size(720.0, 480.0)
        .build()?;
    Ok(())
}
