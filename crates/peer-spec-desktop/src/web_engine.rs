//! The web engine each target runs (D29, ADR-001 amendment). Windows and Linux embed Chromium
//! through Tauri's CEF runtime, so both run the one engine Peer Spec ships and patches (D31);
//! macOS uses the system WebKit through wry until CEF packaging on macOS is proven.
//!
//! The CEF binary distribution is pinned in `tools/cef-fetch/cef-archives.json` and checked by
//! `build.rs`; `main.rs` hands CEF's helper processes to the runtime before [`crate::run`].

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
compile_error!("peer-spec-desktop supports Windows, Linux and macOS only");

/// Runtime attributes for Windows and Linux: CEF with its defaults.
#[cfg(any(target_os = "windows", target_os = "linux"))]
pub(crate) fn runtime() -> tauri_runtime_cef::Cef {
    tauri_runtime_cef::Cef::default()
}

/// Runtime attributes for macOS: the system WebKit through wry.
#[cfg(target_os = "macos")]
pub(crate) fn runtime() -> tauri_runtime_wry::Wry {
    tauri_runtime_wry::Wry::default()
}
