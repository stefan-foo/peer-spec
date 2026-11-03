//! Application windows and their labels. Capabilities (`capabilities/main.json`) grant commands
//! by label, so every application window is created here with a label they name: the main window
//! and detached discussion windows (`discussion-<id>`, T3.1). The content frame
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
//! mirrors this choice in `desktop/src/app/windowChrome.ts`. A detached discussion window keeps the
//! system title bar on every OS: it shows the discussion's
//! title, has no toolbar to draw and needs no window command beyond closing itself and setting its
//! title (`capabilities/window-discussion.json`).
//!
//! The design capture window ([`DESIGN_CAPTURE`], SPEC-024 T5.4) renders the agent's copy of a
//! design for the agent's look tool (`design_capture::look_again`): an application window the design
//! protocol answers, but named by no capability, so its page can call no command. It is created
//! shown but never focused, undecorated, without a taskbar entry and beyond every monitor, because
//! Chromium keeps painting an off-screen window but not a hidden or minimised one.
//!
//! Page windows ([`PAGE_PREFIX`], SPEC-034 D9) load one design or the renderer's page as their own
//! page, so it can be saved as PDF or printed without the application around it: off-screen like
//! the capture window for a PDF, as an ordinary window under the engine's print dialog for
//! printing. Each is created for one export and closed after it; no capability names them, and
//! they navigate nowhere but to their page.
//!
//! The main window is the application window: when it is destroyed the application exits, and
//! with it every detached discussion window. Closing it quits on Windows and Linux and hides it on
//! macOS ([`on_main_window_event`]).

