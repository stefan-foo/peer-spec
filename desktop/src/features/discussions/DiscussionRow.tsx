import { memo, useState } from "react";

import { Icon, IconButton, pluralize } from "../../components";
import type { DiscussionAnchor, DiscussionSummary } from "../../generated/bindings";
import {
  activityTime,
  attachmentOf,
  displayTitle,
  onlyYouCanSee,
  previewLine,
  rowLocation,
  rowPlace,
  rowStatus,
} from "./discussionModel";
import type { RowAgentStatus } from "./rowAgentStatus";

/**
 * The row of a posted discussion in the Discussions panel (SPEC-015 REQ-089.2, D14): a mark at the
 * start and at most two lines. The mark shows the agent's state (`status`): a pulsing dot while it
 * works, a ring while a request waits, a dot when the discussion needs the person. The first line is
 * the title, bolder while unread, with the status as plain text, or else the time of the last
 * activity; the second is the newest message, with the place at the right ("Whole spec" or the
 * passage's file). Every value is the core's; `anchor` is the inline discussion's current
 * attachment, absent for a specification-wide one or while it is read. A discussion only you can
 * see (SPEC-018 REQ-116.2) shows a lock before its title. A parent with side chats nested under it
 * has a disclosure chevron under its mark that hides or shows them; a nested side chat hangs from
 * its parent by a tree line. While the row is hovered, a button that archives or unarchives the
 * discussion without opening it takes the place of the status or time.
 */
