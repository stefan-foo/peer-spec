import { type ReactElement, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Button, InlineNotice, LoadingStatus } from "../../components";
import type { DocumentSelection, PluginViewer, ReviewSide, ViewerAskContext } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import {
  editFromViewer,
  pluginPreferences,
  readPluginResource,
  savePluginResource,
  pluginRequest,
  pluginReviewRequest,
  pluginViewerUrl,
  revealViewerArtifact,
  savePluginPreferences,
  undoEditFromViewer,
} from "../../ipc/plugins";
import { useResolvedTheme } from "../../theme/useResolvedTheme";
import {
  isViewerReady,
  isViewerRequest,
  maxRequestsInFlight,
  readViewerDecision,
  readViewerEdit,
  readViewerFullScreen,
  readViewerOpenDiscussion,
  readViewerPreferences,
  readViewerPrivateState,
  readViewerRequest,
  readViewerRevealArtifact,
  readViewerPointerMode,
  readViewerSelection,
  readViewerUndoEdit,
  readViewerViewState,
  type ViewerAgentAsk,
  type ViewerConversation,
  type ViewerDecisionRequest,
  type ViewerDocument,
  type ViewerDraft,
  type ViewerPreferences,
  type ViewerResponseMessage,
  viewerAgentClosedMessage,
  viewerAgentMessage,
  viewerErrorResponse,
  viewerFullScreenMessage,
  viewerLoadMessage,
  viewerResultResponse,
} from "./pluginViewerMessages";
import { PrivateViewerData } from "./privateViewerData";
import { savedViewState, saveViewState } from "./viewerViewStates";

/** How long a viewer may take to say `peer-spec/ready` before the frame offers Retry, in milliseconds. */
export const viewerStartTimeoutMilliseconds = 15_000;

/** One side of a change in a proposal, which a viewer in review mode draws read-only. */
export interface ReviewTarget {
  proposalId: string;
  side: ReviewSide;
}

/** Props of {@link PluginViewerFrame}. */
export interface PluginViewerFrameProps {
  /** The specification the document belongs to, for the viewer's requests. */
  specificationId: string;
  viewer: PluginViewer;
  title: string;
  document: ViewerDocument;
  /**
   * Review mode: `document` is one side of a change, not a file on disk. Requests go to the core
   * for that side of the proposal, which answers only what the extension allows in a preview;
   * the viewer's view state is neither kept nor restored, and it can neither reference nor
   * refine, because no source action is passed.
   */
  review?: ReviewTarget;
  /** Enables agent pointing only while the reader permits source actions. */
  pointerMode?: "own_agent" | null;
  /** Handles mode shortcuts from the sandbox; the reader retains mode ownership. */
  onPointerModeRequest?: ((mode: "own_agent" | null) => void) | undefined;
  /** Inserts a checked source passage into the open composer, when one is available. */
  onReference?: ((selection: DocumentSelection) => Promise<void>) | undefined;
  /** Opens an unsent agent draft anchored to a checked source passage. */
  onRefine?: ((selection: DocumentSelection, context?: ViewerAskContext) => Promise<void>) | undefined;
  /** Confirms a literal HTTPS link selected in the current source. */
  onOpenLink?: (url: string, extension: string) => Promise<void>;
  /** Offers a suggestion to the user in the reader. This action cannot submit or run an agent. */
  onCompose?:
    | ((
        selection: DocumentSelection,
        context: ViewerAskContext | undefined,
        draft: ViewerDraft,
      ) => Promise<void>)
    | undefined;
  peerDraft?: "images" | "text" | undefined;
  /**
   * Sends the person's request about a checked passage to their own agent in the background,
   * without opening a composer or the Discussions panel; resolves with the discussion it went to.
   */
  onAsk?:
    | ((
        selection: DocumentSelection,
        text: string,
        conversation: ViewerConversation,
        context?: ViewerAskContext,
        snapshotTarget?: string,
      ) => Promise<{ discussion: string; conversation: "continued" | "started" }>)
    | undefined;
  /**
   * The open discussions this viewer asked in on the document, newest first; the frame is told
   * each change (`peer-spec/agent`). Only these can be opened from the frame; `undefined` while
   * they are not known for the shown document.
   */
  asks?: ViewerAgentAsk[] | undefined;
  /** Shows a discussion the viewer asked in, in the Discussions panel. */
  onOpenDiscussion?: ((discussion: string) => void) | undefined;
  /**
   * Keep, Discard or Undo of the newest change of a discussion the viewer asked in; refuses any
   * other discussion.
   */
  onDecide?: ((discussion: string, decision: ViewerDecisionRequest["decision"]) => Promise<void>) | undefined;
  /** Whether the viewer fills the window; the frame is told each change (`peer-spec/full-screen`). */
  fullScreen?: boolean;
  /** Takes the viewer's request to enter or leave full screen; the reader decides. */
  onFullScreenRequest?: ((on: boolean) => void) | undefined;
}