use tauri::webview::NewWindowResponse;
use tauri::{
    App, AppHandle, Manager, PhysicalPosition, Runtime, Url, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

use crate::state::LaunchedWorkbench;
use crate::window_state::{self, Area, WindowStateTracker};

/// Label of the main window.
pub(crate) const MAIN: &str = "main";

/// Label prefix of detached discussion windows; `capabilities/main.json` names `discussion-*`.
const DISCUSSION_PREFIX: &str = "discussion-";

/// Label of the design capture window. No capability names it.
pub(crate) const DESIGN_CAPTURE: &str = "design-capture";

/// The packaged page the capture window shows (`desktop/public/design-capture.html`).
const DESIGN_CAPTURE_PAGE: &str = "design-capture.html";

/// The capture window's own size in points; the page is emulated at each request's size.
const DESIGN_CAPTURE_SIZE: (f64, f64) = (640.0, 480.0);

/// How far beyond the rightmost monitor edge the capture window is placed, in pixels.
const DESIGN_CAPTURE_OFFSET: i32 = 10_000;

/// Label prefix of page windows (`page-<n>`). No capability names them.
const PAGE_PREFIX: &str = "page-";

/// The size of a page window shown for printing, in points: room for the engine's print dialog.
const PRINT_WINDOW_SIZE: (f64, f64) = (1000.0, 760.0);

/// The query parameter of a detached discussion window's address that carries the discussion's id.
/// The interface reads it at startup (`desktop/src/app/windowRoute.ts`); change both together.
const DISCUSSION_QUERY: &str = "discussion";

/// The size a detached discussion window opens at (680x700 points).
const DISCUSSION_SIZE: (f64, f64) = (680.0, 700.0);

/// The smallest the main window can be (900x600 points). The reader (360)
/// and the open Discussions pane (480) fit side by side; the interface hides the sidebar while
/// they would not fit beside it (`desktop/src/app/discussionsRoom.ts`).
const MAIN_MINIMUM_SIZE: (f64, f64) = (900.0, 600.0);

/// The smallest a detached discussion window can be: room for the thread's header actions and a
/// few lines of transcript.
const DISCUSSION_MINIMUM_SIZE: (f64, f64) = (420.0, 320.0);

/// Creates the main window showing the packaged interface, at the geometry the data directory
/// remembers ([`window_state`]).
pub(crate) fn create_main(app: &App) -> tauri::Result<()> {
    let development_server = development_server(app);
    let saved = app
        .state::<LaunchedWorkbench>()
        .opened_data_directory()
        .and_then(|directory| window_state::load(&directory));
    let available_monitors = app.available_monitors()?;
    let monitors: Vec<Area> = available_monitors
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
    app.manage(WindowStateTracker::starting_at(
        restored.map(|(area, _)| area),
    ));

    let builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("Peer Spec")
        .inner_size(1200.0, 800.0)
        .min_inner_size(MAIN_MINIMUM_SIZE.0, MAIN_MINIMUM_SIZE.1)
        .on_navigation(move |url| is_allowed_navigation(url, development_server.as_ref()))
        .on_new_window(|_, _| NewWindowResponse::Deny)
        // The CEF runtime injects its file drag-and-drop script into every document a custom
        // protocol serves, subframes included, and adds the script's hash to their CSP. Without
        // the handler the content frame (crate::content) receives no script but its own.
        .disable_drag_drop_handler();
    let window = with_application_chrome(builder).build()?;
    if let Some((area, monitor_index)) = restored {
        // Applying physical geometry during macOS startup can use a transient window scale.
        // Use logical geometry derived from the destination screen instead.
        #[cfg(target_os = "macos")]
        {
            let scale = available_monitors[monitor_index].scale_factor();
            let ((x, y), (width, height)) = window_state::logical_geometry(area, scale);
            window.set_position(tauri::LogicalPosition::new(x, y))?;
            window.set_size(tauri::LogicalSize::new(width, height))?;
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = monitor_index;
            window.set_position(PhysicalPosition::new(area.x, area.y))?;
            window.set_size(tauri::PhysicalSize::new(area.width, area.height))?;
        }
    }
    if saved.is_some_and(|state| state.maximized) {
        window.maximize()?;
    }
    Ok(())
}

/// The development server that replaces the packaged interface in development builds.
fn development_server<M: Manager<R>, R: Runtime>(manager: &M) -> Option<Url> {
    tauri::is_dev()
        .then(|| manager.config().build.dev_url.clone())
        .flatten()
}

/// Brings the main window to the front, restoring it when it is minimized. A second launch for the
/// same data directory ends in this call (D25).
pub(crate) fn focus_main<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(MAIN) else {
        return Ok(());
    };
    bring_forward(&window)
}

fn bring_forward<R: Runtime>(window: &WebviewWindow<R>) -> tauri::Result<()> {
    if window.is_minimized()? {
        window.unminimize()?;
    }
    window.show()?;
    window.set_focus()
}

/// Whether `label` names an application window (the main window, a detached discussion window,
/// `discussion-<id>`, the design capture window or a page window): the windows that show the
/// content surface and may load its protocols.
pub(crate) fn is_application_window(label: &str) -> bool {
    label == MAIN
        || label.starts_with(DISCUSSION_PREFIX)
        || label == DESIGN_CAPTURE
        || label.starts_with(PAGE_PREFIX)
}

/// Whether `label` names a window that shows the interface (the main window or a detached
/// discussion window): the windows that listen for application commands. The capture and page
/// windows show content only.
// Only the application menu asks, and Windows has none.
#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(crate) fn shows_interface(label: &str) -> bool {
    label == MAIN || label.starts_with(DISCUSSION_PREFIX)
}

/// A label no page window has had yet in this process.
pub(crate) fn new_page_window_label() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{PAGE_PREFIX}{number}")
}

/// How a page window is shown.
pub(crate) enum PageWindowShown {
    /// Beyond every monitor and never focused, like the capture window: for a PDF.
    OffScreen,
    /// As an ordinary window titled `title` over the main window, for the print dialog.
    Print { title: String },
}

