import type {
  Actor,
  DiscussionAnchor,
  DiscussionFilter,
  DiscussionScope,
  DiscussionSummary,
  SourceSpan,
  UnattachedReason,
} from "../../generated/bindings";
import type { IconName } from "../../components";

/**
 * Presentation of discussions (SPEC-008 T3.1). Ordering, filtering, unread state, paging and the
 * location of an inline discussion in the current source are the core's; this file only words
 * what the core reported and maps a verified location to the renderer's source spans.
 */

/** The status filters of the list, in the native menu's order; Open is the default. */
export const statusFilters: ReadonlyArray<{ value: DiscussionFilter; label: string }> = [
  { value: "All", label: "All" },
  { value: "Open", label: "Open" },
  { value: "Unread", label: "Unread" },
  { value: "Unattached", label: "Unattached" },
  { value: "Resolved", label: "Resolved" },
];

export const defaultStatusFilter: DiscussionFilter = "Open";

/** The scopes of the list, Global first. */
export const scopes: ReadonlyArray<{ value: DiscussionScope; label: string }> = [
  { value: "Global", label: "Global" },
  { value: "Inline", label: "Inline" },
];

/** Where the core found an inline discussion’s passage in the current source of its file. */
export type Attachment =
  | { kind: "attached"; path: string; revision: string; start: number; end: number }
  | { kind: "unattached"; reason: string }
  | { kind: "unavailable"; message: string };

/** The core's reasons a passage is not attached, as the native app words them. */
export function unattachedReasonText(reason: UnattachedReason): string {
  if (typeof reason === "object") {
    return `the discussed text now appears ${String(reason.DuplicateMatch.occurrences)} times`;
  }
  switch (reason) {
    case "UnverifiedFileIdentity":
      return "the file’s identity could not be verified";
    case "DifferentFileIdentity":
      return "the file is not the one that was discussed";
    case "InvalidCurrentSource":
      return "the current source could not be read as valid text";
    case "OriginalRangeInvalid":
      return "the original range is not valid in the saved source";
    case "RemovedContent":
      return "the discussed text was removed";
    case "ContextMismatch":
      return "the surrounding text changed";
    case "RelocationLimit":
      return "the passage could not be relocated within the search limit";
  }
}

/** What the core's current attachment of `anchor` says, without judging it again. */
export function attachmentOf(anchor: DiscussionAnchor): Attachment {
  const current = anchor.current;
  if ("SourceUnavailable" in current) {
    return { kind: "unavailable", message: current.SourceUnavailable };
  }
  const resolution = current.Located;
  if ("Unattached" in resolution) {
    return { kind: "unattached", reason: unattachedReasonText(resolution.Unattached) };
  }
  const attached = resolution.Attached;
  return {
    kind: "attached",
    path: attached.relative_path,
    revision: attached.revision,
    start: attached.range.start,
    end: attached.range.end,
  };
}

/** A discussion’s title as listed; an untitled one says so. */
export function displayTitle(title: string): string {
  return title.trim() === "" ? "Untitled discussion" : title;
}

/** The icon of a list row: its scope, or the problem with an inline discussion’s passage. */
export function rowIcon(scope: DiscussionScope, attachment: Attachment | undefined): IconName {
  if (scope === "Global") return "discussions";
  switch (attachment?.kind) {
    case "unattached":
      return "unattached";
    case "unavailable":
      return "warning";
    default:
      return "inlineDiscussion";
  }
}

/** The second line of a row: `Open · Unread · Attached`, joined as the native list joins them. */
export function rowStatus(summary: DiscussionSummary, attachment: Attachment | undefined): string {
  const parts = [summary.resolved ? "Resolved" : "Open"];
  if (summary.is_unread) parts.push("Unread");
  if (summary.scope === "Inline" && attachment !== undefined) {
    parts.push(
      attachment.kind === "attached"
        ? "Attached"
        : attachment.kind === "unattached"
          ? "Unattached"
          : "Source unavailable",
    );
  }
  return parts.join(" · ");
}

/** The name of a message's author: the person, or the provider ("Codex"). */
export function authorName(author: Actor): string {
  if (author === "LocalHuman") return "You";
  const { provider } = author.Provider;
  return provider.charAt(0).toUpperCase() + provider.slice(1);
}

/** What a marker needs to find its source span: the shown document and its source map. */
export interface MarkerDocument {
  relativePath: string;
  revision: string;
  spans: ReadonlyArray<Pick<SourceSpan, "start_utf8" | "end_utf8">>;
}

/**
 * The renderer's discussion markers for the shown document: each inline discussion whose
 * current, core-verified attachment lies in this exact revision of this file, mapped to the first
 * source span its range touches. An unattached or stale discussion has no marker.
 */
export function discussionMarkers(
  anchors: Iterable<readonly [string, DiscussionAnchor]>,
  document: MarkerDocument,
): Record<string, number> {
  const markers: Record<string, number> = {};
  for (const [id, anchor] of anchors) {
    const attachment = attachmentOf(anchor);
    if (
      attachment.kind !== "attached" ||
      attachment.path !== document.relativePath ||
      attachment.revision !== document.revision ||
      attachment.start >= attachment.end
    ) {
      continue;
    }
    const index = document.spans.findIndex(
      (span) => span.start_utf8 < attachment.end && attachment.start < span.end_utf8,
    );
    if (index >= 0) markers[id] = index;
  }
  return markers;
}
