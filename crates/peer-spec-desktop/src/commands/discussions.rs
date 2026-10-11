//! Discussions: the list of a specification's global or inline discussions, a transcript's
//! messages, anchors and reattachment, and the actions on a discussion (read state, rename,
//! resolve, edit a message, copy, delete) and opening one in its own window. The core owns ordering, filters, unread state, paging,
//! the editable message, attachment and every concurrency check; these commands only forward its
//! calls on the lane the native app's FFI uses. Composing and sending are in `composer`.

use peer_spec_core::anchors::{AnchorKind, Utf16Range};
use peer_spec_core::conversations::{
    BellPage, Conversation, ConversationSnapshot, DiscussionCursor, DiscussionDeletionPreview,
    DiscussionFilter, DiscussionPage, DiscussionScope, DiscussionSort, Message, MessagePage,
    ReadTarget, ResolutionTarget, SpecificationMarks,
};
use peer_spec_core::conversations::{
    DiscussionInboxCursor, DiscussionInboxFilter, DiscussionInboxPage,
};
use peer_spec_core::discussions::{
    DiscussionAnchor, ReattachmentRequest, SpecificationDiscussionAnchor,
};
use peer_spec_core::{
    DocumentSelection, Lane, RenderedSelection, WorkbenchError, WorkbenchFailure,
};
use tauri::{AppHandle, Runtime, State};

use super::{failure, submit, workbench};
use crate::app_windows;
use crate::state::LaunchedWorkbench;

/// Durable attention and unread replies; the core owns membership, order and count.
#[tauri::command(rename_all = "snake_case")]
pub async fn bell(
    launched: State<'_, LaunchedWorkbench>,
    limit: u32,
) -> Result<BellPage, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.bell(limit)).await
}

/// The navigator's state marks: the specifications (of one project, or all) that need the person,
/// have changes to review or have the agent working. The core owns the definitions and priority.
#[tauri::command(rename_all = "snake_case")]
pub async fn specification_marks(
    launched: State<'_, LaunchedWorkbench>,
    project_id: Option<String>,
) -> Result<Vec<SpecificationMarks>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.specification_marks(project_id.as_deref())
    })
    .await
}

/// Atomically acknowledges only the observed message versions; newer replies remain unread.
#[tauri::command(rename_all = "snake_case")]
pub async fn mark_discussions_read(
    launched: State<'_, LaunchedWorkbench>,
    targets: Vec<ReadTarget>,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.mark_discussions_read(targets)
    })
    .await
}

/// Cross-specification inbox and open-group counts from one core snapshot. No source/provider reads.
#[tauri::command(rename_all = "snake_case")]
pub async fn discussion_inbox(
    launched: State<'_, LaunchedWorkbench>,
    project_id: Option<String>,
    filter: DiscussionInboxFilter,
    cursor: Option<DiscussionInboxCursor>,
) -> Result<DiscussionInboxPage, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.discussion_inbox(project_id.as_deref(), filter, cursor.as_ref())
    })
    .await
}

/// One page of the posted discussions of `specification_id` in `scope` (`None` for both scopes),
/// already filtered and ordered by the core. Pass the previous page's `next_cursor` with the same `sort` to continue.
/// The Unattached filter reads current source files.
#[tauri::command(rename_all = "snake_case")]
pub async fn discussion_summaries(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    scope: Option<DiscussionScope>,
    filter: DiscussionFilter,
    sort: DiscussionSort,
    cursor: Option<DiscussionCursor>,
) -> Result<DiscussionPage, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.discussion_summaries(&specification_id, scope, filter, sort, cursor.as_ref())
    })
    .await
}

/// A discussion with the message a person may still correct and its personal runs, read in one
/// consistent snapshot.
#[tauri::command(rename_all = "snake_case")]
pub async fn conversation_snapshot(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
) -> Result<ConversationSnapshot, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.conversation_snapshot(&conversation_id)
    })
    .await
}