/// Opens the page window `label` (from [`new_page_window_label`]) on `page`, which is the only
/// address it may show. Close it with `destroy` once its export is done.
pub(crate) fn open_page_window(
    app: &AppHandle,
    label: &str,
    page: Url,
    shown: PageWindowShown,
) -> tauri::Result<WebviewWindow> {
    let mut allowed = page.clone();
    allowed.set_fragment(None);
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::External(page))
        .on_navigation(move |url| {
            let mut url = url.clone();
            url.set_fragment(None);
            url == allowed
        })
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .disable_drag_drop_handler();
    match shown {
        PageWindowShown::OffScreen => {
            let (x, y) = beyond_monitors(app)?;
            let window = builder
                .title("Peer Spec")
                .inner_size(DESIGN_CAPTURE_SIZE.0, DESIGN_CAPTURE_SIZE.1)
                .position(f64::from(x), f64::from(y))
                .visible(!cfg!(target_os = "windows"))
                .focused(false)
                .decorations(false)
                .skip_taskbar(true)
                .resizable(false)
                .build()?;
            window.set_position(PhysicalPosition::new(x, y))?;
            #[cfg(target_os = "windows")]
            crate::design_capture::no_activate::show_without_activating(&window)?;
            Ok(window)
        }
        PageWindowShown::Print { title } => builder
            .title(title)
            .inner_size(PRINT_WINDOW_SIZE.0, PRINT_WINDOW_SIZE.1)
            .center()
            .build(),
    }
}

/// Opens the design capture window, or returns it when it is open. It is shown (a hidden window
/// paints nothing), never focused, undecorated, without a taskbar entry, and placed beyond every
/// monitor so it is never seen; the application's other windows keep the focus.
pub(crate) fn open_design_capture(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(DESIGN_CAPTURE) {
        return Ok(window);
    }
    let (x, y) = beyond_monitors(app)?;
    let development_server = development_server(app);
    let window = WebviewWindowBuilder::new(
        app,
        DESIGN_CAPTURE,
        WebviewUrl::App(DESIGN_CAPTURE_PAGE.into()),
    )
    .title("Peer Spec")
    .inner_size(DESIGN_CAPTURE_SIZE.0, DESIGN_CAPTURE_SIZE.1)
    // Logical here; the physical position below is exact. Either way beyond the monitors, so the
    // window never shows on one, also not before it is moved.
    .position(f64::from(x), f64::from(y))
    // Windows: shown only once it cannot be activated (below).
    .visible(!cfg!(target_os = "windows"))
    .focused(false)
    .decorations(false)
    .skip_taskbar(true)
    .resizable(false)
    .on_navigation(move |url| is_allowed_navigation(url, development_server.as_ref()))
    .on_new_window(|_, _| NewWindowResponse::Deny)
    // As for the main window: the design frame must receive no script but its own.
    .disable_drag_drop_handler()
    .build()?;
    window.set_position(PhysicalPosition::new(x, y))?;
    #[cfg(target_os = "windows")]
    crate::design_capture::no_activate::show_without_activating(&window)?;
    Ok(window)
}

/// A physical position right of every monitor, [`DESIGN_CAPTURE_OFFSET`] beyond the rightmost
/// edge, at the top of the highest monitor.
fn beyond_monitors(app: &AppHandle) -> tauri::Result<(i32, i32)> {
    let monitors = app.available_monitors()?;
    let right = monitors
        .iter()
        .map(|monitor| {
            let width = i32::try_from(monitor.size().width).unwrap_or(i32::MAX);
            monitor.position().x.saturating_add(width)
        })
        .max()
        .unwrap_or(0);
    let top = monitors
        .iter()
        .map(|monitor| monitor.position().y)
        .min()
        .unwrap_or(0);
    Ok((right.saturating_add(DESIGN_CAPTURE_OFFSET), top))
}

