import { Button, Icon } from "../../components";
import type { Draft } from "../../generated/bindings";
import { Composer } from "../composer/Composer";
import { useDiscussions } from "./DiscussionsContext";
import { attachmentOf } from "./discussionModel";
import { SourceEvidence } from "./DiscussionThread";

/**
 * A discussion that has no message yet, shown in the Discussions view: its composer, and for an
 * inline one the source passage it will be attached to. The first message the core records makes
 * it a discussion (`adoptPosted`), and the view then shows that discussion in its place. Nothing
 * about it is saved until it has text, and an emptied one is forgotten when it is left.
 */
export function UnpostedDiscussion({ draft }: { draft: Draft }) {
  const discussions = useDiscussions();
  const anchor = discussions.drafts.anchors.get(draft.id);
  const attachment = anchor === undefined ? undefined : attachmentOf(anchor);
  const inline = draft.scope === "Inline";

  return (
    <div className="discussion-thread" data-presentation="pane">
      <header className="discussion-thread-header">
        <div className="discussion-title-row">
          <h2 className="discussion-title">New discussion</h2>
        </div>
        {inline && attachment?.kind === "attached" && (
          <div className="discussion-actions">
            <Button
              size="small"
              title="Open this passage in the document"
              onClick={() => {
                discussions.showDraftInDocument(draft.id);
              }}
            >
              <Icon name="showInDocument" size={12} />
              Show in document
            </Button>
          </div>
        )}
      </header>
      {inline && anchor !== undefined && <SourceEvidence anchor={anchor} onReattach={undefined} />}
      <p className="empty-state discussion-empty discussion-unposted-empty">No messages yet</p>
      <Composer draft={draft} presentation="pane" focusRequest={1} />
    </div>
  );
}
