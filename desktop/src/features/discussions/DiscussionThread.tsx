import { type KeyboardEvent, type RefObject, useCallback, useEffect, useMemo, useRef, useState } from "react";

import {
  Button,
  Icon,
  IconButton,
  InlineNotice,
  type MenuAction,
  MenuButton,
  useFocusAfterBusy,
} from "../../components";
import { useOpenDocument } from "../../app/OpenDocuments";
import type {
  Attachment as MessageAttachment,
  CodeContextStatus,
  Conversation,
  DiscussionAnchor,
  Draft,
  Message,
  SideChatParent,
} from "../../generated/bindings";
import { type OpenAttachmentRequest, openAttachment } from "../../ipc/attachments";
import { retryMessage } from "../../ipc/collaboration";
import {
  exportDiscussion,
  markConversationRead,
  openDiscussionWindow,
  renameConversation,
  setConversationResolved,
} from "../../ipc/discussions";
import { listDocuments } from "../../ipc/documents";
import { continueAgentExchange, forkDiscussion, sendOptionChoice } from "../../ipc/composer";
import { describeFailure } from "../../ipc/host";

import type { RunFailureAction } from "../agent/runPresentation";
import { RunInput } from "../agent/RunInput";
import { ContentSurface } from "../reader/ContentSurface";
import { useFileReference } from "../reader/useFileReference";
import { FindBar, type FindTarget } from "../reader/FindBar";
import { copyFrameText } from "../reader/frameCopy";
import { type ReaderControls, useReaderControls } from "../reader/ReaderControls";
import { transcriptKey } from "../reader/readerState";
import { CreationProposals } from "../review/CreationProposals";
import { useTranscriptSuggestions } from "../review/ProposalSuggestions";
import { firstTranscriptSpan } from "../review/transcriptSlots";
import { AttachmentPreview } from "./AttachmentPreview";
import { attachmentOpening, lookedPictureImages } from "./attachmentModel";
import { DeleteDiscussionDialog } from "./DeleteDiscussionDialog";
import { useDiscussionScope, useDiscussions, useOwnerDrafts } from "./DiscussionsContext";
import { excerptRepliesMarkdown } from "../composer/excerptReplies";
import type { MessageSelection } from "../reader/messageSelection";
import { MessageSelectionOverlay, type ReplyTarget } from "./MessageSelectionBar";
import { SideChatExcerpt } from "./SideChatExcerpt";
import { closeOnEscape } from "./SideChatSurfaces";
import type { SideChatForm } from "./sideChatModel";
import { WorkspaceContextIndicator } from "../collaboration/CodeContext";
import { isCollaborating } from "../collaboration/collaborationModel";
import { usePresence, usePresenceReading } from "../collaboration/usePresence";
import { type Sharing, useCodeContext, useOwnKeyPin, useSharing } from "../collaboration/useSharing";
import {
  type Attachment,
  attachmentOf,
  type DesignPlaceKind,
  designPlaceQuote,
  displayTitle,
  hasOtherParticipants,
  onlyYouCanSee,
  rowLocation,
  suggestedPromptFor,
  transcriptParticipants,
} from "./discussionModel";
import { useDesignPlaceKind } from "./useDesignPlaceKind";
import { useTetheredQuote } from "./tetherEnds";
import { EditMessageDialog } from "./EditMessageDialog";
import { messageText } from "./messageText";
import { type SideChatBar, ThreadBar, type ThreadPanelControls } from "./ThreadBar";
import { AgentRequestActions } from "./AgentRequestActions";
import { useRequestCardSlots } from "./AgentRequestCard";
import { type AgentRequestOutcome, ownerCheckout } from "./agentRequestModel";
import { PausedExchange } from "./PausedExchange";
import { PeerActivityLines } from "./PeerActivityLines";
import { type PeerAgentTurn, peerAgentTurns, peopleNames } from "./peerActivityModel";
import { ThreadComposer } from "./ThreadComposer";
import { SecondAgentAvatar, ThreadParticipants } from "./ThreadParticipants";
import {
  advertisedModelNames,
  type SecondAgentActivity,
  transcriptMarkup,
  transcriptWorkUpdates,
  unsentMessages,
} from "./transcriptMarkup";
import { useAgentModels } from "../composer/AgentModels";
import { useSpecificationEditing } from "../editing/useEditing";
import { useReadAcknowledgement } from "./useReadAcknowledgement";
import { useThreadColumnStyle } from "./useThreadColumnStyle";
import { useTranscript } from "./useTranscript";
import { useTranscriptFailure } from "./useTranscriptFailure";
import { useTranscriptWork } from "./useTranscriptWork";
import { useResumedWork } from "./useResumedWork";

/** The part of an original revision digest the native app shows. */
const shownRevisionCharacters = 8;

const noMessages: readonly Message[] = [];

/** How long "Copied" stays after copying the discussion. */
const copiedStatusMilliseconds = 2000;

/**
 * Where a thread is shown; the presentations share this component, as the native editor does.
 * `pane` is the thread of the Discussions panel; `page` is the detached window's.
 */
export type ThreadPresentation = "pane" | "page";

/**
 * What a thread that can have side chats gets from the layout around it (SPEC-033): the bar's
 * **Start a side chat** and the links below its messages, and a message to bring into view when the
 * side chat's excerpt was pressed.
 */
