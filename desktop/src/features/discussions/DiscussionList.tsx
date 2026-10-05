import { useState } from "react";

import { Button, Icon, InlineNotice, PopUpButton, SegmentedControl, SelectableList } from "../../components";
import type { DiscussionFilter, DiscussionScope, DiscussionSummary } from "../../generated/bindings";
import { useDiscussions } from "./DiscussionsContext";
import {
  type Attachment,
  attachmentOf,
  displayTitle,
  rowIcon,
  rowStatus,
  scopes,
  statusFilters,
} from "./discussionModel";
import { ResolveAllDialog } from "./ResolveAllDialog";
import { useDiscussionList } from "./useDiscussionList";

/**
 * The list half of the Discussions pane (`conversations-review.md` §2): New and Resolve all, the
 * Global and Inline scopes, the status filter, the rows and More discussions. The core orders,
 * filters and pages the rows; each row shows what it reports (unread, resolved) and, for an inline
 * discussion, where the core currently finds its passage. New discussion starts a composer, which
 * the next increment adds, so the button is present and disabled.
 */
export function DiscussionList() {
  const discussions = useDiscussions();
  const { specificationId, scope, filter, selectedId, anchors } = discussions;
  const list = useDiscussionList(specificationId, scope, filter);
  const [resolvingAll, setResolvingAll] = useState(false);

  const attachmentOfRow = (summary: DiscussionSummary): Attachment | undefined => {
    const anchor = anchors.anchors.get(summary.id);
    return anchor === undefined ? undefined : attachmentOf(anchor);
  };

  return (
    <div className="discussion-list">
      <div className="discussion-list-header">
        <h2 className="discussion-list-title">Discussions</h2>
        <div className="discussion-list-actions">
          <Button
            size="small"
            disabled
            title="New global discussion (needs the composer, which is not available yet)"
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
        <label className="discussion-filter">
          <span>Show</span>
          <PopUpButton<DiscussionFilter>
            label="Show"
            size="small"
            options={statusFilters}
            value={filter}
            onChange={discussions.setFilter}
          />
        </label>
      </div>
      {list.failure !== null && (
        <div className="discussion-list-notice">
          <InlineNotice title="Couldn't load discussions">{list.failure}</InlineNotice>
        </div>
      )}
      {anchors.failure !== null && scope === "Inline" && (
        <div className="discussion-list-notice">
          <InlineNotice severity="warning" title="Some passages could not be located">
            {anchors.failure}
          </InlineNotice>
        </div>
      )}
      <SelectableList<DiscussionSummary>
        label="Discussions"
        items={list.items}
        getId={(summary) => summary.id}
        selectedId={selectedId ?? undefined}
        onSelect={discussions.select}
        emptyContent={
          list.loading ? (
            <span className="discussion-list-empty">Loading…</span>
          ) : (
            <span className="discussion-list-empty">
              <Icon name="discussions" size={24} />
              No discussions
            </span>
          )
        }
        renderItem={(summary) => {
          const attachment = attachmentOfRow(summary);
          const tone = summary.resolved
            ? "resolved"
            : attachment !== undefined && attachment.kind !== "attached"
              ? "problem"
              : "normal";
          return (
            <div className="discussion-row">
              <span className="discussion-row-icon" data-tone={tone}>
                <Icon name={rowIcon(summary.scope, attachment)} size={14} />
              </span>
              <span className="discussion-row-text">
                <span className="discussion-row-title">{displayTitle(summary.title)}</span>
                <span className="discussion-row-status">{rowStatus(summary, attachment)}</span>
              </span>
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
