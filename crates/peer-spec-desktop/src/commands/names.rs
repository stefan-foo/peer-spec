/// Every application command, included by both the crate (`commands/mod.rs`) and `build.rs`.
/// `build.rs` declares them to Tauri, which generates an `allow-<command>` permission for each and
/// denies every command a window's capabilities do not grant; `capabilities/main.json` grants
/// exactly these (checked by a test).
// The crate itself reads the list only in that test.
#[cfg_attr(not(test), allow(dead_code))]
pub const COMMANDS: &[&str] = &[
    "app_info",
    "catalog_view",
    "presentation_preferences",
    "save_presentation_preferences",
    "add_project",
    "refresh_project",
    "rename_project",
    "set_project_trust",
    "remove_project",
    "rename_specification",
    "choose_project_folder",
    "cancel_operation",
    "latest_change_sequence",
    "follow_changes",
    "retry_open",
    "start_fresh",
    "quit_application",
    "list_documents",
    "document_inventory",
    "read_document",
    "describe_image",
    "check_frame_message",
    "storage_usage",
    "clear_temporary_storage",
    "repository_snapshot",
    "repository_branch_preview",
    "open_reference",
    "moved_manual_order",
    "complete_project_location",
    "set_project_roots",
    "preview_creation",
    "create_specification",
    "repair_specification",
    "project_specification_selections",
    "save_project_specification_selection",
];
