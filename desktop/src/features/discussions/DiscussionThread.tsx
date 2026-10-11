import { type ReactNode, type RefObject, useCallback, useEffect, useMemo, useRef, useState } from "react";

import { Button, Icon, IconButton, InlineNotice, useFocusAfterBusy, useMinuteClock } from "../../components";
import { startOfLocalDay } from "../../components/localTime";
import { useOpenDocument } from "../../app/OpenDocuments";
import type { Conversation, DiscussionAnchor } from "../../generated/bindings";
import { retryMessage } from "../../ipc/collaboration";
import {
  exportDiscussion,
  markConversationRead,
  openDiscussionWindow,
  renameConversation,
  setConversationResolved,
} from "../../ipc/discussions";
import { listDocuments } from "../../ipc/documents";
import { describeFailure } from "../../ipc/host";
import { currentPlatform } from "../../theme/platform";

import { ContentSurface } from "../reader/ContentSurface";
import { FindBar, type FindTarget } from "../reader/FindBar";
import { type ReaderControls, useReaderControls } from "../reader/ReaderControls";
import { transcriptKey } from "../reader/readerState";
import { CreationProposals } from "../review/CreationProposals";
import { ProposalSuggestions } from "../review/ProposalSuggestions";
import { DeleteDiscussionDialog } from "./DeleteDiscussionDialog";
import { useDiscussions } from "./DiscussionsContext";
import { type Attachment, attachmentOf, displayTitle, rowLocation } from "./discussionModel";
import { EditMessageDialog } from "./EditMessageDialog";
import { ThreadComposer } from "./ThreadComposer";
import { transcriptMarkup, unsentMessages } from "./transcriptMarkup";
import { useReadAcknowledgement } from "./useReadAcknowledgement";
import { useTranscript } from "./useTranscript";
import { useTranscriptWork } from "./useTranscriptWork";

/** The part of an original revision digest the native app shows. */
const shownRevisionCharacters = 8;

/** Show in document's shortcut in the Discussions view (`DiscussionsView` handles it). */
const showInDocumentShortcut = currentPlatform === "macos" ? "⌥Return" : "Alt+Enter";

/** How long "Copied" stays after copying the discussion. */
const copiedStatusMilliseconds = 2000;

/** The tallest the transcript of an inline card grows before it scrolls (`conversations-review.md` §4). */
const inlineTranscriptMaximumHeight = 250;

/**
 * Where a thread is shown; the presentations share this component, as the native editor does.
 * `pane` is the thread column of the Discussions view; it and the detached window's page are the
 * standard presentation (title, actions, source evidence, transcript); the card is the compact one.
 */
export type ThreadPresentation = "pane" | "inline" | "page";

/** What an inline card adds around its thread: the card's own header actions and block tabs. */
export interface InlineThreadChrome {
  /** Closes the card (the header's close button). */
  onClose: () => void;
  /** Opens the discussion in the Discussions view, where renaming, copying and its source are. */
  onOpenInDiscussions: () => void;
  /** The tab strip of the discussions on the same block, when there are several. */
  tabs: ReactNode;
  /** The thread is read and shown, so the card can be revealed at its measured height. */
  onReady: () => void;
}

/** What the detached window adds around its thread: what the window does when the discussion changes. */
export interface PageThreadChrome {
  /** The discussion no longer exists (it was deleted); the window has nothing left to show. */
  onGone: () => void;
  /** The discussion’s current title, for the window's title. */
  onTitle: (title: string) => void;
}

