import type {
  DiscussionPage,
  DocumentEntry,
  ProposalPresentation,
  ProposalRow,
} from "../../generated/bindings";

/** Core-shaped evidence for review UI tests; no provider, placement or decisions are simulated in production. */
export const reviewDocuments: DocumentEntry[] = [
  { relative_path: "requirements.md", title: "Requirements", kind: "Markdown", size: 100 },
  { relative_path: "design.md", title: "Design", kind: "Markdown", size: 100 },
];

export function reviewPresentation(
  id = "p1",
  conversationId = "c1",
  files: readonly { path: string; spans: readonly number[]; revision?: string }[] = [
    { path: "requirements.md", spans: [2] },
  ],
): ProposalPresentation {
  return {
    detail: {
      summary: {
        proposal_id: id,
        conversation_id: conversationId,
        specification_id: "spec",
        ordinal: 1,
        predecessor_id: null,
        run_id: `run-${id}`,
        rationale: "Clarify scope",
        group_digest: `group-${id}`,
        base_revision: `base-${id}`,
        affected_paths: files.map((file) => file.path),
        status: "Pending",
        operation_status: null,
        diagnostic: null,
        after_message_id: "message",
      },
      files: files.map((file) => ({
        relative_path: file.path,
        before_source: "Old",
        after_source: "New",
        after_html: "<p>New</p>",
        before_revision: file.revision ?? "r1",
        after_revision: "r2",
        blocks: file.spans.map((span) => ({
          id: `block-${String(span)}`,
          before_start: span,
          before_end: span + 1,
          after_source: "New",
          rows: [],
        })),
      })),
      current_files: [],
      acceptance_digest: `acceptance-${id}`,
      changed_paths: [],
      acceptance_diagnostic: null,
      accepted_block_count: 0,
    },
    decisions: {
      accept_all: "Available",
      accept_block: "Available",
      reject: "Available",
      refresh: "Available",
    },
    transcript: {
      after_message_id: "message",
      starts_collapsed: false,
      offers_inline_decisions: true,
      has_following_person_message: false,
    },
    files: files.map((file) => ({
      relative_path: file.path,
      placement: {
        Placed: {
          document_revision: file.revision ?? "r1",
          passages: file.spans.map((span) => ({
            block_id: `block-${String(span)}`,
            span_index: span,
            markup: `<div class="peer-spec-proposal-diff">Change ${String(span)}</div>`,
          })),
        },
      },
    })),
  };
}

export function reviewRow(presentation: ProposalPresentation): ProposalRow {
  return {
    ...presentation.detail.summary,
    placement_message_id: "message",
    is_outstanding: presentation.detail.summary.status === "Pending",
  };
}

export function reviewDiscussionPage(ids = ["c1"]): DiscussionPage {
  return {
    has_more: false,
    next_cursor: null,
    items: ids.map((id, index) => ({
      id,
      specification_id: "spec",
      project_id: null,
      scope: "Global",
      title: id,
      ordinal: index + 1,
      message_version: 1,
      resolution_version: 1,
      read_message_version: 0,
      resolved: false,
      latest_message_ordinal: 1,
      is_unread: true,
      has_unread_agent_reply: false,
      last_activity_at: null,
      preview: null,
      attention: "Review",
      group: "ReadyForReview",
    })),
  };
}
