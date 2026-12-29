import type {
  Actor,
  DiscussionAnchor,
  DiscussionAttention,
  DiscussionGroup,
  DiscussionPreview,
  DiscussionScope,
  DiscussionSummary,
  Message,
  PersonRef,
  ShownDesignRequest,
  UnattachedReason,
} from "../../generated/bindings";
import type { IconName } from "../../components";
import { calendarDaysBetween, shortDate } from "../../components/localTime";

/**
 * Presentation of discussions (SPEC-008 T3.1). Ordering, filtering, unread state, paging, the
 * preview, the attention state and the location of an inline discussion in the current source are
 * the core's; this file only words what the core reported and formats times. The reader maps a
 * verified location to the renderer's source spans (`reader/anchoredSpans`).
 */

/**
 * The latest own-agent answer's first suggested reply, or none once anyone writes again. What the
 * second agent wrote or was asked leaves the offer as it is.
 */
export function suggestedPromptFor(messages: readonly Message[]): string | null {
  const latest = messages.filter((message) => !message.second_agent).at(-1);
  if (latest === undefined || latest.author === "LocalHuman" || !latest.person.is_self) return null;
  return latest.suggested_replies[0] ?? null;
}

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
export function rowLocation(
  anchor: DiscussionAnchor | undefined,
  attachment: Attachment | undefined,
): string | null {
  if (anchor === undefined || attachment === undefined) return null;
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
  const parts = [summary.resolved ? "Archived" : "Open"];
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
 * The file an inline discussion's passage is in: where the core locates it now, else the file it
 * was started in. `null` without an anchor (a specification-wide discussion, or one still read).
 */
export function placePath(anchor: DiscussionAnchor | undefined): string | null {
  if (anchor === undefined) return null;
  const attachment = attachmentOf(anchor);
  return attachment.kind === "attached" ? attachment.path : anchor.original.relative_path;
}

/**
 * Where a row's discussion is, at the row's right (SPEC-015 REQ-089.2): "Whole spec" for a
 * specification-wide discussion, else the file its passage is in (`placePath`); `null` while an
 * inline discussion's anchor is read.
 */
export function rowPlace(scope: DiscussionScope, anchor: DiscussionAnchor | undefined): string | null {
  return scope === "Global" ? "Whole spec" : placePath(anchor);
}

/**
 * The core's one-line preview of the newest message. An agent's message names the agent first
 * ("Codex: …"), because whether the agent or the person spoke last is what decides the next step;
 * the person's own message is shown as written.
 */
export function previewLine(preview: DiscussionPreview | null): string | null {
  if (preview === null) return null;
  return isOwnMessage(preview.author, preview.person)
    ? preview.text
    : `${authorLabel(preview.author, preview.person, preview.second_agent)}: ${preview.text}`;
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

/**
 * The core's sole needs-you group; review has its own group and count (REQ-091.1).
 */
export function waitsForPerson(group: DiscussionGroup | null): boolean {
  return group === "NeedsInput";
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
    case "AgentRequest":
      return {
        icon: "agent",
        label: "Agent request",
        description: "Another person asked your agent and is waiting for your approval",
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

/** Whether the message was written by the person using this app (a person or their own agent). */
export function isOwnMessage(author: Actor, person: PersonRef): boolean {
  return author === "LocalHuman" && person.is_self;
}

/** What the interface calls an agent: "Agent", whatever the provider (SPEC-015 D8). */
export const agentLabel = "Agent";

/** What the interface calls a discussion's second agent where its model is not named. */
export const secondAgentLabel = "Second agent";

/** The app itself as an author: messages the removed look-again pass stored (SPEC-024 REQ-185.6). */
export const peerSpecLabel = "PeerSpec";

/** Another person's agent as every view names it: "‹Name›'s agent". */
export function personAgentLabel(owner: Pick<PersonRef, "label">): string {
  return `${owner.label}'s agent`;
}

/**
 * Who a message is from, as the transcript names it (SPEC-018 REQ-113.3, with SPEC-015 D8): the
 * person's own message is "You"; another person's is their name; an agent of this person is "Agent";
 * another person's agent is "‹Name›'s agent"; a message of a discussion's second agent
 * (`bySecondAgent`) is "Second agent"; the app's own messages are "PeerSpec", never a person or an
 * agent. The provider is named only in Settings.
 */
export function authorLabel(author: Actor, person: PersonRef, bySecondAgent = false): string {
  if (author === "LocalHuman") return person.is_self ? "You" : person.label;
  if (author === "PeerSpec") return peerSpecLabel;
  if (bySecondAgent) return secondAgentLabel;
  return person.is_self ? agentLabel : personAgentLabel(person);
}

/** Saved attribution keeps a discussion's participants visible after live sharing ends. */
export function hasOtherParticipants(messages: ReadonlyArray<{ person: PersonRef }>): boolean {
  return messages.some(({ person }) => !person.is_self);
}

/**
 * The distinct people of a loaded transcript in order of first appearance (REQ-113.5): a person and
 * their agent count once.
 */
export function transcriptParticipants(messages: ReadonlyArray<{ person: PersonRef }>): PersonRef[] {
  const seen = new Set<string>();
  const participants: PersonRef[] = [];
  for (const { person } of messages) {
    if (seen.has(person.id)) continue;
    seen.add(person.id);
    participants.push(person);
  }
  return participants;
}

/** The words of the lock on a discussion only you can see (SPEC-018 REQ-116.2), its tooltip and spoken name. */
export const onlyYouCanSee = "Only you can see this discussion";

/** What the first place of a design request is where it has no element, as its quote line words it. */
export type DesignPlaceKind = "Area" | "Whole design";

/** The quote line of a design discussion on an area or the whole design, as the selection dialog words it. */
export function designPlaceQuote(kind: DesignPlaceKind, path: string): string {
  return `${kind} · ${path.split("/").at(-1) ?? path}`;
}

/** The kind of a request's first place; `null` for an element (its start tag is the quote). */
export function designPlaceKind(shown: ShownDesignRequest | null): DesignPlaceKind | null {
  const target = shown?.places.find((place) => place.number === 1)?.target;
  if (target === undefined) return null;
  if (target === "Screen") return "Whole design";
  return "Area" in target ? "Area" : null;
}
