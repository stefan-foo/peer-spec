//! The web engine each target runs (D29, ADR-001 amendment). Windows and Linux embed Chromium
//! through Tauri's CEF runtime, so both run the one engine PeerSpec ships and patches (D31);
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

/// Chromium switches that stop its background network services (REQ-058.5, D8). The browser
/// process applies them; none loads or blocks a page the application shows. Each is a switch
/// name in the pinned libcef (CEF 152, checked against its binary); the sources are Chromium's.
///
/// - `--disable-background-networking`: `chrome/common/chrome_switches.cc`, "Disables several
///   subsystems which run network requests in the background"; the browser-side services that
///   would otherwise contact their servers while the application idles.
/// - `--disable-domain-reliability`: `components/domain_reliability`, no reliability beacons.
/// - `--disable-sync`: `components/sync`, no Chrome Sync; there is no signed-in profile.
/// - `--no-pings`: `chrome/common/chrome_switches.cc`, no hyperlink-auditing `ping` requests.
/// - `--metrics-recording-only`: `chrome/common/chrome_switches.cc`, metrics are recorded but
///   never reported, in case a build ever turns reporting on.
/// - `--disable-quic`: on Windows, Chromium otherwise keeps ephemeral UDP sockets bound for
///   HTTP/3 even when all sharing is off. The local desktop interface does not need HTTP/3.
///
/// The component updater (`Cef::component_updates`) and Safe Browsing (`Cef::safe_browsing`) have
/// their own runtime settings and are set in [`runtime`]. Crash reporting needs no switch: CEF
/// uploads nothing unless the application ships a `crash_reporter.cfg`, and this one does not.
#[cfg(any(target_os = "windows", target_os = "linux"))]
const NO_BACKGROUND_NETWORKING: &[&str] = &[
    "--disable-background-networking",
    "--disable-domain-reliability",
    "--disable-sync",
    "--no-pings",
    "--metrics-recording-only",
    #[cfg(target_os = "windows")]
    "--disable-quic",
];

/// Chromium features switched off because they contact a server on their own (names from
/// Chromium's `base::Feature` definitions, present in the pinned libcef; the same set Chrome
/// automation tools such as Puppeteer and Playwright disable). Merged into `--disable-features`
/// by the runtime so CEF's own entries survive.
///
/// - `Translate`: `components/translate`, language detection and the translate-script fetch.
/// - `MediaRouter`, `DialMediaRouteProvider`: `chrome/browser/media/router`, Cast and DIAL device
///   discovery on the local network.
/// - `OptimizationHints`, `OptimizationHintsFetching`: `components/optimization_guide`, the hints
///   component and per-navigation hint fetches.
/// - `AutofillServerCommunication`: `components/autofill`, form-field classification queries.
/// - `PrivacySandboxSettings4`: `components/privacy_sandbox`, the Privacy Sandbox consent and
///   Topics/Attribution services.
/// - `NetworkTimeServiceQuerying`: `components/network_time`, the periodic query of Google's
///   time server.
#[cfg(any(target_os = "windows", target_os = "linux"))]
const DISABLED_BACKGROUND_FEATURES: &[&str] = &[
    "Translate",
    "MediaRouter",
    "DialMediaRouteProvider",
    "OptimizationHints",
    "OptimizationHintsFetching",
    "AutofillServerCommunication",
    "PrivacySandboxSettings4",
    "NetworkTimeServiceQuerying",
];

/// Runtime attributes for Windows and Linux: CEF with its profile under `data_directory`, no
/// browser extensions ([`NO_BROWSER_EXTENSIONS`]) and reduced background network activity
/// ([`NO_BACKGROUND_NETWORKING`], [`DISABLED_BACKGROUND_FEATURES`], the component updater and Safe
/// Browsing off). Chromium can still initiate outbound requests at startup.
/// Spell checking stays on, because the composer uses it; Chromium may fetch a dictionary the
/// first time it checks a language the system does not provide. When there is no open data
/// directory (the core refused the workbench), CEF keeps its own default profile location, so no
/// profile lands in a directory the core refused.
///
/// Debug builds alone also honour [`E2E_CDP_PORT_VARIABLE`] (see [`end_to_end_remote_debugging`])
/// and, with it, [`E2E_PRODUCTION_PAINTING_VARIABLE`].
#[cfg(any(target_os = "windows", target_os = "linux"))]
pub(crate) fn runtime(data_directory: Option<&Path>) -> tauri_runtime_cef::Cef {
    let cef = tauri_runtime_cef::Cef::default()
        .command_line_args(
            NO_BROWSER_EXTENSIONS
                .iter()
                .chain(NO_BACKGROUND_NETWORKING)
                .map(|switch| (*switch, None::<&str>)),
        )
        .component_updates(false)
        .safe_browsing(false)
        .disable_features(DISABLED_BACKGROUND_FEATURES.iter().copied());
    #[cfg(debug_assertions)]
    let cef = match end_to_end_remote_debugging() {
        Some(remote_debugging) if end_to_end_production_painting() => {
            crate::log::warning(
                "desktop.web_engine",
                format_args!(
                    "{E2E_PRODUCTION_PAINTING_VARIABLE} kept production painting: a hidden or covered window may stop painting"
                ),
            );
            cef.remote_debugging(remote_debugging)
        }
        Some(remote_debugging) => cef
            .remote_debugging(remote_debugging)
            .command_line_args(
                E2E_ALWAYS_VISIBLE_SWITCHES
                    .iter()
                    .map(|switch| (*switch, None::<&str>)),
            )
            .disable_features(E2E_ALWAYS_VISIBLE_FEATURES.iter().copied()),
        None => cef,
    };
    match data_directory {
        Some(directory) => cef.root_cache_path(cef_cache_directory(directory)),
        None => cef,
    }
}

