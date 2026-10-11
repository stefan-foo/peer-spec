//! The content surface's messages (`crate::content`, design §7.3). The interface hands every
//! envelope its content frame posts to [`check_frame_message`] after checking that it came from that
//! frame, and acts only on what the core accepted. Rejections carry their reason, which the
//! interface reports in the reader and on the renderer console (S-10).

use peer_spec_core::renderer_protocol::{self, FrameMessage};

/// Validates an envelope the content frame posted while the interface shows renderer generation
/// `generation`: protocol version, envelope schema, and for a renderer message its name,
/// generation, payload schema and limits. Needs no workbench and touches no state.
#[tauri::command(rename_all = "snake_case")]
pub fn check_frame_message(message: serde_json::Value, generation: String) -> FrameMessage {
    renderer_protocol::check_frame_message(&message, &generation)
}