// A new token on each grant, including when returning to the same document after
// a permission change. No document or project identifier travels to the frame.
function useFrameToken(identity: string | null) {
  return useMemo(() => (identity === null ? undefined : crypto.randomUUID()), [identity]);
}

/**
 * Draws a document with an extension's viewer (SPEC-022 D9): the viewer page runs in a sandboxed
 * frame without `allow-same-origin`, so it has an opaque origin and no access to this window. The
 * frame says `peer-spec/ready` when it can listen; the interface answers with the document and the
 * appearance, and again for every new revision or appearance. A viewer whose extension allows it
 * may also post `peer-spec/request`; the interface forwards it to the core for the revision shown
 * (at most {@link maxRequestsInFlight} at once) and answers `peer-spec/response` (SPEC-031 §3).
 *
 * Source actions (`peer-spec/selection`: reference, refine and ask) and decisions
 * (`peer-spec/decision`) go to the reader's callbacks and are answered the same way; ask sends the
 * person's request to their own agent in the background. The frame is told the state of each
 * discussion it asked in (`peer-spec/agent`, with state `closed` once a discussion leaves the list)
 * and full screen (`peer-spec/full-screen`) as they change, without a new load; each load carries
 * both, so only what differs from the last load or message is told again. It may ask to open one of
 * those discussions or to enter or leave full screen for the document it shows, and the reader
 * decides.
 *
 * Edits (`peer-spec/edit`) and their undo (`peer-spec/undo-edit`) go to the core, which runs the
 * extension's program and writes the person's own change, when the core says the viewer may edit
 * the document (`viewer.edits`) and the frame is not in review mode; the new revision arrives as
 * the usual new load.
 *
 * The frame has no storage of its own, so the interface keeps two kinds of state for it. A
 * `peer-spec/view-state` message keeps a JSON value for the document at its `path` in memory for
 * this app session ({@link saveViewState}); every load carries what is kept for the shown document
 * as `viewState`, read when the load is sent, so saving never sends a load. A
 * `peer-spec/preferences` message saves a JSON object for the whole extension through the core,
 * kept across restarts; every load carries the latest copy as `preferences`. The frame reads them
 * when it mounts and whenever the extension settings change; a load sent before the read arrives
 * carries `null`, and a read that brings other preferences than the frame's copy sends a new load.
 * In review mode ({@link PluginViewerFrameProps.review}) requests are answered from a side of a
 * change and nothing is kept for later. Only the frame's own window is heard. The frame stays mounted while the document changes, so the
 * viewer keeps its state; the caller keys it by extension and entry. Until the frame says ready it
 * is covered by a loading line; a frame silent for {@link viewerStartTimeoutMilliseconds} is
 * covered by a failure line with Retry, which loads the viewer again.
 */