/// The environment variable that opens Chromium's DevTools protocol server for the end-to-end
/// harness (`scripts/e2e/`), as `PEER_SPEC_E2E_CDP_PORT=<port>`. Test only: it exists in debug
/// builds alone, so release builds contain no path to a DevTools listener, and without the
/// variable debug builds keep the runtime's default (no server, preference pinned off).
#[cfg(all(debug_assertions, any(target_os = "windows", target_os = "linux")))]
const E2E_CDP_PORT_VARIABLE: &str = "PEER_SPEC_E2E_CDP_PORT";

/// The DevTools protocol server the end-to-end harness asked for through
/// [`E2E_CDP_PORT_VARIABLE`], or `None` when the variable is absent.
///
/// This is a deliberate, test-only network listener: Chromium binds `--remote-debugging-port` to
/// the loopback address (127.0.0.1) and accepts WebSocket connections from `localhost` only (no
/// extra origins are allowed), but the protocol has no authentication, so any local process can
/// read and drive every page while it listens. The opening is recorded in the application log.
///
/// # Panics
///
/// Panics when the variable is set but is not a port between 1024 and 65535: the harness would
/// otherwise wait for a server that never starts.
#[cfg(all(debug_assertions, any(target_os = "windows", target_os = "linux")))]
fn end_to_end_remote_debugging() -> Option<tauri_runtime_cef::RemoteDebugging> {
    let value = std::env::var_os(E2E_CDP_PORT_VARIABLE)?;
    let port = parse_end_to_end_port(&value.to_string_lossy())
        .unwrap_or_else(|reason| panic!("{E2E_CDP_PORT_VARIABLE}: {reason}"));
    crate::log::warning(
        "desktop.web_engine",
        format_args!(
            "{E2E_CDP_PORT_VARIABLE} opened the DevTools protocol on 127.0.0.1:{port} (debug build, end-to-end tests only)"
        ),
    );
    Some(tauri_runtime_cef::RemoteDebugging::Port {
        port,
        allowed_origins: Vec::new(),
    })
}

/// Whether the end-to-end harness drives this process: a debug build started with
/// [`E2E_CDP_PORT_VARIABLE`]. Test-only behaviour (the command log of
/// [`crate::commands::with_end_to_end_command_log`]) keys on it.
#[cfg(all(debug_assertions, any(target_os = "windows", target_os = "linux")))]
pub(crate) fn driven_by_end_to_end_harness() -> bool {
    std::env::var_os(E2E_CDP_PORT_VARIABLE).is_some()
}

/// Chromium switches that keep a harness-driven window painting while Windows reports it hidden.
/// With the display asleep, the session locked or the window covered, Chromium marks the page
/// `hidden`: it stops animation frames, so `Page.captureScreenshot` and the input the harness
/// dispatches wait for a frame that never comes. Applied only with [`E2E_CDP_PORT_VARIABLE`].
///
/// - `--disable-backgrounding-occluded-windows`: `content/public/common/content_switches.cc`, an
///   occluded window is not backgrounded.
/// - `--disable-renderer-backgrounding`: `content/public/common/content_switches.cc`, a hidden
///   renderer keeps its priority and timers.
#[cfg(all(debug_assertions, any(target_os = "windows", target_os = "linux")))]
const E2E_ALWAYS_VISIBLE_SWITCHES: &[&str] = &[
    "--disable-backgrounding-occluded-windows",
    "--disable-renderer-backgrounding",
];

