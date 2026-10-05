//! Peer Spec desktop host (SPEC-008 ADR-001, design §7.1).
//!
//! A thin Tauri 3 host that links `peer-spec-core` in process and exposes it to the desktop
//! interface (`desktop/`) through commands. The core owns domain rules, persistence and agent
//! orchestration; this crate opens the workbench for this interface ([`state`]), forwards commands
//! to it ([`commands`]), manages windows ([`app_windows`]), serves the sandboxed content surface
//! ([`content`]) and selects the web engine per target ([`web_engine`]: CEF on Windows and Linux,
//! system WebKit on macOS). Dependency direction: desktop -> core, never the reverse.
//!
//! Security boundaries live in configuration: `capabilities/main.json` grants application commands
//! to the main and discussion windows only, `capabilities/window-chrome-*.json` grant the main
//! window the few window commands of its drawn title bar, and `tauri.conf.json` restricts application windows to
//! packaged assets and enables Tauri's Isolation pattern (`isolation/`), so that only the main frame
//! of an application window can produce an IPC message the host accepts. Builds with the `tauri/custom-protocol` feature load the packaged interface;
//! without it (Tauri's development mode, whatever the Cargo profile) the window loads the
//! development server named by `devUrl`, and `build.rs` refuses such a release build.

// `WorkbenchFailure` is the core's wire-format error (D28); the host forwards it unchanged, as the
// FFI crate does.
#![allow(clippy::result_large_err)]

mod app_windows;
#[cfg(test)]
mod bindings;
mod commands;
mod content;
mod launch;
mod state;
mod web_engine;

// Lane panic containment in the core catches unwinding panics; with `panic = "abort"` a panic in
// one lane would end the whole application instead (T2.1).
#[cfg(not(panic = "unwind"))]
compile_error!(
    "peer-spec-desktop requires `panic = \"unwind\"`: core lane panic containment depends on it"
);

/// The name this interface records in the data-directory holder, so another interface that finds
/// the directory in use can name it (REQ-051).
pub const INTERFACE_NAME: &str = "Peer Spec Desktop";

/// Opens the workbench named by the command line and runs the application until it exits.
///
/// # Panics
///
/// Panics when Tauri cannot start its runtime, event loop or main window; there is no interface
/// to report that in.
pub fn run() {
    use tauri::Manager as _;

    let launched = state::LaunchedWorkbench::open(std::env::args_os().skip(1));
    let runtime = web_engine::runtime(launched.data_directory());
    tauri::Builder::default()
        .runtime(runtime)
        .manage(launched)
        .manage(commands::changes::ChangeFeeds::default())
        .invoke_handler(tauri::generate_handler![
            commands::app::app_info,
            commands::catalog::catalog_view,
            commands::preferences::presentation_preferences,
            commands::preferences::save_presentation_preferences,
            commands::projects::add_project,
            commands::projects::refresh_project,
            commands::projects::rename_project,
            commands::projects::remove_project,
            commands::projects::rename_specification,
            commands::folders::choose_project_folder,
            commands::operations::cancel_operation,
            commands::changes::latest_change_sequence,
            commands::changes::follow_changes,
            commands::documents::list_documents,
            commands::documents::read_document,
            commands::content::check_frame_message,
        ])
        .register_uri_scheme_protocol(content::RENDERER_SCHEME, content::serve_renderer)
        .register_asynchronous_uri_scheme_protocol(content::ASSET_SCHEME, content::serve_asset)
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                window
                    .state::<commands::changes::ChangeFeeds>()
                    .stop(window.label());
            }
        })
        .setup(|app| Ok(app_windows::create_main(app)?))
        .run(tauri::generate_context!())
        .expect("the Tauri application starts");
}
