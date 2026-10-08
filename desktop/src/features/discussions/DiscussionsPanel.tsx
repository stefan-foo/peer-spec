import { type KeyboardEvent, useRef, useState } from "react";

import { Button, Icon, SplitView } from "../../components";
import { DiscussionList } from "./DiscussionList";
import { useDiscussions } from "./DiscussionsContext";
import { attachmentOf, rowLocation } from "./discussionModel";
import { DiscussionThread } from "./DiscussionThread";
import { UnpostedDiscussion } from "./UnpostedDiscussion";

import "./discussions.css";

/** The smallest the pane can be: the list's minimum and the thread's minimum. */
export const discussionsPaneMinimum = 480;

/** The id of the toolbar button that shows and hides the pane; Escape returns focus to it. */
export const discussionsToggleId = "discussions-toggle";

/**
 * The Discussions pane beside the reader (`conversations-review.md` §2): the list on the left and
 * the open discussion on the right. Escape closes it, unless a find bar, a dialog or a menu took the
 * key first. An inline discussion the list showed at its passage is not repeated here: the thread
 * column says where it is and offers to open it here instead. `onOpenDocument` selects a document a
 * message links to.
 */
export function DiscussionsPanel({
  onOpenDocument,
}: {
  onOpenDocument: (specificationId: string, path: string) => void;
}) {
  const { specificationId, panelOpen, setPanelOpen, selectedId, selectedAtPassage, selectedDraftId, drafts } =
    useDiscussions();
  // An unposted discussion (a composer without a message yet) takes the thread's place.
  const unposted = drafts.drafts.find(
    (draft) => draft.id === selectedDraftId && draft.conversation_id === null,
  );
  const panel = useRef<HTMLElement>(null);
  // Nothing is read before the pane is first shown; after that it stays mounted, hidden.
  const [opened, setOpened] = useState(panelOpen);
  if (panelOpen && !opened) setOpened(true);

  const handleKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    const inDialog = event.target instanceof Element && event.target.closest("dialog") !== null;
    if (event.key === "Escape" && !event.defaultPrevented && !inDialog) {
      event.preventDefault();
      setPanelOpen(false);
      document.getElementById(discussionsToggleId)?.focus();
    }
  };

  if (!opened) return null;

  return (
    <section ref={panel} className="discussions" aria-label="Discussions" onKeyDown={handleKeyDown}>
      {specificationId === null ? (
        <p className="empty-state discussions-unselected">Select a specification to see its discussions</p>
      ) : (
        <SplitView
          orientation="horizontal"
          panes={[
            {
              id: "discussion-list",
              label: "Discussion list",
              defaultSize: 260,
              minSize: 180,
              maxSize: 360,
              content: <DiscussionList />,
            },
            {
              id: "discussion-thread",
              label: "Discussion",
              minSize: 300,
              content:
                unposted !== undefined ? (
                  <UnpostedDiscussion key={unposted.id} draft={unposted} />
                ) : selectedAtPassage && selectedId !== null ? (
                  <ShownAtPassage conversationId={selectedId} />
                ) : (
                  <DiscussionThread
                    conversationId={selectedId}
                    presentation="pane"
                    shown={panelOpen}
                    scope={panel}
                    onOpenDocument={onOpenDocument}
                  />
                ),
            },
          ]}
        />
      )}
    </section>
  );
}

/**
 * The thread column while the selected inline discussion is shown as its card at the passage: where
 * it is, Show in document to bring the passage back into view, and Open here to read it in the pane.
 */
function ShownAtPassage({ conversationId }: { conversationId: string }) {
  const discussions = useDiscussions();
  const anchor = discussions.anchors.anchors.get(conversationId);
  const location = rowLocation(anchor, anchor === undefined ? undefined : attachmentOf(anchor));
  return (
    <div className="discussion-at-passage" role="status">
      <Icon name="inlineDiscussion" size={24} />
      <p className="discussion-at-passage-text">
        Open at its passage{location === null ? "" : ` in ${location}`}
      </p>
      <span className="discussion-at-passage-actions">
        <Button
          size="small"
          onClick={() => {
            discussions.showInDocument(conversationId);
          }}
        >
          <Icon name="showInDocument" size={12} />
          Show in document
        </Button>
        <Button
          size="small"
          onClick={() => {
            discussions.openDiscussion(conversationId);
          }}
        >
          Open here
        </Button>
      </span>
    </div>
  );
}
