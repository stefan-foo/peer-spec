import type { IconName } from "../../components";
import type { DiscussionSummary } from "../../generated/bindings";
import type { WaitingDiscussion } from "../../ipc/discussions";
import {
  type AttentionBadge,
  activityTime,
  attentionBadge,
  displayTitle,
  rowIcon,
} from "../discussions/discussionModel";

/**
 * Presentation of Home (SPEC-014 D6, option C, without the start composer): the short "Waiting
 * for you" strip and the sidebar's count. Which discussions wait, and in what order, is the
 * core's inbox and durable bell; this file only words and cuts them for the page.
 */

/** The sidebar badge's text: the count, or "99+" beyond what a badge has room for. */
export function countLabel(count: number): string {
  return count > 99 ? "99+" : String(count);
}

/** Rows the strip shows before "Show all". */
export const waitingCollapsedCount = 5;

/** Rows the expanded strip asks the core for; a larger list belongs to the Discussions pane. */
export const waitingExpandedLimit = 200;

/** What the strip draws: the rows and which of its two controls are offered. */
export interface WaitingStrip {
  rows: WaitingDiscussion[];
  /** "Show all N": more discussions wait than the collapsed strip shows. */
  showAll: boolean;
  /** "Show fewer": the strip is expanded beyond its collapsed size. */
  showFewer: boolean;
}

/**
 * The strip for the core's waiting discussions in its order (attention first): at most
 * {@link waitingCollapsedCount} rows while collapsed, all that were read when expanded. With
 * nothing waiting there is no strip at all (`null`), so Home stays calm.
 */
export function waitingStrip(
  items: ReadonlyArray<WaitingDiscussion>,
  count: number,
  expanded: boolean,
): WaitingStrip | null {
  if (count === 0 || items.length === 0) return null;
  const rows = expanded ? [...items] : items.slice(0, waitingCollapsedCount);
  return {
    rows,
    showAll: !expanded && count > rows.length,
    showFewer: expanded && rows.length > waitingCollapsedCount,
  };
}

/** One row of the strip as it is drawn and spoken. */
export interface WaitingRow {
  id: string;
  specificationId: string;
  scope: DiscussionSummary["scope"];
  icon: IconName;
  title: string;
  /** What the discussion needs, when the core says so; unread alone shows only the dot. */
  badge: AttentionBadge | null;
  unread: boolean;
  specificationTitle: string;
  /** Relative time of the last activity; `null` when the core reported none. */
  time: { text: string; full: string } | null;
  /** The row's spoken name. */
  spoken: string;
}

/** Words one waiting discussion for its row. */
export function waitingRow(item: WaitingDiscussion, now: Date): WaitingRow {
  const { discussion } = item;
  const title = displayTitle(discussion.title);
  const badge = discussion.attention === null ? null : attentionBadge(discussion.attention);
  const time = activityTime(discussion.last_activity_at, now);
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
    specificationTitle: item.specification_title ?? item.project_title ?? "",
    time,
    spoken: [title, item.specification_title, status, time?.full].filter((part) => part !== null).join(", "),
  };
}
