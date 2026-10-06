import { useState } from "react";

import {
  Button,
  Icon,
  InfoButton,
  InlineNotice,
  PopUpButton,
  SegmentedControl,
  SelectableList,
  useMinuteClock,
} from "../../components";
import type { DiscussionFilter, DiscussionScope, DiscussionSummary, Draft } from "../../generated/bindings";
import { useComposerSession, useComposerSnapshot } from "../composer/ComposerSessions";
import { QueueBadge, useQueuePositions } from "../editing/QueueBadge";
import { useDiscussions } from "./DiscussionsContext";
import {
  type Attachment,
  activityTime,
  attachmentOf,
  attentionBadge,
  displayTitle,
  emptyListText,
  previewLine,
  rowIcon,
  rowSecondLine,
  rowStatus,
  scopes,
  statusFilters,
} from "./discussionModel";
import { ResolveAllDialog } from "./ResolveAllDialog";
import { useDiscussionList } from "./useDiscussionList";

/** A row of the list: a posted discussion, or an unposted one that has no message yet. */
type Entry = { kind: "draft"; draft: Draft } | { kind: "posted"; summary: DiscussionSummary };

const draftPrefix = "draft:";

const entryId = (entry: Entry): string =>
  entry.kind === "draft" ? `${draftPrefix}${entry.draft.id}` : entry.summary.id;

/** The longest first line of an unposted discussion’s text shown in its row. */
const draftPreviewCharacters = 80;

/**
 * The list half of the Discussions pane (`conversations-review.md` §2): New and Resolve all, the
 * Global and Inline scopes, the status filter, the rows and More discussions. The core orders,
 * filters and pages the rows; each row shows what it reports (unread, resolved, the newest
 * message, its time and what the discussion needs from the person) and, for an inline discussion,
 * where the core currently finds its passage. Every posted row has two lines, so rows keep one
 * height whether or not they carry a badge; relative times follow one shared minute clock. Unposted discussions (composers without a
 * message yet, including those saved before a restart) come first, as in the native list; they are
 * new and open, so they appear under All and Open only. New starts a specification-wide one.
 */
