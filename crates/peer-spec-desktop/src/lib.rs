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
//! window the few window commands of its drawn title bar, `capabilities/window-discussion.json`
//! grants a discussion window its own title and close, and `tauri.conf.json` restricts application windows to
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
mod exit_deadline;
mod external_launch;
mod instance;
mod launch;
mod log;
// The drawn title bar replaces a window menu bar on Windows; the interface offers the same commands.
#[cfg(not(target_os = "windows"))]
mod menu;
mod state;
mod web_engine;
mod window_selection;
mod window_state;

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
                "{error}. Git or agent processes may outlive Peer Spec if it is ended abruptly; end any left in Task Manager."
            ),
        );
    }
    let launched = state::LaunchedWorkbench::open(arguments);
    let runtime = web_engine::runtime(launched.opened_data_directory().as_deref());
    let mut context = tauri::generate_context!();
    content::permit_isolation_frame(&mut context);
    let mut builder = tauri::Builder::default().runtime(runtime);
    // One instance per data directory (D25): the identifier the plugin keys on carries the
    // directory. A launch whose arguments are invalid has no directory and shows that error.
    if let Ok(data_directory) = launched.resolved_data_directory() {
        let identifier = instance::identifier(&context.config().identifier, &data_directory);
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
        .manage(exit_deadline::ExitDeadline::default())
        .manage(commands::changes::ChangeFeeds::default())
        .invoke_handler(tauri::generate_handler![
            commands::clipboard::write_clipboard_text,
            commands::app::app_info,
            commands::collaboration::collaboration_state,
            commands::collaboration::set_collaboration_enabled,
            commands::collaboration::suggested_display_name,
            commands::collaboration::collaboration_profile,
            commands::collaboration::save_collaboration_profile,
            commands::collaboration::share_specification,
            commands::collaboration::share_status,
            commands::collaboration::resume_sharing,
            commands::collaboration::set_share_options,
            commands::collaboration::set_share_access,
            commands::collaboration::admit_share_request,
            commands::collaboration::decline_share_request,
            commands::collaboration::show_share_code,
            commands::collaboration::create_share_invitation,
            commands::collaboration::stop_sharing,
            commands::collaboration::set_host_open_file,
            commands::collaboration::pending_join_counts,
            commands::collaboration::presence_status,
            commands::collaboration::set_typing,
            commands::collaboration::own_key_pin,
            commands::collaboration::start_nearby_browse,
            commands::collaboration::nearby_shares,
            commands::collaboration::stop_nearby_browse,
            commands::collaboration::begin_join,
            commands::collaboration::join_status,
            commands::collaboration::cancel_join,
            commands::collaboration::leave_share,
            commands::collaboration::reconnect_share,
            commands::collaboration::retry_message,
            commands::collaboration::replica_status,
            commands::collaboration::set_replica_open_file,
            commands::collaboration::collaboration_context,
            commands::collaboration::shared_copy,
            commands::collaboration::link_replica_checkout,
            commands::catalog::catalog_view,
            commands::preferences::presentation_preferences,
            commands::preferences::save_presentation_preferences,
            commands::preferences::reading_history,
            commands::preferences::recent_specifications,
            commands::preferences::record_document_reading,
            commands::window_selection::last_selected_specification,
            commands::window_selection::save_last_selected_specification,
            commands::projects::add_project,
            commands::projects::refresh_project,
            commands::projects::rename_project,
            commands::projects::set_project_trust,
            commands::projects::reveal_project,
            commands::projects::remove_project,
            commands::projects::rename_specification,
            commands::folders::choose_project_folder,
            commands::folders::choose_program_file,
            commands::operations::cancel_operation,
            commands::changes::latest_change_sequence,
            commands::changes::follow_changes,
            commands::startup::retry_open,
            commands::startup::start_fresh,
            commands::startup::quit_application,
            commands::documents::list_documents,
            commands::documents::document_inventory,
            commands::documents::read_document,
            commands::documents::set_open_documents,
            commands::references::open_document_externally,
            commands::references::open_external_link,
            commands::documents::describe_image,
            commands::content::check_frame_message,
            commands::storage::storage_usage,
            commands::storage::clear_temporary_storage,
            commands::diagnostics::export_diagnostics,
            commands::diagnostics::reveal_diagnostics_export,
            commands::repositories::repository_snapshot,
            commands::repositories::repository_recent_branches,
            commands::repositories::repository_branch_preview,
            commands::repositories::repository_commit_source,
            commands::repositories::repository_switch_carry,
            commands::repositories::preview_repository_worktree_deletion,
            commands::repositories::fetch_repository_branches,
            commands::repositories::switch_repository_branch,
            commands::repositories::fast_forward_repository_branch,
            commands::repositories::open_repository_worktree,
            commands::repositories::create_repository_worktree,
            commands::repositories::create_commit_worktree,
            commands::repositories::delete_repository_worktree,
            commands::references::open_reference,
            commands::catalog::moved_manual_order,
            commands::locations::complete_project_location,
            commands::locations::set_project_roots,
            commands::specifications::preview_creation,
            commands::specifications::create_specification,
            commands::specifications::create_specification_from_proposal,
            commands::specifications::specification_origin,
            commands::specifications::repair_specification,
            commands::specifications::project_specification_selections,
            commands::specifications::save_project_specification_selection,
            commands::discussions::discussion_summaries,
            commands::discussions::discussion_inbox,
            commands::discussions::bell,
            commands::discussions::specification_marks,
            commands::discussions::mark_discussions_read,
            commands::discussions::conversation_snapshot,
            commands::discussions::message_page,
            commands::discussions::read_conversation_anchor,
            commands::discussions::discussion_anchors,
            commands::discussions::resolve_rendered_selection,
            commands::discussions::reattach_discussion,
            commands::discussions::mark_conversation_read,
            commands::discussions::rename_conversation,
            commands::discussions::set_conversation_resolved,
            commands::discussions::resolve_discussions,
            commands::discussions::correct_message,
            commands::discussions::export_discussion,
            commands::discussions::preview_discussion_deletion,
            commands::discussions::delete_discussion,
            commands::discussions::open_discussion_window,
            commands::composer::start_chat_draft,
            commands::composer::start_reply_draft,
            commands::composer::start_inline_discussion_draft,
            commands::composer::read_draft,
            commands::composer::list_drafts,
            commands::composer::read_draft_anchor,
            commands::composer::save_draft,
            commands::composer::save_composer_preferences,
            commands::composer::set_draft_visibility,
            commands::composer::composer_state_for_draft,
            commands::composer::submit_and_act,
            commands::composer::send_suggested_reply,
            commands::composer::submission_receipt,
            commands::composer::queue_follow_up,
            commands::composer::list_follow_ups,
            commands::composer::edit_follow_up,
            commands::composer::remove_follow_up,
            commands::composer::send_follow_up_now,
            commands::composer::ask_follow_up_now,
            commands::composer::approve_agent_request,
            commands::composer::decline_agent_request,
            commands::composer::steer_agent_with_message,
            commands::composer::refine_prompt,
            commands::composer::agent_configuration,
            commands::composer::discover_agent,
            commands::composer::latest_agent_setup,
            commands::composer::discover_skills,
            commands::composer::prepare_skill_mentions,
            commands::composer::rank_skills,
            commands::composer::locate_skill_mentions,
            commands::composer::locate_peer_tokens,
            commands::composer::reference_candidates,
            commands::composer::rank_references,
            commands::composer::locate_references,
            commands::composer::passage_reference,
            commands::composer::encode_peer_token,
            commands::attachments::add_draft_attachment,
            commands::attachments::remove_draft_attachment,
            commands::attachments::read_attachment_bytes,
            commands::attachments::open_attachment,
            commands::agent_settings::configure_agent,
            commands::agent_settings::check_provider,
            commands::agent_settings::refresh_sign_in,
            commands::agent_settings::sign_in_provider,
            commands::agent_settings::sign_in_with_api_key,
            commands::agent_settings::sign_out_provider,
            commands::agent_settings::session_switches,
            commands::agent_settings::save_session_switch,
            commands::agent_settings::model_picker_state,
            commands::agent_settings::toggle_model_visibility,
            commands::agent_settings::set_provider_models_shown,
            commands::agent_settings::containment_status,
            commands::agent_settings::provider_program,
            commands::agent_settings::save_provider_program,
            commands::agent_settings::claude_code_commands,
            commands::agent_settings::save_claude_code_commands,
            commands::agent_settings::provider_web_access,
            commands::agent_settings::save_provider_web_access,
            commands::agent_settings::provider_approvals,
            commands::agent_settings::save_provider_approval_mode,
            commands::agent_settings::agent_talk_settings,
            commands::agent_settings::set_agent_talk_policy,
            commands::agent_settings::set_agent_talk_override,
            commands::usage::context_usage,
            commands::usage::provider_limits,
            commands::usage::provider_cost,
            commands::usage::refresh_provider_limits,
            commands::agent_settings::default_models,
            commands::agent_settings::save_inline_chat_defaults,
            commands::agent_settings::effective_diagram_repair_defaults,
            commands::agent_settings::save_diagram_repair_defaults,
            commands::prompts::agent_prompt_settings,
            commands::prompts::save_agent_prompt_templates,
            commands::prompts::preview_agent_prompt,
            commands::prompts::prompt_refinement_settings,
            commands::prompts::save_prompt_refinement_settings,
            commands::prompts::discover_refinement_skills,
            commands::editing::agent_edit_preferences,
            commands::editing::save_agent_edit_preferences,
            commands::editing::editing_options,
            commands::editing::save_editing_options,
            commands::agent_runs::agent_run,
            commands::agent_runs::run_work_steps,
            commands::agent_runs::conversation_work_steps,
            commands::agent_runs::find_agent_run,
            commands::agent_runs::stop_agent,
            commands::agent_runs::dismiss_run_failure,
            commands::agent_runs::reset_agent_context,
            commands::agent_runs::compact_agent_context,
            commands::agent_runs::agent_action,
            commands::agent_runs::agent_run_proposal,
            commands::agent_runs::agent_run_containment,
            commands::agent_runs::agent_run_input,
            commands::agent_runs::agent_run_input_entry,
            commands::agent_runs::begin_agent_action,
            commands::agent_runs::latest_human_message,
            commands::agent_runs::list_agent_question_drafts,
            commands::agent_runs::read_agent_question_draft,
            commands::agent_runs::save_agent_question_draft,
            commands::agent_runs::answer_agent_questions,
            commands::shutdown::prepare_shutdown,
            commands::shutdown::stop_all_agents,
            commands::shutdown::release_and_quit,
            commands::editing_activity::editing_activity,
            commands::editing_activity::editing_dispatch_failure,
            commands::editing_activity::save_specification_editing_options,
            commands::editing_activity::save_specification_automatic_edit_approval,
            commands::editing_activity::select_editing_mode,
            commands::editing_activity::pause_editing_queue,
            commands::editing_activity::resume_editing_queue,
            commands::editing_activity::reorder_editing_queue,
            commands::editing_activity::cancel_queued_edit,
            commands::editing_activity::retry_editing_job,
            commands::editing_activity::run_queued_edit_now,
            commands::editing_activity::next_worker_context,
            commands::editing_activity::revise_queued_edit,
            commands::editing_activity::preview_proposal,
            commands::review::list_proposals,
            commands::review::list_creation_proposals,
            commands::review::read_creation_proposal,
            commands::review::preview_creation_proposal,
            commands::review::reject_creation_proposal,
            commands::review::outstanding_proposals,
            commands::review::latest_proposal,
            commands::review::proposal_presentation,
            commands::review::accept_reviewed_proposal,
            commands::review::accept_proposal_block,
            commands::review::reject_proposal,
            commands::review::proposal_revertibility,
            commands::review::revert_proposal,
            commands::recovery::recovery_blockers,
            commands::recovery::resolve_source_operation,
            commands::recovery::discard_creation,
        ])
        .register_uri_scheme_protocol(content::RENDERER_SCHEME, content::serve_renderer)
        .register_asynchronous_uri_scheme_protocol(content::ASSET_SCHEME, content::serve_asset)
        .on_window_event(|window, event| {
            window_state::on_window_event(window, event);
            app_windows::on_main_window_event(window, event);
            if let tauri::WindowEvent::Destroyed = event {
                if let Ok(workbench) = window.state::<state::LaunchedWorkbench>().workbench() {
                    if let Err(error) =
                        workbench.set_open_documents_for_view(window.label(), Vec::new())
                    {
                        log::warning("desktop.documents", error.code());
                    }
                }
                window
                    .state::<commands::changes::ChangeFeeds>()
                    .stop(window.label());
            }
        })
        .setup(|app| {
            // D12: the launch, not a view, starts model discovery once the runtime runs.
            app.state::<state::LaunchedWorkbench>().discover_provider();
            Ok(app_windows::create_main(app)?)
        })
        .build(context)
        .expect("the Tauri application starts")
        .run(|app, event| match event {
            tauri::RunEvent::ExitRequested { .. } => {
                window_state::on_exit_requested(app);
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
