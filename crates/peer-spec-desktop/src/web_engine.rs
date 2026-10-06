//! The web engine each target runs (D29, ADR-001 amendment). Windows and Linux embed Chromium
//! through Tauri's CEF runtime, so both run the one engine Peer Spec ships and patches (D31);
//! macOS uses the system WebKit through wry until CEF packaging on macOS is proven.
//!
//! The CEF binary distribution is pinned in `tools/cef-fetch/cef-archives.json` and checked by
//! `build.rs`; `main.rs` hands CEF's helper processes to the runtime before [`crate::run`].

use std::path::{Path, PathBuf};

use serde::Serialize;

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
compile_error!("peer-spec-desktop supports Windows, Linux and macOS only");

/// The web engine this build runs, for About and diagnostics (D31).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct WebEngineInfo {
    /// `Chromium (CEF)`, or `WebKit` on macOS.
    pub name: String,
    /// The pinned Chromium version; `None` for the system WebKit, whose version the OS owns.
    pub version: Option<String>,
    /// The pinned CEF build, for example `152.0.6+g708dc14+chromium-152.0.7977.83`.
    pub cef_version: Option<String>,
}

/// The engine this build was compiled for.
#[cfg(any(target_os = "windows", target_os = "linux"))]
pub(crate) fn info() -> WebEngineInfo {
    WebEngineInfo {
        name: "Chromium (CEF)".to_owned(),
        version: Some(env!("PEERSPEC_CHROMIUM_VERSION").to_owned()),
        cef_version: Some(env!("PEERSPEC_CEF_VERSION").to_owned()),
    }
}

/// The engine this build was compiled for.
#[cfg(target_os = "macos")]
pub(crate) fn info() -> WebEngineInfo {
    WebEngineInfo {
        name: "WebKit".to_owned(),
        version: None,
        cef_version: None,
    }
}

/// The engine and its pinned versions on one line, for a diagnostics bundle (D31).
pub(crate) fn describe() -> String {
    let info = info();
    match (info.version, info.cef_version) {
        (Some(version), Some(cef)) => format!("{} {version}, CEF {cef}", info.name),
        (Some(version), None) => format!("{} {version}", info.name),
        _ => format!("{} (version provided by the operating system)", info.name),
    }
}

/// The renderer sandbox state this build knows, for a diagnostics bundle (D35). Chromium does not
/// report it to the host, so the Windows state is the documented limitation of the CEF runtime.
#[cfg(target_os = "windows")]
pub(crate) fn renderer_sandbox() -> &'static str {
    "Off: Tauri's CEF runtime runs Chromium renderers without Chromium's sandbox on Windows (accepted alpha risk, D35)"
}

/// The renderer sandbox state this build knows, for a diagnostics bundle (D35).
#[cfg(target_os = "linux")]
pub(crate) fn renderer_sandbox() -> &'static str {
    "Not reported by the host; the Linux package is checked for a working sandbox when it is built (D35)"
}

/// The renderer sandbox state this build knows, for a diagnostics bundle (D35).
#[cfg(target_os = "macos")]
pub(crate) fn renderer_sandbox() -> &'static str {
    "Not applicable: the system WebKit runs its own sandboxed web content process"
}

/// Where CEF keeps its profile and caches: under the data directory, so two data directories
/// never share a Chromium profile (D25). Chromium's process singleton ends a second process that
/// opens a profile another process uses, which would silently end a launch with a different
/// `--data-directory`.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn cef_cache_directory(data_directory: &Path) -> PathBuf {
    data_directory.join("webview").join("cef")
}

/// Chromium switches that keep browser extensions out of the application: no installed,
/// external (machine- or policy-registered, for example a PDF reader's Chrome extension) or
/// component extension with a background page loads, so no extension code runs beside the
/// interface or reads its pages.
#[cfg(any(target_os = "windows", target_os = "linux"))]
const NO_BROWSER_EXTENSIONS: &[&str] = &[
    "--disable-extensions",
    "--disable-component-extensions-with-background-pages",
];

/// Runtime attributes for Windows and Linux: CEF with its profile under `data_directory`, and no
/// browser extensions ([`NO_BROWSER_EXTENSIONS`]). When
/// there is no open data directory (the core refused the workbench), CEF keeps its own default
/// profile location, so no profile lands in a directory the core refused.
#[cfg(any(target_os = "windows", target_os = "linux"))]
pub(crate) fn runtime(data_directory: Option<&Path>) -> tauri_runtime_cef::Cef {
    let cef = tauri_runtime_cef::Cef::default().command_line_args(
        NO_BROWSER_EXTENSIONS
            .iter()
            .map(|switch| (*switch, None::<&str>)),
    );
    match data_directory {
        Some(directory) => cef.root_cache_path(cef_cache_directory(directory)),
        None => cef,
    }
}

/// Runtime attributes for macOS: the system WebKit through wry, which keeps its website data in
/// the system store until the macOS profile location is decided.
#[cfg(target_os = "macos")]
pub(crate) fn runtime(_data_directory: Option<&Path>) -> tauri_runtime_wry::Wry {
    tauri_runtime_wry::Wry::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cef_profile_lives_under_the_data_directory() {
        let directory = Path::new("data");
        assert_eq!(
            cef_cache_directory(directory),
            directory.join("webview").join("cef")
        );
    }

    #[cfg(any(target_os = "windows", target_os = "linux"))]
    #[test]
    fn engine_info_names_the_pinned_chromium() {
        let info = info();
        assert_eq!(info.name, "Chromium (CEF)");
        let chromium = info.version.expect("CEF builds record a Chromium version");
        assert!(chromium.chars().next().is_some_and(|c| c.is_ascii_digit()));
        assert!(
            info.cef_version
                .expect("CEF builds record a CEF version")
                .ends_with(&format!("chromium-{chromium}"))
        );
    }
}