/// One transcript page after the message with ordinal `after` (0 for the first page); the core
/// owns the page size.
#[tauri::command(rename_all = "snake_case")]
pub async fn message_page(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
    after: i64,
) -> Result<MessagePage, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.message_page(&conversation_id, after)
    })
    .await
}

/// The immutable original evidence of an inline discussion and where the core finds it in the
/// current source of its own file now; `null` for a global discussion.
#[tauri::command(rename_all = "snake_case")]
pub async fn read_conversation_anchor(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
) -> Result<Option<DiscussionAnchor>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.read_conversation_anchor(&conversation_id, None)
    })
    .await
}

/// Every posted inline discussion of a specification with its anchor, oldest first, in one core
/// read; a discussion whose anchor cannot be read carries its failure.
#[tauri::command(rename_all = "snake_case")]
pub async fn discussion_anchors(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<Vec<SpecificationDiscussionAnchor>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.discussion_anchors(&specification_id)
    })
    .await
}

/// Converts the renderer's selection endpoints in the displayed revision of a document into exact
/// source coordinates; refuses a revision that changed. Creates nothing.
#[tauri::command(rename_all = "snake_case")]
pub async fn resolve_rendered_selection(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: String,
    expected_revision: String,
    selection: RenderedSelection,
) -> Result<DocumentSelection, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.resolve_rendered_selection(
            &specification_id,
            &relative_path,
            &expected_revision,
            selection,
        )
    })
    .await
}

/// Attaches an inline discussion to the resolved `selection` of `relative_path` at the displayed
/// `expected_revision`, appending evidence without rewriting the original. A repeat of the same
/// `request_id` with the same input returns the same attachment; a stale
/// `expected_anchor_version` conflicts.
#[tauri::command(rename_all = "snake_case")]
pub async fn reattach_discussion(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
    request_id: String,
    expected_anchor_version: i64,
    relative_path: String,
    expected_revision: String,
    selection: DocumentSelection,
) -> Result<DiscussionAnchor, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.reattach_discussion(
            &conversation_id,
            &request_id,
            ReattachmentRequest {
                expected_anchor_version,
                relative_path: &relative_path,
                expected_revision: &expected_revision,
                selection: Utf16Range::new(selection.start_utf16, selection.end_utf16),
                kind: AnchorKind::from(selection.kind),
            },
        )
    })
    .await
}

/// Acknowledges the messages up to `observed_message_version` as read; a newer reply stays unread.
#[tauri::command(rename_all = "snake_case")]
pub async fn mark_conversation_read(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
    observed_message_version: i64,
) -> Result<Conversation, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.mark_conversation_read(&conversation_id, observed_message_version)
    })
    .await
}

/// Renames a discussion when it still has the title the caller observed.
#[tauri::command(rename_all = "snake_case")]
pub async fn rename_conversation(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
    expected_title: String,
    title: String,
) -> Result<Conversation, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.rename_conversation(&conversation_id, &expected_title, &title)
    })
    .await
}

/// Resolves or reopens a discussion when both observed versions are still current.
#[tauri::command(rename_all = "snake_case")]
pub async fn set_conversation_resolved(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
    message_version: i64,
    resolution_version: i64,
    resolved: bool,
) -> Result<Conversation, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.set_conversation_resolved(
            &conversation_id,
            message_version,
            resolution_version,
            resolved,
        )
    })
    .await
}

/// Resolves the observed set of discussions of one scope (or `All`) together; the core refuses
/// all of them when any changed.
#[tauri::command(rename_all = "snake_case")]
pub async fn resolve_discussions(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    scope: Option<DiscussionScope>,
    targets: Vec<ResolutionTarget>,
) -> Result<Vec<Conversation>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.resolve_discussions(&specification_id, scope, &targets)
    })
    .await
}

/// Corrects the observed version of the person's own message; the core refuses a message an agent
/// already received.
#[tauri::command(rename_all = "snake_case")]
pub async fn correct_message(
    launched: State<'_, LaunchedWorkbench>,
    message_id: String,
    expected_version: i64,
    body: String,
) -> Result<Message, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.correct_message(&message_id, expected_version, &body)
    })
    .await
}

