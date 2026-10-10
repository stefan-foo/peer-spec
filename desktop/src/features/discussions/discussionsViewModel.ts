import type { DiscussionSummary, Draft } from "../../generated/bindings";

/**
 * Presentation of a specification's two views (desktop/DESIGN.md, improvement 67): Document, the
 * reader at full width, and Discussions, the one list of every discussion of the specification
 * beside one thread. Which discussions need the person, which are open and in what order is the
 * core's (`discussion_summaries` with its filters); this file only groups what the core returned,
 * removes a discussion the earlier group already holds, and decides the layout for a width.
 */

/** The view of a specification that the content area shows. */
export type SpecificationView = "document" | "discussions";

/** The view each specification was left in; a specification not in the map shows Document. */
export type SpecificationViews = ReadonlyMap<string, SpecificationView>;

/** The view `specificationId` shows: the one it was left in, else Document. */
export function viewOf(views: SpecificationViews, specificationId: string | null): SpecificationView {
  return specificationId === null ? "document" : (views.get(specificationId) ?? "document");
}

/** `views` with `specificationId` showing `view`; the same map when nothing changes. */
export function withView(
  views: SpecificationViews,
  specificationId: string,
  view: SpecificationView,
): SpecificationViews {
  if (viewOf(views, specificationId) === view) return views;
  const next = new Map(views);
  next.set(specificationId, view);
  return next;
}

/** The other view: Ctrl+Shift+D and the Discussions tab switch between the two. */
export function toggledView(view: SpecificationView): SpecificationView {
  return view === "document" ? "discussions" : "document";
}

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
 * The entry the view selects when it has no selection: the first row (the first that needs the
 * person, else the newest open one), so the thread column is never empty while there are rows.
 */
export function firstEntryId(entries: ReadonlyArray<DiscussionEntry>): string | null {
  const first = entries[0];
  return first === undefined ? null : entryId(first);
}

/**
 * The Discussions tab's count of the discussions that need the person: the loaded rows, with "+"
 * when the core has more pages; `null` (no pill) when none needs the person.
 */
export function needsYouCountLabel(count: number, hasMore: boolean): string | null {
  if (count === 0) return null;
  return hasMore ? `${String(count)}+` : String(count);
}

/** Below this content width the view is one column: the list, or the thread with a Back control. */
export const singleColumnBelow = 760;
/** Content at least this wide gives the list its wider default. */
const wideContent = 1100;

/** How the Discussions view lays out its list and thread in `contentWidth` pixels. */
export type DiscussionsLayout = { kind: "split"; listWidth: number } | { kind: "single" };

/** The layout for a content area `contentWidth` wide (the sidebar never gives way to it). */
export function discussionsLayout(contentWidth: number): DiscussionsLayout {
  if (contentWidth < singleColumnBelow) return { kind: "single" };
  return { kind: "split", listWidth: contentWidth >= wideContent ? 340 : 300 };
}