export interface ParentSideChats {
  /** Starts a side chat about `excerpt` of message `messageId` and shows it; rejects with the core's refusal. */
  onStart: (messageId: string, excerpt: string) => Promise<void>;
  /** Shows the side chat `conversationId` (a link below a message was pressed). */
  onOpen: (conversationId: string) => void;
  reveal: { messageId: string; excerpt: string; serial: number } | null;
  onRevealed: (serial: number) => void;
}

/**
 * What a thread that is a side chat gets from the layout around it: how it is shown, and its way back.
 * The thread knows where it came from (an unposted side chat's composer, a posted one's snapshot) and
 * passes it back with the way back.
 */
export interface SideChatOfThread {
  form: SideChatForm;
  /** Close side chat: it goes away, nothing is deleted. */
  onClose: () => void;
  /**
   * The stacked side chat's back link, Back and Escape: the parent at the parent message, or the parent
   * alone while `parent` is still being read (`null`).
   */
  onBackToParent: (parent: SideChatParent | null) => void;
  /** The excerpt was pressed: the parent shows the parent message with the excerpt highlighted. */
  onRevealInParent: (parent: SideChatParent) => void;
}

/**
 * What a thread shown as `sideChat` (posted or unposted) that came from `parent` (`null` while it is
 * read) puts in its bar, and its way back: stacked, the back link, Back and Escape show the parent at
 * the parent message; in the card or the column, Escape closes it (the card's own handler).
 */
export function sideChatChrome(
  sideChat: SideChatOfThread | undefined,
  parent: SideChatParent | null,
): {
  bar: SideChatBar | undefined;
  /** Escape while the side chat is stacked in place of its parent. */
  onKeyDown: ((event: KeyboardEvent<HTMLElement>) => void) | undefined;
  /** Escape in the transcript, when nothing in it used the key. */
  onEscape: (() => void) | undefined;
} {
  if (sideChat === undefined) return { bar: undefined, onKeyDown: undefined, onEscape: undefined };
  const back = (): void => {
    sideChat.onBackToParent(parent);
  };
  const stacked = sideChat.form === "stacked";
  return {
    bar: {
      form: sideChat.form,
      parentTitle: displayTitle(parent?.parent_title ?? "Parent discussion"),
      onBackToParent: back,
      onClose: sideChat.onClose,
    },
    onKeyDown: stacked
      ? (event) => {
          closeOnEscape(event, back);
        }
      : undefined,
    onEscape: stacked ? back : sideChat.onClose,
  };
}

/** What the detached window adds around its thread: what the window does when the discussion changes. */
export interface PageThreadChrome {
  /** The discussion no longer exists (it was deleted); the window has nothing left to show. */
  onGone: () => void;
  /** The discussion’s current title, for the window's title. */
  onTitle: (title: string) => void;
}

/**
 * One discussion’s thread (`conversations-review.md` §3, §5, §9), in the Discussions panel or in
 * a detached window. It shows the title with Rename, the actions (Edit comment, Copy, Open in
 * window, Resolve or Reopen, Delete), for a block discussion the quoted passage with its location
 * and Show in document (which shows its document scrolled to the passage), its source evidence and
 * attachment with Reattach, a find bar, and the transcript. All messages are one document in the shared content surface, so find, selection and
 * the reading position work across them; the reading position of each discussion is kept while
 * another is shown. A discussion is acknowledged as read once its newest message was seen
 * (`useReadAcknowledgement`), which the core turns into the list's unread state. The detached window shows the pane's thread over the full window, as the
 * native app's discussion window does, without what needs the main window's reader (Show in
 * document, Reattach, document links). Under the transcript of every presentation are the
 * discussion’s proposed specifications (`CreationProposals`, from Agent turns in a project
 * discussion), its suggestions (`useTranscriptSuggestions`, placed after their messages, with the rest in a footer) and its composer (`ThreadComposer`), where a
 * reply is written, saved and sent.
 */
