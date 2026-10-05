import { type RefObject, useCallback, useEffect, useMemo, useRef, useState } from "react";

import { Button, Icon, IconButton, InlineNotice } from "../../components";
import type { DiscussionAnchor } from "../../generated/bindings";
import {
  exportDiscussion,
  markConversationRead,
  renameConversation,
  setConversationResolved,
} from "../../ipc/discussions";
import { listDocuments } from "../../ipc/documents";
import { describeFailure } from "../../ipc/host";
import { ContentSurface } from "../reader/ContentSurface";
import { FindBar, type FindTarget } from "../reader/FindBar";
import { type ReaderControls, useReaderControls } from "../reader/ReaderControls";
import { transcriptKey } from "../reader/readerState";
import { DeleteDiscussionDialog } from "./DeleteDiscussionDialog";
import { useDiscussions } from "./DiscussionsContext";
import { attachmentOf, displayTitle } from "./discussionModel";
import { EditMessageDialog } from "./EditMessageDialog";
import { transcriptMarkup } from "./transcriptMarkup";
import { useTranscript } from "./useTranscript";

/** The part of an original revision digest the native app shows. */
const shownRevisionCharacters = 8;

/**
 * The thread half of the Discussions pane (`conversations-review.md` §3, §5, §9): the title with
 * Rename, the actions (Show in document, Edit comment, Copy, Resolve or Reopen, Delete), for an
 * inline discussion its source evidence and attachment with Reattach, a find bar, and the
 * transcript. All messages are one document in the shared content surface, so find, selection and
 * the reading position work across them; the reading position of each discussion is kept while
 * another is shown. Opening a discussion acknowledges the messages read, which the core turns into
 * the list's unread state. Composing and sending are the next increment.
 */
