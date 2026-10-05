//! Application windows and their labels. Capabilities (`capabilities/main.json`) grant commands
//! by label, so every application window is created here with a label they name: the main window
//! and detached discussion windows (`discussion-<id>`, T2.7). The content frame
//! ([`crate::content`]) is not a window and is never named.
//!
//! Application windows show the packaged interface only: navigation away from the application
//! origin is cancelled and pop-up windows are denied, because CEF otherwise allows both.
//!
//! Window chrome (D36, `desktop/DESIGN.md`): the interface draws one unified title-bar toolbar.
//! On Windows the window has no system decorations and the interface draws the caption buttons
//! (`capabilities/window-chrome-windows.json` grants exactly the window commands they need); on
//! macOS the title bar is transparent over the interface and the traffic lights stay native
//! (`window-chrome-macos.json`); Linux keeps the desktop environment's decorations. The interface
//! mirrors this choice in `desktop/src/app/windowChrome.ts`.

use tauri::webview::NewWindowResponse;
use tauri::{
    App, AppHandle, Manager, PhysicalPosition, PhysicalSize, Runtime, Url, WebviewUrl,
    WebviewWindowBuilder,
};

use crate::state::LaunchedWorkbench;
use crate::window_state::{self, Area, WindowStateTracker};

/// Label of the main window.
pub(crate) const MAIN: &str = "main";

/// Creates the main window showing the packaged interface, at the geometry the data directory
/// remembers ([`window_state`]).
pub(crate) fn create_main(app: &App) -> tauri::Result<()> {
    let development_server = tauri::is_dev()
        .then(|| app.config().build.dev_url.clone())
        .flatten();
    let saved = app
        .state::<LaunchedWorkbench>()
        .opened_data_directory()
        .and_then(|directory| window_state::load(&directory));
    let monitors: Vec<Area> = app
        .available_monitors()?
        .iter()
        .map(|monitor| {
            let work = monitor.work_area();
            Area {
                x: work.position.x,
                y: work.position.y,
                width: work.size.width,
                height: work.size.height,
            }
        })
        .collect();
    let restored = saved.and_then(|state| window_state::placement(state, &monitors));
    app.manage(WindowStateTracker::starting_at(restored));

    let builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("Peer Spec")
        .inner_size(1200.0, 800.0)
        .min_inner_size(720.0, 480.0)
        .on_navigation(move |url| is_application_origin(url, development_server.as_ref()))
        .on_new_window(|_, _| NewWindowResponse::Deny)
        // The CEF runtime injects its file drag-and-drop script into every document a custom
        // protocol serves, subframes included, and adds the script's hash to their CSP. Without
        // the handler the content frame (crate::content) receives no script but its own.
        .disable_drag_drop_handler();
    let window = with_application_chrome(builder).build()?;
    if let Some(area) = restored {
        // Position first: moving onto a monitor with another scale factor rescales the window,
        // so the saved physical size is applied once the window is on its monitor.
        window.set_position(PhysicalPosition::new(area.x, area.y))?;
        window.set_size(PhysicalSize::new(area.width, area.height))?;
    }
    if saved.is_some_and(|state| state.maximized) {
        window.maximize()?;
    }
    Ok(())
}

/// Brings the main window to the front, restoring it when it is minimized. A second launch for the
/// same data directory ends in this call (D25).
pub(crate) fn focus_main<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(MAIN) else {
        return Ok(());
    };
    if window.is_minimized()? {
        window.unminimize()?;
    }
    window.show()?;
    window.set_focus()
}

/// Whether `label` names an application window (the main window or a detached discussion window,
/// `discussion-<id>`): the windows that show the content surface and may load its protocols.
pub(crate) fn is_application_window(label: &str) -> bool {
    label == MAIN || label.starts_with("discussion-")
}