export function PluginViewerFrame({
  specificationId,
  viewer,
  title,
  document,
  review,
  pointerMode = null,
  onPointerModeRequest,
  onReference,
  onRefine,
  onCompose,
  onOpenLink,
  peerDraft,
  onAsk,
  asks,
  onOpenDiscussion,
  onDecide,
  fullScreen = false,
  onFullScreenRequest,
}: PluginViewerFrameProps): ReactElement {
  const frameRef = useRef<HTMLIFrameElement>(null);
  const appearance = useResolvedTheme();
  // Counts the ready signals, so a frame that reloads is answered again.
  const [readySignals, setReadySignals] = useState(0);
  // Grows when the person retries a viewer that never said ready; it remounts the frame.
  const [attempt, setAttempt] = useState(0);
  // Parent-owned identity changes with the document/revision; the sandbox cannot choose a
  // crop or substitute bytes. Native capture checks this identity around the frozen surface.
  const frameIdentity = JSON.stringify([
    specificationId,
    viewer.plugin_id,
    viewer.entry,
    viewer.checksum,
    viewer.private_installation,
    document.path,
    document.revision,
    attempt,
  ]);
  const snapshotTarget = useFrameToken(viewer.request_snapshots ? frameIdentity : null);
  const [silent, setSilent] = useState(false);
  // The extension's saved preferences as far as this frame knows: the core's text and its value.
  const preferences = useRef<{ text: string | null; value: ViewerPreferences | null }>({
    text: null,
    value: null,
  });
  // Grows when a read brings preferences other than the frame's copy, so a new load goes out.
  const [preferencesReads, setPreferencesReads] = useState(0);
  // Grows when a save fails, so the saved preferences are read again and replace the copy.
  const [failedSaves, setFailedSaves] = useState(0);
  const settingsRevision = useSettingsRevision("Plugins");
  const pluginId = viewer.plugin_id;
  // What a request is about: the document shown when it arrives.
  // A revoked grant never comes back to life, even for identical document bytes.
  const keepPrivateState = review === undefined && viewer.private_state === true && !!viewer.checksum;
  const privateStateScope = useFrameToken(keepPrivateState ? frameIdentity : null);
  const canRefine = review === undefined && !viewer.private_state && onRefine !== undefined;
  const canCompose = review === undefined && onCompose !== undefined;
  // Pointing chooses a passage. A private viewer must still use the reviewed draft path.
  const canPoint = canRefine || canCompose;
  const requestTarget = useRef({
    canPoint,
    privateStateScope,
    specificationId,
    viewer,
    document,
    review,
    onReference,
    onRefine,
    onCompose,
    onOpenLink,
    peerDraft,
    onPointerModeRequest,
    onAsk,
    asks,
    onOpenDiscussion,
    onDecide,
    fullScreen,
    onFullScreenRequest,
  });
  useLayoutEffect(() => {
    requestTarget.current = {
      canPoint,
      privateStateScope,
      specificationId,
      viewer,
      document,
      review,
      onReference,
      onRefine,
      onCompose,
      onOpenLink,
      peerDraft,
      onPointerModeRequest,
      onAsk,
      asks,
      onOpenDiscussion,
      onDecide,
      fullScreen,
      onFullScreenRequest,
    };
  }, [
    canPoint,
    privateStateScope,
    specificationId,
    viewer,
    document,
    review,
    onReference,
    onRefine,
    onCompose,
    onOpenLink,
    peerDraft,
    onPointerModeRequest,
    onAsk,
    asks,
    onOpenDiscussion,
    onDecide,
    fullScreen,
    onFullScreenRequest,
  ]);

  useEffect(() => {
    let active = true;
    pluginPreferences(pluginId).then(
      (text) => {
        if (!active || text === preferences.current.text) return;
        // The core accepts only JSON object text.
        preferences.current = { text, value: text === null ? null : (JSON.parse(text) as ViewerPreferences) };
        setPreferencesReads((count) => count + 1);
      },
      () => {
        // The viewer keeps the copy it has; the next settings change reads again.
      },
    );
    return () => {
      active = false;
    };
  }, [pluginId, settingsRevision, failedSaves]);

  useEffect(() => {
    let privateData: PrivateViewerData | undefined;
    let inFlight = 0;
    let mounted = true;
    const answer = (message: ViewerResponseMessage): void => {
      // The frame has an opaque origin, so "*" is the only target origin that reaches it.
      if (mounted) frameRef.current?.contentWindow?.postMessage(message, "*");
    };
    const onMessage = (event: MessageEvent): void => {
      const frame = frameRef.current?.contentWindow;
      if (frame == null || event.source !== frame) return;
      if (isViewerReady(event.data)) {
        setReadySignals((count) => count + 1);
        return;
      }
      const target = requestTarget.current;
      const viewState = readViewerViewState(event.data);
      if (viewState !== null) {
        // A side of a change is not a document to come back to.
        if (target.review !== undefined || target.viewer.private_state) return;
        // Under the message's path: a viewer may save for the previous document after a switch.
        saveViewState(target.viewer.plugin_id, target.specificationId, viewState.path, viewState.state);
        return;
      }
      const saved = readViewerPreferences(event.data);
      if (saved !== null) {
        if (target.viewer.private_state) return;
        const text = JSON.stringify(saved);
        if (text === preferences.current.text) return;
        preferences.current = { text, value: saved };
        savePluginPreferences(target.viewer.plugin_id, text).catch(() => {
          if (mounted) setFailedSaves((count) => count + 1);
        });
        return;
      }
      const pointing = readViewerPointerMode(event.data, target.document);
      if (pointing !== null) {
        if (pointing.mode === null || target.canPoint) {
          target.onPointerModeRequest?.(pointing.mode);
        }
        return;
      }
      const fullScreenRequest = readViewerFullScreen(event.data, target.document);
      if (fullScreenRequest !== null) {
        target.onFullScreenRequest?.(fullScreenRequest.on);
        return;
      }
      const opening = readViewerOpenDiscussion(event.data);
      if (opening !== null) {
        // Only a discussion this viewer asked in on the shown document can be opened.
        if (target.asks?.some((ask) => ask.discussion === opening.discussion) === true) {
          target.onOpenDiscussion?.(opening.discussion);
        }
        return;
      }
      // Runs a source action or a decision, at most `maxRequestsInFlight` at once, and answers it.
      const settle = (id: string, act: () => Promise<unknown>): void => {
        if (inFlight >= maxRequestsInFlight) {
          answer(viewerErrorResponse(id, "Too many requests at once. Wait for an answer and try again."));
          return;
        }
        inFlight += 1;
        Promise.resolve()
          .then(act)
          .then(
            (result) => {
              answer(viewerResultResponse(id, result ?? null));
            },
            (error: unknown) => {
              answer(viewerErrorResponse(id, describeFailure(error)));
            },
          )
          .finally(() => {
            inFlight -= 1;
          });
      };
      const state = readViewerPrivateState(event.data);
      if (state !== null) {
        if ("type" in state) {
          answer(state);
          return;
        }
        if (!target.viewer.checksum || state.scope !== target.privateStateScope) {
          answer(viewerErrorResponse(state.id, "Private data is unavailable for this document."));
          return;
        }
        const identity = {
          specification_id: target.specificationId,
          plugin_id: target.viewer.plugin_id,
          checksum: target.viewer.checksum,
          ...(target.viewer.private_installation
            ? { private_installation: target.viewer.private_installation }
            : {}),
          path: target.document.path,
          revision: target.document.revision,
        };
        if (privateData?.scope !== state.scope) privateData = new PrivateViewerData(state.scope, identity);
        const data = privateData;
        if (state.action === "autosave") {
          // The queue owns this snapshot before the viewer can navigate away. Replies
          // carry a version only, and are never published to another document.
          const { id } = state;
          const respond = (reply: ViewerResponseMessage) => {
            answer(
              requestTarget.current.privateStateScope === data.scope
                ? reply
                : viewerErrorResponse(id, "The document changed while saving private data."),
            );
          };
          void data.autosave(state.value).then(
            (result) => {
              respond(viewerResultResponse(id, result));
            },
            (error: unknown) => {
              respond(viewerErrorResponse(id, describeFailure(error)));
            },
          );
          return;
        }
        settle(state.id, async () => {
          const checkAccess = () => {
            if (requestTarget.current.privateStateScope !== state.scope) {
              throw new Error("The document changed while accessing private data.");
            }
          };
          checkAccess();
          if (state.action === "readFile" || state.action === "saveFile") {
            if (state.action === "saveFile") {
              await savePluginResource(identity, state.digest, state.bytes);
              checkAccess();
              return null;
            }
            const resource = await readPluginResource(identity, state.digest);
            checkAccess();
            return resource;
          }
          const saved =
            state.action === "read" ? await data.read() : await data.save(state.expected, state.value);
          checkAccess();
          return {
            version: saved.version,
            value: saved.value === null ? null : (JSON.parse(saved.value) as unknown),
            ...("unsaved" in saved && typeof saved.unsaved === "string"
              ? { unsaved: JSON.parse(saved.unsaved) as unknown }
              : {}),
          };
        });
        return;
      }
      const reveal = readViewerRevealArtifact(event.data);
      if (reveal !== null) {
        if ("type" in reveal) {
          answer(reveal);
          return;
        }
        if (target.review !== undefined || !target.viewer.reveal_artifacts) {
          answer(viewerErrorResponse(reveal.id, "This viewer cannot reveal artifacts."));
          return;
        }
        settle(reveal.id, () =>
          revealViewerArtifact(
            target.specificationId,
            target.viewer.plugin_id,
            target.document.path,
            target.document.revision,
            reveal.artifactId,
          ),
        );
        return;
      }
      const decision = readViewerDecision(event.data);
      if (decision !== null) {
        if ("type" in decision) {
          answer(decision);
          return;
        }
        const decide = target.onDecide;
        if (decide === undefined || target.viewer.private_state) {
          answer(viewerErrorResponse(decision.id, "Changes can’t be decided from this view."));
          return;
        }
        settle(decision.id, () => decide(decision.discussion, decision.decision));
        return;
      }
      const edit = readViewerEdit(event.data);
      if (edit !== null) {
        if ("type" in edit) {
          answer(edit);
          return;
        }
        if (target.review !== undefined || !target.viewer.edits) {
          answer(viewerErrorResponse(edit.id, "This viewer can’t change the document right now."));
          return;
        }
        settle(edit.id, () =>
          editFromViewer(
            target.specificationId,
            target.viewer.plugin_id,
            target.document.path,
            edit.revision,
            edit.method,
            edit.params,
          ),
        );
        return;
      }
      const undoEdit = readViewerUndoEdit(event.data, target.document);
      if (undoEdit !== null) {
        if ("type" in undoEdit) {
          answer(undoEdit);
          return;
        }
        if (target.review !== undefined || !target.viewer.edits || target.viewer.private_state) {
          answer(viewerErrorResponse(undoEdit.id, "Changes can’t be undone from this view."));
          return;
        }
        settle(undoEdit.id, () =>
          undoEditFromViewer(target.specificationId, target.document.path, undoEdit.change),
        );
        return;
      }
      const selection = readViewerSelection(event.data, target.document);
      if (selection !== null) {
        if ("type" in selection) {
          answer(selection);
          return;
        }
        if (selection.action === "openLink") {
          const reviewLink = target.onOpenLink;
          if (target.review || !reviewLink) {
            answer(viewerErrorResponse(selection.id, "Links are unavailable in this view."));
            return;
          }
          settle(selection.id, () => reviewLink(selection.url, target.viewer.plugin_name));
          return;
        }
        if (selection.action === "compose") {
          const compose = target.onCompose;
          const { draft } = selection;
          const peersAllowed =
            target.peerDraft === "images" || (target.peerDraft === "text" && draft.images.length === 0);
          if (target.review || !compose || (draft.recipient === "peers" && !peersAllowed)) {
            answer(
              viewerErrorResponse(selection.id, "That draft is unavailable for this document or audience."),
            );
            return;
          }
          settle(selection.id, () => compose(selection.selection, selection.context, draft));
          return;
        }
        // Data from a private document may leave its viewer only through host review.
        if (target.viewer.private_state) {
          answer(viewerErrorResponse(selection.id, "Private data requires a reviewed draft."));
          return;
        }
        if (selection.action === "ask") {
          const ask = target.onAsk;
          if (ask === undefined) {
            answer(
              viewerErrorResponse(selection.id, "Your agent can’t be asked from this document right now."),
            );
            return;
          }
          const capture = target.viewer.request_snapshots
            ? frameRef.current?.dataset.viewerCapture
            : undefined;
          settle(selection.id, () =>
            capture === undefined
              ? ask(selection.selection, selection.text, selection.conversation, selection.context)
              : ask(selection.selection, selection.text, selection.conversation, selection.context, capture),
          );
          return;
        }
        const action = selection.action === "reference" ? target.onReference : target.onRefine;
        if (action === undefined) {
          answer(
            viewerErrorResponse(
              selection.id,
              selection.action === "reference"
                ? "Open a discussion or draft before referencing this element in chat."
                : "This document cannot start an agent draft right now.",
            ),
          );
          return;
        }
        settle(selection.id, () =>
          selection.action === "refine" && selection.context !== undefined
            ? action(selection.selection, selection.context)
            : action(selection.selection),
        );
        return;
      }
      const read = readViewerRequest(event.data);
      if (read === null) return;
      if (!isViewerRequest(read)) {
        answer(read);
        return;
      }
      if (!target.viewer.requests) {
        answer(viewerErrorResponse(read.id, "This viewer cannot make requests."));
        return;
      }
      if (inFlight >= maxRequestsInFlight) {
        answer(viewerErrorResponse(read.id, "Too many requests at once. Wait for an answer and try again."));
        return;
      }
      inFlight += 1;
      (target.review === undefined
        ? pluginRequest(
            target.specificationId,
            target.viewer.plugin_id,
            target.document.path,
            target.document.revision,
            read.method,
            read.params,
          )
        : pluginReviewRequest(
            target.review.proposalId,
            target.viewer.plugin_id,
            target.document.path,
            target.review.side,
            read.method,
            read.params,
          )
      )
        .then(
          (result) => {
            answer(viewerResultResponse(read.id, result));
          },
          (error: unknown) => {
            answer(viewerErrorResponse(read.id, describeFailure(error)));
          },
        )
        .finally(() => {
          inFlight -= 1;
        });
    };
    window.addEventListener("message", onMessage);
    return () => {
      mounted = false;
      window.removeEventListener("message", onMessage);
    };
  }, []);

  const { path, source, revision } = document;
  // Only availability reaches the viewer; new callback identities must not resend the load.
  const canReference = !viewer.private_state && onReference !== undefined;
  const canOpenLink = review === undefined && onOpenLink !== undefined;
  const canAsk = !viewer.private_state && onAsk !== undefined;
  const canFullScreen = onFullScreenRequest !== undefined;
  const canEdit = review === undefined && viewer.edits;
  const canRevealArtifact = review === undefined && viewer.reveal_artifacts === true;
  // What the frame was last told of full screen and of each discussion (by the last load or a
  // message since), so a change is told once and a load's state is not told again.
  const toldFullScreen = useRef(false);
  const toldAsks = useRef(new Map<string, string>());
  useEffect(() => {
    if (readySignals === 0) return;
    const target = requestTarget.current;
    const asks = target.asks ?? [];
    toldFullScreen.current = target.fullScreen;
    toldAsks.current = new Map(asks.map((ask) => [ask.discussion, JSON.stringify(ask)]));
    // The frame has an opaque origin, so "*" is the only target origin that reaches it.
    frameRef.current?.contentWindow?.postMessage(
      {
        ...viewerLoadMessage(
          { path, source, revision },
          appearance,
          {
            reference: canReference,
            refine: canRefine,
            refineContext: canRefine || canCompose,
            ...(canOpenLink ? { openLink: true } : {}),
            ...(canCompose ? { compose: true, ...(peerDraft ? { peerDraft } : {}) } : {}),
            ask: canAsk,
            askContext: canAsk,
            fullScreen: canFullScreen,
            edit: canEdit,
            revealArtifact: canRevealArtifact,
            ...(privateStateScope === undefined ? {} : { privateState: true }),
          },
          canPoint ? pointerMode : null,
          // Read at send time, not a dependency: saving a view state must not send a load.
          target.review === undefined
            ? savedViewState(target.viewer.plugin_id, target.specificationId, path)
            : null,
          preferences.current.value,
          // Read at send time too: their changes have messages of their own, which keep the view.
          target.fullScreen,
          asks,
        ),
        ...(privateStateScope === undefined ? {} : { privateStateScope }),
      },
      "*",
    );
  }, [
    readySignals,
    preferencesReads,
    path,
    source,
    revision,
    appearance,
    canReference,
    canPoint,
    canRefine,
    canCompose,
    canOpenLink,
    peerDraft,
    canAsk,
    canFullScreen,
    canEdit,
    canRevealArtifact,
    privateStateScope,
    pointerMode,
  ]);

  // Full screen and the viewer's discussions reach a ready frame as they change, without a load:
  // full screen when it differs from what the frame was told, one `peer-spec/agent` for each
  // discussion whose state differs, and one with state `closed` for each that left the list. The
  // asks of another document are not known yet (`undefined`), so nothing is told until they are.
  const started = readySignals > 0;
  useEffect(() => {
    if (!started || toldFullScreen.current === fullScreen) return;
    toldFullScreen.current = fullScreen;
    frameRef.current?.contentWindow?.postMessage(viewerFullScreenMessage(fullScreen), "*");
  }, [started, fullScreen]);
  useEffect(() => {
    if (!started || asks === undefined) return;
    const told = toldAsks.current;
    const listed = new Set(asks.map((ask) => ask.discussion));
    for (const discussion of [...told.keys()]) {
      if (listed.has(discussion)) continue;
      told.delete(discussion);
      frameRef.current?.contentWindow?.postMessage(viewerAgentClosedMessage(discussion), "*");
    }
    for (const ask of asks) {
      const text = JSON.stringify(ask);
      if (told.get(ask.discussion) === text) continue;
      told.set(ask.discussion, text);
      frameRef.current?.contentWindow?.postMessage(viewerAgentMessage(ask), "*");
    }
  }, [started, asks]);

  // A viewer that has not said ready by the timeout is reported once; its ready signal still wins.
  useEffect(() => {
    if (readySignals > 0) return;
    const timer = window.setTimeout(() => {
      setSilent(true);
    }, viewerStartTimeoutMilliseconds);
    return () => {
      window.clearTimeout(timer);
    };
  }, [readySignals, attempt]);
  const starting = readySignals === 0;

  return (
    <div className="plugin-viewer">
      <iframe
        key={attempt}
        ref={frameRef}
        data-viewer-capture={snapshotTarget}
        className="plugin-viewer-frame"
        style={{ colorScheme: appearance }}
        aria-label={title}
        src={pluginViewerUrl(viewer)}
        sandbox="allow-scripts"
        referrerPolicy="no-referrer"
      />
      {starting && (
        <div className="plugin-viewer-status">
          {silent ? (
            <InlineNotice
              severity="warning"
              action={
                <Button
                  size="small"
                  onClick={() => {
                    setSilent(false);
                    setAttempt((count) => count + 1);
                  }}
                >
                  Retry
                </Button>
              }
            >
              {`${viewer.plugin_name} didn’t start`}
            </InlineNotice>
          ) : (
            <LoadingStatus bar>Loading viewer…</LoadingStatus>
          )}
        </div>
      )}
    </div>
  );
}