export const PostedDiscussionRow = memo(function PostedDiscussionRow({
  summary,
  depth,
  lastSideChat,
  sideChatCount,
  sideChatsCollapsed,
  onFoldSideChats,
  sidePlace,
  anchor,
  status,
  now,
  onSetArchived,
}: {
  summary: DiscussionSummary;
  /** 1 for a side chat nested under its parent's row, which is indented. */
  depth: 0 | 1;
  /** A nested side chat that ends its parent's branch. */
  lastSideChat: boolean;
  /** How many side chats are nested under this row, shown or hidden. */
  sideChatCount: number;
  sideChatsCollapsed: boolean;
  onFoldSideChats: (discussionId: string, collapsed: boolean) => void;
  /** A side chat's place ("Side chat of ‹Parent›") when it is not nested under its parent. */
  sidePlace: string | null;
  anchor: DiscussionAnchor | undefined;
  status: RowAgentStatus | null;
  /** The window's minute clock, which relative times follow. */
  now: Date;
  /** Archives or unarchives the discussion and settles either way; absent for a viewer. */
  onSetArchived: ((summary: DiscussionSummary, archived: boolean) => Promise<void>) | undefined;
}) {
  const [archiving, setArchiving] = useState(false);
  const attachment = anchor === undefined ? undefined : attachmentOf(anchor);
  const time = activityTime(summary.last_activity_at, now);
  // A design request is listed with its places, or as the whole design (SPEC-024 REQ-181.6), and
  // with its result once decided (REQ-229.4); cooking and ready are its status.
  const request = summary.design_request;
  const decided =
    request?.state === "Kept" ? " · Kept" : request?.state === "Discarded" ? " · Discarded" : "";
  const place =
    request === null
      ? summary.side_chat_parent === null
        ? rowPlace(summary.scope, anchor)
        : sidePlace
      : (request.whole_design
          ? "Whole design"
          : `${String(request.places)} ${request.places === 1 ? "place" : "places"}`) + decided;
  // The place line runs right to left so a long path loses its start; a design request's words
  // are isolated left to right, or "1 place · Kept" would read "place · Kept 1".
  const shownPlace = request === null || place === null ? place : `⁦${place}⁩`;
  const location = rowLocation(anchor, attachment);
  const kind =
    summary.side_chat_parent !== null
      ? "Side chat"
      : summary.scope === "Global"
        ? "Specification discussion"
        : "Inline discussion";
  const preview = previewLine(summary.preview) ?? "No messages";
  const problem =
    summary.scope === "Inline" && attachment !== undefined && attachment.kind !== "attached"
      ? attachment.kind === "unattached"
        ? "Unattached"
        : "Source unavailable"
      : null;
  return (
    <div
      className="discussion-row"
      data-scope={summary.scope}
      data-unread={summary.is_unread || undefined}
      data-resolved={summary.resolved || undefined}
      data-depth={depth || undefined}
      data-last-side-chat={lastSideChat || undefined}
      data-side-chats={sideChatCount > 0 ? (sideChatsCollapsed ? "collapsed" : "expanded") : undefined}
    >
      <span
        className={status?.tone === "working" ? "discussion-row-mark ps-pulse-dot" : "discussion-row-mark"}
        data-tone={status?.tone}
        aria-hidden="true"
      />
      {sideChatCount > 0 && (
        // Not a separate control in the list box: the keyboard folds with Left and Right.
        <span
          className="discussion-row-disclosure"
          aria-hidden="true"
          title={sideChatsCollapsed ? "Show side chats" : "Hide side chats"}
          onClick={(event) => {
            event.stopPropagation();
            onFoldSideChats(summary.id, !sideChatsCollapsed);
          }}
        >
          <Icon name={sideChatsCollapsed ? "disclosure" : "disclosureExpanded"} size={10} />
        </span>
      )}
      <span className="discussion-row-heading">
        {summary.visibility === "OnlyMe" && (
          <span className="discussion-lock" title={onlyYouCanSee}>
            <Icon name="private" size={11} />
          </span>
        )}
        {summary.is_fork && (
          <span className="discussion-fork-mark" title="Fork">
            <Icon name="branch" size={11} />
          </span>
        )}
        <span className="discussion-row-title">{displayTitle(summary.title)}</span>
        {status !== null ? (
          <span className="discussion-row-status" data-tone={status.tone} title={status.description}>
            <span aria-hidden="true">{status.label}</span>
            <span className="ps-visually-hidden">
              , {status.description}
              {time === null ? "" : `, last activity ${time.full}`}
            </span>
          </span>
        ) : (
          time !== null && (
            <span className="discussion-row-time" title={time.full}>
              <span aria-hidden="true">{time.text}</span>
              <span className="ps-visually-hidden">, last activity {time.full}</span>
            </span>
          )
        )}
        {onSetArchived !== undefined && (
          <span className="discussion-row-archive">
            <IconButton
              size="small"
              label={summary.resolved ? "Unarchive" : "Archive"}
              icon={<Icon name={summary.resolved ? "reopen" : "archive"} size={14} />}
              tabIndex={-1}
              disabled={archiving}
              onClick={(event) => {
                event.stopPropagation();
                setArchiving(true);
                void onSetArchived(summary, !summary.resolved).finally(() => {
                  setArchiving(false);
                });
              }}
            />
          </span>
        )}
      </span>
      <span className="discussion-row-detail">
        <span className="discussion-row-preview" aria-hidden="true">
          {problem === null ? preview : `${problem} · ${preview}`}
        </span>
        {place !== null && (
          <span className="discussion-row-place" aria-hidden="true" title={location ?? place}>
            {shownPlace}
          </span>
        )}
        {/* Spoken in full: the visible line leaves Open, Unread and the lines to the weight and tooltip. */}
        <span className="ps-visually-hidden">
          {summary.visibility === "OnlyMe" ? `, ${onlyYouCanSee}` : ""}, {summary.is_fork ? "Fork, " : ""}
          {location === null ? kind : `${kind} at ${location}`}, {rowStatus(summary, attachment)}, {preview}
          {sideChatCount > 0 &&
            `, ${pluralize(sideChatCount, "side chat")}${sideChatsCollapsed ? ", collapsed" : ""}`}
        </span>
      </span>
    </div>
  );
});
