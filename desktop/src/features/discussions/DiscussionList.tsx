import { useState } from "react";

import {
  Button,
  Icon,
  InfoButton,
  InlineNotice,
  PopUpButton,
  SelectableList,
  useMinuteClock,
} from "../../components";
import type { DiscussionFilter, DiscussionSummary, Draft } from "../../generated/bindings";
import { useComposerSession, useComposerSnapshot } from "../composer/ComposerSessions";
import { useQueuePositions } from "../editing/QueueBadge";
import { PostedDiscussionRow } from "./DiscussionRow";
import { useDiscussions } from "./DiscussionsContext";
import { attachmentOf, emptyListText, rowIcon, statusFilters } from "./discussionModel";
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
 * status filter, the rows and More discussions. One list holds the specification's global and
 * inline discussions together (`discussions-direction.md` item 2): the core orders, filters and
 * pages them across both scopes (`All`), and each row shows its kind as its icon and, for an
 * inline discussion, the file and lines where the core finds its passage now. Selecting an inline
 * discussion whose passage is located shows it there (the reader scrolls to the block and opens
 * its card) instead of repeating the thread in the pane; one that cannot be located opens in the
 * pane, where it can be reattached. Unposted discussions (composers without a message yet,
 * including those saved before a restart) come first, as in the native list; they are new and
 * open, so they appear under All and Open only. New starts a specification-wide one.
 */
export function DiscussionList() {
  const discussions = useDiscussions();
  const { specificationId, filter, selectedId, selectedDraftId, anchors, drafts } = discussions;
  const list = useDiscussionList(specificationId, "All", filter);
  const queuePositions = useQueuePositions(specificationId);
  const now = useMinuteClock();
  const [resolvingAll, setResolvingAll] = useState(false);

  const showsDrafts = filter === "All" || filter === "Open";
  const entries: Entry[] = [
    ...(showsDrafts
      ? drafts.drafts
          .filter((draft) => draft.conversation_id === null)
          .map((draft): Entry => ({ kind: "draft", draft }))
      : []),
    ...list.items.map((summary): Entry => ({ kind: "posted", summary })),
  ];

  const selectPosted = (id: string) => {
    const summary = list.items.find((item) => item.id === id);
    const anchor = anchors.anchors.get(id);
    const located =
      summary?.scope === "Inline" && anchor !== undefined && attachmentOf(anchor).kind === "attached";
    if (located) discussions.selectAtPassage(id);
    else discussions.select(id);
  };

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
            title="Resolve all open discussions of the specification, global and inline"
            onClick={() => {
              setResolvingAll(true);
            }}
          >
            <Icon name="selected" size={12} />
            Resolve all
          </Button>
        </div>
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
      {anchors.failure !== null && (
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
          else selectPosted(id);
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
                  <Button
                    size="small"
                    disabled={specificationId === null}
                    onClick={discussions.newDiscussion}
                  >
                    New discussion
                  </Button>
                  <InfoButton
                    title="About inline discussions"
                    details="To discuss a passage, hover a paragraph in the document and choose +."
                  />
                </span>
              )}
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
          scope="All"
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