/// The complete posted discussion as Markdown, for an explicit copy.
#[tauri::command(rename_all = "snake_case")]
pub async fn export_discussion(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
) -> Result<String, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.export_discussion(&conversation_id)
    })
    .await
}

/// What deleting a discussion removes and what stays, with the token `delete_discussion` needs.
#[tauri::command(rename_all = "snake_case")]
pub async fn preview_discussion_deletion(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
) -> Result<DiscussionDeletionPreview, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.preview_discussion_deletion(&conversation_id)
    })
    .await
}

/// Deletes exactly the previewed discussion; the core refuses a changed one and keeps source and
/// immutable run, proposal and source history.
#[tauri::command(rename_all = "snake_case")]
pub async fn delete_discussion(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
    expected_revision_token: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.delete_discussion(&conversation_id, &expected_revision_token)
    })
    .await
}

/// Opens the discussion in its own window, or brings its window forward when it is open. The
/// core confirms that the discussion exists (a deleted one is refused) and names it; the window
/// then follows the discussion itself, through the same commands and change feed as the pane.
#[tauri::command(rename_all = "snake_case")]
pub async fn open_discussion_window<R: Runtime>(
    app: AppHandle<R>,
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let snapshot = submit(Lane::Interactive, move |_| {
        workbench.conversation_snapshot(&conversation_id)
    })
    .await?;
    let conversation = snapshot.conversation;
    app_windows::open_discussion(&app, &conversation.id, &conversation.title).map_err(|error| {
        failure(WorkbenchError::Unavailable(format!(
            "The discussion window could not be opened: {error}"
        )))
    })
}

#[cfg(test)]
mod tests {
    use peer_spec_core::anchors::AnchorKind;
    use peer_spec_core::conversations::{
        DiscussionCursor, DiscussionFilter, DiscussionScope, DiscussionSort, ResolutionTarget,
    };
    use serde_json::json;

    /// The interface sends these arguments as JSON in the core's wire format (D28): a unit variant
    /// as its name, a cursor as the opaque string the core returned, a target with every field.
    #[test]
    fn arguments_use_the_core_wire_format() {
        assert_eq!(
            serde_json::from_value::<DiscussionScope>(json!("Inline")).unwrap(),
            DiscussionScope::Inline
        );
        // The listing and Resolve all also take both scopes together.
        assert_eq!(
            serde_json::from_value::<Option<DiscussionScope>>(json!(null)).unwrap(),
            None
        );
        assert_eq!(
            serde_json::from_value::<Option<DiscussionScope>>(json!("Inline")).unwrap(),
            Some(DiscussionScope::Inline)
        );
        assert!(serde_json::from_value::<Option<DiscussionScope>>(json!("All")).is_err());
        assert_eq!(
            serde_json::from_value::<DiscussionFilter>(json!("Unattached")).unwrap(),
            DiscussionFilter::Unattached
        );
        assert_eq!(
            serde_json::from_value::<DiscussionSort>(json!("LatestActivity")).unwrap(),
            DiscussionSort::LatestActivity
        );
        assert_eq!(
            serde_json::from_value::<AnchorKind>(json!("WholeDiagram")).unwrap(),
            AnchorKind::WholeDiagram
        );
        let cursor: DiscussionCursor = serde_json::from_value(json!("d1.a.4.2")).unwrap();
        assert_eq!(cursor.as_str(), "d1.a.4.2");
        let target: ResolutionTarget = serde_json::from_value(json!({
            "conversation_id": "c", "message_version": 3, "resolution_version": 1
        }))
        .unwrap();
        assert_eq!(target.message_version, 3);
        // A misspelled filter is an error, not a silent default.
        assert!(serde_json::from_value::<DiscussionFilter>(json!("open")).is_err());
    }
}
