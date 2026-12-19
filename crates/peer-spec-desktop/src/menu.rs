//! The application menu and its keymap (T2.7, D36): one set of accelerators written with
//! `CmdOrCtrl`, so the shortcut is Cmd on macOS and Ctrl on Windows and Linux. Menu items only
//! name an action; the focused application window's interface performs it (`desktop/src/app/appCommands.ts`), the
//! same code a click in the interface runs, so the menu cannot diverge from the toolbar and
//! sidebar. Quit goes to the main window's quit flow (T3.5), which asks before interrupting work;
//! the host exits directly only when no workbench is open, because then nothing can be interrupted
//! and the refusal screen has no flow.
//!
//! The actions are the ones the interface has today: add a project or a specification, rename,
//! close and refresh the selected project, search, show or hide the navigator, and the reader's
//! presentation, find, zoom and the move to the next or previous file of the specification. Later
//! features add their items here, with their accelerators, in the same place.

use tauri::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager as _, Runtime};

use crate::app_windows::{MAIN, focus_main, shows_interface};
use crate::state::LaunchedWorkbench;

/// The event the interface listens to: its payload is the id of a menu action.
pub(crate) const APP_COMMAND_EVENT: &str = "app-command";

/// The action ids the interface understands (`desktop/src/app/appCommands.ts`).
const ADD_PROJECT: &str = "add_project";
const ADD_SPECIFICATION: &str = "add_specification";
const JOIN_SPECIFICATION: &str = "join_specification";
const RENAME_PROJECT: &str = "rename_project";
const CLOSE_PROJECT: &str = "close_project";
const REFRESH_PROJECT: &str = "refresh_project";
const SEARCH_PROJECTS: &str = "search_projects";
const TOGGLE_SIDEBAR: &str = "toggle_sidebar";
const TOGGLE_DISCUSSIONS_PANEL: &str = "toggle_discussions_panel";
const EXPAND_THREAD: &str = "expand_thread";
const TOGGLE_DISCUSSION_LIST: &str = "toggle_discussion_list";
const SWITCH_SPECIFICATION: &str = "switch_specification";
const SHOW_REPOSITORIES: &str = "show_repositories";
const OPEN_PALETTE: &str = "open_palette";
const SHOW_NOTIFICATIONS: &str = "show_notifications";
const SHOW_ACTIVITY: &str = "show_activity";
const FIND_IN_DOCUMENT: &str = "find_in_document";
const FIND_NEXT: &str = "find_next";
const FIND_PREVIOUS: &str = "find_previous";
const READ_MODE: &str = "read_mode";
const SOURCE_MODE: &str = "source_mode";
const NEXT_FILE: &str = "next_file";
const PREVIOUS_FILE: &str = "previous_file";
const ZOOM_IN: &str = "zoom_in";
const ZOOM_OUT: &str = "zoom_out";
const ZOOM_ACTUAL: &str = "zoom_actual";
const TOGGLE_DESIGN_FULL_SCREEN: &str = "toggle_design_full_screen";
const TOGGLE_DESIGN_TRAY: &str = "toggle_design_tray";
const VERSION_HISTORY: &str = "version_history";
const DESIGN_PROPERTIES: &str = "design_properties";
const OPEN_SETTINGS: &str = "open_settings";
const QUIT: &str = "quit";

