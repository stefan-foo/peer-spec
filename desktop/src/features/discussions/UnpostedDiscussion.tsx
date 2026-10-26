import { useCallback, useEffect, useState } from "react";

import { InlineNotice } from "../../components";
import type { Draft } from "../../generated/bindings";
import { Composer } from "../composer/Composer";
import { useComposerSession, useComposerSnapshot } from "../composer/ComposerSessions";
import { ownAgent } from "../composer/recipient";
import { useDiscussionActions, useDraftAnchors } from "./DiscussionsContext";
import { attachmentOf } from "./discussionModel";
import { PassageHeader, SourceEvidence } from "./DiscussionThread";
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
export function UnpostedDiscussion({ draft, panel }: { draft: Draft; panel: ThreadPanelControls }) {
  const discussions = useDiscussionActions();
  const [readingFailure, setReadingFailure] = useState<string | null>(null);
  const reportReadingFailure = useCallback((message: string) => {
    setReadingFailure(message);
  }, []);
  const columnStyle = useThreadColumnStyle(reportReadingFailure);
  const anchor = useDraftAnchors().get(draft.id);
  const attachment = anchor === undefined ? undefined : attachmentOf(anchor);
  const inline = draft.scope === "Inline";
  // Design a screen… (REQ-187.1) is a request to your own agent, set once the draft is loaded.
  const session = useComposerSession(draft);
  const { loaded, designScreen, to } = useComposerSnapshot(session);
  const toKind = to.kind;
  useEffect(() => {
    if (loaded && designScreen && toKind !== "own_agent") session.setTo(ownAgent);
  }, [loaded, designScreen, toKind, session]);
  const showInDocument =
    inline && attachment?.kind === "attached"
      ? () => {
          panel.onExpandedChange(false);
          discussions.showDraftInDocument(draft.id);
        }
      : undefined;

  return (
    <div className="discussion-thread" data-presentation="pane" style={columnStyle}>
      <ThreadBar
        panel={panel}
        title={<h2 className="discussion-title">{designScreen ? "Design a screen" : "New discussion"}</h2>}
      />
      {inline && anchor !== undefined && attachment !== undefined && (
        <PassageHeader
          anchor={anchor}
          attachment={attachment}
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
      <Composer
        draft={draft}
        presentation="pane"
        focusRequest={1}
        {...(designScreen ? { placeholder: "Describe the screen" } : {})}
      />
    </div>
  );
}
