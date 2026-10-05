//! Peer Spec desktop host (SPEC-008 ADR-001, design §7.1).
//!
//! A thin Tauri 3 host that links `peer-spec-core` in process and exposes it to the desktop
//! interface (`desktop/`) through commands. The core owns domain rules, persistence and agent
//! orchestration; this crate opens the workbench for this interface ([`state`]), forwards commands
//! to it ([`commands`]), manages windows ([`windows`]) and selects the web engine per target
//! ([`web_engine`]: CEF on Windows and Linux, system WebKit on macOS). Dependency direction:
//! desktop -> core, never the reverse.
//!
//! Security boundaries live in configuration: `capabilities/main.json` grants application commands
//! to the main and discussion windows only, and `tauri.conf.json` restricts application windows to
//! packaged assets. Release builds load the packaged interface; the development server named by
//! `devUrl` is used by debug builds only.

mod commands;
mod launch;
mod state;
mod web_engine;
mod windows;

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
    let launched = state::LaunchedWorkbench::open(std::env::args().skip(1));
    tauri::Builder::default()
        .runtime(web_engine::runtime())
        .manage(launched)
        .invoke_handler(tauri::generate_handler![commands::app::app_info])
        .setup(|app| Ok(windows::create_main(app)?))
        .run(tauri::generate_context!())
        .expect("the Tauri application starts");
}
