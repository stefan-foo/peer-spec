import type { IconName } from "../../components";
import type { DiscussionGroup, DiscussionInboxRow, DiscussionSummary } from "../../generated/bindings";
import {
  type AttentionBadge,
  activityTime,
  attentionBadge,
  displayTitle,
  rowIcon,
} from "../discussions/discussionModel";

/**
 * Presentation of Home (SPEC-014 D6, option C, without the start composer): the short "Waiting
 * for you" strip and the sidebar's count. Which discussions wait, their groups, the count and the
 * order are the core's (`discussion_inbox`); this file only words and cuts them for the page.
 */

/** The sidebar badge's text: the count, or "99+" beyond what a badge has room for. */
export function countLabel(count: number): string {
  return count > 99 ? "99+" : String(count);
}

/** Rows the strip shows before "Show all". */
export const waitingCollapsedCount = 5;

/** The inbox groups the strip lists: what waits for the person, then unread discussions. */
const stripGroups: ReadonlySet<DiscussionGroup> = new Set(["NeedsInput", "ReadyForReview", "Unread"]);

/** The rows of an inbox page that the strip lists, in the core's order (group, then activity). */
export function stripRows(items: ReadonlyArray<DiscussionInboxRow>): DiscussionInboxRow[] {
  return items.filter(({ discussion }) => discussion.group !== null && stripGroups.has(discussion.group));
}

/** What the strip draws: the rows and which of its two controls are offered. */
export interface WaitingStrip {
  rows: DiscussionInboxRow[];
  /** Every row that was read, which "Show all" names. */
  total: number;
  /** "Show all N": more discussions wait than the collapsed strip shows. */
  showAll: boolean;
  /** "Show fewer": the strip is expanded beyond its collapsed size. */
  showFewer: boolean;
}

/**
 * The strip for the rows {@link stripRows} kept: at most {@link waitingCollapsedCount} rows while
 * collapsed, all that were read when expanded. With nothing to list there is no strip at all
 * (`null`), so Home stays calm.
 */
export function waitingStrip(
  items: ReadonlyArray<DiscussionInboxRow>,
  expanded: boolean,
): WaitingStrip | null {
  if (items.length === 0) return null;
  const rows = expanded ? [...items] : items.slice(0, waitingCollapsedCount);
  return {
    rows,
    total: items.length,
    showAll: !expanded && items.length > rows.length,
    showFewer: expanded && rows.length > waitingCollapsedCount,
  };
}

/** One row of the strip as it is drawn and spoken. */
export interface WaitingRow {
  id: string;
  /** `null` for a project discussion, which belongs to no specification. */
  specificationId: string | null;
  scope: DiscussionSummary["scope"];
  icon: IconName;
  title: string;
  /** What the discussion needs, when the core says so; unread alone shows only the dot. */
  badge: AttentionBadge | null;
  unread: boolean;
  /** The specification's title, else its project's; `null` when the core names neither. */
  specificationTitle: string | null;
  /** Relative time of the last activity; `null` when the core reported none. */
  time: { text: string; full: string } | null;
  /** The row's spoken name. */
  spoken: string;
}

/** Words one waiting discussion for its row. */
export function waitingRow(item: DiscussionInboxRow, now: Date): WaitingRow {
  const { discussion } = item;
  const title = displayTitle(discussion.title);
  const badge = discussion.attention === null ? null : attentionBadge(discussion.attention);
  const time = activityTime(discussion.last_activity_at, now);
  const specificationTitle = item.specification_title ?? item.project_title;
  const status =
    badge?.description ??
    (discussion.group === "Working" ? "Working" : discussion.is_unread ? "Unread messages" : null);
  return {
    id: discussion.id,
    specificationId: discussion.specification_id,
    scope: discussion.scope,
    icon: rowIcon(discussion.scope, undefined),
    title,
    badge,
    unread: discussion.is_unread,
    specificationTitle,
    time,
    spoken: [title, specificationTitle, status, time?.full ?? null]
      .filter((part) => part !== null)
      .join(", "),
  };
}
