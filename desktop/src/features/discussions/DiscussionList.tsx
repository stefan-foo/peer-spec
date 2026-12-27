import { type KeyboardEvent, type Ref, useCallback, useMemo, useState } from "react";

import { Button, InlineNotice, SelectableList, useMinuteClock } from "../../components";
import type { DiscussionSummary, Draft, SideChatParent } from "../../generated/bindings";
import { setConversationResolved } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";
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
  type DiscussionOrder,
  type PlaceFilter,
  discussionEntries,
  discussionOrderLabels,
  draftEntryId,
  draftIdOf,
  entryId,
  countLabel,
  foldSideChats,
  groupHeadingAt,
  inDocumentOrder,
  inPlace,
  nestSideChats,
  placeFilterLabels,
  sideChatParentOf,
  sideChatPlace,
} from "./discussionsViewModel";
import { FilterMenu, filterGroup } from "./FilterMenu";
import { OneSessionStrip } from "./OneSessionStrip";
import { rowAgentStatus } from "./rowAgentStatus";
import { type DiscussionList as LoadedList, useDiscussionList } from "./useDiscussionList";
import { useEveryPage } from "./useEveryPage";

/** The longest first line of an unposted discussion’s text shown in its row. */
const draftPreviewCharacters = 80;

/** What the status filter lists besides Needs you and Open. */
type ListShows = "open" | "withResolved";

const listShowsOptions: ReadonlyArray<{ value: ListShows; label: string }> = [
  { value: "open", label: "Open" },
  { value: "withResolved", label: "Open and archived" },
];

const placeOptions: ReadonlyArray<{ value: PlaceFilter; label: string }> = (
  ["all", "document", "specification"] as const
).map((value) => ({ value, label: placeFilterLabels[value] }));

const orderOptions: ReadonlyArray<{ value: DiscussionOrder; label: string }> = (
  ["activity", "document"] as const
).map((value) => ({ value, label: discussionOrderLabels[value] }));

/**
 * The list of the Discussions panel (SPEC-015 REQ-089.1): the start field of a specification-wide
 * discussion with the one filter menu (status, place and order), then every discussion of the specification, inline and
 * specification-wide, in one list: "Needs you" (the core's `NeedsAttention` pages), "Open" (the
 * core's `Open` pages without those) and "Archived" when the status filter includes it. The core
 * decides membership and order; the list only removes a discussion an earlier group already holds
 * and keeps the rows of the chosen place. While the specification runs One session, the session's
 * strip sits above the rows. The arrow keys select a row; Enter and a click open it
 * (`onOpen`); the hovered row's button archives it in place. `needsYou` is the caller's reading of
 * the `NeedsAttention` filter, which the title bar counts too; `shownPath` is the document the window shows, for "This document".
 */
