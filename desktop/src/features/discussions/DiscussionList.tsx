import { type KeyboardEvent, type MouseEvent, type Ref, useMemo, useRef } from "react";

import { Button, Icon, InlineNotice, PopUpButton, SelectableList, useMinuteClock } from "../../components";
import type { Draft } from "../../generated/bindings";
import { useComposerSession, useComposerSnapshot } from "../composer/ComposerSessions";
import { useSpecificationEditing } from "../editing/useEditing";
import { PostedDiscussionRow } from "./DiscussionRow";
import {
  useDiscussionActions,
  useDiscussionAnchors,
  useDiscussionListOptions,
  useDiscussionScope,
  useDiscussionSelection,
  useDraftAnchors,
  useDraftsFailure,
  useUnpostedDrafts,
} from "./DiscussionsContext";
import { placePath, rowPlace } from "./discussionModel";
import {
  type DiscussionEntry,
  type PlaceFilter,
  discussionEntries,
  draftEntryId,
  draftIdOf,
  entryId,
  groupHeadingAt,
  inPlace,
  placeFilterLabels,
} from "./discussionsViewModel";
import { OneSessionStrip } from "./OneSessionStrip";
import { rowAgentStatus } from "./rowAgentStatus";
import { type DiscussionList as LoadedList, useDiscussionList } from "./useDiscussionList";

/** The longest first line of an unposted discussion’s text shown in its row. */
const draftPreviewCharacters = 80;

/** What the status filter lists besides Needs you and Open. */
type ListShows = "open" | "withResolved";

const listShowsOptions: ReadonlyArray<{ value: ListShows; label: string }> = [
  { value: "open", label: "Open" },
  { value: "withResolved", label: "Open and resolved" },
];

const placeOptions: ReadonlyArray<{ value: PlaceFilter; label: string }> = (
  ["all", "document", "specification"] as const
).map((value) => ({ value, label: placeFilterLabels[value] }));

/**
 * The list of the Discussions panel (SPEC-015 REQ-089.1): the start field of a specification-wide
 * discussion, the status and place filters, then every discussion of the specification, inline and
 * specification-wide, in one list: "Needs you" (the core's `NeedsAttention` pages), "Open" (the
 * core's `Open` pages without those) and "Resolved" when the status filter includes it. The core
 * decides membership and order; the list only removes a discussion an earlier group already holds
 * and keeps the rows of the chosen place. While the specification runs One session, the session's
 * strip sits above the rows. The arrow keys select a row; Enter and a click open it
 * (`onOpen`). `needsYou` is the caller's reading of the `NeedsAttention` filter, which the title
 * bar counts too; `shownPath` is the document the window shows, for "This document".
 */