/// The label of the detached window of discussion `conversation_id`. Conversation ids are UUIDs,
/// which a label may contain, so one discussion has one label and so one window.
fn discussion_label(conversation_id: &str) -> String {
    format!("{DISCUSSION_PREFIX}{conversation_id}")
}

/// Opens the detached window of a discussion, or brings its window forward when it is already
/// open. The window loads the same packaged interface as the main window; the interface reads the
/// discussion's id from the address ([`DISCUSSION_QUERY`]) and shows that discussion's page.
/// `title` is the window's title until the interface sets the discussion's current one.
pub(crate) fn open_discussion<R: Runtime>(
    app: &AppHandle<R>,
    conversation_id: &str,
    title: &str,
) -> tauri::Result<()> {
    let label = discussion_label(conversation_id);
    if let Some(window) = app.get_webview_window(&label) {
        return bring_forward(&window);
    }
    let development_server = development_server(app);
    let address = format!("index.html?{DISCUSSION_QUERY}={conversation_id}");
    let built = WebviewWindowBuilder::new(app, &label, WebviewUrl::App(address.into()))
        .title(if title.trim().is_empty() {
            "Untitled discussion"
        } else {
            title
        })
        .inner_size(DISCUSSION_SIZE.0, DISCUSSION_SIZE.1)
        .min_inner_size(DISCUSSION_MINIMUM_SIZE.0, DISCUSSION_MINIMUM_SIZE.1)
        .center()
        .on_navigation(move |url| is_allowed_navigation(url, development_server.as_ref()))
        .on_new_window(|_, _| NewWindowResponse::Deny)
        // As for the main window: the content frame must receive no script but its own.
        .disable_drag_drop_handler()
        .build();
    match built {
        Ok(_) => Ok(()),
        // A second request for the same discussion can arrive while the first window is created.
        Err(error) => match app.get_webview_window(&label) {
            Some(window) => bring_forward(&window),
            None => Err(error),
        },
    }
}

/// Applies each OS's rule for closing the main window (T3.5).
///
/// - Windows and Linux: closing the main window quits. The interface takes the close request
///   (`desktop/src/app/QuitFlow.tsx` listens for it, so Tauri keeps the window open) and runs the
///   quit flow, which exits through `release_and_quit`. A window whose interface does not take it
///   (a refused launch, or an interface that has not started) closes, and its destruction exits.
/// - macOS: closing the last window keeps the application running with its menu bar, as macOS
///   applications do. The main window is hidden, not destroyed, so its drafts, selection and
///   reading positions stay; the Dock icon ([`reopen`]) and any menu command bring it back, and
///   Quit (Cmd+Q) runs the quit flow.
///
/// On every OS the destruction of the main window ends the application, so that no detached
/// discussion window keeps the process running without it.
pub(crate) fn on_main_window_event<R: Runtime>(window: &tauri::Window<R>, event: &WindowEvent) {
    if window.label() != MAIN {
        return;
    }
    match event {
        #[cfg(target_os = "macos")]
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            if let Err(error) = window.hide() {
                crate::log::warning(
                    "desktop.window",
                    format_args!("could not hide its window: {error}"),
                );
            }
        }
        WindowEvent::Destroyed => window.app_handle().exit(0),
        _ => {}
    }
}