export function DiscussionThread({
  onOpenDocument,
  panel,
}: {
  onOpenDocument: (specificationId: string, path: string) => void;
  /** The pane element, so Ctrl+F finds in the thread only while focus is inside it. */
  panel: RefObject<HTMLElement | null>;
}) {
  const discussions = useDiscussions();
  const { specificationId, selectedId, anchors, panelOpen } = discussions;
  const state = useTranscript(selectedId);
  const controls = useReaderControls();
  const { transcript } = state;
  const conversation = transcript?.snapshot.conversation ?? null;
  const anchor: DiscussionAnchor | undefined =
    selectedId === null ? undefined : anchors.anchors.get(selectedId);
  const attachment = anchor === undefined ? undefined : attachmentOf(anchor);

  const [actionFailure, setActionFailure] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [find, setFind] = useState<ReaderControls["find"]>({ open: false, focusRequest: 0, step: null });
  const [findTarget, setFindTarget] = useState<FindTarget | null>(null);

  // Another discussion starts without the previous one's transient state.
  const [stateFor, setStateFor] = useState(selectedId);
  if (stateFor !== selectedId) {
    setStateFor(selectedId);
    setActionFailure(null);
    setRenaming(null);
    setEditing(false);
    setDeleting(false);
    setFind((current) => ({ ...current, open: false }));
  }

  // Ctrl+F, Ctrl+G and Ctrl+Shift+G act on the discussion while focus is in this pane; elsewhere
  // they act on the document.
  const { setFindOverride } = controls;
  useEffect(() => {
    setFindOverride((request) => {
      const inside = panelOpen && panel.current?.contains(document.activeElement) === true;
      if (!inside || selectedId === null) return false;
      setFind((current) =>
        request !== "open" && current.open
          ? { ...current, step: { serial: (current.step?.serial ?? 0) + 1, direction: request } }
          : { ...current, open: true, focusRequest: current.focusRequest + 1 },
      );
      return true;
    });
    return () => {
      setFindOverride(null);
    };
  }, [setFindOverride, panelOpen, panel, selectedId]);

  // The messages of an open discussion are acknowledged as read once they are shown.
  const acknowledged = useRef<string | null>(null);
  const readVersion = conversation?.read_message_version;
  const messageVersion = conversation?.message_version;
  useEffect(() => {
    if (
      !panelOpen ||
      selectedId === null ||
      readVersion === undefined ||
      messageVersion === undefined ||
      readVersion >= messageVersion
    ) {
      return;
    }
    const token = `${selectedId}:${String(messageVersion)}`;
    if (acknowledged.current === token) return;
    acknowledged.current = token;
    markConversationRead(selectedId, messageVersion).catch((error: unknown) => {
      acknowledged.current = null;
      setActionFailure(`The discussion could not be marked as read: ${describeFailure(error)}`);
    });
  }, [panelOpen, selectedId, readVersion, messageVersion]);

  // The messages keep their identity across a reading that found no change, so the transcript is
  // rendered again only when a message did.
  const messages = transcript?.messages;
  const content = useMemo(
    () =>
      selectedId === null || messages === undefined || messages.length === 0
        ? null
        : { document: transcriptKey(selectedId), markup: transcriptMarkup(messages) },
    [selectedId, messages],
  );

  // A link in a message to another document of the specification.
  const openLink = useCallback(
    (path: string) => {
      if (specificationId === null) return;
      listDocuments(specificationId).then(
        (entries) => {
          if (entries.some((entry) => entry.relative_path === path)) {
            onOpenDocument(specificationId, path);
          } else {
            setActionFailure(`The linked path is not in this specification's document inventory: ${path}`);
          }
        },
        (error: unknown) => {
          setActionFailure(describeFailure(error));
        },
      );
    },
    [specificationId, onOpenDocument],
  );
  const noReveal = useCallback(() => undefined, []);

  if (selectedId === null) {
    return (
      <div className="discussion-thread discussion-thread-empty">
        <p className="empty-state">Choose a discussion</p>
      </div>
    );
  }

  const run = (action: () => Promise<unknown>) => {
    setActionFailure(null);
    action().then(
      () => {
        state.reload();
      },
      (error: unknown) => {
        setActionFailure(describeFailure(error));
      },
    );
  };

  const editableId = transcript?.snapshot.editable_message_id ?? null;
  const editable =
    editableId === null ? undefined : transcript?.messages.find((message) => message.id === editableId);

  const copyDiscussion = () => {
    setActionFailure(null);
    exportDiscussion(selectedId)
      .then((markdown) => navigator.clipboard.writeText(markdown))
      .catch((error: unknown) => {
        setActionFailure(
          error instanceof Error && error.name === "NotAllowedError"
            ? "The clipboard could not accept this discussion."
            : `The discussion could not be copied: ${describeFailure(error)}`,
        );
      });
  };

  const saveTitle = () => {
    if (conversation === null || renaming === null) return;
    const title = renaming.trim();
    setRenaming(null);
    if (title === "" || title === conversation.title) return;
    run(() => renameConversation(conversation.id, conversation.title, title));
  };

  return (
    <div className="discussion-thread">
      <header className="discussion-thread-header">
        <div className="discussion-title-row">
          {renaming !== null ? (
            <form
              className="discussion-rename"
              onSubmit={(event) => {
                event.preventDefault();
                saveTitle();
              }}
            >
              <input
                type="text"
                aria-label="Discussion title"
                value={renaming}
                autoFocus
                onChange={(event) => {
                  setRenaming(event.target.value);
                }}
                onKeyDown={(event) => {
                  if (event.key === "Escape") {
                    event.preventDefault();
                    setRenaming(null);
                  }
                }}
              />
              <Button size="small" variant="prominent" onClick={saveTitle}>
                Save
              </Button>
              <Button
                size="small"
                onClick={() => {
                  setRenaming(null);
                }}
              >
                Cancel
              </Button>
            </form>
          ) : (
            <>
              <h2 className="discussion-title" title={conversation?.title}>
                {conversation === null ? "" : displayTitle(conversation.title)}
              </h2>
              <IconButton
                variant="borderless"
                size="small"
                label="Rename discussion"
                icon={<Icon name="rename" size={12} />}
                disabled={conversation === null}
                onClick={() => {
                  setRenaming(conversation?.title ?? "");
                }}
              />
            </>
          )}
        </div>
        <div className="discussion-actions">
          {attachment?.kind === "attached" && (
            <Button
              size="small"
              title="Open this discussion at its passage in the document"
              onClick={() => {
                discussions.showInDocument(selectedId);
              }}
            >
              <Icon name="showInDocument" size={12} />
              Show in document
            </Button>
          )}
          <span className="discussion-actions-spacer" />
          {editable !== undefined && (
            <Button
              size="small"
              title="Edit your last comment"
              onClick={() => {
                setEditing(true);
              }}
            >
              Edit comment
            </Button>
          )}
          <IconButton
            size="small"
            label="Copy complete discussion as Markdown"
            icon={<Icon name="copy" size={12} />}
            onClick={copyDiscussion}
          />
          {conversation !== null && (
            <Button
              size="small"
              title={
                conversation.resolved
                  ? "Reopen this discussion"
                  : "Resolve this discussion without changing source files"
              }
              onClick={() => {
                run(() => setConversationResolved(conversation, !conversation.resolved));
              }}
            >
              <Icon name={conversation.resolved ? "reopen" : "selected"} size={12} />
              {conversation.resolved ? "Reopen" : "Resolve"}
            </Button>
          )}
          <IconButton
            size="small"
            label="Delete discussion"
            icon={<Icon name="delete" size={12} />}
            onClick={() => {
              setDeleting(true);
            }}
          />
        </div>
      </header>
      {anchor !== undefined && conversation !== null && specificationId !== null && (
        <SourceEvidence
          anchor={anchor}
          onReattach={() => {
            discussions.beginReattach({
              conversationId: conversation.id,
              specificationId,
              anchorVersion: anchor.attachment_version,
            });
          }}
        />
      )}
      {(state.failure !== null || actionFailure !== null) && (
        <div className="discussion-thread-notices">
          {state.failure !== null && (
            <InlineNotice title="Couldn't load the discussion">{state.failure}</InlineNotice>
          )}
          {actionFailure !== null && (
            <InlineNotice
              onDismiss={() => {
                setActionFailure(null);
              }}
            >
              {actionFailure}
            </InlineNotice>
          )}
        </div>
      )}
      {find.open && (
        <FindBar
          label="Find in discussion"
          target={findTarget}
          focusRequest={find.focusRequest}
          stepRequest={find.step}
          onClose={() => {
            setFind((current) => ({ ...current, open: false }));
          }}
        />
      )}
      {transcript !== null && transcript.messages.length === 0 && (
        <p className="empty-state discussion-empty">No messages yet</p>
      )}
      <div className="discussion-transcript-area" data-empty={content === null || undefined}>
        <ContentSurface
          title="Discussion"
          content={content}
          hidden={content === null}
          zoom={controls.zoom}
          positions={controls.positions}
          reveal={null}
          onRevealed={noReveal}
          onOpenDocument={openLink}
          onFindTarget={setFindTarget}
          startAt="end"
        />
      </div>
      {editing && editable !== undefined && (
        <EditMessageDialog
          message={editable}
          onSaved={() => {
            setEditing(false);
            state.reload();
          }}
          onClose={() => {
            setEditing(false);
          }}
        />
      )}
      {deleting && (
        <DeleteDiscussionDialog
          conversationId={selectedId}
          onDeleted={() => {
            setDeleting(false);
            discussions.select(null);
          }}
          onClose={() => {
            setDeleting(false);
          }}
        />
      )}
    </div>
  );
}

