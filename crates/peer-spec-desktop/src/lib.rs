//! PeerSpec desktop host (SPEC-008 ADR-001, design §7.1).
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
//! window the few window commands of its drawn title bar, `capabilities/window-discussion.json`
//! grants a discussion window its own title and close, and `tauri.conf.json` restricts application windows to
//! packaged assets and enables Tauri's Isolation pattern (`isolation/`), so that only the main frame
//! of an application window can produce an IPC message the host accepts. Builds with the `tauri/custom-protocol` feature load the packaged interface;
//! without it (Tauri's development mode, whatever the Cargo profile) the window loads the
//! development server named by `devUrl`, and `build.rs` refuses such a release build.

// `WorkbenchFailure` is the core's wire-format error (D28); the host forwards it unchanged.
#![allow(clippy::result_large_err)]

mod app_windows;
#[cfg(test)]
mod bindings;
#[macro_use]
mod commands;
mod content;
mod design_capture;
mod exit_deadline;
mod external_launch;
mod instance;
mod launch;
mod log;
// The drawn title bar replaces a window menu bar on Windows; the interface offers the same commands.
#[cfg(not(target_os = "windows"))]
mod menu;
mod phone_network;
mod phone_resume;
mod state;
mod updates;
mod web_engine;
mod window_selection;
mod window_state;

// Lane panic containment in the core catches unwinding panics; with `panic = "abort"` a panic in
// one lane would end the whole application instead (T2.1).
#[cfg(not(panic = "unwind"))]
compile_error!(
    "peer-spec-desktop requires `panic = \"unwind\"`: core lane panic containment depends on it"
);

/// Registers the application commands that `commands/names.rs` lists with Tauri.
macro_rules! command_handler {
    ($($module:ident::$command:ident,)*) => {
        tauri::generate_handler![$(commands::$module::$command),*]
    };
}

/// The name this interface records in the data-directory holder, so another interface that finds
/// the directory in use can name it (REQ-051).
pub const INTERFACE_NAME: &str = "PeerSpec Desktop";

