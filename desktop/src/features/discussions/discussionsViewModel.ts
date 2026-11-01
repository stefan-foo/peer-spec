import type {
  DiscussionAnchor,
  DiscussionScope,
  DiscussionSummary,
  Draft,
  SideChatParent,
} from "../../generated/bindings";
import { attachmentOf } from "./discussionModel";

/**
 * Presentation of the Discussions panel's list (SPEC-015 REQ-089): the one list of every discussion
 * of the specification. Which discussions need the person, which are open and in what order is the
 * core's (`discussion_summaries` with its filters); this file only groups what the core returned,
 * removes a discussion the earlier group already holds, and keeps the rows of the chosen place.
 */

/** The groups of the list, in their order. */
export type DiscussionGroup = "needsYou" | "open" | "resolved";

export const groupHeadings: Readonly<Record<DiscussionGroup, string>> = {
  needsYou: "Needs you",
  open: "Open",
  resolved: "Resolved",
};

/**
 * A row of the list: an unposted discussion (a composer without a message yet), or a posted one.
 * `depth` is 1 for a side chat listed directly under its parent (SPEC-033 REQ-257.1), else 0.
 */
export type DiscussionEntry = (
  | { kind: "draft"; group: "open"; draft: Draft }
  | { kind: "posted"; group: DiscussionGroup; summary: DiscussionSummary }
) & { depth: 0 | 1 };

const draftPrefix = "draft:";

/** The list id of an entry; an unposted discussion's id is kept apart from posted ones. */
export function entryId(entry: DiscussionEntry): string {
  return entry.kind === "draft" ? `${draftPrefix}${entry.draft.id}` : entry.summary.id;
}

/** The unposted discussion a list id names, or `null` for a posted one. */
export function draftIdOf(id: string): string | null {
  return id.startsWith(draftPrefix) ? id.slice(draftPrefix.length) : null;
}

/** The list id of an unposted discussion. */
export function draftEntryId(draftId: string): string {
  return `${draftPrefix}${draftId}`;
}

/**
 * The rows of the list: "Needs you" (the core's `NeedsAttention` pages), then "Open" (unposted
 * discussions first, then the core's `Open` pages), then, when shown, "Resolved". A discussion is
 * listed once, in the first group that holds it; the groups keep the core's order. `resolved` is
 * `null` while Resolved is not shown.
 */
export function discussionEntries(
  needsYou: ReadonlyArray<DiscussionSummary>,
  open: ReadonlyArray<DiscussionSummary>,
  resolved: ReadonlyArray<DiscussionSummary> | null,
  drafts: ReadonlyArray<Draft>,
): DiscussionEntry[] {
  const listed = new Set<string>();
  const posted = (group: DiscussionGroup, summaries: ReadonlyArray<DiscussionSummary>): DiscussionEntry[] =>
    summaries.flatMap((summary) => {
      if (listed.has(summary.id)) return [];
      listed.add(summary.id);
      return [{ kind: "posted", group, summary, depth: 0 }];
    });
  return [
    ...posted("needsYou", needsYou),
    ...drafts
      .filter((draft) => draft.conversation_id === null)
      .map((draft): DiscussionEntry => ({ kind: "draft", group: "open", draft, depth: 0 })),
    ...posted("open", open),
    ...posted("resolved", resolved ?? []),
  ];
}

/** Where a side chat came from, if the entry is one. */
export function sideChatParentOf(entry: DiscussionEntry): SideChatParent | null {
  return entry.kind === "draft" ? entry.draft.side_chat_parent : entry.summary.side_chat_parent;
}

/**
 * The place a side chat row shows when it is not nested under its parent: "Side chat of ‹Parent
 * title›", or "Side chat · parent deleted" (REQ-257.2); `null` for any other entry.
 */
export function sideChatPlace(entry: DiscussionEntry): string | null {
  const parent = sideChatParentOf(entry);
  if (parent === null) return null;
  return parent.parent_title === null ? "Side chat · parent deleted" : `Side chat of ${parent.parent_title}`;
}

/**
 * Nests each side chat directly below its parent's row when both are in the same group and the
 * parent's row is listed (REQ-257.1); any other side chat stays where it is, as a normal row whose
 * place is {@link sideChatPlace}. `entries` are in the order to show; the side chats of one parent
 * follow it by last activity, newest first, which is the order of `byActivity` (the list as the
 * core ordered it). Document order nests the same way (REQ-257.3). Up and Down move through the
 * nested rows like any others, so nesting changes only the sequence and `depth`.
 */
