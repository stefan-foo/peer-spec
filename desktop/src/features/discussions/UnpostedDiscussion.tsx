import { useCallback, useState } from "react";

import { Button, Icon, IconButton, InlineNotice, ModalDialog } from "../../components";
import type { Draft } from "../../generated/bindings";
import { discardInlineDraft } from "../../ipc/composer";
import { describeFailure } from "../../ipc/host";
import { Composer } from "../composer/Composer";
import { useComposerSession, useComposerSnapshot } from "../composer/ComposerSessions";
import { useDiscussionActions, useDraftAnchors } from "./DiscussionsContext";
import { attachmentOf } from "./discussionModel";
import { PassageHeader, SourceEvidence, type SideChatOfThread, sideChatChrome } from "./DiscussionThread";
import { SideChatExcerpt } from "./SideChatExcerpt";
import { ThreadBar, type ThreadPanelControls } from "./ThreadBar";
import { useThreadColumnStyle } from "./useThreadColumnStyle";

/** A retained passage or side chat occupies the single inline slot across windows.
 * Back leaves that work intact. Discard requires confirmation of the displayed revision. */
function DiscardDraft({ draft }: { draft: Draft }) {
  const session = useComposerSession(draft);
  const state = useComposerSnapshot(session);
  const [revision, setRevision] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const blocked =
    !state.loaded ||
    state.draft.conversation_id !== null ||
    state.posting ||
    state.submissionPending ||
    state.unsaved ||
    state.saveFailure !== null ||
    state.pendingAttachments.length > 0 ||
    state.refinement.kind === "running";
  const changed = revision !== null && revision !== state.draft.revision;
  const close = () => {
    setRevision(null);
    setFailure(null);
    setBusy(false);
  };
  const confirm = () => {
    if (busy || blocked || changed || revision === null || session.getSnapshot() !== state) return;
    setBusy(true);
    discardInlineDraft(draft.id, revision).then(close, (error: unknown) => {
      setFailure(describeFailure(error));
      setBusy(false);
    });
  };

  return (
    <>
      <IconButton
        variant="borderless"
        size="small"
        label="Discard draft"
        icon={<Icon name="delete" />}
        disabled={blocked || busy}
        onClick={() => {
          setRevision(state.draft.revision);
        }}
      />
      {revision !== null && (
        <ModalDialog title="Discard draft?" onCancel={close} busy={busy}>
          <div className="dialog-form">
            <p className="dialog-note">
              This removes the unsent message, its attachments and any saved context from all windows.
            </p>
            {changed ? (
              <InlineNotice>The draft changed. Review it again before discarding.</InlineNotice>
            ) : failure !== null ? (
              <InlineNotice>{failure}</InlineNotice>
            ) : null}
            <div className="dialog-actions">
              <Button autoFocus disabled={busy} onClick={close}>
                Cancel
              </Button>
              <Button variant="destructive" disabled={busy || blocked || changed} onClick={confirm}>
                Discard
              </Button>
            </div>
          </div>
        </ModalDialog>
      )}
    </>
  );
}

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
        actions={inline || parent !== null ? <DiscardDraft key={draft.id} draft={draft} /> : null}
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
