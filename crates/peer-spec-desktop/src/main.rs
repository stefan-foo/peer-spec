// Release builds on Windows are GUI applications without a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// CEF starts its renderer, GPU and utility processes from this executable (`--type=...`). The
// entry point runs those as CEF helpers and returns; only the browser process reaches `run`, so
// helpers never open the workbench.
#[cfg_attr(
    any(target_os = "windows", target_os = "linux"),
    tauri_runtime_cef::cef_entry_point
)]
fn main() {
    peer_spec_desktop::run();
}