export function nestSideChats(
  entries: ReadonlyArray<DiscussionEntry>,
  byActivity: ReadonlyArray<DiscussionEntry>,
): DiscussionEntry[] {
  const rank = new Map(byActivity.map((entry, index) => [entryId(entry), index]));
  const parentRows = new Map(
    entries.flatMap((entry) => (entry.kind === "posted" ? [[entry.summary.id, entry] as const] : [])),
  );
  const nestedUnder = (entry: DiscussionEntry): string | null => {
    const parent = sideChatParentOf(entry);
    if (parent === null || parent.parent_title === null) return null;
    const row = parentRows.get(parent.conversation_id);
    return row !== undefined && row.group === entry.group && row.depth === 0 ? parent.conversation_id : null;
  };
  const children = new Map<string, DiscussionEntry[]>();
  for (const entry of entries) {
    const under = nestedUnder(entry);
    if (under !== null) children.set(under, [...(children.get(under) ?? []), entry]);
  }
  const rankOf = (entry: DiscussionEntry): number => rank.get(entryId(entry)) ?? Number.MAX_SAFE_INTEGER;
  return entries.flatMap((entry) => {
    if (nestedUnder(entry) !== null) return [];
    const nested = [...(entry.kind === "posted" ? (children.get(entry.summary.id) ?? []) : [])]
      .sort((a, b) => rankOf(a) - rankOf(b))
      .map((child): DiscussionEntry => ({ ...child, depth: 1 }));
    return [entry, ...nested];
  });
}

/**
 * The rows of nested side chats as shown: a parent in `collapsed` hides the side chats nested under
 * it, unless one of them is `selectedId` (the selection is never hidden). Also returns how many side
 * chats are nested under each parent, shown or hidden, and the nested rows that end their parent's
 * branch. `entries` are {@link nestSideChats}'s.
 */
export function foldSideChats(
  entries: ReadonlyArray<DiscussionEntry>,
  collapsed: ReadonlySet<string>,
  selectedId: string | undefined,
): { entries: DiscussionEntry[]; sideChatCounts: Map<string, number>; lastSideChats: Set<string> } {
  const parentOf = new Map<string, string>();
  const sideChatCounts = new Map<string, number>();
  let parent: string | null = null;
  for (const entry of entries) {
    if (entry.depth === 0) parent = entryId(entry);
    else if (parent !== null) {
      parentOf.set(entryId(entry), parent);
      sideChatCounts.set(parent, (sideChatCounts.get(parent) ?? 0) + 1);
    }
  }
  const selectedParent = selectedId === undefined ? undefined : parentOf.get(selectedId);
  const shown = entries.filter((entry) => {
    const under = parentOf.get(entryId(entry));
    return under === undefined || !collapsed.has(under) || under === selectedParent;
  });
  const lastSideChats = new Set(
    shown.flatMap((entry, index) =>
      entry.depth === 1 && shown[index + 1]?.depth !== 1 ? [entryId(entry)] : [],
    ),
  );
  return { entries: shown, sideChatCounts, lastSideChats };
}

/** The heading above `entries[index]` when it starts a group, else `null`. */
export function groupHeadingAt(entries: ReadonlyArray<DiscussionEntry>, index: number): string | null {
  const entry = entries[index];
  if (entry === undefined) return null;
  return index === 0 || entries[index - 1]?.group !== entry.group ? groupHeadings[entry.group] : null;
}

/**
 * The panel toggle's count of the discussions that need the person: the loaded rows, with "+"
 * when the core has more pages; `null` (no pill) when none needs the person.
 */
export function needsYouCountLabel(count: number, hasMore: boolean): string | null {
  return countLabel(count, hasMore);
}

/** A count of loaded rows, with "+" when the core has more pages; `null` when there are none. */
export function countLabel(count: number, hasMore: boolean): string | null {
  if (count === 0) return null;
  return hasMore ? `${String(count)}+` : String(count);
}

/**
 * How many discussions the panel's title counts: the open ones, among them those that need the
 * person, each once (the `Open` pages do not exclude the `NeedsAttention` ones they overlap).
 */