/// Builds the menu: File and View everywhere, with the application and Edit menus macOS needs for
/// its standard window and text commands.
pub(crate) fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let add_project = MenuItem::with_id(
        app,
        ADD_PROJECT,
        "Add project…",
        true,
        Some("CmdOrCtrl+Shift+O"),
    )?;
    let add_specification = MenuItem::with_id(
        app,
        ADD_SPECIFICATION,
        "Add specification…",
        true,
        Some("CmdOrCtrl+N"),
    )?;
    let join_specification = MenuItem::with_id(
        app,
        JOIN_SPECIFICATION,
        "Join shared specification…",
        true,
        Some("CmdOrCtrl+Shift+J"),
    )?;
    let rename_project = MenuItem::with_id(
        app,
        RENAME_PROJECT,
        "Rename project…",
        true,
        Some("CmdOrCtrl+Shift+R"),
    )?;
    // The Delete key of a Mac keyboard is the backspace key.
    #[cfg(target_os = "macos")]
    let close_accelerator = "CmdOrCtrl+Shift+Backspace";
    #[cfg(not(target_os = "macos"))]
    let close_accelerator = "CmdOrCtrl+Shift+Delete";
    let close_project = MenuItem::with_id(
        app,
        CLOSE_PROJECT,
        "Close project",
        true,
        Some(close_accelerator),
    )?;
    let refresh = MenuItem::with_id(
        app,
        REFRESH_PROJECT,
        "Refresh project",
        true,
        Some("CmdOrCtrl+R"),
    )?;
    let toggle_sidebar = MenuItem::with_id(
        app,
        TOGGLE_SIDEBAR,
        "Toggle navigator",
        true,
        Some("CmdOrCtrl+B"),
    )?;
    let search = MenuItem::with_id(
        app,
        SEARCH_PROJECTS,
        "Search projects and specifications",
        true,
        Some("CmdOrCtrl+Shift+F"),
    )?;
    // A rendered document is an opaque iframe: its key events cannot bubble to the shell.
    // Native accelerators keep these commands available while the document has focus.
    let palette = MenuItem::with_id(
        app,
        OPEN_PALETTE,
        "Command palette",
        true,
        Some("CmdOrCtrl+K"),
    )?;
    let switch_specification = MenuItem::with_id(
        app,
        SWITCH_SPECIFICATION,
        "Switch specification…",
        true,
        Some("CmdOrCtrl+P"),
    )?;
    let discussions = MenuItem::with_id(
        app,
        TOGGLE_DISCUSSIONS_PANEL,
        "Show or hide discussions",
        true,
        Some("CmdOrCtrl+Shift+D"),
    )?;
    let expand_thread = MenuItem::with_id(
        app,
        EXPAND_THREAD,
        "Expand thread",
        true,
        Some("CmdOrCtrl+Shift+Enter"),
    )?;
    let discussion_list = MenuItem::with_id(
        app,
        TOGGLE_DISCUSSION_LIST,
        "Show or hide discussion list",
        true,
        Some("CmdOrCtrl+Alt+B"),
    )?;
    let repositories = MenuItem::with_id(
        app,
        SHOW_REPOSITORIES,
        "Git branches and worktrees…",
        true,
        Some("CmdOrCtrl+Shift+B"),
    )?;
    let agent_work = MenuItem::with_id(
        app,
        SHOW_NOTIFICATIONS,
        "Agent work",
        true,
        Some("CmdOrCtrl+Shift+A"),
    )?;
    let edit_history = MenuItem::with_id(
        app,
        SHOW_ACTIVITY,
        "Show edit history",
        true,
        Some("CmdOrCtrl+Shift+N"),
    )?;

    let find = MenuItem::with_id(
        app,
        FIND_IN_DOCUMENT,
        "Find in document",
        true,
        Some("CmdOrCtrl+F"),
    )?;
    let find_next = MenuItem::with_id(app, FIND_NEXT, "Find next", true, Some("CmdOrCtrl+G"))?;
    let find_previous = MenuItem::with_id(
        app,
        FIND_PREVIOUS,
        "Find previous",
        true,
        Some("CmdOrCtrl+Shift+G"),
    )?;
    let read_mode = MenuItem::with_id(app, READ_MODE, "Read", true, Some("CmdOrCtrl+1"))?;
    let source_mode = MenuItem::with_id(app, SOURCE_MODE, "Source", true, Some("CmdOrCtrl+2"))?;
    // The Control key on every OS: Cmd+Tab is the macOS app switcher.
    let next_file = MenuItem::with_id(app, NEXT_FILE, "Next file", true, Some("Ctrl+Tab"))?;
    let previous_file = MenuItem::with_id(
        app,
        PREVIOUS_FILE,
        "Previous file",
        true,
        Some("Ctrl+Shift+Tab"),
    )?;
    let zoom_in = MenuItem::with_id(app, ZOOM_IN, "Zoom in", true, Some("CmdOrCtrl+="))?;
    let zoom_out = MenuItem::with_id(app, ZOOM_OUT, "Zoom out", true, Some("CmdOrCtrl+-"))?;
    let settings = MenuItem::with_id(app, OPEN_SETTINGS, "Settings…", true, Some("CmdOrCtrl+,"))?;
    let zoom_actual =
        MenuItem::with_id(app, ZOOM_ACTUAL, "Actual size", true, Some("CmdOrCtrl+0"))?;
    // Full screen of a design (SPEC-024 REQ-175.3) or an extension viewer: F11 on Windows and
    // Linux, Ctrl+Cmd+F on macOS.
    #[cfg(target_os = "macos")]
    let design_full_screen_accelerator = "Ctrl+Cmd+F";
    #[cfg(not(target_os = "macos"))]
    let design_full_screen_accelerator = "F11";
    let design_full_screen = MenuItem::with_id(
        app,
        TOGGLE_DESIGN_FULL_SCREEN,
        "Full screen",
        true,
        Some(design_full_screen_accelerator),
    )?;
    // The tray of kept places (SPEC-024 REQ-178.2).
    let design_tray = MenuItem::with_id(
        app,
        TOGGLE_DESIGN_TRAY,
        "Design tray",
        true,
        Some("CmdOrCtrl+J"),
    )?;
    // The shown design's Version history panel (SPEC-024 REQ-240.1, D62).
    let version_history = MenuItem::with_id(
        app,
        VERSION_HISTORY,
        "Version history…",
        true,
        Some("CmdOrCtrl+Shift+H"),
    )?;
    // The properties panel of the selected elements (SPEC-024 REQ-180.2).
    let design_properties = MenuItem::with_id(
        app,
        DESIGN_PROPERTIES,
        "Design properties",
        true,
        Some("CmdOrCtrl+\\"),
    )?;
    let quit = MenuItem::with_id(app, QUIT, "Quit PeerSpec", true, Some("CmdOrCtrl+Q"))?;

    #[cfg(target_os = "macos")]
    let application = Submenu::with_items(
        app,
        "PeerSpec",
        true,
        &[
            &PredefinedMenuItem::about(app, None, None)?,
            &settings,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            // Not the predefined Quit: it would end the process without the quit flow.
            &quit,
        ],
    )?;
    let file = Submenu::with_items(
        app,
        "File",
        true,
        &[
            &add_project,
            &add_specification,
            &join_specification,
            &PredefinedMenuItem::separator(app)?,
            &rename_project,
            &close_project,
            &refresh,
        ],
    )?;
    #[cfg(not(target_os = "macos"))]
    {
        file.append(&PredefinedMenuItem::separator(app)?)?;
        file.append(&settings)?;
    }
    #[cfg(not(target_os = "macos"))]
    {
        file.append(&PredefinedMenuItem::separator(app)?)?;
        file.append(&quit)?;
    }
    #[cfg(target_os = "macos")]
    let edit = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;
    let view = Submenu::with_items(
        app,
        "View",
        true,
        &[
            &toggle_sidebar,
            &search,
            &palette,
            &switch_specification,
            &discussions,
            &expand_thread,
            &discussion_list,
            &repositories,
            &agent_work,
            &edit_history,
            &PredefinedMenuItem::separator(app)?,
            &find,
            &find_next,
            &find_previous,
            &PredefinedMenuItem::separator(app)?,
            &read_mode,
            &source_mode,
            &PredefinedMenuItem::separator(app)?,
            &next_file,
            &previous_file,
            &PredefinedMenuItem::separator(app)?,
            &zoom_in,
            &zoom_out,
            &zoom_actual,
            &PredefinedMenuItem::separator(app)?,
            &design_full_screen,
            &design_tray,
            &design_properties,
            &version_history,
        ],
    )?;

    #[cfg(target_os = "macos")]
    return Menu::with_items(app, &[&application, &file, &edit, &view]);
    #[cfg(not(target_os = "macos"))]
    Menu::with_items(app, &[&file, &view])
}