/**
 * One discussion’s thread (`conversations-review.md` §3, §4, §5, §9), in the Discussions view, in
 * a detached window or in the inline card under its block. The view shows the title with Rename,
 * the actions (Edit comment, Copy, Open in window, Resolve or Reopen, Delete), for a block
 * discussion the quoted passage with its location and Show in document (Alt+Enter, which switches
 * to Document and opens the card at the block), its source evidence and attachment with Reattach,
 * a find bar, and the transcript. The card shows a compact
 * header (close, Resolve or Reopen, Delete, Open in Discussions, Open in window), the block's tabs, a find bar and a transcript at most
 * 250 px tall. All messages are one document in the shared content surface, so find, selection and
 * the reading position work across them; the reading position of each discussion is kept while
 * another is shown. A discussion is acknowledged as read once its newest message was seen
 * (`useReadAcknowledgement`), which the core turns into the list's unread state. The detached window shows the pane's thread over the full window, as the
 * native app's discussion window does, without what needs the main window's reader (Show in
 * document, Reattach, document links). Under the transcript of every presentation are the
 * discussion’s proposed specifications (`CreationProposals`, from Agent turns in a project
 * discussion), its suggestions (`ProposalSuggestions`) and its composer (`ThreadComposer`), where a
 * reply is written, saved and sent.
 */