export function DiscussionList() {
  const discussions = useDiscussions();
  const { specificationId, scope, filter, selectedId, selectedDraftId, anchors, drafts } = discussions;
  const list = useDiscussionList(specificationId, scope, filter);
  const queuePositions = useQueuePositions(specificationId);
  const now = useMinuteClock();
  const [resolvingAll, setResolvingAll] = useState(false);

  const attachmentOfRow = (summary: DiscussionSummary): Attachment | undefined => {
    const anchor = anchors.anchors.get(summary.id);
    return anchor === undefined ? undefined : attachmentOf(anchor);
  };

  const showsDrafts = filter === "All" || filter === "Open";
  const entries: Entry[] = [
    ...(showsDrafts
      ? drafts.drafts
          .filter((draft) => draft.conversation_id === null && draft.scope === scope)
          .map((draft): Entry => ({ kind: "draft", draft }))
      : []),
    ...list.items.map((summary): Entry => ({ kind: "posted", summary })),
  ];

  return (
    <div className="discussion-list">
      <div className="discussion-list-header">
        <h2 className="discussion-list-title">Discussions</h2>
        <div className="discussion-list-actions">
          <Button
            size="small"
            disabled={specificationId === null}
            title="Start a discussion about the whole specification"
            onClick={discussions.newDiscussion}
          >
            <Icon name="newDiscussion" size={12} />
            New
          </Button>
          <Button
            size="small"
            disabled={specificationId === null}
            title="Resolve all open discussions in this scope of the specification"
            onClick={() => {
              setResolvingAll(true);
            }}
          >
            <Icon name="selected" size={12} />
            Resolve all
          </Button>
        </div>
        <SegmentedControl<DiscussionScope>
          label="Scope"
          size="small"
          segments={scopes}
          value={scope}
          onChange={discussions.setScope}
        />
        {/* The pop-up is named by its own label; the visible caption is not a second name. */}
        <div className="discussion-filter">
          <span aria-hidden="true">Show</span>
          <PopUpButton<DiscussionFilter>
            label="Show"
            size="small"
            options={statusFilters}
            value={filter}
            onChange={discussions.setFilter}
          />
        </div>
      </div>
      {discussions.creationFailure !== null && (
        <div className="discussion-list-notice">
          <InlineNotice onDismiss={discussions.dismissCreationFailure}>
            {discussions.creationFailure}
          </InlineNotice>
        </div>
      )}
      {drafts.failure !== null && (
        <div className="discussion-list-notice">
          <InlineNotice severity="warning">{drafts.failure}</InlineNotice>
        </div>
      )}
      {list.failure !== null && (
        <div className="discussion-list-notice">
          <InlineNotice title="Couldn’t load discussions">{list.failure}</InlineNotice>
        </div>
      )}
      {anchors.failure !== null && scope === "Inline" && (
        <div className="discussion-list-notice">
          <InlineNotice severity="warning" title="Some passages could not be located">
            {anchors.failure}
          </InlineNotice>
        </div>
      )}
      <SelectableList<Entry>
        label="Discussions"
        items={entries}
        getId={entryId}
        selectedId={selectedDraftId === null ? (selectedId ?? undefined) : `${draftPrefix}${selectedDraftId}`}
        onSelect={(id) => {
          if (id.startsWith(draftPrefix)) discussions.selectDraft(id.slice(draftPrefix.length));
          else discussions.select(id);
        }}
        emptyContent={
          list.loading ? (
            <span className="discussion-list-empty" role="status">
              Loading…
            </span>
          ) : (
            <span className="discussion-list-empty">
              <Icon name="discussions" size={24} />
              {emptyListText(filter)}
              {(filter === "All" || filter === "Open") && (
                <span className="discussion-list-empty-actions">
                  {scope === "Global" && (
                    <Button
                      size="small"
                      disabled={specificationId === null}
                      onClick={discussions.newDiscussion}
                    >
                      New discussion
                    </Button>
                  )}
                  <InfoButton
                    title="About inline discussions"
                    details="To discuss a passage, hover a paragraph in the document and choose +."
                  />
                </span>
              )}
            </span>
          )
        }
        renderItem={(entry) => {
          if (entry.kind === "draft") return <DraftRow draft={entry.draft} />;
          const { summary } = entry;
          const attachment = attachmentOfRow(summary);
          const tone = summary.resolved
            ? "resolved"
            : attachment !== undefined && attachment.kind !== "attached"
              ? "problem"
              : "normal";
          const queuePosition = queuePositions.get(summary.id);
          const time = activityTime(summary.last_activity_at, now);
          const badge = summary.attention === null ? null : attentionBadge(summary.attention);
          return (
            <div className="discussion-row">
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
                    {rowSecondLine(summary, attachment)}
                  </span>
                  {/* Spoken in full: the visible line leaves Open, Unread and Attached to the icon and dot. */}
                  <span className="ps-visually-hidden">
                    , {rowStatus(summary, attachment)}, {previewLine(summary.preview) ?? "No messages"}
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
        }}
      />
      {list.hasMore && (
        <div className="discussion-list-footer">
          <Button variant="borderless" size="small" disabled={list.loading} onClick={list.loadMore}>
            More discussions
          </Button>
        </div>
      )}
      {resolvingAll && specificationId !== null && (
        <ResolveAllDialog
          specificationId={specificationId}
          scope={scope}
          onResolved={() => {
            setResolvingAll(false);
          }}
          onClose={() => {
            setResolvingAll(false);
          }}
        />
      )}
    </div>
  );
}

/** The row of an unposted discussion: the first line of what is written so far, or "New discussion". */
function DraftRow({ draft }: { draft: Draft }) {
  const { drafts } = useDiscussions();
  const snapshot = useComposerSnapshot(useComposerSession(draft));
  const anchor = drafts.anchors.get(draft.id);
  const firstLine = snapshot.projection.text
    .split("\n")
    .map((line) => line.trim())
    .find((line) => line !== "");
  const preview =
    firstLine === undefined
      ? "New discussion"
      : firstLine.length > draftPreviewCharacters
        ? `${firstLine.slice(0, draftPreviewCharacters)}…`
        : firstLine;
  return (
    <div className="discussion-row">
      <span className="discussion-row-icon">
        <Icon
          name={rowIcon(draft.scope, anchor === undefined ? undefined : attachmentOf(anchor))}
          size={14}
        />
      </span>
      <span className="discussion-row-text">
        <span className="discussion-row-title">{preview}</span>
        <span className="discussion-row-status">{snapshot.unsaved ? "Draft · Saving…" : "Draft"}</span>
      </span>
    </div>
  );
}
