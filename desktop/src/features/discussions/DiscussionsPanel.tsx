import { type KeyboardEvent, useRef, useState } from "react";

import { SplitView } from "../../components";
import { DiscussionList } from "./DiscussionList";
import { useDiscussions } from "./DiscussionsContext";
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
 * key first. `onOpenDocument` selects a document a message links to.
 */
export function DiscussionsPanel({
  onOpenDocument,
}: {
  onOpenDocument: (specificationId: string, path: string) => void;
}) {
  const { specificationId, panelOpen, setPanelOpen, selectedId, selectedDraftId, drafts } = useDiscussions();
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
