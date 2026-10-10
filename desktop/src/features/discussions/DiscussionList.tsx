import { type KeyboardEvent, type MouseEvent, useEffect, useState } from "react";

import {
  Button,
  Icon,
  InfoButton,
  InlineNotice,
  PopUpButton,
  SelectableList,
  useMinuteClock,
} from "../../components";
import type { Draft } from "../../generated/bindings";
import { useComposerSession, useComposerSnapshot } from "../composer/ComposerSessions";
import { useQueuePositions } from "../editing/QueueBadge";
import { PostedDiscussionRow } from "./DiscussionRow";
import { useDiscussions } from "./DiscussionsContext";
import { attachmentOf, rowIcon } from "./discussionModel";
import {
  type DiscussionEntry,
  discussionEntries,
  draftEntryId,
  draftIdOf,
  entryId,
  firstEntryId,
  groupHeadingAt,
} from "./discussionsViewModel";
import { ResolveAllDialog } from "./ResolveAllDialog";
import { type DiscussionList as LoadedList, useDiscussionList } from "./useDiscussionList";

/** The longest first line of an unposted discussion’s text shown in its row. */
const draftPreviewCharacters = 80;

/** What the Show pop-up lists besides Needs you and Open. */
type ListShows = "open" | "withResolved";

const listShowsOptions: ReadonlyArray<{ value: ListShows; label: string }> = [
  { value: "open", label: "Open" },
  { value: "withResolved", label: "Open and resolved" },
];

/**
 * The list column of the Discussions view (desktop/DESIGN.md, improvement 67): the start field of a
 * specification-wide discussion (SPEC-014 D8: the only place one starts), then every discussion of
 * the specification, block and specification-wide, from every file, in one list with one row
 * vocabulary (`PostedDiscussionRow`): "Needs you" (the core's `NeedsAttention` pages), "Open" (the
 * core's `Open` pages without those), and "Resolved" when Show includes it. The core decides
 * membership and order; the list only removes a discussion an earlier group already holds. The
 * arrow keys select and show a thread without moving the document; Enter and a click on a row call
 * `onOpen` (the view moves to the thread's composer, or to the thread column when it is one
 * column). With no selection the
 * first row is selected, so the thread column is never empty while there are rows.
 * `needsYou` is the caller's reading of the `NeedsAttention` filter, which the toolbar counts too.
 */
