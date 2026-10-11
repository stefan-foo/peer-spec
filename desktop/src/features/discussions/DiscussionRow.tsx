import { memo } from "react";

import { Icon } from "../../components";
import type { DiscussionAnchor, DiscussionSummary } from "../../generated/bindings";
import { QueueBadge } from "../editing/QueueBadge";
import {
  activityTime,
  attachmentOf,
  attentionBadge,
  displayTitle,
  previewLine,
  rowIcon,
  rowLocation,
  rowSecondLine,
  rowStatus,
} from "./discussionModel";

/**
 * The row of a posted discussion in the one list of a specification: its kind as the icon (or the
 * problem with an inline passage), the title and last activity, then what is unusual, where an
 * inline discussion is ("requirements.md · Lines 21–28") and the newest message, with the
 * attention badge, the queue position and the unread dot. Every value is the core's; `anchor` is
 * the inline discussion's current attachment, absent for a global one or while it is read.
 */
export const PostedDiscussionRow = memo(function PostedDiscussionRow({
  summary,
  anchor,
  queuePosition,
  now,
}: {
  summary: DiscussionSummary;
  anchor: DiscussionAnchor | undefined;
  queuePosition: number | undefined;
  /** The window's minute clock, which relative times follow. */
  now: Date;
}) {
  const attachment = anchor === undefined ? undefined : attachmentOf(anchor);
  const tone = summary.resolved
    ? "resolved"
    : attachment !== undefined && attachment.kind !== "attached"
      ? "problem"
      : "normal";
  const time = activityTime(summary.last_activity_at, now);
  const badge = summary.attention === null ? null : attentionBadge(summary.attention);
  const location = rowLocation(anchor, attachment);
  const kind = summary.scope === "Global" ? "Specification discussion" : "Inline discussion";
  return (
    <div className="discussion-row" data-scope={summary.scope}>
      <span className="discussion-row-icon" data-tone={tone}>
        <Icon name={rowIcon(summary.scope, attachment)} size={14} />
      </span>
      <span className="discussion-row-text">
        <span className="discussion-row-heading">
          <span className="discussion-row-title">{displayTitle(summary.title)}</span>
          {time !== null && (
            <span className="discussion-row-time" title={time.full}>
              <span aria-hidden="true">{time.text}</span>
              <span className="ps-visually-hidden">, last activity {time.full}</span>
            </span>
          )}
        </span>
        <span className="discussion-row-detail">
          <span className="discussion-row-status" aria-hidden="true">
            {rowSecondLine(summary, attachment, location)}
          </span>
          {/* Spoken in full: the visible line leaves the kind, Open, Unread and Attached to the icon and dot. */}
          <span className="ps-visually-hidden">
            , {location === null ? kind : `${kind} at ${location}`}, {rowStatus(summary, attachment)},{" "}
            {previewLine(summary.preview) ?? "No messages"}
          </span>
          {badge !== null && (
            <span className="discussion-attention" data-tone={badge.tone} title={badge.description}>
              <Icon name={badge.icon} size={12} />
              <span aria-hidden="true">{badge.label}</span>
              <span className="ps-visually-hidden">, {badge.description}</span>
            </span>
          )}
        </span>
      </span>
      {queuePosition !== undefined && <QueueBadge position={queuePosition} />}
      {summary.is_unread && <span className="discussion-unread-dot" aria-hidden="true" />}
    </div>
  );
});