/**
 * An inline discussion's source: its exact selected passage and original revision, and where the
 * core finds the passage now. A passage the core cannot place is a visible warning with Reattach,
 * which asks the reader for a new block (the core appends it as evidence).
 */
function SourceEvidence({ anchor, onReattach }: { anchor: DiscussionAnchor; onReattach: () => void }) {
  const attachment = attachmentOf(anchor);
  const original = anchor.original;
  return (
    <div className="discussion-source">
      {attachment.kind !== "attached" && (
        <InlineNotice
          severity="warning"
          title={attachment.kind === "unattached" ? "Unattached" : "Source unavailable"}
        >
          {attachment.kind === "unattached"
            ? `This discussion no longer matches the document: ${attachment.reason}.`
            : attachment.message}
          <span className="discussion-source-action">
            <Button
              size="small"
              onClick={onReattach}
              title="Select a new passage to reattach this discussion"
            >
              <Icon name="unattached" size={12} />
              Reattach
            </Button>
          </span>
        </InlineNotice>
      )}
      <details className="discussion-source-details">
        <summary>{`Source: ${original.relative_path}`}</summary>
        <pre className="discussion-source-text">{original.selected_source}</pre>
        <p className="discussion-source-caption">
          {`Original revision: ${original.original_revision.slice(0, shownRevisionCharacters)}`}
        </p>
        <div className="discussion-source-status">
          <Icon name={attachment.kind === "attached" ? "attached" : "unattached"} size={12} />
          <span>
            {attachment.kind === "attached"
              ? "Attached to current source"
              : attachment.kind === "unattached"
                ? `Unattached: ${attachment.reason}`
                : `Source unavailable: ${attachment.message}`}
          </span>
          {attachment.kind === "attached" && (
            <Button
              size="small"
              onClick={onReattach}
              title="Select a new passage to reattach this discussion"
            >
              Reattach
            </Button>
          )}
        </div>
      </details>
    </div>
  );
}