export function DiscussionList({
  needsYou,
  shown,
  onOpen,
}: {
  needsYou: LoadedList;
  /** The view is on screen; the first row is selected only then. */
  shown: boolean;
  /** The selected row was opened, by Enter or by a click. */
  onOpen: (via: "keyboard" | "pointer") => void;
}) {
  const discussions = useDiscussions();
  const { specificationId, showResolved, selectedId, selectedDraftId, anchors, drafts } = discussions;
  const open = useDiscussionList(specificationId, "Open");
  const resolved = useDiscussionList(showResolved ? specificationId : null, "Resolved");
  const queuePositions = useQueuePositions(specificationId);
  const now = useMinuteClock();
  const [resolvingAll, setResolvingAll] = useState(false);

  const entries = discussionEntries(
    needsYou.items,
    open.items,
    showResolved ? resolved.items : null,
    drafts.drafts,
  );
  const selectedEntryId =
    selectedDraftId === null ? (selectedId ?? undefined) : draftEntryId(selectedDraftId);
  const loading = needsYou.loading || open.loading;
  const failures = [needsYou.failure, open.failure, showResolved ? resolved.failure : null].filter(
    (failure): failure is string => failure !== null,
  );

  const choose = (id: string) => {
    const draftId = draftIdOf(id);
    if (draftId === null) discussions.select(id);
    else discussions.selectDraft(draftId);
  };

  // The view is never an empty "choose a discussion" state: with nothing selected, the first row is.
  const first = firstEntryId(entries);
  const unselected = selectedEntryId === undefined;
  useEffect(() => {
    if (!shown || !unselected || loading || first === null) return;
    const draftId = draftIdOf(first);
    if (draftId === null) discussions.select(first);
    else discussions.selectDraft(draftId);
  }, [shown, unselected, loading, first, discussions]);

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const inList = event.target instanceof Element && event.target.closest('[role="listbox"]') !== null;
    if (inList && event.key === "Enter" && !event.altKey && !event.ctrlKey && !event.metaKey) {
      event.preventDefault();
      onOpen("keyboard");
    }
  };
  const handleClick = (event: MouseEvent<HTMLDivElement>) => {
    if (event.target instanceof Element && event.target.closest('[role="option"]') !== null)
      onOpen("pointer");
  };

  const hasMore = open.hasMore || (showResolved && resolved.hasMore);
  const loadMore = () => {
    if (open.hasMore) open.loadMore();
    else resolved.loadMore();
  };

  return (
    <div className="discussion-list" onKeyDown={handleKeyDown} onClick={handleClick}>
      <div className="discussion-list-header">
        <button
          type="button"
          className="discussion-start-field"
          disabled={specificationId === null || !discussions.canComment}
          title={
            discussions.canComment
              ? undefined
              : "Viewers read discussions. Ask the host for the Commenter role to start one."
          }
          onClick={discussions.newDiscussion}
        >
          <Icon name="newDiscussion" size={12} />
          <span>Start a discussion about this specification…</span>
        </button>
        <div className="discussion-list-actions">
          {/* The pop-up is named by its own label; the visible caption is not a second name. */}
          <div className="discussion-filter">
            <span aria-hidden="true">Show</span>
            <PopUpButton<ListShows>
              label="Show"
              size="small"
              options={listShowsOptions}
              value={showResolved ? "withResolved" : "open"}
              onChange={(value) => {
                discussions.setShowResolved(value === "withResolved");
              }}
            />
          </div>
          <Button
            size="small"
            variant="borderless"
            disabled={specificationId === null}
            title="Resolve all open discussions of the specification, specification-wide and block"
            onClick={() => {
              setResolvingAll(true);
            }}
          >
            Resolve all…
          </Button>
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
      {failures.map((failure) => (
        <div key={failure} className="discussion-list-notice">
          <InlineNotice title="Couldn’t load discussions">{failure}</InlineNotice>
        </div>
      ))}
      {anchors.failure !== null && (
        <div className="discussion-list-notice">
          <InlineNotice severity="warning" title="Some passages could not be located">
            {anchors.failure}
          </InlineNotice>
        </div>
      )}
      <SelectableList<DiscussionEntry>
        label="Discussions"
        items={entries}
        getId={entryId}
        selectedId={selectedEntryId}
        onSelect={choose}
        groupHeading={(_entry, index) => groupHeadingAt(entries, index)}
        emptyContent={
          loading ? (
            <span className="discussion-list-empty" role="status">
              Loading…
            </span>
          ) : (
            <span className="discussion-list-empty">
              <Icon name="discussions" size={24} />
              No discussions yet
              <InfoButton
                title="About block discussions"
                details="To discuss a passage, hover a paragraph in the document and choose +."
              />
            </span>
          )
        }
        renderItem={(entry) =>
          entry.kind === "draft" ? (
            <DraftRow draft={entry.draft} />
          ) : (
            <PostedDiscussionRow
              summary={entry.summary}
              anchor={anchors.anchors.get(entry.summary.id)}
              queuePosition={queuePositions.get(entry.summary.id)}
              now={now}
            />
          )
        }
      />
      {hasMore && (
        <div className="discussion-list-footer">
          <Button
            variant="borderless"
            size="small"
            disabled={open.loading || (showResolved && resolved.loading)}
            onClick={loadMore}
          >
            More discussions
          </Button>
        </div>
      )}
      {resolvingAll && specificationId !== null && (
        <ResolveAllDialog
          specificationId={specificationId}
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