export function DiscussionList({
  needsYou,
  shownPath,
  place,
  onPlaceChange,
  listRef,
  onOpen,
}: {
  needsYou: LoadedList;
  shownPath: string | null;
  place: PlaceFilter;
  onPlaceChange: (place: PlaceFilter) => void;
  /** The list box, which takes focus when the panel returns to the list. */
  listRef: Ref<HTMLDivElement>;
  /**
   * A row was opened, by Enter or by a click; `entry` is the list entry's id (a discussion's id, or
   * a draft's entry id). A click selects and opens in one event, before the selection is drawn.
   */
  onOpen: (via: "keyboard" | "pointer", entry: string) => void;
}) {
  const discussions = useDiscussionActions();
  const { specificationId, canComment } = useDiscussionScope();
  const { showResolved, creationFailure } = useDiscussionListOptions();
  const { selectedId, selectedDraftId } = useDiscussionSelection();
  const anchors = useDiscussionAnchors();
  const unposted = useUnpostedDrafts();
  const draftAnchors = useDraftAnchors();
  const draftsFailure = useDraftsFailure();
  const open = useDiscussionList(specificationId, "Open");
  const resolved = useDiscussionList(showResolved ? specificationId : null, "Resolved");
  const editing = useSpecificationEditing(specificationId);
  const jobs = editing.activity?.jobs ?? [];
  const now = useMinuteClock();

  const entries = discussionEntries(
    needsYou.items,
    open.items,
    showResolved ? resolved.items : null,
    unposted,
  ).filter((entry) =>
    entry.kind === "draft"
      ? inPlace(place, entry.draft.scope, placePath(draftAnchors.get(entry.draft.id)), shownPath)
      : inPlace(place, entry.summary.scope, placePath(anchors.anchors.get(entry.summary.id)), shownPath),
  );
  // The discussions the list holds, which name the One session strip's requests.
  const summaries = useMemo(
    () =>
      new Map(
        [...needsYou.items, ...open.items, ...(showResolved ? resolved.items : [])].map((summary) => [
          summary.id,
          summary,
        ]),
      ),
    [needsYou.items, open.items, resolved.items, showResolved],
  );
  const selectedEntryId =
    selectedDraftId === null ? (selectedId ?? undefined) : draftEntryId(selectedDraftId);
  const loading = needsYou.loading || open.loading;
  const failures = [needsYou.failure, open.failure, showResolved ? resolved.failure : null].filter(
    (failure): failure is string => failure !== null,
  );

  // The row a click chose: the click reaches the list in the same event that selects it.
  const chosen = useRef<string | null>(null);
  const choose = (id: string) => {
    chosen.current = id;
    const draftId = draftIdOf(id);
    if (draftId === null) discussions.select(id);
    else discussions.selectDraft(draftId);
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const inList = event.target instanceof Element && event.target.closest('[role="listbox"]') !== null;
    if (inList && event.key === "Enter" && !event.altKey && !event.ctrlKey && !event.metaKey) {
      event.preventDefault();
      if (selectedEntryId !== undefined) onOpen("keyboard", selectedEntryId);
    }
  };
  const handleClick = (event: MouseEvent<HTMLDivElement>) => {
    // The row's own click chose it just before this handler runs.
    const entry = chosen.current;
    if (entry !== null && event.target instanceof Element && event.target.closest('[role="option"]') !== null)
      onOpen("pointer", entry);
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
          disabled={specificationId === null || !canComment}
          title={canComment ? undefined : "Viewers read discussions"}
          onClick={discussions.newDiscussion}
        >
          <Icon name="newDiscussion" size={12} />
          <span>New discussion…</span>
        </button>
        <div className="discussion-list-filters">
          <PopUpButton<ListShows>
            label="Status"
            size="small"
            options={listShowsOptions}
            value={showResolved ? "withResolved" : "open"}
            onChange={(value) => {
              discussions.setShowResolved(value === "withResolved");
            }}
          />
          <PopUpButton<PlaceFilter>
            label="Place"
            size="small"
            options={placeOptions}
            value={place}
            onChange={onPlaceChange}
          />
        </div>
      </div>
      <OneSessionStrip editing={editing} summaries={summaries} />
      {creationFailure !== null && (
        <div className="discussion-list-notice">
          <InlineNotice onDismiss={discussions.dismissCreationFailure}>{creationFailure}</InlineNotice>
        </div>
      )}
      {draftsFailure !== null && (
        <div className="discussion-list-notice">
          <InlineNotice severity="warning">{draftsFailure}</InlineNotice>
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
      <div ref={listRef} className="discussion-list-rows">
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
              <span className="discussion-list-empty">No discussions</span>
            )
          }
          renderItem={(entry) =>
            entry.kind === "draft" ? (
              <DraftRow draft={entry.draft} />
            ) : (
              <PostedDiscussionRow
                summary={entry.summary}
                anchor={anchors.anchors.get(entry.summary.id)}
                status={rowAgentStatus(entry.summary, jobs)}
                now={now}
              />
            )
          }
        />
      </div>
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
    </div>
  );
}

/** The row of an unposted discussion: the first line of what is written so far, or "New discussion". */
function DraftRow({ draft }: { draft: Draft }) {
  const snapshot = useComposerSnapshot(useComposerSession(draft));
  const place = rowPlace(draft.scope, useDraftAnchors().get(draft.id));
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
    <div className="discussion-row" data-draft="">
      <span className="discussion-row-heading">
        <span className="discussion-row-title">{preview}</span>
      </span>
      <span className="discussion-row-detail">
        <span className="discussion-row-preview">{snapshot.unsaved ? "Draft · Saving…" : "Draft"}</span>
        {place !== null && <span className="discussion-row-place">{place}</span>}
      </span>
    </div>
  );
}