export function DiscussionThread({
  conversationId: selectedId,
  presentation,
  shown,
  scope,
  onOpenDocument,
  panel,
  page,
  sideChats,
  sideChat,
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
  /** The panel's controls the `pane` presentation shows in its bar: Back, Expand and Close. */
  panel?: ThreadPanelControls;
  /** Required for the `page` presentation. */
  page?: PageThreadChrome;
  /** Set where this thread can start side chats and show their links. */
  sideChats?: ParentSideChats | undefined;
  /**
   * Set where this thread is a side chat shown by a layout (card, column or stacked). A side chat whose
   * parent was deleted is shown alone in place of a thread, without it.
   */
  sideChat?: SideChatOfThread | undefined;
}) {
  const discussions = useDiscussions();
  const { specificationId, anchors } = discussions;
  const state = useTranscript(selectedId);
  const controls = useReaderControls();
  const { transcript } = state;
  const work = useTranscriptWork(
    selectedId,
    transcript?.messages,
    transcript?.snapshot.active_run_id ?? null,
    transcript?.snapshot.latest_run_id ?? null,
    transcript?.snapshot.companion ?? null,
  );
  const secondAgent = transcript?.snapshot.companion ?? null;
  const secondWorking = work?.secondWorking ?? null;
  const answering = secondAgent?.answering === true;
  const secondDoing = useMemo(
    (): SecondAgentActivity | null =>
      secondWorking === null
        ? null
        : {
            doing: secondWorking.work.waiting ? "waiting for you" : answering ? "answering" : "reading",
            model: secondWorking.model,
          },
    [secondWorking, answering],
  );
  const conversation = transcript?.snapshot.conversation ?? null;
  // The detached window's page has no heading above the discussion, so its title is the page's h1.
  const Title = presentation === "page" ? "h1" : "h2";
  const anchor: DiscussionAnchor | undefined =
    selectedId === null ? undefined : anchors.anchors.get(selectedId);
  const attachment = anchor === undefined ? undefined : attachmentOf(anchor);
  const isDesignRequest =
    selectedId !== null && (anchors.summaries.get(selectedId)?.design_request ?? null) !== null;
  const designPlace = useDesignPlaceKind(selectedId, isDesignRequest);
  useOpenDocument(
    shown && specificationId !== null && attachment?.kind === "attached"
      ? {
          specification_id: specificationId,
          relative_path: attachment.path,
          revision: attachment.revision,
        }
      : null,
  );

  const own = useRef<HTMLDivElement>(null);
  const isSideChat = sideChat !== undefined;
  const [actionFailure, setActionFailure] = useState<string | null>(null);
  // What an action on another person's message did that is not a failure (e.g. kept as a follow-up).
  const [actionNotice, setActionNotice] = useState<string | null>(null);
  const reportReadingFailure = useCallback((message: string) => {
    setActionFailure(message);
  }, []);
  const columnStyle = useThreadColumnStyle(reportReadingFailure);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [deleting, setDeleting] = useState(false);
  // The images of the message whose attachment the person opened, and the one shown first.
  const [preview, setPreview] = useState<{ images: readonly MessageAttachment[]; index: number } | null>(
    null,
  );
  // The selection in a message, the excerpt being replied to, and the thread's reply draft (SPEC-033).
  const [messageSelection, setMessageSelection] = useState<MessageSelection | null>(null);
  const [replying, setReplying] = useState<ReplyTarget | null>(null);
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
  const [menuOpen, setMenuOpen] = useState(false);
  // Closing the rename field puts focus on the title it edited, as the menu entry that opened it is gone.
  const titleElement = useRef<HTMLHeadingElement>(null);
  const restoreRenameFocus = useRef(false);
  useEffect(() => {
    if (renaming === null && restoreRenameFocus.current) {
      restoreRenameFocus.current = false;
      titleElement.current?.focus();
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
    setActionNotice(null);
    setRenaming(null);
    setEditing(false);
    setDeleting(false);
    setPreview(null);
    setCopied(false);
    setMessageSelection(null);
    setReplying(null);
    setFind((current) => ({ ...current, open: false }));
  }

  // Ctrl+F, Ctrl+G and Ctrl+Shift+G act on the discussion while focus is in it; elsewhere they act
  // on the document. The detached window has no other document: they always act on its thread.
  const { addFindOverride } = controls;
  useEffect(
    () =>
      addFindOverride((request) => {
        // A side chat finds in its own thread; its parent's find leaves focus inside the side chat alone.
        const active = document.activeElement;
        const inSideChatRegion = active?.closest('[aria-label="Side chat"]') != null;
        const inside =
          shown &&
          (isSideChat
            ? own.current?.contains(active) === true
            : !inSideChatRegion && (presentation === "page" || scope.current?.contains(active) === true));
        if (!inside || selectedId === null) return false;
        setFind((current) =>
          request !== "open" && current.open
            ? { ...current, step: { serial: (current.step?.serial ?? 0) + 1, direction: request } }
            : { ...current, open: true, focusRequest: current.focusRequest + 1 },
        );
        return true;
      }),
    [addFindOverride, shown, presentation, scope, selectedId, isSideChat],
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
  // rendered again only when a message did.
  const messages = transcript?.messages;
  const sharing = useSharing(specificationId).sharing;
  const replica = sharing?.replica ?? null;
  const proposals = useTranscriptSuggestions(
    selectedId,
    messages ?? noMessages,
    presentation,
    conversation === null
      ? null
      : {
          resolved: conversation.resolved,
          busy: resolving,
          onToggle: () => {
            toggleResolved(conversation);
          },
        },
  );
  // Live presence follows the sharing state; saved attribution remains after sharing ends.
  const shared = sharing !== null && isCollaborating(sharing.share, replica);
  const codeContext = useCodeContext(
    shared ? specificationId : null,
    usePresence(shared ? specificationId : null),
  );
  const firstSpan = useMemo(() => firstTranscriptSpan(messages ?? noMessages), [messages]);
  const showOutcome = useCallback((outcome: AgentRequestOutcome) => {
    setActionFailure(outcome.failure);
    setActionNotice(outcome.notice);
  }, []);
  // Each request waiting for your agent has its decision card directly under it (SPEC-020 D6).
  const requests = useRequestCardSlots({
    messages: messages ?? noMessages,
    takenSpans: proposals.messageSpans,
    firstSpan,
    usedSlots: proposals.suggestions.slots.length,
    onChanged: state.reload,
    onOutcome: showOutcome,
  });
  const messageSpans = requests.spans;
  const ownPin = useOwnKeyPin();
  const showPeople = shared || hasOtherParticipants(messages ?? noMessages);
  const participants = useMemo(
    () => (!showPeople || messages === undefined ? [] : transcriptParticipants(messages)),
    [showPeople, messages],
  );
  const checkouts = useRequestCheckouts(messages ?? noMessages, codeContext);
  const peerTurns = usePeerAgentTurns(shared ? specificationId : null, selectedId, sharing);
  const workLines = work?.work;
  const reasoning = work?.reasoning;
  const steeredMessages = work?.steeredMessages;
  // Answers store the model's id ("haiku" or the full "claude-haiku-5-5"); the transcript names it as
  // the picker does ("Haiku 5.5").
  const { setup, pickable } = useAgentModels();
  const advertised = setup?.models ?? pickable?.models;
  const modelNames = useMemo(() => advertisedModelNames(advertised ?? []), [advertised]);
  // A turn that ended with an error is the failed state of its work line, with Retry and Dismiss
  // (and Open settings when its provider is not set up).
  const failure = useTranscriptFailure(
    specificationId,
    selectedId,
    work?.working ?? null,
    transcript?.snapshot ?? null,
    reportReadingFailure,
  );
  const working = failure.working;
  const secondFailure = useTranscriptFailure(
    specificationId,
    selectedId,
    work?.secondFailed ?? null,
    transcript?.snapshot ?? null,
    reportReadingFailure,
  );
  // Each acts on its own run alone.
  const actOnFailure = (runId: string, action: RunFailureAction) => {
    failure.act(runId, action);
    secondFailure.act(runId, action);
  };
  const { canComment } = useDiscussionScope();
  // A side chat belongs to its parent message, so it is not forked.
  const canFork = canComment && sideChat === undefined && transcript?.snapshot.side_chat_parent === null;
  const markup =
    selectedId === null || messages === undefined || (messages.length === 0 && working === null)
      ? null
      : transcriptMarkup(messages, workLines, messageSpans, shared, {
          working,
          second: secondAgent?.companion?.model ?? null,
          secondDoing,
          secondFailed: secondFailure.working,
          secondFailedReading: secondAgent?.failed_run?.can_retry === false,
          reasoning,
          steeredMessages,
          questionAnswers: work?.questionAnswers,
          ownPin,
          checkouts,
          peerTurns,
          modelNames,
          canFork,
          forkedFrom: transcript?.snapshot.forked_from ?? null,
        });
  // Active steps and progress travel separately, so their updates keep this document and its slots intact.
  const content = useMemo(
    () => (selectedId === null || markup === null ? null : { document: transcriptKey(selectedId), markup }),
    [selectedId, markup],
  );
  const workUpdates = useMemo(
    () => transcriptWorkUpdates(workLines, working, messages, steeredMessages),
    [workLines, working, messages, steeredMessages],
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

  // A link in a message to another document of the specification; a `#` reference chip also names
  // its heading, which the reader then scrolls to (SPEC-018 REQ-121.3).
  const { revealHeading, revealCitedLine } = controls;
  const openLink = useCallback(
    (path: string, fragment: string | null) => {
      if (specificationId === null) return;
      if (onOpenDocument === undefined) {
        setActionFailure(`Documents open in the main window. Follow this link there: ${path}`);
        return;
      }
      listDocuments(specificationId).then(
        (entries) => {
          if (entries.some((entry) => entry.relative_path === path)) {
            onOpenDocument(specificationId, path);
            if (fragment !== null) revealHeading({ specificationId, path }, fragment);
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
    [specificationId, onOpenDocument, revealHeading],
  );
  const { openReference, confirmation: referenceConfirmation } = useFileReference();
  // File authority belongs to the discussion owner, including project discussions.
  const openCitation = useCallback(
    (path: string, line: number) => {
      const owner = discussions.owner;
      if (owner === null) {
        setActionFailure("This discussion has no available owner for the file citation.");
        return;
      }
      setActionFailure(null);
      openReference(owner, `${path}#L${String(line)}`).then(
        (target) => {
          if ("Specification" in target) {
            const document = target.Specification;
            if (onOpenDocument === undefined) {
              setActionFailure(
                `Documents open in the main window. Follow this citation there: ${path}:${String(line)}`,
              );
            } else {
              onOpenDocument(document.specification_id, document.relative_path);
              revealCitedLine(
                { specificationId: document.specification_id, path: document.relative_path },
                { revision: document.revision, start: document.start_utf8, end: document.end_utf8 },
              );
            }
          }
        },
        (error: unknown) => {
          setActionFailure(describeFailure(error));
        },
      );
    },
    [discussions.owner, onOpenDocument, revealCitedLine, openReference],
  );
  const noReveal = useCallback(() => undefined, []);
  // Sending a message or resuming its queue reveals the discussion's newest work.
  const [endRequest, setEndRequest] = useState(0);
  const revealEnd = useCallback(() => {
    setEndRequest((count) => count + 1);
  }, []);
  const queueEditing = useSpecificationEditing(specificationId);
  useResumedWork(
    selectedId,
    shown,
    queueEditing.activity,
    working?.work.active === true ? working.runId : null,
    revealEnd,
  );
  const reloadTranscript = state.reload;
  const posted = useCallback(() => {
    revealEnd();
    reloadTranscript();
  }, [revealEnd, reloadTranscript]);
  // An agent answer's options (SPEC-034 D10): a choice goes back as the person's next message, which
  // the core words and checks; "Something else…" hands the focus to the composer.
  const chooseOptions = useCallback(
    (messageId: string, indices: number[]) => {
      if (selectedId === null) return;
      setActionFailure(null);
      sendOptionChoice(selectedId, messageId, indices).then(posted, (error: unknown) => {
        setActionFailure(`The choice could not be sent: ${describeFailure(error)}`);
        reloadTranscript();
      });
    },
    [selectedId, posted, reloadTranscript],
  );
  // Asks the message box of one discussion for the focus; another discussion shown later keeps its own.
  const [composerFocus, setComposerFocus] = useState<{ conversationId: string | null; count: number }>({
    conversationId: null,
    count: 0,
  });
  const focusComposer = useCallback((conversationId: string | null) => {
    setComposerFocus(({ count }) => ({ conversationId, count: count + 1 }));
  }, []);
  const forking = useRef(false);
  const chooseOtherOption = useCallback(() => {
    focusComposer(selectedId);
  }, [focusComposer, selectedId]);
  // Copy on a message copies its text as its author wrote it; the surface writes the clipboard.
  const [instructionsFor, setInstructionsFor] = useState<{ conversationId: string; runId: string } | null>(
    null,
  );
  const showInstructions = (messageId: string) => {
    const message = messages?.find((candidate) => candidate.id === messageId);
    if (
      selectedId === null ||
      message === undefined ||
      message.author === "LocalHuman" ||
      message.author === "PeerSpec" ||
      !message.person.is_self
    )
      return;
    setInstructionsFor({ conversationId: selectedId, runId: message.id });
  };
  // An image opens the preview over the window; any other file opens in its application. A picture the agent
  // looked at in its work opens in the preview among the other pictures of that turn.
  const openMessageAttachment = useCallback(
    ({ messageId, digest }: OpenAttachmentRequest) => {
      const opening =
        attachmentOpening(messages?.find((message) => message.id === messageId)?.attachments ?? [], digest) ??
        attachmentOpening(lookedPictureImages(workLines?.get(messageId)?.steps ?? []), digest);
      if (opening === null) return;
      if (opening.kind === "preview") {
        setPreview({ images: opening.images, index: opening.index });
        return;
      }
      openAttachment(digest).catch((error: unknown) => {
        setActionFailure(`${opening.attachment.name} could not be opened: ${describeFailure(error)}`);
      });
    },
    [messages, workLines],
  );
  // Copy puts each excerpt reply first, as a quote followed by its note (REQ-252.4).
  const copyMessage = useCallback(
    (messageId: string) => {
      const copied = messages?.find((message) => message.id === messageId);
      return copied === undefined
        ? Promise.reject(new Error("the message is no longer in this discussion"))
        : messageText(copied.body).then((text) => excerptRepliesMarkdown(copied.excerpt_replies) + text);
    },
    [messages],
  );
  // The thread's reply draft is where Reply puts its chips; it is the composer's own draft.
  const ownerDrafts = useOwnerDrafts();
  const { loaded: draftsLoaded, replyDraft } = ownerDrafts;
  const [reply, setReply] = useState<{ conversationId: string; draft: Draft } | null>(null);
  useEffect(() => {
    if (!draftsLoaded || !canComment || selectedId === null) return;
    let current = true;
    replyDraft(selectedId).then(
      (draft) => {
        if (current) setReply({ conversationId: selectedId, draft });
      },
      (error: unknown) => {
        if (current) setActionFailure(`Replies to excerpts are unavailable: ${describeFailure(error)}`);
      },
    );
    return () => {
      current = false;
    };
  }, [draftsLoaded, canComment, replyDraft, selectedId]);
  const replyDraftOfThread = reply?.conversationId === selectedId ? reply.draft : null;
  const origin = transcript?.snapshot.side_chat_parent ?? null;
  // A side chat shown alone in place of a thread (its parent was deleted) still says where it came from.
  const alone = sideChat === undefined && origin !== null && origin.parent_title === null;
  const inSideChat = sideChat !== undefined || alone;
  const sideChatParts = sideChatChrome(sideChat, origin);
  const startSideChat = sideChats?.onStart;
  const startSideChatAbout = useCallback(
    (messageId: string, excerpt: string) => {
      setMessageSelection(null);
      startSideChat?.(messageId, excerpt).catch((error: unknown) => {
        setActionFailure(`The side chat could not be started: ${describeFailure(error)}`);
      });
    },
    [startSideChat],
  );
  // In the detached window, whose one page is this discussion, another discussion opens in a window of its own.
  const inWindow = presentation === "page";
  const openInWindow = (conversationId: string) => {
    setActionFailure(null);
    openDiscussionWindow(conversationId).catch((error: unknown) => {
      setActionFailure(`The discussion could not be opened in a window: ${describeFailure(error)}`);
    });
  };
  const forkFromMessage = (messageId: string) => {
    if (selectedId === null || forking.current) return;
    forking.current = true;
    setActionFailure(null);
    forkDiscussion(selectedId, messageId)
      .then(
        (fork) => {
          if (inWindow) openInWindow(fork.conversation_id);
          else if (discussions.openFork(selectedId, fork)) focusComposer(fork.conversation_id);
        },
        (error: unknown) => {
          setActionFailure(`The discussion could not be forked: ${describeFailure(error)}`);
        },
      )
      .finally(() => {
        forking.current = false;
      });
  };
  const forkSource = transcript?.snapshot.forked_from?.conversation_id;
  const forkTitle = transcript?.snapshot.forked_from?.title ?? null;
  const openForkSource = () => {
    if (forkSource === undefined) return;
    if (inWindow) openInWindow(forkSource);
    else discussions.openDiscussion(forkSource);
  };
  const openSideChatLink = sideChats?.onOpen;
  const messageReveal = sideChats?.reveal ?? null;
  const onMessageRevealed = sideChats?.onRevealed;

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
    void copyFrameText("discussion", exportDiscussion(selectedId)).then((failure) => {
      if (failure === null) setCopied(true);
      else setActionFailure(failure);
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

  // A side chat in its card or column keeps its bar small: Archive and Unarchive are in the menu.
  const floatingSideChat = sideChat !== undefined && sideChat.form !== "stacked";
  const reattachable =
    presentation === "pane" &&
    anchor !== undefined &&
    attachment?.kind === "attached" &&
    specificationId !== null &&
    conversation !== null;
  const threadActions: MenuAction[] = [
    {
      label: "Rename…",
      onSelect: () => {
        setRenaming(conversation?.title ?? "");
      },
    },
    ...(editable === undefined
      ? []
      : [
          {
            label: "Edit comment…",
            onSelect: () => {
              setEditing(true);
            },
          },
        ]),
    { label: "Copy as Markdown", onSelect: copyDiscussion },
    ...(presentation === "pane" || floatingSideChat
      ? [
          {
            label: "Open in window",
            onSelect: () => {
              openInWindow(selectedId);
            },
          },
        ]
      : []),
    ...(floatingSideChat && conversation !== null
      ? [
          {
            label: conversation.resolved ? "Unarchive" : "Archive",
            disabled: resolving,
            onSelect: () => {
              toggleResolved(conversation);
            },
          },
        ]
      : []),
    ...(reattachable
      ? [
          {
            label: "Reattach to another passage…",
            onSelect: () => {
              discussions.beginReattach({
                conversationId: conversation.id,
                specificationId,
                anchorVersion: anchor.attachment_version,
              });
            },
          },
        ]
      : []),
    ...(conversation?.may_delete === true
      ? [
          {
            label: "Delete…",
            destructive: true,
            separated: true,
            onSelect: () => {
              setDeleting(true);
            },
          },
        ]
      : []),
  ];

  const showInDocument =
    presentation === "pane" && attachment?.kind === "attached"
      ? () => {
          panel?.onExpandedChange(false);
          discussions.showInDocument(selectedId);
        }
      : undefined;

  return (
    <div
      ref={own}
      className="discussion-thread"
      data-presentation={presentation}
      data-side-chat={sideChat?.form ?? (alone ? "alone" : undefined)}
      style={columnStyle}
      onKeyDown={sideChatParts.onKeyDown}
    >
      <ThreadBar
        panel={panel}
        sideChat={sideChatParts.bar}
        participants={
          <>
            {secondAgent?.may_add === true && secondAgent.companion !== null && (
              <SecondAgentAvatar model={secondAgent.companion.model} names={modelNames} ownPin={ownPin} />
            )}
            {showPeople && (
              <>
                {participants.length > 0 && (
                  <ThreadParticipants
                    participants={participants}
                    specificationId={shared ? specificationId : null}
                  />
                )}
                {shared && (
                  <WorkspaceContextIndicator
                    specificationId={specificationId}
                    context={codeContext}
                    allowMatch={presentation === "pane"}
                  />
                )}
              </>
            )}
          </>
        }
        title={
          renaming !== null ? (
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
              <Button size="small" variant="prominent" disabled={renaming.trim() === ""} onClick={saveTitle}>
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
              {conversation?.visibility === "OnlyMe" && (
                <span className="discussion-lock" role="img" aria-label={onlyYouCanSee} title={onlyYouCanSee}>
                  <Icon name="private" size={12} />
                </span>
              )}
              {forkTitle !== null && (
                <IconButton
                  size="small"
                  label={`Forked from ${displayTitle(forkTitle)}`}
                  icon={<Icon name="branch" size={12} />}
                  onClick={openForkSource}
                />
              )}
              <Title
                ref={titleElement}
                tabIndex={-1}
                className="discussion-title"
                title={conversation?.title}
              >
                {conversation === null ? "" : displayTitle(conversation.title)}
              </Title>
              {/* Mounted always, so the confirmation is announced when it appears. */}
              <span className="discussion-copy-status" role="status">
                {copied && (
                  <>
                    <Icon name="check" size={12} />
                    <span className="ps-visually-hidden">Copied</span>
                  </>
                )}
              </span>
            </>
          )
        }
        actions={
          conversation !== null &&
          !floatingSideChat && (
            <Button
              size="small"
              disabled={resolving}
              title={
                conversation.resolved
                  ? "Unarchive this discussion"
                  : "Archive this discussion without changing source files"
              }
              onClick={() => {
                toggleResolved(conversation);
              }}
            >
              {conversation.resolved ? "Unarchive" : "Archive"}
            </Button>
          )
        }
        menu={
          <MenuButton
            label="Discussion actions"
            icon={<Icon name="more" />}
            actions={threadActions}
            open={menuOpen}
            onOpenChange={setMenuOpen}
            disabled={conversation === null}
          />
        }
      />
      {inSideChat && (
        <SideChatExcerpt
          parent={origin}
          onReveal={sideChat === undefined ? undefined : sideChat.onRevealInParent}
        />
      )}
      {anchor !== undefined && attachment !== undefined && messages !== undefined && (
        <PassageHeader
          anchor={anchor}
          attachment={attachment}
          designPlace={designPlace}
          viewerLabel={
            messages[0]?.viewer_contexts.find(
              (context) => context.relative_path === anchor.original.relative_path,
            )?.label
          }
          // Showing a passage in its document needs the main window's reader.
          onShowInDocument={showInDocument}
          // Only the Discussions panel is beside the reader.
          tetherId={panel === undefined ? undefined : selectedId}
        />
      )}
      {anchor !== undefined && conversation !== null && specificationId !== null && (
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
      {(state.failure !== null || actionFailure !== null || actionNotice !== null) && (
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
          {actionNotice !== null && (
            <InlineNotice
              severity="information"
              onDismiss={() => {
                setActionNotice(null);
              }}
            >
              {actionNotice}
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
      {transcript !== null && transcript.messages.length === 0 && working === null && (
        <p className="empty-state discussion-empty">No messages yet</p>
      )}
      {/* Collapsed only once read with nothing to show: while it loads, it holds the composer at the bottom. */}
      <div
        className="discussion-transcript-area"
        data-empty={(transcript !== null && content === null) || undefined}
      >
        {work?.failure !== null && work?.failure !== undefined && (
          <InlineNotice density="compact" title="Couldn’t read work steps">
            {work.failure}
          </InlineNotice>
        )}
        <ContentSurface
          title="Discussion"
          readingKind="discussion"
          content={content}
          workUpdates={workUpdates}
          hidden={!shown || content === null}
          zoom={controls.zoom}
          positions={controls.positions}
          reveal={null}
          onRevealed={noReveal}
          onOpenDocument={openLink}
          onOpenFileCitation={openCitation}
          onCopyMessage={copyMessage}
          onShowInstructions={showInstructions}
          onForkFromMessage={forkFromMessage}
          onOpenForkSource={openForkSource}
          onOpenAttachment={openMessageAttachment}
          onRunFailureAction={actOnFailure}
          onChooseOptions={chooseOptions}
          onChooseOtherOption={chooseOtherOption}
          onEscape={sideChat === undefined ? panel?.onBack : sideChatParts.onEscape}
          overlay={
            replyDraftOfThread !== null && (messageSelection !== null || replying !== null) ? (
              <MessageSelectionOverlay
                draft={replyDraftOfThread}
                selection={messageSelection}
                replying={replying}
                canWrite={canComment}
                inSideChat={inSideChat}
                canStartSideChat={sideChats !== undefined}
                onReply={(target) => {
                  setReplying(target);
                }}
                onCloseReply={() => {
                  setReplying(null);
                }}
                onStartSideChat={startSideChatAbout}
              />
            ) : undefined
          }
          onMessageSelection={shown ? setMessageSelection : undefined}
          onOpenSideChat={openSideChatLink}
          messageReveal={messageReveal}
          onMessageRevealed={onMessageRevealed}
          onFindTarget={setFindTarget}
          startAt="end"
          endRequest={endRequest}
          suggestions={{
            ...proposals.suggestions,
            slots: [...requests.slots, ...proposals.suggestions.slots],
          }}
          onEndInView={setEndVisible}
        />
      </div>
      {referenceConfirmation}
      {preview !== null && (
        <AttachmentPreview
          images={preview.images}
          initialIndex={preview.index}
          onClose={() => {
            setPreview(null);
          }}
        />
      )}
      {instructionsFor?.conversationId === selectedId && (
        <RunInput
          runId={instructionsFor.runId}
          onClose={() => {
            setInstructionsFor(null);
          }}
        />
      )}
      {shared && (
        <PeerActivityLines specificationId={specificationId} conversationId={selectedId} sharing={sharing} />
      )}
      {transcript?.snapshot.companion.can_continue === true && canComment && (
        <PausedExchange
          onContinue={() => {
            setActionFailure(null);
            return continueAgentExchange(selectedId).then(posted, (error: unknown) => {
              setActionFailure(`The agents could not continue: ${describeFailure(error)}`);
              reloadTranscript();
            });
          }}
        />
      )}
      {requests.unplaced}
      {transcript !== null && (
        <AgentRequestActions
          messages={transcript.messages}
          steerableAfter={transcript.snapshot.steerable_after_ordinal}
          onChanged={state.reload}
          onOutcome={showOutcome}
        />
      )}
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
                variant="borderless"
                title="Send again"
                disabled={retrying === message.id}
                onClick={() => {
                  retry(message.id);
                }}
              >
                <Icon name="refresh" size={12} />
                Retry
              </Button>
            </li>
          ))}
        </ul>
      )}
      <CreationProposals conversationId={selectedId} presentation={presentation} />
      {proposals.footer}
      <ThreadComposer
        conversationId={selectedId}
        presentation={presentation}
        onPosted={posted}
        suggestedPrompt={working === null ? suggestedPromptFor(messages ?? noMessages) : null}
        focusRequest={composerFocus.conversationId === selectedId ? composerFocus.count : 0}
      />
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
            sideChat?.onClose();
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
 * The passage a block discussion is about, at the top of its thread in the panel: one card with a
 * label line (the file and lines where the core locates it now, or the file it was started in) and
 * the quoted `selected_source` (three lines, then an ellipsis). While the passage is attached the
 * card is a button that shows its document scrolled to the passage; one the core cannot locate, or
 * shown where there is no reader, is not clickable, and the source evidence below says why. In the
 * Discussions panel the card is the panel end of the discussion tether (`useTetheredQuote`).
 */
export function PassageHeader({
  anchor,
  attachment,
  designPlace = null,
  viewerLabel,
  onShowInDocument,
  tetherId,
}: {
  anchor: DiscussionAnchor;
  attachment: Attachment;
  /** What the first place of a design request is where it has no element: its quote line names that, not a start tag. */
  designPlace?: DesignPlaceKind | null;
  /** A retained viewer request's readable label; absent on ordinary and historical discussions. */
  viewerLabel?: string | undefined;
  /** Absent where the reader is not available (the detached window): the card only quotes. */
  onShowInDocument: (() => void) | undefined;
  /** The discussion (or unposted draft) the card quotes, where the tether may reach it: in the panel. */
  tetherId?: string | undefined;
}) {
  const location = rowLocation(anchor, attachment);
  const { register: registerQuote, tethered } = useTetheredQuote(tetherId);
  const content =
    designPlace !== null ? (
      <span className="discussion-passage-location" translate="no">
        {designPlaceQuote(
          designPlace,
          attachment.kind === "attached" ? attachment.path : anchor.original.relative_path,
        )}
      </span>
    ) : (
      <>
        {location !== null && (
          <span className="discussion-passage-location" translate="no">
            {location}
          </span>
        )}
        <span className="discussion-passage-quote" translate="no">
          {viewerLabel ?? anchor.original.selected_source}
        </span>
      </>
    );
  return (
    <div className="discussion-passage-area">
      {attachment.kind === "attached" && onShowInDocument !== undefined ? (
        <button
          ref={registerQuote}
          type="button"
          className="discussion-passage"
          title="Show in document"
          data-tethered={tethered || undefined}
          onClick={onShowInDocument}
        >
          {content}
        </button>
      ) : (
        <div ref={registerQuote} className="discussion-passage" data-tethered={tethered || undefined}>
          {content}
        </div>
      )}
    </div>
  );
}

/**
 * The source evidence of an inline discussion whose passage the core cannot place: a visible
 * warning with Reattach, which asks the reader for a new block (the core appends it as evidence),
 * and the exact selected passage with its original revision. An attached passage has none: it is
 * the card above the transcript.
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
  // An attached passage is the card above the transcript; only a passage with a problem has evidence to show.
  if (attachment.kind === "attached") return null;
  return (
    <div className="discussion-source">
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
          <Icon name="unattached" size={12} />
          <span>
            {attachment.kind === "unattached"
              ? `Unattached: ${attachment.reason}`
              : `Source unavailable: ${attachment.message}`}
          </span>
        </div>
      </details>
    </div>
  );
}

/**
 * Where each other person's agent cooks on their approved requests when it differs from the
 * reader's checkout (`ownerCheckout`), by the owner's person id. The map is kept while its entries
 * are, so a presence or code context reading that changes nothing else never renders the
 * transcript again.
 */
function useRequestCheckouts(
  messages: ReadonlyArray<Message>,
  codeContext: CodeContextStatus | null,
): ReadonlyMap<string, string> {
  const entries: [string, string][] = [];
  for (const message of messages) {
    const request = message.agent_request;
    if (request?.card !== "Cooking" || entries.some(([id]) => id === request.agent_owner.id)) continue;
    const checkout = ownerCheckout(request.agent_owner, codeContext);
    if (checkout !== null) entries.push([request.agent_owner.id, checkout]);
  }
  const key = JSON.stringify(entries);
  return useMemo(() => new Map(JSON.parse(key) as [string, string][]), [key]);
}

/**
 * Other people's agents cooking in discussion `conversationId`, from presence, for the transcript.
 * A turn keeps the start it was first read with while later readings agree within two seconds (the
 * reported age arrives with network delay), and the list is kept while its entries are, so a
 * presence reading that changes nothing visible never renders the transcript again.
 */
function usePeerAgentTurns(
  specificationId: string | null,
  conversationId: string | null,
  sharing: Sharing | null,
): ReadonlyArray<PeerAgentTurn> {
  const reading = usePresenceReading(specificationId);
  const people = useMemo(() => peopleNames(sharing), [sharing]);
  // The starts of the turns shown, adjusted during render as React allows for derived state.
  const [starts, setStarts] = useState<ReadonlyMap<string, number>>(new Map());
  const read =
    reading === null || conversationId === null
      ? []
      : peerAgentTurns(reading.presence, reading.readAt, conversationId, people);
  const turns = read.map((turn) => {
    const known = starts.get(turn.key);
    return known !== undefined && Math.abs(known - turn.startedAt) <= 2000
      ? { ...turn, startedAt: known }
      : turn;
  });
  const shown = new Map(turns.map((turn) => [turn.key, turn.startedAt]));
  if (shown.size !== starts.size || turns.some((turn) => starts.get(turn.key) !== turn.startedAt))
    setStarts(shown);
  const key = JSON.stringify(turns);
  return useMemo(() => JSON.parse(key) as PeerAgentTurn[], [key]);
}