export function openDiscussionCount(
  needsYou: ReadonlyArray<DiscussionSummary>,
  open: ReadonlyArray<DiscussionSummary>,
): number {
  return new Set([...needsYou, ...open].map((summary) => summary.id)).size;
}

/**
 * How the rows of each group are ordered: the core's order (newest activity first), or the order
 * of the passages in the specification.
 */
export type DiscussionOrder = "activity" | "document";

export const discussionOrderLabels: Readonly<Record<DiscussionOrder, string>> = {
  activity: "Last activity",
  document: "Document order",
};

/**
 * Where an entry sits in the specification: a specification-wide discussion spans all of it and
 * comes first; an inline one follows by its document, then by its located lines (one the core
 * cannot locate follows the located ones of the document it was started in; one whose anchor is not
 * read yet comes last).
 */
type DocumentPosition =
  | { kind: "specification" }
  | { kind: "passage"; path: string; located: { firstLine: number; start: number } | null }
  | { kind: "unknown" };

function documentPosition(entry: DiscussionEntry, anchor: DiscussionAnchor | undefined): DocumentPosition {
  const scope = entry.kind === "draft" ? entry.draft.scope : entry.summary.scope;
  if (scope === "Global") return { kind: "specification" };
  if (anchor === undefined) return { kind: "unknown" };
  const attachment = attachmentOf(anchor);
  return attachment.kind === "attached"
    ? {
        kind: "passage",
        path: attachment.path,
        located: { firstLine: attachment.firstLine, start: attachment.start },
      }
    : { kind: "passage", path: anchor.original.relative_path, located: null };
}

const positionKinds: Readonly<Record<DocumentPosition["kind"], number>> = {
  specification: 0,
  passage: 1,
  unknown: 2,
};

/**
 * The entries of each group in document order: specification-wide discussions first, then inline
 * ones by `documentPaths` (the specification's documents in their switcher order; a path not in it
 * follows them, by name), then by line. The groups stay in their order, and entries at the same
 * place keep their given order, so newest activity breaks ties.
 */
export function inDocumentOrder(
  entries: ReadonlyArray<DiscussionEntry>,
  anchorOf: (entry: DiscussionEntry) => DiscussionAnchor | undefined,
  documentPaths: ReadonlyArray<string>,
): DiscussionEntry[] {
  const groupRank: Readonly<Record<DiscussionGroup, number>> = { needsYou: 0, open: 1, resolved: 2 };
  const pathRank = new Map(documentPaths.map((path, index) => [path, index]));
  const keyed = entries.map((entry, index) => ({
    entry,
    index,
    position: documentPosition(entry, anchorOf(entry)),
  }));
  const compare = (a: DocumentPosition, b: DocumentPosition): number => {
    if (a.kind !== "passage" || b.kind !== "passage") return positionKinds[a.kind] - positionKinds[b.kind];
    if (a.path !== b.path) {
      const rankA = pathRank.get(a.path) ?? Number.POSITIVE_INFINITY;
      const rankB = pathRank.get(b.path) ?? Number.POSITIVE_INFINITY;
      if (rankA !== rankB) return rankA < rankB ? -1 : 1;
      return a.path < b.path ? -1 : 1;
    }
    if (a.located === null || b.located === null) {
      return Number(a.located === null) - Number(b.located === null);
    }
    return a.located.firstLine - b.located.firstLine || a.located.start - b.located.start;
  };
  return keyed
    .sort(
      (a, b) =>
        groupRank[a.entry.group] - groupRank[b.entry.group] ||
        compare(a.position, b.position) ||
        a.index - b.index,
    )
    .map(({ entry }) => entry);
}

/** Which discussions the list shows by where they are (REQ-089.1). */
export type PlaceFilter = "all" | "document" | "specification";

export const placeFilterLabels: Readonly<Record<PlaceFilter, string>> = {
  all: "All places",
  document: "This document",
  specification: "Whole specification",
};

/**
 * Whether a discussion of `scope` whose passage is in `path` (`null`: not known, or none) is
 * listed under `filter` while `shownPath` is the document shown: every discussion, the inline
 * discussions of the shown document, or the specification-wide ones.
 */
export function inPlace(
  filter: PlaceFilter,
  scope: DiscussionScope,
  path: string | null,
  shownPath: string | null,
): boolean {
  switch (filter) {
    case "all":
      return true;
    case "specification":
      return scope === "Global";
    case "document":
      return scope === "Inline" && path !== null && path === shownPath;
  }
}
