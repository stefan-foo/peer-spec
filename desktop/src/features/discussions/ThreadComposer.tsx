import { useEffect, useState } from "react";

import { InlineNotice } from "../../components";
import type { Draft, Message, SubmitReceipt } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import type { Sharing } from "../collaboration/useSharing";
import { Composer, type ComposerPresentation } from "../composer/Composer";
import { useDiscussionScope, useOwnerDrafts } from "./DiscussionsContext";

/**
 * The reply composer under a posted discussion's thread, in every presentation (pane, floating
 * comment composer, detached page). The composer is the discussion's saved draft, or a new one the
 * first time the discussion is shown, so an unsent reply is still there after navigation and restart.
 */
export function ThreadComposer({
  conversationId,
  presentation,
  onPosted,
  transcript,
  sharing,
}: {
  conversationId: string;
  presentation: ComposerPresentation;
  /** Called once the core recorded a message; the thread reads the discussion again. */
  onPosted: (receipt: SubmitReceipt) => void;
  /** The discussion's messages as the thread loaded them (`undefined` until loaded), for the agent tag (SPEC-018 §4.1). */
  transcript: ReadonlyArray<Message> | undefined;
  /** The thread's reading of who shares the specification (`null` until read), so the composer reads none itself. */
  sharing: Sharing | null;
}) {
  const drafts = useOwnerDrafts();
  const { canComment } = useDiscussionScope();
  const [reply, setReply] = useState<
    { conversationId: string; draft: Draft } | { conversationId: string; failure: string } | null
  >(null);
  const { loaded, replyDraft } = drafts;

  useEffect(() => {
    // A Viewer of a joined specification reads only: no reply draft is started for them.
    if (!loaded || !canComment) return;
    let current = true;
    replyDraft(conversationId).then(
      (draft) => {
        if (current) setReply({ conversationId, draft });
      },
      (error: unknown) => {
        if (current) {
          setReply({
            conversationId,
            failure: `The composer could not be opened: ${describeFailure(error)}`,
          });
        }
      },
    );
    return () => {
      current = false;
    };
  }, [loaded, canComment, replyDraft, conversationId]);

  if (!canComment) {
    return (
      <div className="composer" data-presentation={presentation}>
        <p className="dialog-note">
          You can read this discussion. Ask the host for the Commenter role to reply.
        </p>
      </div>
    );
  }
  if (reply?.conversationId !== conversationId) return null;
  if ("failure" in reply) {
    return (
      <div className="composer" data-presentation={presentation}>
        <InlineNotice>{reply.failure}</InlineNotice>
      </div>
    );
  }
  return (
    <Composer
      draft={reply.draft}
      presentation={presentation}
      onPosted={onPosted}
      transcript={transcript}
      sharing={sharing}
    />
  );
}