export function DiscussionList({
  needsYou,
  open,
  shownPath,
  place,
  onPlaceChange,
  order,
  onOrderChange,
  documentPaths,
  listRef,
  onOpen,
}: {
  needsYou: LoadedList;
  /** The `Open` pages, which the panel's title counts too. */
  open: LoadedList;
  shownPath: string | null;
  place: PlaceFilter;
  onPlaceChange: (place: PlaceFilter) => void;
  order: DiscussionOrder;
  onOrderChange: (order: DiscussionOrder) => void;
  /** The specification's documents in the switcher's order, which document order follows. */
  documentPaths: ReadonlyArray<string>;
  /** The list box, which takes focus when the panel returns to the list. */
  listRef: Ref<HTMLDivElement>;
  /**
   * A row was opened, by Enter or by a click; `entry` is the list entry's id (a discussion's id, or
   * a draft's entry id). A click selects and opens in one event, before the selection is drawn.
   */
  onOpen: (via: "keyboard" | "pointer", entry: string, sideChat: SideChatParent | null) => void;
}) {
  const discussions = useDiscussionActions();
  const { specificationId, canComment } = useDiscussionScope();
  const { showResolved, creationFailure, collapsedSideChats } = useDiscussionListOptions();
  const { selectedId, selectedDraftId } = useDiscussionSelection();
  const anchors = useDiscussionAnchors();
  const unposted = useUnpostedDrafts();
  const draftAnchors = useDraftAnchors();
  const draftsFailure = useDraftsFailure();
  const resolved = useDiscussionList(showResolved ? specificationId : null, "Resolved");
  const editing = useSpecificationEditing(specificationId);
  const jobs = editing.activity?.jobs ?? [];
  const now = useMinuteClock();
  const [archiveFailure, setArchiveFailure] = useState<string | null>(null);
  // The change feed moves the row; only a failure is left to say.
  const setArchived = useCallback(async (summary: DiscussionSummary, archived: boolean) => {
    setArchiveFailure(null);
    try {
      await setConversationResolved(summary, archived);
    } catch (error: unknown) {
      const action = archived ? "archived" : "unarchived";
      setArchiveFailure(`The discussion could not be ${action}: ${describeFailure(error)}`);
    }
  }, []);
  // Document order sorts every discussion, so it loads every page and shows the rows once they are in.
  const allLoaded = useEveryPage(
    needsYou,
    open,
    showResolved ? resolved : null,
    order === "document",
    specificationId,
  );

  const anchorOf = (entry: DiscussionEntry) =>
    entry.kind === "draft" ? draftAnchors.get(entry.draft.id) : anchors.anchors.get(entry.summary.id);
  const listed = discussionEntries(
    needsYou.items,
    open.items,
    showResolved ? resolved.items : null,
    unposted,
  ).filter((entry) =>
    inPlace(
      place,
      entry.kind === "draft" ? entry.draft.scope : entry.summary.scope,
      placePath(anchorOf(entry)),
      shownPath,
    ),
  );
  const selectedEntryId =
    selectedDraftId === null ? (selectedId ?? undefined) : draftEntryId(selectedDraftId);
  // Side chats follow their parent in both orders (REQ-257.3); a collapsed parent hides them.
  const nested = nestSideChats(
    order === "activity" ? listed : allLoaded ? inDocumentOrder(listed, anchorOf, documentPaths) : [],
    listed,
  );
  const { entries, sideChatCounts, lastSideChats } = foldSideChats(
    nested,
    collapsedSideChats,
    selectedEntryId,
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
  const loading = needsYou.loading || open.loading || !allLoaded;
  const failures = [needsYou.failure, open.failure, showResolved ? resolved.failure : null].filter(
    (failure): failure is string => failure !== null,
  );

  const choose = (id: string) => {
    const draftId = draftIdOf(id);
    if (draftId === null) discussions.select(id);
    else discussions.selectDraft(draftId);
  };

  const openRow = (via: "keyboard" | "pointer", id: string) => {
    const entry = entries.find((candidate) => entryId(candidate) === id);
    onOpen(via, id, entry === undefined ? null : sideChatParentOf(entry));
  };
  // Left and Right fold the selected parent's side chats, as in an outline; Left on a side chat selects its parent.
  const foldByKey = (key: string): boolean => {
    const entry = entries.find((candidate) => entryId(candidate) === selectedEntryId);
    if (entry === undefined || selectedEntryId === undefined) return false;
    if (entry.depth === 1) {
      const parent = sideChatParentOf(entry)?.conversation_id;
      if (key !== "ArrowLeft" || parent === undefined) return false;
      discussions.select(parent);
      return true;
    }
    if (!sideChatCounts.has(selectedEntryId)) return false;
    const collapse = key === "ArrowLeft";
    if (collapsedSideChats.has(selectedEntryId) === collapse) return false;
    discussions.setSideChatsCollapsed(selectedEntryId, collapse);
    return true;
  };
  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const inList = event.target instanceof Element && event.target.closest('[role="listbox"]') !== null;
    if (!inList || event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.key === "Enter") {
      event.preventDefault();
      if (selectedEntryId !== undefined) openRow("keyboard", selectedEntryId);
    } else if (
      (event.key === "ArrowLeft" || event.key === "ArrowRight") &&
      !event.shiftKey &&
      foldByKey(event.key)
    ) {
      event.preventDefault();
    }
  };
  // Document order has loaded every page.
  const hasMore = order === "activity" && (open.hasMore || (showResolved && resolved.hasMore));
  const loadMore = () => {
    if (open.hasMore) open.loadMore();
    else resolved.loadMore();
  };

  return (
    <div className="discussion-list" onKeyDown={handleKeyDown}>
      <div className="discussion-list-header">
        <button
          type="button"
          className="discussion-start-field"
          disabled={specificationId === null || !canComment}
          title={canComment ? undefined : "Viewers read discussions"}
          onClick={discussions.newDiscussion}
        >
          <span>New discussion…</span>
        </button>
        <FilterMenu
          groups={[
            filterGroup<ListShows>({
              label: "Show",
              options: listShowsOptions,
              value: showResolved ? "withResolved" : "open",
              initial: "open",
              onChange: (value) => {
                discussions.setShowResolved(value === "withResolved");
              },
            }),
            filterGroup<PlaceFilter>({
              label: "Place",
              options: placeOptions,
              value: place,
              initial: "all",
              onChange: onPlaceChange,
            }),
            filterGroup<DiscussionOrder>({
              label: "Order",
              options: orderOptions,
              value: order,
              initial: "activity",
              onChange: onOrderChange,
            }),
          ]}
        />
      </div>
      <OneSessionStrip editing={editing} summaries={summaries} />
      {creationFailure !== null && (
        <div className="discussion-list-notice">
          <InlineNotice onDismiss={discussions.dismissCreationFailure}>{creationFailure}</InlineNotice>
        </div>
      )}
      {archiveFailure !== null && (
        <div className="discussion-list-notice">
          <InlineNotice
            onDismiss={() => {
              setArchiveFailure(null);
            }}
          >
            {archiveFailure}
          </InlineNotice>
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
          onActivate={(id) => {
            openRow("pointer", id);
          }}
          groupHeading={(entry, index) => {
            const heading = groupHeadingAt(entries, index);
            if (heading === null) return null;
            // Folded side chats still count: folding hides rows, not discussions.
            const size = nested.filter((other) => other.group === entry.group).length;
            const more =
              entry.group === "open" ? open.hasMore : entry.group === "resolved" && resolved.hasMore;
            return (
              <>
                {heading} <span className="discussion-group-count">{countLabel(size, more)}</span>
              </>
            );
          }}
          emptyContent={
            loading ? (
              <span className="discussion-list-empty" role="status">
                Loading…
              </span>
            ) : (
              <span className="discussion-list-empty">{emptyListText(place, showResolved)}</span>
            )
          }
          renderItem={(entry) =>
            entry.kind === "draft" ? (
              <DraftRow
                draft={entry.draft}
                depth={entry.depth}
                lastSideChat={lastSideChats.has(entryId(entry))}
                sidePlace={sideChatPlaceOf(entry)}
              />
            ) : (
              <PostedDiscussionRow
                summary={entry.summary}
                depth={entry.depth}
                lastSideChat={lastSideChats.has(entry.summary.id)}
                sideChatCount={sideChatCounts.get(entry.summary.id) ?? 0}
                sideChatsCollapsed={collapsedSideChats.has(entry.summary.id)}
                onFoldSideChats={discussions.setSideChatsCollapsed}
                sidePlace={sideChatPlaceOf(entry)}
                anchor={anchors.anchors.get(entry.summary.id)}
                status={rowAgentStatus(entry.summary, jobs)}
                now={now}
                onSetArchived={canComment ? setArchived : undefined}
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

/** What an empty list says: "No discussions yet" only while the filters are at their defaults. */
function emptyListText(place: PlaceFilter, showResolved: boolean): string {
  if (place === "document") return "No discussions in this document";
  return place === "all" && !showResolved ? "No discussions yet" : "No discussions match these filters";
}

/** The place text of a side chat row that is not nested under its parent; `null` for a nested row or any other. */
function sideChatPlaceOf(entry: DiscussionEntry): string | null {
  return entry.depth === 1 ? null : sideChatPlace(entry);
}

/** The row of an unposted discussion: the first line of what is written so far, or "New discussion". */
function DraftRow({
  draft,
  depth,
  lastSideChat,
  sidePlace,
}: {
  draft: Draft;
  depth: 0 | 1;
  /** A nested side chat that ends its parent's branch. */
  lastSideChat: boolean;
  /** A side chat's place when it is not nested under its parent. */
  sidePlace: string | null;
}) {
  const snapshot = useComposerSnapshot(useComposerSession(draft));
  const anchor = useDraftAnchors().get(draft.id);
  const place = draft.side_chat_parent === null ? rowPlace(draft.scope, anchor) : sidePlace;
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
    <div
      className="discussion-row"
      data-draft=""
      data-depth={depth || undefined}
      data-last-side-chat={lastSideChat || undefined}
    >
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
