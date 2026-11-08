import { useCallback, useState } from "react";

import { InlineNotice } from "../../components";
import type { Draft } from "../../generated/bindings";
import { Composer } from "../composer/Composer";
import { useDiscussionActions, useDraftAnchors } from "./DiscussionsContext";
import { attachmentOf } from "./discussionModel";
import { PassageHeader, SourceEvidence, type SideChatOfThread, sideChatChrome } from "./DiscussionThread";
import { SideChatExcerpt } from "./SideChatExcerpt";
import { ThreadBar, type ThreadPanelControls } from "./ThreadBar";
import { useThreadColumnStyle } from "./useThreadColumnStyle";

/**
 * A discussion that has no message yet, shown in the Discussions panel: its composer, and for an
 * inline one the source passage it will be attached to. The first message the core records makes
 * it a discussion (`adoptPosted`), and the panel then shows that discussion in its place. Nothing
 * about it is saved until it has text, and an emptied one is forgotten when it is left. It has the
 * column width of a discussion with messages, so the composer does not change width when the first
 * message arrives.
 */
export function UnpostedDiscussion({
  draft,
  panel,
  sideChat,
}: {
  draft: Draft;
  /** Absent outside the panel; a side chat's card or column shows none of its controls. */
  panel: ThreadPanelControls | undefined;
  /** Set for an unposted side chat (SPEC-033): how it is shown, and the excerpt it is about. */
  sideChat?: SideChatOfThread;
}) {
  const discussions = useDiscussionActions();
  const [readingFailure, setReadingFailure] = useState<string | null>(null);
  const reportReadingFailure = useCallback((message: string) => {
    setReadingFailure(message);
  }, []);
  const columnStyle = useThreadColumnStyle(reportReadingFailure);
  const anchor = useDraftAnchors().get(draft.id);
  const attachment = anchor === undefined ? undefined : attachmentOf(anchor);
  const inline = draft.scope === "Inline";
  const parent = draft.side_chat_parent;
  const sideChatParts = sideChatChrome(sideChat, parent);
  // A side chat shown alone (its parent was deleted) still says where it came from.
  const showsExcerpt = parent !== null && (sideChat !== undefined || parent.parent_title === null);
  const showInDocument =
    inline && attachment?.kind === "attached" && panel !== undefined
      ? () => {
          panel.onExpandedChange(false);
          discussions.showDraftInDocument(draft.id);
        }
      : undefined;

  return (
    <div
      className="discussion-thread"
      data-presentation="pane"
      data-side-chat={sideChat?.form}
      style={columnStyle}
      onKeyDown={sideChatParts.onKeyDown}
    >
      <ThreadBar
        panel={panel}
        sideChat={sideChatParts.bar}
        title={<h2 className="discussion-title">New discussion</h2>}
      />
      {showsExcerpt && <SideChatExcerpt parent={parent} onReveal={sideChat?.onRevealInParent} />}
      {inline && anchor !== undefined && attachment !== undefined && (
        <PassageHeader
          anchor={anchor}
          attachment={attachment}
          viewerLabel={
            draft.viewer_contexts.find((context) => context.relative_path === anchor.original.relative_path)
              ?.label
          }
          onShowInDocument={showInDocument}
          tetherId={draft.id}
        />
      )}
      {inline && anchor !== undefined && <SourceEvidence anchor={anchor} onReattach={undefined} />}
      {readingFailure !== null && (
        <div className="discussion-thread-notices">
          <InlineNotice
            onDismiss={() => {
              setReadingFailure(null);
            }}
          >
            {readingFailure}
          </InlineNotice>
        </div>
      )}
      <p className="empty-state discussion-empty discussion-unposted-empty">No messages yet</p>
      <Composer draft={draft} presentation="pane" focusRequest={1} />
    </div>
  );
}
