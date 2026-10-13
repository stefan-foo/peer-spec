import type { DiscussionScope, DiscussionSummary, Draft } from "../../generated/bindings";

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

/** A row of the list: an unposted discussion (a composer without a message yet), or a posted one. */
export type DiscussionEntry =
  | { kind: "draft"; group: "open"; draft: Draft }
  | { kind: "posted"; group: DiscussionGroup; summary: DiscussionSummary };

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
      return [{ kind: "posted", group, summary }];
    });
  return [
    ...posted("needsYou", needsYou),
    ...drafts
      .filter((draft) => draft.conversation_id === null)
      .map((draft): DiscussionEntry => ({ kind: "draft", group: "open", draft })),
    ...posted("open", open),
    ...posted("resolved", resolved ?? []),
  ];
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