/// Windows: no system title bar; the interface draws the toolbar and caption buttons, and the
/// shadow keeps the system border, rounded corners and resize edges of Windows 11.
#[cfg(target_os = "windows")]
fn with_application_chrome<'a, R: tauri::Runtime, M: tauri::Manager<R>>(
    builder: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    builder.decorations(false).shadow(true)
}

/// macOS: a transparent title bar over the interface's toolbar, with the native traffic lights.
#[cfg(target_os = "macos")]
fn with_application_chrome<'a, R: tauri::Runtime, M: tauri::Manager<R>>(
    builder: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
}

/// Linux: the desktop environment's own decorations.
#[cfg(target_os = "linux")]
fn with_application_chrome<'a, R: tauri::Runtime, M: tauri::Manager<R>>(
    builder: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    builder
}

/// Whether `url` is served by the application: Tauri's packaged-asset origin (`tauri://localhost`,
/// or `http(s)://tauri.localhost` on Windows) or, in development builds, the development server.
fn is_application_origin(url: &Url, development_server: Option<&Url>) -> bool {
    let packaged = match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        "http" | "https" => url.host_str() == Some("tauri.localhost"),
        _ => false,
    };
    packaged || development_server.is_some_and(|server| server.origin() == url.origin())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).expect("test URL is valid")
    }

    /// The permissions a capability file grants and the windows it names.
    fn capability(json: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
        let capability: serde_json::Value =
            serde_json::from_str(json).expect("the capability is JSON");
        let strings = |key: &str| -> Vec<String> {
            capability[key]
                .as_array()
                .unwrap_or_else(|| panic!("the capability lists {key}"))
                .iter()
                .map(|value| value.as_str().expect("a string").to_owned())
                .collect()
        };
        (
            strings("permissions"),
            strings("windows"),
            strings("platforms"),
        )
    }

    /// The drawn title bar gets exactly the window commands it uses, on its own platform and for
    /// the main window only; every other window command stays denied.
    #[test]
    fn window_chrome_capabilities_grant_only_the_title_bar_commands() {
        let (windows_permissions, windows_windows, windows_platforms) =
            capability(include_str!("../capabilities/window-chrome-windows.json"));
        assert_eq!(
            windows_permissions,
            [
                "core:window:allow-start-dragging",
                "core:window:allow-internal-toggle-maximize",
                "core:window:allow-minimize",
                "core:window:allow-toggle-maximize",
                "core:window:allow-is-maximized",
                "core:window:allow-close",
            ]
        );
        assert_eq!(windows_windows, [MAIN]);
        assert_eq!(windows_platforms, ["windows"]);

        let (macos_permissions, macos_windows, macos_platforms) =
            capability(include_str!("../capabilities/window-chrome-macos.json"));
        assert_eq!(
            macos_permissions,
            [
                "core:window:allow-start-dragging",
                "core:window:allow-internal-toggle-maximize",
            ]
        );
        assert_eq!(macos_windows, [MAIN]);
        assert_eq!(macos_platforms, ["macOS"]);
    }

    #[test]
    fn packaged_origins_are_application_origins() {
        for allowed in [
            "tauri://localhost/index.html",
            "http://tauri.localhost/index.html",
            "https://tauri.localhost/",
        ] {
            assert!(is_application_origin(&url(allowed), None), "{allowed}");
        }
    }

    #[test]
    fn other_origins_are_refused() {
        for refused in [
            "https://example.com/",
            "http://tauri.localhost.example.com/",
            "http://127.0.0.1:5173/",
            "file:///C:/Windows/win.ini",
            "about:blank",
        ] {
            assert!(!is_application_origin(&url(refused), None), "{refused}");
        }
    }

    #[test]
    fn the_development_server_is_allowed_only_when_given() {
        let server = url("http://127.0.0.1:5173");
        assert!(is_application_origin(
            &url("http://127.0.0.1:5173/src/main.tsx"),
            Some(&server)
        ));
        assert!(!is_application_origin(
            &url("http://127.0.0.1:5174/"),
            Some(&server)
        ));
    }
}