export function DiscussionThread({
  conversationId: selectedId,
  presentation,
  shown,
  scope,
  onOpenDocument,
  inline,
  page,
}: {
  /** The discussion to show; `null` shows an empty thread. */
  conversationId: string | null;
  presentation: ThreadPresentation;
  /** Whether the thread is on screen; only a shown thread can acknowledge its messages as read. */
  shown: boolean;
  /** The element around the thread, so Ctrl+F finds in the thread only while focus is inside it. */
  scope: RefObject<HTMLElement | null>;
  /** Selects a document in the main window; absent in the detached window, which has no reader. */
  onOpenDocument?: (specificationId: string, path: string) => void;
  /** Required for the `inline` presentation. */
  inline?: InlineThreadChrome;
  /** Required for the `page` presentation. */
  page?: PageThreadChrome;
}) {
  const discussions = useDiscussions();
  const { specificationId, anchors } = discussions;
  const state = useTranscript(selectedId);
  const [contentHeight, setContentHeight] = useState<number | null>(null);
  const controls = useReaderControls();
  const { transcript } = state;
  const work = useTranscriptWork(selectedId, transcript?.messages);
  const conversation = transcript?.snapshot.conversation ?? null;
  const standard = presentation !== "inline";
  // The detached window's page has no heading above the discussion, so its title is the page's h1.
  const Title = presentation === "page" ? "h1" : "h2";
  const anchor: DiscussionAnchor | undefined =
    selectedId === null ? undefined : anchors.anchors.get(selectedId);
  const attachment = anchor === undefined ? undefined : attachmentOf(anchor);
  useOpenDocument(
    shown && specificationId !== null && attachment?.kind === "attached"
      ? {
          specification_id: specificationId,
          relative_path: attachment.path,
          revision: attachment.revision,
        }
      : null,
  );

  const [actionFailure, setActionFailure] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [find, setFind] = useState<ReaderControls["find"]>({ open: false, focusRequest: 0, step: null });
  const [findTarget, setFindTarget] = useState<FindTarget | null>(null);
  // Resolve and Reopen wait for the core; Copy says it worked for a moment.
  const [resolving, setResolving] = useState(false);
  useFocusAfterBusy(resolving);
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => {
      setCopied(false);
    }, copiedStatusMilliseconds);
    return () => {
      window.clearTimeout(timer);
    };
  }, [copied]);
  // Closing the rename field puts focus back on the Rename button that opened it.
  const renameButton = useRef<HTMLButtonElement>(null);
  const restoreRenameFocus = useRef(false);
  useEffect(() => {
    if (renaming === null && restoreRenameFocus.current) {
      restoreRenameFocus.current = false;
      renameButton.current?.focus();
    }
  }, [renaming]);
  const closeRename = () => {
    restoreRenameFocus.current = true;
    setRenaming(null);
  };

  // Another discussion starts without the previous one's transient state.
  const [stateFor, setStateFor] = useState(selectedId);
  if (stateFor !== selectedId) {
    setStateFor(selectedId);
    setActionFailure(null);
    setRenaming(null);
    setEditing(false);
    setDeleting(false);
    setCopied(false);
    setFind((current) => ({ ...current, open: false }));
  }

  // Ctrl+F, Ctrl+G and Ctrl+Shift+G act on the discussion while focus is in it; elsewhere they act
  // on the document. The detached window has no other document: they always act on its thread.
  const { addFindOverride } = controls;
  useEffect(
    () =>
      addFindOverride((request) => {
        const inside =
          shown && (presentation === "page" || scope.current?.contains(document.activeElement) === true);
        if (!inside || selectedId === null) return false;
        setFind((current) =>
          request !== "open" && current.open
            ? { ...current, step: { serial: (current.step?.serial ?? 0) + 1, direction: request } }
            : { ...current, open: true, focusRequest: current.focusRequest + 1 },
        );
        return true;
      }),
    [addFindOverride, shown, presentation, scope, selectedId],
  );

  // The detached window follows its discussion: a deleted one leaves it nothing to show, and a
  // rename is the window's title.
  const onGone = page?.onGone;
  useEffect(() => {
    if (state.gone) onGone?.();
  }, [state.gone, onGone]);
  const onTitle = page?.onTitle;
  const title = conversation?.title;
  useEffect(() => {
    if (title !== undefined) onTitle?.(displayTitle(title));
  }, [title, onTitle]);

  // The messages keep their identity across a reading that found no change, so the transcript is
  // rendered again only when a message did, or when a new day changes what "today" means.
  const messages = transcript?.messages;
  const now = useMinuteClock();
  const day = startOfLocalDay(now.getTime());
  const content = useMemo(
    () =>
      selectedId === null || messages === undefined || messages.length === 0
        ? null
        : {
            document: transcriptKey(selectedId),
            markup: transcriptMarkup(messages, new Date(day), work?.work),
          },
    [selectedId, messages, day, work?.work],
  );
  // The person's own messages the host refused, each offered again under the transcript.
  const unsent = useMemo(() => (messages === undefined ? [] : unsentMessages(messages)), [messages]);
  const [retrying, setRetrying] = useState<string | null>(null);

  // The discussion is acknowledged as read once its newest message was seen (the end of the
  // transcript in view, in a focused window, after a short dwell), not when it is merely selected.
  // A report about earlier content does not count: new content starts unseen, and the surface
  // reports afresh for it.
  const [endVisible, setEndVisible] = useState(false);
  const [endFor, setEndFor] = useState(content);
  if (endFor !== content) {
    setEndFor(content);
    setEndVisible(false);
  }
  useReadAcknowledgement({
    shown,
    conversationId: selectedId,
    readVersion: conversation?.read_message_version,
    messageVersion: conversation?.message_version,
    endVisible,
    onAcknowledge: markConversationRead,
    onFailure: (error) => {
      setActionFailure(`The discussion could not be marked as read: ${describeFailure(error)}`);
    },
  });

  // A link in a message to another document of the specification.
  const openLink = useCallback(
    (path: string) => {
      if (specificationId === null) return;
      if (onOpenDocument === undefined) {
        setActionFailure(`Documents open in the main window. Follow this link there: ${path}`);
        return;
      }
      listDocuments(specificationId).then(
        (entries) => {
          if (entries.some((entry) => entry.relative_path === path)) {
            onOpenDocument(specificationId, path);
          } else {
            setActionFailure(
              `The link points to ${path}, which is not a document of this specification. Check the link in the message.`,
            );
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

  // An inline card is revealed once, at the height its thread settles at: after the messages are
  // read and, when there are any, the transcript reported how tall it is.
  const onReady = inline?.onReady;
  const settled = transcript !== null && (transcript.messages.length === 0 || contentHeight !== null);
  useEffect(() => {
    if (settled) onReady?.();
  }, [settled, onReady]);

  if (selectedId === null) {
    return (
      <div className="discussion-thread discussion-thread-empty">
        <p className="empty-state">No discussion selected</p>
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

  const toggleResolved = (target: Conversation) => {
    setResolving(true);
    setActionFailure(null);
    setConversationResolved(target, !target.resolved)
      .then(
        () => {
          state.reload();
        },
        (error: unknown) => {
          setActionFailure(describeFailure(error));
        },
      )
      .finally(() => {
        setResolving(false);
      });
  };

  const retry = (messageId: string) => {
    setRetrying(messageId);
    setActionFailure(null);
    retryMessage(messageId)
      .then(
        () => {
          state.reload();
        },
        (error: unknown) => {
          setActionFailure(`The message could not be sent again: ${describeFailure(error)}`);
        },
      )
      .finally(() => {
        setRetrying(null);
      });
  };

  const editableId = transcript?.snapshot.editable_message_id ?? null;
  const editable =
    editableId === null ? undefined : transcript?.messages.find((message) => message.id === editableId);

  const copyDiscussion = () => {
    setActionFailure(null);
    exportDiscussion(selectedId)
      .then((markdown) => navigator.clipboard.writeText(markdown))
      .then(() => {
        setCopied(true);
      })
      .catch((error: unknown) => {
        setActionFailure(
          error instanceof Error && error.name === "NotAllowedError"
            ? "The clipboard could not accept this discussion."
            : `The discussion could not be copied: ${describeFailure(error)}`,
        );
      });
  };

  const openInWindow = () => {
    setActionFailure(null);
    openDiscussionWindow(selectedId).catch((error: unknown) => {
      setActionFailure(`The discussion could not be opened in a window: ${describeFailure(error)}`);
    });
  };

  const saveTitle = () => {
    if (conversation === null || renaming === null) return;
    const title = renaming.trim();
    // An empty title is not saved; the field stays open (Save is disabled meanwhile).
    if (title === "") return;
    closeRename();
    if (title === conversation.title) return;
    run(() => renameConversation(conversation.id, conversation.title, title));
  };

  return (
    <div className="discussion-thread" data-presentation={presentation}>
      {presentation === "inline" && inline !== undefined && conversation !== null && (
        <InlineThreadHeader
          chrome={inline}
          conversation={conversation}
          resolving={resolving}
          onResolve={() => {
            toggleResolved(conversation);
          }}
          onDelete={
            discussions.canDelete
              ? () => {
                  setDeleting(true);
                }
              : null
          }
          onOpenInWindow={openInWindow}
        />
      )}
      {presentation === "inline" && inline?.tabs}
      {standard && (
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
                  autoComplete="off"
                  aria-label="Discussion title"
                  value={renaming}
                  autoFocus
                  onChange={(event) => {
                    setRenaming(event.target.value);
                  }}
                  onKeyDown={(event) => {
                    if (event.key === "Escape") {
                      event.preventDefault();
                      closeRename();
                    }
                  }}
                />
                <Button
                  size="small"
                  variant="prominent"
                  disabled={renaming.trim() === ""}
                  onClick={saveTitle}
                >
                  Save
                </Button>
                <Button
                  size="small"
                  onClick={() => {
                    closeRename();
                  }}
                >
                  Cancel
                </Button>
              </form>
            ) : (
              <>
                <Title className="discussion-title" title={conversation?.title}>
                  {conversation === null ? "" : displayTitle(conversation.title)}
                </Title>
                <IconButton
                  ref={renameButton}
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
            {/* Mounted always, so the confirmation is announced when it appears. */}
            <span className="discussion-copy-status" role="status">
              {copied ? "Copied" : ""}
            </span>
            <IconButton
              size="small"
              label="Copy complete discussion as Markdown"
              icon={<Icon name="copy" size={12} />}
              onClick={copyDiscussion}
            />
            {presentation === "pane" && (
              <IconButton
                size="small"
                label="Open in window"
                icon={<Icon name="openExternally" size={12} />}
                onClick={openInWindow}
              />
            )}
            {conversation !== null && (
              <Button
                size="small"
                disabled={resolving}
                title={
                  conversation.resolved
                    ? "Reopen this discussion"
                    : "Resolve this discussion without changing source files"
                }
                onClick={() => {
                  toggleResolved(conversation);
                }}
              >
                <Icon name={conversation.resolved ? "reopen" : "selected"} size={12} />
                {conversation.resolved ? "Reopen" : "Resolve"}
              </Button>
            )}
            {discussions.canDelete && (
              <IconButton
                size="small"
                label="Delete discussion"
                icon={<Icon name="delete" size={12} />}
                onClick={() => {
                  setDeleting(true);
                }}
              />
            )}
          </div>
        </header>
      )}
      {presentation === "pane" && anchor !== undefined && attachment !== undefined && (
        <PassageHeader
          anchor={anchor}
          attachment={attachment}
          onShowInDocument={() => {
            discussions.showInDocument(selectedId);
          }}
        />
      )}
      {standard && anchor !== undefined && conversation !== null && specificationId !== null && (
        <SourceEvidence
          anchor={anchor}
          // Reattaching asks the reader for a new passage, which only the main window has.
          onReattach={
            presentation === "pane"
              ? () => {
                  discussions.beginReattach({
                    conversationId: conversation.id,
                    specificationId,
                    anchorVersion: anchor.attachment_version,
                  });
                }
              : undefined
          }
        />
      )}
      {(state.failure !== null || actionFailure !== null) && (
        <div className="discussion-thread-notices">
          {state.failure !== null && (
            <InlineNotice title="Couldn’t load the discussion">{state.failure}</InlineNotice>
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
      {standard && transcript !== null && transcript.messages.length === 0 && (
        <p className="empty-state discussion-empty">No messages yet</p>
      )}
      <div
        className="discussion-transcript-area"
        data-empty={content === null || undefined}
        style={
          presentation === "inline" && content !== null
            ? {
                height: Math.min(
                  inlineTranscriptMaximumHeight,
                  contentHeight ?? inlineTranscriptMaximumHeight,
                ),
              }
            : undefined
        }
      >
        {work?.failure !== null && work?.failure !== undefined && (
          <InlineNotice title="Couldn’t read work steps">{work.failure}</InlineNotice>
        )}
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
          onContentHeight={setContentHeight}
          onEndInView={setEndVisible}
        />
      </div>
      {unsent.length > 0 && (
        <ul className="discussion-unsent" aria-label="Messages not sent">
          {unsent.map((message) => (
            <li key={message.id} className="discussion-unsent-row">
              <span className="discussion-unsent-status">Not sent</span>
              <span className="discussion-unsent-excerpt" title={message.body}>
                {message.body}
              </span>
              <Button
                size="small"
                title="Send this message to the host again"
                disabled={retrying === message.id}
                onClick={() => {
                  retry(message.id);
                }}
              >
                Retry
              </Button>
            </li>
          ))}
        </ul>
      )}
      <CreationProposals conversationId={selectedId} presentation={presentation} />
      <ProposalSuggestions
        conversationId={selectedId}
        presentation={presentation}
        resolution={
          conversation === null
            ? null
            : {
                resolved: conversation.resolved,
                busy: resolving,
                onToggle: () => {
                  toggleResolved(conversation);
                },
              }
        }
      />
      <ThreadComposer conversationId={selectedId} presentation={presentation} onPosted={state.reload} />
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
            if (discussions.selectedId === selectedId) discussions.select(null);
            if (discussions.inline?.conversationId === selectedId) discussions.closeInline();
            page?.onGone();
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
 * The passage a block discussion is about, at the top of its thread in the Discussions view: the
 * quoted `selected_source` (three lines, then a fade), where the core locates it now, and Show in
 * document (Alt+Enter), which switches to Document and opens the card at the block. A passage the
 * core cannot locate offers no Show in document; the source evidence below says why.
 */
function PassageHeader({
  anchor,
  attachment,
  onShowInDocument,
}: {
  anchor: DiscussionAnchor;
  attachment: Attachment;
  onShowInDocument: () => void;
}) {
  const location = rowLocation(anchor, attachment);
  return (
    <div className="discussion-passage">
      <blockquote className="discussion-passage-quote" translate="no">
        {anchor.original.selected_source}
      </blockquote>
      <div className="discussion-passage-footer">
        {location !== null && (
          <span className="discussion-passage-location" translate="no">
            {location}
          </span>
        )}
        <span className="discussion-actions-spacer" />
        {attachment.kind === "attached" && (
          <Button
            size="small"
            title={`Open this discussion at its passage in the document (${showInDocumentShortcut})`}
            onClick={onShowInDocument}
          >
            <Icon name="showInDocument" size={12} />
            Show in document
          </Button>
        )}
      </div>
    </div>
  );
}

/**
 * An inline discussion’s source: its exact selected passage and original revision, and where the
 * core finds the passage now. A passage the core cannot place is a visible warning with Reattach,
 * which asks the reader for a new block (the core appends it as evidence).
 */
export function SourceEvidence({
  anchor,
  onReattach,
}: {
  anchor: DiscussionAnchor;
  /** Absent where the reader that selects the new passage is not available (the detached window). */
  onReattach: (() => void) | undefined;
}) {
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
          {onReattach !== undefined && (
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
          )}
        </InlineNotice>
      )}
      <details className="discussion-source-details">
        <summary>
          Source: <span translate="no">{original.relative_path}</span>
        </summary>
        {/* Scrollable, so it takes focus: a keyboard user can scroll a long passage. */}
        <pre className="discussion-source-text" tabIndex={0} role="region" aria-label="Original passage">
          {original.selected_source}
        </pre>
        <p className="discussion-source-caption">
          Original revision:{" "}
          <span translate="no">{original.original_revision.slice(0, shownRevisionCharacters)}</span>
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
          {attachment.kind === "attached" && onReattach !== undefined && (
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

/**
 * The header of an inline card (`conversations-review.md` §4): close, the discussion’s title when
 * the card has no tabs, and the borderless Resolve or Reopen, Delete, Show in pane and Open in
 * window actions. Rename, copy and the source evidence are in the Discussions view, one action away.
 */
function InlineThreadHeader({
  chrome,
  conversation,
  onResolve,
  resolving,
  onDelete,
  onOpenInWindow,
}: {
  chrome: InlineThreadChrome;
  conversation: Conversation;
  onResolve: () => void;
  /** The change is being saved. */
  resolving: boolean;
  /** `null` where the discussion cannot be deleted here (a joined specification's). */
  onDelete: (() => void) | null;
  onOpenInWindow: () => void;
}) {
  return (
    <header className="discussion-card-header">
      <IconButton
        variant="borderless"
        size="small"
        label="Close inline discussion"
        shortcut="Esc"
        icon={<Icon name="close" size={12} />}
        onClick={chrome.onClose}
      />
      <span className="discussion-card-heading" title={conversation.title}>
        {chrome.tabs === null ? displayTitle(conversation.title) : ""}
      </span>
      <IconButton
        variant="borderless"
        size="small"
        label={conversation.resolved ? "Reopen discussion" : "Resolve discussion"}
        icon={<Icon name={conversation.resolved ? "reopen" : "selected"} size={12} />}
        disabled={resolving}
        onClick={onResolve}
      />
      {onDelete !== null && (
        <IconButton
          variant="borderless"
          size="small"
          label="Delete discussion"
          icon={<Icon name="delete" size={12} />}
          onClick={onDelete}
        />
      )}
      <IconButton
        variant="borderless"
        size="small"
        label="Open in Discussions"
        icon={<Icon name="discussions" size={12} />}
        onClick={chrome.onOpenInDiscussions}
      />
      <IconButton
        variant="borderless"
        size="small"
        label="Open in window"
        icon={<Icon name="openExternally" size={12} />}
        onClick={onOpenInWindow}
      />
    </header>
  );
}