/// Forwards a chosen menu action to the focused window that shows the interface (the main
/// window when none is focused, for example while the menu has the focus); Quit always goes to the
/// main window. A
/// detached discussion window acts on its own discussion, so Find and Zoom must not reach the
/// main window's reader.
pub(crate) fn on_menu_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    let id = event.id().as_ref();
    let target = if id == QUIT {
        // The quit flow lives in the main window, whichever window has the focus.
        if app.state::<LaunchedWorkbench>().workbench().is_err() {
            app.exit(0);
            return;
        }
        MAIN.to_owned()
    } else {
        app.webview_windows()
            .into_iter()
            .find(|(label, window)| shows_interface(label) && window.is_focused().unwrap_or(false))
            .map_or_else(|| MAIN.to_owned(), |(label, _)| label)
    };
    // The main window may be hidden (macOS keeps running after its window closed): a command
    // for it shows it first, so its dialog or warning is seen.
    if target == MAIN
        && let Err(error) = focus_main(app)
    {
        crate::log::warning(
            "desktop.menu",
            format_args!("could not show its window: {error}"),
        );
    }
    if let Err(error) = app.emit_to(target, APP_COMMAND_EVENT, id) {
        crate::log::warning(
            "desktop.menu",
            format_args!("could not deliver the menu action {id}: {error}"),
        );
    }
}
