import type {
  Conversation,
  BellPage,
  ReadTarget,
  ConversationSnapshot,
  DiscussionAnchor,
  DiscussionDeletionPreview,
  DiscussionFilter,
  DiscussionInboxFilter,
  DiscussionInboxPage,
  DiscussionScope,
  DiscussionPage,
  DiscussionSort,
  DocumentSelection,
  Message,
  SpecificationDiscussionAnchor,
  SpecificationMarks,
  MessagePage,
  RenderedSelection,
  ResolutionTarget,
} from "../generated/bindings";
import { call } from "./host";

/** Inbox rows and open-group counts. Return the cursor unchanged with the same filter/project. */
export function discussionInbox(
  projectId: string | null = null,
  filter: DiscussionInboxFilter = "Open",
  cursor: string | null = null,
): Promise<DiscussionInboxPage> {
  return call("discussion_inbox", { project_id: projectId, filter, cursor });
}

/**
 * `discussion_summaries`: one page of the posted discussions of a specification in one scope, or
 * in both together (`null`), filtered and ordered by the core. Continue with the page's
 * `next_cursor` and the same sort.
 */
export function discussionSummaries(
  specificationId: string,
  scope: DiscussionScope | null,
  filter: DiscussionFilter,
  sort: DiscussionSort,
  cursor: string | null,
): Promise<DiscussionPage> {
  return call("discussion_summaries", { specification_id: specificationId, scope, filter, sort, cursor });
}

/** Durable attention and unread replies in the core's order; reading acknowledges nothing. */
export function bell(limit: number): Promise<BellPage> {
  return call("bell", { limit });
}

/**
 * `specification_marks`: the specifications (of one project, or all) that need the person, have
 * changes to review or have the agent working, with the core's counts and priority. A
 * specification without a mark is absent.
 */
export function specificationMarks(projectId: string | null): Promise<SpecificationMarks[]> {
  return call("specification_marks", { project_id: projectId });
}

/** Acknowledge only the displayed message versions, atomically across discussions. */
export function markDiscussionsRead(targets: ReadTarget[]): Promise<void> {
  return call("mark_discussions_read", { targets });
}

/** `conversation_snapshot`: a discussion with the message a person may still correct. */
export function conversationSnapshot(conversationId: string): Promise<ConversationSnapshot> {
  return call("conversation_snapshot", { conversation_id: conversationId });
}

/** `message_page`: one transcript page after the message with ordinal `after` (0 for the first page). */
export function messagePage(conversationId: string, after: number): Promise<MessagePage> {
  return call("message_page", { conversation_id: conversationId, after });
}

/** `read_conversation_anchor`: an inline discussion's original evidence and current location; `null` when global. */
export function readConversationAnchor(conversationId: string): Promise<DiscussionAnchor | null> {
  return call("read_conversation_anchor", { conversation_id: conversationId });
}

/**
 * `discussion_anchors`: every posted inline discussion of a specification, oldest first, with its
 * anchor or why that anchor could not be read, in one core read.
 */
export function discussionAnchors(specificationId: string): Promise<SpecificationDiscussionAnchor[]> {
  return call("discussion_anchors", { specification_id: specificationId });
}

/** `resolve_rendered_selection`: the renderer's selection endpoints as exact source coordinates. */
export function resolveRenderedSelection(
  specificationId: string,
  relativePath: string,
  expectedRevision: string,
  selection: RenderedSelection,
): Promise<DocumentSelection> {
  return call("resolve_rendered_selection", {
    specification_id: specificationId,
    relative_path: relativePath,
    expected_revision: expectedRevision,
    selection,
  });
}

/** `reattach_discussion`: attaches an inline discussion to a newly selected passage. */
export function reattachDiscussion(
  conversationId: string,
  requestId: string,
  expectedAnchorVersion: number,
  relativePath: string,
  expectedRevision: string,
  selection: DocumentSelection,
): Promise<DiscussionAnchor> {
  return call("reattach_discussion", {
    conversation_id: conversationId,
    request_id: requestId,
    expected_anchor_version: expectedAnchorVersion,
    relative_path: relativePath,
    expected_revision: expectedRevision,
    selection,
  });
}

/** `mark_conversation_read`: acknowledges the messages up to the observed version. */
export function markConversationRead(
  conversationId: string,
  observedMessageVersion: number,
): Promise<Conversation> {
  return call("mark_conversation_read", {
    conversation_id: conversationId,
    observed_message_version: observedMessageVersion,
  });
}

/** `rename_conversation`: renames a discussion that still has the title the caller observed. */
export function renameConversation(
  conversationId: string,
  expectedTitle: string,
  title: string,
): Promise<Conversation> {
  return call("rename_conversation", {
    conversation_id: conversationId,
    expected_title: expectedTitle,
    title,
  });
}

/** `set_conversation_resolved`: resolves or reopens a discussion at its observed versions. */
export function setConversationResolved(
  conversation: Pick<Conversation, "id" | "message_version" | "resolution_version">,
  resolved: boolean,
): Promise<Conversation> {
  return call("set_conversation_resolved", {
    conversation_id: conversation.id,
    message_version: conversation.message_version,
    resolution_version: conversation.resolution_version,
    resolved,
  });
}

/** `resolve_discussions`: resolves the observed discussions of one scope (`null` for both) together, or none. */
export function resolveDiscussions(
  specificationId: string,
  scope: DiscussionScope | null,
  targets: ResolutionTarget[],
): Promise<Conversation[]> {
  return call("resolve_discussions", { specification_id: specificationId, scope, targets });
}

/** `correct_message`: corrects the observed version of the person's own message. */
export function correctMessage(messageId: string, expectedVersion: number, body: string): Promise<Message> {
  return call("correct_message", { message_id: messageId, expected_version: expectedVersion, body });
}

/** `export_discussion`: the complete posted discussion as Markdown. */
export function exportDiscussion(conversationId: string): Promise<string> {
  return call("export_discussion", { conversation_id: conversationId });
}

/** `preview_discussion_deletion`: what deleting removes and what stays, with the token to delete. */
export function previewDiscussionDeletion(conversationId: string): Promise<DiscussionDeletionPreview> {
  return call("preview_discussion_deletion", { conversation_id: conversationId });
}

/** `delete_discussion`: deletes exactly the previewed discussion. */
export function deleteDiscussion(conversationId: string, expectedRevisionToken: string): Promise<void> {
  return call("delete_discussion", {
    conversation_id: conversationId,
    expected_revision_token: expectedRevisionToken,
  });
}

/**
 * `open_discussion_window`: shows the discussion in its own window, or brings its window forward
 * when it is open. The core refuses a discussion that does not exist or was deleted.
 */
export function openDiscussionWindow(conversationId: string): Promise<void> {
  return call("open_discussion_window", { conversation_id: conversationId });
}
