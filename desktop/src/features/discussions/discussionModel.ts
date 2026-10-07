import type {
  Actor,
  DiscussionAnchor,
  DiscussionAttention,
  DiscussionFilter,
  DiscussionPreview,
  DiscussionScope,
  DiscussionSummary,
  SourceSpan,
  UnattachedReason,
} from "../../generated/bindings";
import type { IconName } from "../../components";
import { calendarDaysBetween, shortDate } from "../../components/localTime";

/**
 * Presentation of discussions (SPEC-008 T3.1). Ordering, filtering, unread state, paging, the
 * preview, the attention state and the location of an inline discussion in the current source are
 * the core's; this file only words what the core reported, formats times and maps a verified
 * location to the renderer's source spans.
 */

/**
 * The status filters of the list, in the native menu's order with Needs attention after All; Open
 * is the default.
 */
export const statusFilters: ReadonlyArray<{ value: DiscussionFilter; label: string }> = [
  { value: "All", label: "All" },
  { value: "NeedsAttention", label: "Needs attention" },
  { value: "Open", label: "Open" },
  { value: "Unread", label: "Unread" },
  { value: "Unattached", label: "Unattached" },
  { value: "Resolved", label: "Resolved" },
];

export const defaultStatusFilter: DiscussionFilter = "Open";

/** Where the core found an inline discussion’s passage in the current source of its file. */
export type Attachment =
  | {
      kind: "attached";
      path: string;
      revision: string;
      start: number;
      end: number;
      /** The 1-based lines the passage covers, as the core counted them. */
      firstLine: number;
      lastLine: number;
    }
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
    firstLine: attached.lines.first,
    lastLine: attached.lines.last,
  };
}

/** "Line 21" or "Lines 21–28". */
export function linesLabel(first: number, last: number): string {
  return first === last ? `Line ${String(first)}` : `Lines ${String(first)}–${String(last)}`;
}

/**
 * Where an inline discussion is, as its row says it: the file and lines the core located its
 * passage at ("requirements.md · Lines 21–28"), or only the file it was started in when the core
 * cannot locate it now (the row's problem says why). `null` for a specification-wide discussion,
 * and while the anchor is not read yet.
 */
export function rowLocation(scope: DiscussionScope, anchor: DiscussionAnchor | undefined): string | null {
  if (scope === "Global" || anchor === undefined) return null;
  const attachment = attachmentOf(anchor);
  return attachment.kind === "attached"
    ? `${attachment.path} · ${linesLabel(attachment.firstLine, attachment.lastLine)}`
    : anchor.original.relative_path;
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

/**
 * The visible second line of a posted row: what is not the usual state (resolved, a passage the
 * core cannot locate), where an inline discussion is (`location`, from {@link rowLocation}), then
 * the newest message. Open, attached and unread are left to the icon and the unread dot; the full
 * status stays available to assistive technology through `rowStatus`. The line is always present,
 * so every posted row has the same height.
 */
export function rowSecondLine(
  summary: DiscussionSummary,
  attachment: Attachment | undefined,
  location: string | null,
): string {
  const parts: string[] = [];
  if (summary.resolved) parts.push("Resolved");
  if (summary.scope === "Inline" && attachment !== undefined && attachment.kind !== "attached") {
    parts.push(attachment.kind === "unattached" ? "Unattached" : "Source unavailable");
  }
  if (location !== null) parts.push(location);
  parts.push(previewLine(summary.preview) ?? "No messages");
  return parts.join(" · ");
}

/**
 * The core's one-line preview of the newest message. An agent's message names the agent first
 * ("Codex: …"), because whether the agent or the person spoke last is what decides the next step;
 * the person's own message is shown as written.
 */
export function previewLine(preview: DiscussionPreview | null): string | null {
  if (preview === null) return null;
  return preview.author === "LocalHuman" ? preview.text : `${authorName(preview.author)}: ${preview.text}`;
}

/** How a row shows what its discussion needs from the person. */
export interface AttentionBadge {
  icon: IconName;
  /** The short visible text. */
  label: string;
  /** The tooltip and the spoken description. */
  description: string;
  tone: "accent" | "warning" | "error";
}

/** The badge of the core's attention state of a discussion. */
export function attentionBadge(attention: DiscussionAttention): AttentionBadge {
  switch (attention) {
    case "Question":
      return {
        icon: "question",
        label: "Question",
        description: "The agent is waiting for your answer",
        tone: "accent",
      };
    case "Review":
      return {
        icon: "review",
        label: "Review",
        description: "A suggestion is waiting for review",
        tone: "accent",
      };
    case "RunFailed":
      return { icon: "error", label: "Failed", description: "The agent’s last run failed", tone: "error" };
    case "QueuePaused":
      return {
        icon: "warning",
        label: "Paused",
        description: "The queue is paused on a request of this discussion",
        tone: "warning",
      };
  }
}

const minute = 60_000;

/** The full local date and time of a row's last activity, for its tooltip and spoken label. */
const activityFullTime = new Intl.DateTimeFormat(undefined, { dateStyle: "full", timeStyle: "short" });

/**
 * The compact time of a row's last activity relative to `now`: "now", "5m", "2h" (earlier today),
 * "Yesterday", then the local day and month ("3 Oct", with the year when it is not this year), and
 * the full local date and time for the tooltip and the spoken label. A time after `now` (clocks
 * of another device) reads "now". `null` when the core reported no time or one that cannot be read.
 */
export function activityTime(recordedAt: string | null, now: Date): { text: string; full: string } | null {
  if (recordedAt === null) return null;
  const instant = new Date(recordedAt);
  if (Number.isNaN(instant.getTime())) return null;
  const full = activityFullTime.format(instant);
  const elapsed = now.getTime() - instant.getTime();
  const days = calendarDaysBetween(instant.getTime(), now.getTime());
  let text: string;
  if (elapsed < minute) text = "now";
  else if (elapsed < 60 * minute) text = `${String(Math.floor(elapsed / minute))}m`;
  else if (days === 0) text = `${String(Math.floor(elapsed / (60 * minute)))}h`;
  else if (days === 1) text = "Yesterday";
  else text = shortDate(instant, now);
  return { text, full };
}

/** What an empty list says, for the filter that left it empty. */
export function emptyListText(filter: DiscussionFilter): string {
  switch (filter) {
    case "All":
      return "No discussions yet";
    case "NeedsAttention":
      return "Nothing needs your attention";
    case "Open":
      return "No open discussions";
    case "Unread":
      return "No unread discussions";
    case "Unattached":
      return "No unattached discussions";
    case "Resolved":
      return "No resolved discussions";
  }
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