/// Chromium features switched off with [`E2E_ALWAYS_VISIBLE_SWITCHES`]: `CalculateNativeWinOcclusion`
/// (`ui/aura/native_window_occlusion_tracker_win.cc`) marks every window occluded when the display
/// turns off or the session locks, which is what hid the window during unattended runs.
#[cfg(all(debug_assertions, any(target_os = "windows", target_os = "linux")))]
const E2E_ALWAYS_VISIBLE_FEATURES: &[&str] = &["CalculateNativeWinOcclusion"];

/// The environment variable that keeps production painting in a harness-driven debug build:
/// `PEER_SPEC_E2E_PRODUCTION_PAINTING=1` keeps the DevTools port of [`E2E_CDP_PORT_VARIABLE`] but
/// drops [`E2E_ALWAYS_VISIBLE_SWITCHES`] and [`E2E_ALWAYS_VISIBLE_FEATURES`], so a check can see
/// what a covered or minimised window paints in production (SPEC-024 design §11: the capture
/// probe and the capture window's pictures). The switches are process-wide, so this holds for the whole
/// run.
#[cfg(all(debug_assertions, any(target_os = "windows", target_os = "linux")))]
const E2E_PRODUCTION_PAINTING_VARIABLE: &str = "PEER_SPEC_E2E_PRODUCTION_PAINTING";

/// Whether [`E2E_PRODUCTION_PAINTING_VARIABLE`] asks for production painting.
///
/// # Panics
///
/// Panics when the variable is set to anything but `1`: a scenario that asked for production
/// painting must not run with the always-visible switches by mistake.
#[cfg(all(debug_assertions, any(target_os = "windows", target_os = "linux")))]
fn end_to_end_production_painting() -> bool {
    std::env::var_os(E2E_PRODUCTION_PAINTING_VARIABLE).is_some_and(|value| {
        parse_production_painting(&value.to_string_lossy())
            .unwrap_or_else(|reason| panic!("{E2E_PRODUCTION_PAINTING_VARIABLE}: {reason}"))
    })
}

#[cfg(all(debug_assertions, any(target_os = "windows", target_os = "linux")))]
fn parse_production_painting(value: &str) -> Result<bool, String> {
    match value.trim() {
        "1" => Ok(true),
        _ => Err(format!("expected 1, found {value:?}")),
    }
}

/// A port Chromium accepts for `--remote-debugging-port` (it ignores ports below 1024).
#[cfg(all(debug_assertions, any(target_os = "windows", target_os = "linux")))]
fn parse_end_to_end_port(value: &str) -> Result<u16, String> {
    match value.trim().parse::<u16>() {
        Ok(port) if port >= 1024 => Ok(port),
        _ => Err(format!(
            "expected a port between 1024 and 65535, found {value:?}"
        )),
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

    /// The runtime appends a bare name that lacks its `--` prefix as a positional argument, so a
    /// misspelled entry would silently do nothing.
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    #[test]
    fn chromium_switches_are_spelled_as_switches_and_features_as_names() {
        let switches = NO_BROWSER_EXTENSIONS.iter().chain(NO_BACKGROUND_NETWORKING);
        #[cfg(debug_assertions)]
        let switches = switches.chain(E2E_ALWAYS_VISIBLE_SWITCHES);
        for switch in switches {
            assert!(
                switch.starts_with("--") && !switch.contains('='),
                "{switch}"
            );
        }
        let features = DISABLED_BACKGROUND_FEATURES.iter();
        #[cfg(debug_assertions)]
        let features = features.chain(E2E_ALWAYS_VISIBLE_FEATURES);
        for feature in features {
            assert!(
                !feature.is_empty() && !feature.contains([',', '-', '=', ' ']),
                "{feature}"
            );
        }
    }

    #[cfg(all(debug_assertions, any(target_os = "windows", target_os = "linux")))]
    #[test]
    fn end_to_end_port_accepts_only_ports_chromium_listens_on() {
        assert_eq!(parse_end_to_end_port("9333"), Ok(9333));
        assert_eq!(parse_end_to_end_port("65535"), Ok(65535));
        for refused in ["", "0", "1023", "65536", "port", "-1"] {
            assert!(parse_end_to_end_port(refused).is_err(), "{refused:?}");
        }
    }

    #[cfg(all(debug_assertions, any(target_os = "windows", target_os = "linux")))]
    #[test]
    fn production_painting_is_asked_for_with_1_only() {
        assert_eq!(parse_production_painting("1"), Ok(true));
        for refused in ["", "0", "true", "yes"] {
            assert!(parse_production_painting(refused).is_err(), "{refused:?}");
        }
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