/// Opens the workbench named by the command line and runs the application until it exits.
///
/// A process started only to open or reveal a path outside the application job
/// ([`external_launch`]) performs that and exits instead. The application process first places
/// itself in the core's application job, so every process it starts ends with it.
///
/// # Panics
///
/// Panics when Tauri cannot start its runtime, event loop or main window; there is no interface
/// to report that in.
pub fn run() {
    use tauri::Manager as _;

    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(action) = external_launch::requested_action(&arguments) {
        std::process::exit(external_launch::serve(&action));
    }
    // Before any child process starts: a child created earlier would not be in the job.
    if let Err(error) = peer_spec_core::contain_application_processes() {
        log::warning(
            "desktop.process",
            format_args!(
                "{error}. Git or agent processes may outlive PeerSpec if it is ended abruptly; end any left in Task Manager."
            ),
        );
    }
    let launched = state::LaunchedWorkbench::open(arguments);
    let runtime = web_engine::runtime(launched.opened_data_directory().as_deref());
    let mut context = tauri::generate_context!();
    content::permit_isolation_frame(&mut context);
    // Before the plugins read their configuration: the feed override replaces the pinned feed.
    let update_support = updates::configure(&mut context.config_mut().plugins.0);
    let current_version = context.package_info().version.to_string();
    let mut builder = tauri::Builder::default().runtime(runtime);
    // One instance per data directory and build (D25): the identifier the plugin keys on carries
    // both. A launch whose arguments are invalid has no directory and shows that error; one whose
    // executable cannot be read skips the hand-over and meets the data-directory lock instead.
    let build = instance::build().inspect_err(|error| {
        log::warning(
            "desktop.instance",
            format_args!("could not fingerprint the executable: {error}"),
        );
    });
    if let (Ok(data_directory), Ok(build)) = (launched.resolved_data_directory(), build) {
        let identifier = instance::identifier(&context.config().identifier, &data_directory, build);
        context.config_mut().identifier = identifier;
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            // The plugin calls this on the main thread, inside the second launch's blocking
            // message to it; window calls wait for the main thread, so they run elsewhere.
            let app = app.clone();
            std::thread::spawn(move || {
                if let Err(error) = app_windows::focus_main(&app) {
                    log::warning(
                        "desktop.window",
                        format_args!("could not focus its window: {error}"),
                    );
                }
            });
        }));
    }
    #[cfg(not(target_os = "windows"))]
    {
        builder = builder.menu(menu::build).on_menu_event(menu::on_menu_event);
    }
    builder
        .manage(launched)
        .manage(updates::Updates::new(update_support, current_version))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(exit_deadline::ExitDeadline::default())
        .manage(commands::changes::ChangeFeeds::default())
        .manage(commands::dictation::Dictation::default())
        .manage(design_capture::DesignCapture::default())
        .manage(design_capture::Looks::default())
        .manage(design_capture::AppViews::default())
        .invoke_handler(commands::with_end_to_end_command_log(
            application_commands!(command_handler),
        ))
        .register_uri_scheme_protocol(content::RENDERER_SCHEME, content::serve_renderer)
        .register_asynchronous_uri_scheme_protocol(content::ASSET_SCHEME, content::serve_asset)
        .register_asynchronous_uri_scheme_protocol(content::DESIGN_SCHEME, content::serve_design)
        .register_asynchronous_uri_scheme_protocol(content::PLUGIN_SCHEME, content::serve_plugin)
        .on_page_load(|webview, page| {
            if matches!(page.event(), tauri::webview::PageLoadEvent::Started) {
                webview
                    .state::<commands::dictation::Dictation>()
                    .forget_window(webview.label());
            }
        })
        .on_window_event(|window, event| {
            window_state::on_window_event(window, event);
            app_windows::on_main_window_event(window, event);
            if let tauri::WindowEvent::Destroyed = event {
                window
                    .state::<commands::dictation::Dictation>()
                    .forget_window(window.label());
                if let Ok(workbench) = window.state::<state::LaunchedWorkbench>().workbench() {
                    if let Err(error) =
                        workbench.set_open_documents_for_view(window.label(), Vec::new())
                    {
                        log::warning("desktop.documents", error.code());
                    }
                    workbench.end_design_views_of_window(window.label());
                }
                window
                    .state::<commands::changes::ChangeFeeds>()
                    .stop(window.label());
                window
                    .state::<design_capture::DesignCapture>()
                    .forget_window(window);
            }
        })
        .setup(|app| {
            // D12: the launch, not a view, starts model discovery once the runtime runs.
            app.state::<state::LaunchedWorkbench>().discover_provider();
            app.state::<design_capture::Looks>().start(app.handle());
            app.state::<design_capture::AppViews>().start(app.handle());
            // D8: the launch starts the update schedule, never a view.
            app.state::<updates::Updates>().start(app.handle());
            Ok(app_windows::create_main(app)?)
        })
        .build(context)
        .expect("the Tauri application starts")
        .run(|app, event| match event {
            tauri::RunEvent::ExitRequested { .. } => {
                window_state::on_exit_requested(app);
                app.state::<design_capture::Looks>().stop();
                app.state::<design_capture::AppViews>().stop();
                app.state::<updates::Updates>().stop();
                // Only once nothing is held: an exit that skipped the core's close (Quit anyway,
                // a window closed before the quit flow mounted) leaves the workbench's own drop
                // its full bound to stop workers.
                if !app
                    .state::<state::LaunchedWorkbench>()
                    .holds_data_directory()
                {
                    app.state::<exit_deadline::ExitDeadline>().arm();
                }
            }
            tauri::RunEvent::Exit => app
                .state::<exit_deadline::ExitDeadline>()
                .event_loop_ended(),
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen {
                has_visible_windows,
                ..
            } => app_windows::reopen(app, has_visible_windows),
            _ => {}
        });
}
