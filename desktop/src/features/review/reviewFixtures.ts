import type {
  DiscussionPage,
  DocumentEntry,
  ProposalFile,
  ProposalPresentation,
  ProposalRow,
} from "../../generated/bindings";
import type { ReviewApi } from "./reviewStore";

/** The revert half of a test fake's review API, for tests that never revert. */
export const noRevert: Pick<ReviewApi, "revertibility" | "revert"> = {
  revertibility: () => Promise.resolve("NotApplied"),
  revert: () => Promise.reject(new Error("Revert is not used by this test.")),
};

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
        kind: "Modified" as const,
        renamed_from: null,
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
      shows_card: files[0] !== undefined,
      starts_collapsed: false,
      offers_inline_decisions: true,
      has_following_person_message: false,
    },
    may_contain_rejected: null,
    overview:
      files[0] === undefined
        ? null
        : {
            files: files.map((file, index) => ({
              relative_path: file.path,
              file_index: index,
              kind: "Modified" as const,
              added: 1,
              removed: 1,
            })),
            added: files.length,
            removed: files.length,
          },
    held: null,
    may_decide: true,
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

/** An added, deleted or renamed file as the core sends it: one whole-file block, no diff rows. */
export function wholeFile(
  kind: "Added" | "Deleted",
  path: string,
  options: { renamedFrom?: string; text?: string; blockId?: string } = {},
): ProposalFile {
  const text = options.text ?? "# Text\n";
  return {
    relative_path: path,
    kind,
    before_source: kind === "Deleted" ? text : null,
    after_source: kind === "Added" ? text : null,
    after_html: null,
    before_revision: kind === "Deleted" ? "r1" : null,
    after_revision: kind === "Added" ? "r2" : null,
    renamed_from: options.renamedFrom ?? null,
    blocks: [
      {
        id: options.blockId ?? `whole-${path}`,
        before_start: 0,
        before_end: kind === "Deleted" ? text.length : 0,
        after_source: kind === "Added" ? text : "",
        rows: [],
      },
    ],
  };
}

/** A pending suggestion whose files are the given ones; an added or deleted file has no passage to place. */
export function wholeFilePresentation(
  files: readonly ProposalFile[],
  id = "p1",
  conversationId = "c1",
): ProposalPresentation {
  const base = reviewPresentation(id, conversationId, []);
  return {
    ...base,
    detail: {
      ...base.detail,
      summary: { ...base.detail.summary, affected_paths: files.map((file) => file.relative_path) },
      files: [...files],
    },
    transcript: { ...base.transcript, shows_card: files[0] !== undefined },
    overview:
      files[0] === undefined
        ? null
        : {
            // As the core lists them: the old name of a rename is not a file of its own.
            files: files
              .map((file, index) => ({ file, index }))
              .filter(
                ({ file }) =>
                  !(
                    file.kind === "Deleted" &&
                    files.some((other) => other.renamed_from === file.relative_path)
                  ),
              )
              .map(({ file, index }) => ({
                relative_path: file.relative_path,
                file_index: index,
                kind:
                  file.kind === "Modified" || file.kind === "Deleted"
                    ? file.kind
                    : file.renamed_from === null
                      ? ("Added" as const)
                      : { Renamed: { from: file.renamed_from } },
                added: 0,
                removed: 0,
              })),
            added: 0,
            removed: 0,
          },
    files: files.map((file) => ({
      relative_path: file.relative_path,
      placement:
        file.kind === "Modified"
          ? { Placed: { document_revision: "r1", passages: [] } }
          : { Unplaced: { reason: "WholeFileChange" as const } },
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
      visibility: "Everyone",
      may_delete: true,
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
      starter: null,
      attention: "Review",
      group: "ReadyForReview",
    })),
  };
}