/// macOS: a click on the Dock icon while no window is visible shows the main window again.
#[cfg(target_os = "macos")]
pub(crate) fn reopen<R: Runtime>(app: &AppHandle<R>, has_visible_windows: bool) {
    if has_visible_windows {
        return;
    }
    if let Err(error) = focus_main(app) {
        crate::log::warning(
            "desktop.window",
            format_args!("could not show its window: {error}"),
        );
    }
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

/// Allows packaged application pages and the configured development server. WebKit also reports
/// subframe navigations here, so macOS must admit the packaged renderer, design and extension
/// documents. Each frame remains opaque (`sandbox="allow-scripts"`), with its
/// own CSP and no Tauri IPC access.
/// Tauri admits its isolation frame before calling this guard.
fn is_allowed_navigation(url: &Url, development_server: Option<&Url>) -> bool {
    #[cfg(target_os = "macos")]
    if crate::content::is_design_navigation(url) {
        return true;
    }

    #[cfg(target_os = "macos")]
    if crate::content::is_plugin_viewer_navigation(url) {
        return true;
    }

    #[cfg(target_os = "macos")]
    if url.scheme() == crate::content::RENDERER_SCHEME
        && url.host_str() == Some("localhost")
        && url.path() == "/index.html"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
    {
        return true;
    }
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

    /// The permissions a capability file grants, the windows it names and the platforms it is
    /// limited to (none when it applies to every platform).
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
        let platforms = if capability["platforms"].is_null() {
            Vec::new()
        } else {
            strings("platforms")
        };
        (strings("permissions"), strings("windows"), platforms)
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

    /// A detached discussion window has the system title bar, so it gets only the two window
    /// commands it uses itself (set its title, close itself), and the menu events the main window
    /// listens to; its labels are exactly those the application capability names.
    #[test]
    fn discussion_windows_get_only_their_own_window_commands() {
        let (permissions, windows, platforms) =
            capability(include_str!("../capabilities/window-discussion.json"));
        assert_eq!(
            permissions,
            ["core:window:allow-set-title", "core:window:allow-close"]
        );
        assert_eq!(windows, ["discussion-*"]);
        assert!(platforms.is_empty());

        let (_, application_windows, _) = capability(include_str!("../capabilities/main.json"));
        assert_eq!(application_windows, [MAIN, "discussion-*"]);
        let (_, listening_windows, _) =
            capability(include_str!("../capabilities/app-commands.json"));
        assert_eq!(listening_windows, [MAIN, "discussion-*"]);

        let label = discussion_label("0b9e9f0e-2a39-4f43-8d52-3f1d4f7f2c11");
        assert_eq!(label, "discussion-0b9e9f0e-2a39-4f43-8d52-3f1d4f7f2c11");
        assert!(is_application_window(&label));
        assert!(!is_application_window("discussionless"));
    }

    /// The design capture window loads the design protocol like an application window, but no
    /// capability names it, so its page can call no command (SPEC-024 T5.4).
    #[test]
    fn the_design_capture_window_is_served_but_granted_nothing() {
        assert!(is_application_window(DESIGN_CAPTURE));
        for json in [
            include_str!("../capabilities/main.json"),
            include_str!("../capabilities/app-commands.json"),
            include_str!("../capabilities/window-attention.json"),
            include_str!("../capabilities/window-discussion.json"),
            include_str!("../capabilities/window-chrome-windows.json"),
            include_str!("../capabilities/window-chrome-macos.json"),
        ] {
            let (_, windows, _) = capability(json);
            assert!(
                windows
                    .iter()
                    .all(|window| window != DESIGN_CAPTURE && window != "*"),
                "{windows:?}"
            );
        }
    }

    /// Page windows load the content protocols like application windows, but no capability names
    /// them, so their pages can call no command (SPEC-034 D9).
    #[test]
    fn page_windows_are_served_but_granted_nothing() {
        let label = new_page_window_label();
        assert!(is_application_window(&label));
        assert!(!shows_interface(&label));
        assert_ne!(label, new_page_window_label());
        for json in [
            include_str!("../capabilities/main.json"),
            include_str!("../capabilities/app-commands.json"),
            include_str!("../capabilities/window-attention.json"),
            include_str!("../capabilities/window-discussion.json"),
            include_str!("../capabilities/window-chrome-windows.json"),
            include_str!("../capabilities/window-chrome-macos.json"),
        ] {
            let (_, windows, _) = capability(json);
            assert!(
                windows
                    .iter()
                    .all(|window| !window.starts_with(PAGE_PREFIX) && window != "*"),
                "{windows:?}"
            );
        }
    }

    #[test]
    fn packaged_origins_are_application_origins() {
        for allowed in [
            "tauri://localhost/index.html",
            "http://tauri.localhost/index.html",
            "https://tauri.localhost/",
        ] {
            assert!(is_allowed_navigation(&url(allowed), None), "{allowed}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn webkit_can_navigate_to_the_packaged_content_frame_only() {
        assert!(is_allowed_navigation(
            &url("peerspec-renderer://localhost/index.html"),
            None
        ));
        for refused in [
            "peerspec-renderer://example.com/index.html",
            "peerspec-renderer://localhost.example.com/index.html",
            "peerspec-renderer://localhost/renderer.js",
            "peerspec-renderer://localhost/other.html",
            "peerspec-renderer://localhost:1234/index.html",
            "peerspec-renderer://user@localhost/index.html",
            "peerspec-renderer://localhost/index.html?remote=true",
            "peerspec-asset://localhost/index.html",
        ] {
            assert!(!is_allowed_navigation(&url(refused), None), "{refused}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn webkit_can_navigate_to_extension_viewer_documents() {
        for allowed in [
            "peerspec-plugin://localhost/event-demo/viewer/viewer.html",
            "peerspec-plugin://localhost/hello-viewer/viewer.html",
            "peerspec-plugin://localhost/hello%2Dviewer/views/my%20viewer.HTML",
        ] {
            assert!(is_allowed_navigation(&url(allowed), None), "{allowed}");
        }
        for refused in [
            "peerspec-plugin://example.com/event-demo/viewer/viewer.html",
            "peerspec-plugin://localhost.example.com/event-demo/viewer/viewer.html",
            "peerspec-plugin://localhost:1234/event-demo/viewer/viewer.html",
            "peerspec-plugin://user@localhost/event-demo/viewer/viewer.html",
            "peerspec-plugin://localhost/event-demo/viewer/viewer.html?remote=true",
            "peerspec-plugin://localhost/event-demo/viewer/viewer.html#remote",
            "peerspec-plugin://localhost/event-demo/viewer/demo-app.js",
            "peerspec-plugin://localhost/viewer.html",
            "peerspec-plugin://localhost/event-demo/",
            "peerspec-plugin://localhost/event-demo//viewer.html",
            "peerspec-plugin://localhost/event-demo/..%2Fother%2Fviewer.html",
            "peerspec-plugin://localhost/event%2Fflow/viewer.html",
        ] {
            assert!(!is_allowed_navigation(&url(refused), None), "{refused}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn webkit_can_navigate_to_design_documents() {
        for allowed in [
            "peerspec-design://localhost/0123456789abcdef/.peer-spec/designs/screen.html",
            "peerspec-design://localhost/view/designs/my%20screen.HTM#details",
        ] {
            assert!(is_allowed_navigation(&url(allowed), None), "{allowed}");
        }
        for refused in [
            "peerspec-design://example.com/view/design.html",
            "peerspec-design://localhost:1234/view/design.html",
            "peerspec-design://user@localhost/view/design.html",
            "peerspec-design://localhost/view/design.html?remote=true",
            "peerspec-design://localhost/view/script.js",
            "peerspec-design://localhost/view/..%2Fdesign.html",
            "peerspec-design://localhost/design.html",
        ] {
            assert!(!is_allowed_navigation(&url(refused), None), "{refused}");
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
            assert!(!is_allowed_navigation(&url(refused), None), "{refused}");
        }
    }

    #[test]
    fn the_development_server_is_allowed_only_when_given() {
        let server = url("http://127.0.0.1:5173");
        assert!(is_allowed_navigation(
            &url("http://127.0.0.1:5173/src/main.tsx"),
            Some(&server)
        ));
        assert!(!is_allowed_navigation(
            &url("http://127.0.0.1:5174/"),
            Some(&server)
        ));
    }
}
