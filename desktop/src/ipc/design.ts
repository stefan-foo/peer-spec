import type {
  ComposerState,
  CustomProperty,
  DesignComposerRequest,
  DesignDraft,
  DesignDraftInput,
  DesignEdit,
  DesignLookAgainPreference,
  DesignMessage,
  DesignPictureClip,
  DesignPlaceTarget,
  DesignResults,
  DesignReviewViews,
  DesignSubmitRequest,
  DesignView,
  DesignViewAccounting,
  DesignViewRequest,
  DiscussionAnchor,
  Draft,
  KeptVariation,
  OwnChangeReceipt,
  ShownDesignRequest,
  SubmitReceipt,
} from "../generated/bindings";
import { call } from "./host";

/** Saves the visible design as PNG through the native file dialog; cancellation writes nothing. */
export function exportDesignPicture(viewId: string, clip: DesignPictureClip): Promise<void> {
  return call("export_design_picture", { view_id: viewId, clip });
}

/**
 * `design_look_again`: whether a new design request looks again at the agent's result, the person's
 * default on this device (on until turned off, SPEC-024 REQ-185.5).
 */
export function designLookAgain(): Promise<DesignLookAgainPreference> {
  return call("design_look_again");
}

/** `save_design_look_again`: saves that default when the tray's or the dialog's switch changes. */
export function saveDesignLookAgain(preference: DesignLookAgainPreference): Promise<void> {
  return call("save_design_look_again", { preference });
}

/**
 * `register_design_view`: registers a view of a design for this window's frames. Load `url` into an
 * iframe with `sandbox="allow-scripts"` when `scripts` is true and an empty `sandbox` otherwise
 * (an untrusted project runs no scripts). A reload, or a navigation the iframe's `load` event
 * revealed, registers a new view that names the one it replaces.
 */
export function registerDesignView(request: DesignViewRequest): Promise<DesignView> {
  return call("register_design_view", { request });
}

/** `end_design_view`: ends this window's view when its frame closes; ending it again does nothing. */
export function endDesignView(viewId: string): Promise<void> {
  return call("end_design_view", { view_id: viewId });
}

/**
 * `design_view_accounting`: what the view blocked (at most 50 listed entries, all counted) for the
 * design bar's blocked-requests control. Reads the view's in-memory lists only.
 */
export function designViewAccounting(viewId: string): Promise<DesignViewAccounting> {
  return call("design_view_accounting", { view_id: viewId });
}

/**
 * The tool a design frame holds (`setTool`): `none` lets the design take every click and key,
 * `select` reports `Hover`, `Pick` and `Clear`, `play` is for canvases, and `inert` is for while
 * this interface's overlay takes the pointer above the frame (Area, the text field over an element).
 */
export type DesignTool = "none" | "select" | "play" | "inert";

/**
 * What this interface posts into a design frame (`hostMessages` in `renderer/design/protocol.json`).
 * `setPlaces` takes at most `limits.maximumPlaces` offsets, which the frame answers with `Boxes` by offset;
 * `selectRelative` asks for the parent or first child of the element at `offset`, which the frame
 * answers with a `Pick` like a click;
 * `measure` asks for `Ready` and `Boxes` now;
 * `scrollTo` scrolls the document to a position in CSS pixels, after which the frame reports `Scroll`
 * (rendered review);
 * `setSteps` names the steps of a canvas that start from the frame's screen with their start
 * elements' selectors (at most `limits.maximumSteps`), which the frame answers with `StepBoxes`.
 */
export type DesignFrameCommand =
  | { name: "setTool"; payload: { tool: DesignTool } }
  | { name: "setPlaces"; payload: { offsets: number[] } }
  | { name: "selectRelative"; payload: { offset: number; direction: "parent" | "child" } }
  | { name: "select"; payload: { offset: number } }
  | { name: "measure"; payload: Record<string, never> }
  | { name: "preview"; payload: { previews: StylePreview[] } }
  | { name: "applyTweaks"; payload: { tweaks: { name: string; value: string }[] } }
  | { name: "revertPreviews"; payload: Record<string, never> }
  | { name: "scrollTo"; payload: { x: number; y: number } }
  | { name: "pickAt"; payload: { x: number; y: number } }
  | { name: "setSteps"; payload: { steps: { step: string; selector: string }[] } };

/**
 * One previewed value (`preview`): the CSS `property` of the properties panel (`font-family`,
 * `background-color`, …, as `records.stylePreview` lists them) shown as `value` on the element at
 * `offset`; at most `limits.maximumPlaces` per message. `select` asks the frame to pick the element
 * at `offset` again after an own change reloaded it.
 */
export interface StylePreview {
  offset: number;
  property: string;
  value: string;
}

/**
 * Posts `command` into the design frame `frame` (its `contentWindow`). The frame's origin is
 * opaque, so the target origin is `*`; the commands carry only view state and offsets.
 */
export function postToDesignFrame(frame: Window, command: DesignFrameCommand): void {
  frame.postMessage({ peerSpecProtocol: 1, kind: "message", ...command }, "*");
}

/**
 * `check_design_message`: the core's verdict on an envelope the frame of `viewId` posted. Call it
 * only for messages whose `event.source` is that frame's window; `toolActive` is this interface's
 * own tool state. Act only on the view state it returns.
 */
export function checkDesignMessage(
  viewId: string,
  message: unknown,
  toolActive: boolean,
): Promise<DesignMessage> {
  return call("check_design_message", { view_id: viewId, message, tool_active: toolActive });
}

/**
 * `open_design_in_browser`: opens the saved design `relativePath` of the specification in the
 * default web browser (the `.html` association when none is set). The core opens only a design of
 * that specification; outside the app the design runs without the frame's rules. Call it only on
 * the person's menu choice.
 */
export function openDesignInBrowser(specificationId: string, relativePath: string): Promise<void> {
  return call("open_design_in_browser", {
    specification_id: specificationId,
    relative_path: relativePath,
  });
}

/** `open_design_draft`: the design draft of `relativePath`, or `null`; opening writes nothing. */
export function openDesignDraft(specificationId: string, relativePath: string): Promise<DesignDraft | null> {
  return call("open_design_draft", {
    specification_id: specificationId,
    relative_path: relativePath,
  });
}

/**
 * `save_design_draft`: saves the whole draft (places, words, note, recipient, size) and returns it
 * with its new revision. `expectedRevision` is `null` for the first save; a stale one is a
 * `conflict`.
 */
export function saveDesignDraft(
  specificationId: string,
  relativePath: string,
  expectedRevision: number | null,
  draft: DesignDraftInput,
): Promise<DesignDraft> {
  return call("save_design_draft", {
    specification_id: specificationId,
    relative_path: relativePath,
    expected_revision: expectedRevision,
    draft,
  });
}

/**
 * `relocate_design_draft`: after the screen `screenPath` changed on disk, moves the draft's places
 * on it to its saved revision `newSourceRevision`; places it cannot find come back `not_found`.
 */
export function relocateDesignDraft(
  draftId: string,
  expectedRevision: number,
  specificationId: string,
  screenPath: string,
  newSourceRevision: string,
): Promise<DesignDraft> {
  return call("relocate_design_draft", {
    draft_id: draftId,
    expected_revision: expectedRevision,
    specification_id: specificationId,
    screen_path: screenPath,
    new_source_revision: newSourceRevision,
  });
}

/** `clear_design_draft`: discards the draft and its places (the tray's Clear, after confirmation). */
export function clearDesignDraft(draftId: string, expectedRevision: number): Promise<void> {
  return call("clear_design_draft", { draft_id: draftId, expected_revision: expectedRevision });
}

/**
 * `start_design_discussion_draft`: the selection dialog's composer on `target` of the design at
 * `expectedRevision`. It stays live (not durable) until its first nonblank `save_draft`.
 */
export function startDesignDiscussionDraft(
  specificationId: string,
  draftId: string,
  relativePath: string,
  expectedRevision: string,
  target: DesignPlaceTarget,
): Promise<Draft> {
  return call("start_design_discussion_draft", {
    specification_id: specificationId,
    draft_id: draftId,
    relative_path: relativePath,
    expected_revision: expectedRevision,
    target,
  });
}

/**
 * `design_composer_state`: the selection dialog's composer state; `send_without_text` offers Send
 * with an empty field (sent as Polish).
 */
export function designComposerState(request: DesignComposerRequest): Promise<ComposerState> {
  return call("design_composer_state", { request });
}

/**
 * `send_design_request`: the host captures each screen of `clips` from the window (the pictures go
 * to the core in process, never through this call), then sends the saved design draft (with the
 * dialog's open selection) as one discussion and acts on it, idempotently by `submission_id` like
 * `submit_and_act`. A screen that could not be captured is sent without its picture and with the
 * reason. Save the draft first; `mixed_specifications` means the places belong to two
 * specifications.
 */
export function sendDesignRequest(
  request: DesignSubmitRequest,
  clips: DesignPictureClip[],
): Promise<SubmitReceipt> {
  return call("send_design_request", { request, clips });
}

/**
 * `apply_design_edit`: writes one direct edit of the design `relativePath` shown at
 * `expectedRevision` as the person's own change, recorded in local history. Refused with an
 * `own_change_refused`-family code (`document_changed`, `stand_in`, `holds_more_than_text`,
 * `token_outside`, `not_for_guests`) and nothing written. The receipt's revision is that of the
 * written file, which for a token in a stylesheet is the stylesheet.
 */
export function applyDesignEdit(
  specificationId: string,
  relativePath: string,
  expectedRevision: string,
  edit: DesignEdit,
): Promise<OwnChangeReceipt> {
  return call("apply_design_edit", {
    specification_id: specificationId,
    relative_path: relativePath,
    expected_revision: expectedRevision,
    edit,
  });
}

/**
 * `design_custom_properties`: the tokens of the design at `expectedRevision` (at most 64), with
 * their values, kinds and where each is declared; `Outside` ones are read only. A stale revision is
 * a `conflict`.
 */
export function designCustomProperties(
  specificationId: string,
  relativePath: string,
  expectedRevision: string,
): Promise<CustomProperty[]> {
  return call("design_custom_properties", {
    specification_id: specificationId,
    relative_path: relativePath,
    expected_revision: expectedRevision,
  });
}

/** `design_request_places`: the places of the request that started a discussion, or `null`. */
export function designRequestPlaces(conversationId: string): Promise<ShownDesignRequest | null> {
  return call("design_request_places", { conversation_id: conversationId });
}

/**
 * `reattach_discussion_to_element`: attaches an unattached design discussion to the picked
 * element `target` (an `Element` place) of the design at `expectedRevision`, keeping the original
 * evidence. Replaying `requestId` with the same input returns the same attachment; a stale
 * `expectedAnchorVersion` is a `conflict`.
 */
export function reattachDiscussionToElement(
  conversationId: string,
  requestId: string,
  expectedAnchorVersion: number,
  relativePath: string,
  expectedRevision: string,
  target: DesignPlaceTarget,
): Promise<DiscussionAnchor> {
  return call("reattach_discussion_to_element", {
    conversation_id: conversationId,
    request_id: requestId,
    expected_anchor_version: expectedAnchorVersion,
    relative_path: relativePath,
    expected_revision: expectedRevision,
    target,
  });
}

/**
 * `design_review_views`: the designs a proposal contains, each with its entry kind (an `Added` design has
 * no before side, a `Deleted` one no after side) and the start-tag offsets to outline in the before and
 * after views. Show a side by registering a view with a `ProposalBefore` or `ProposalAfter` source.
 */
export function designReviewViews(proposalId: string): Promise<DesignReviewViews> {
  return call("design_review_views", { proposal_id: proposalId });
}

/**
 * `design_results`: the agent results of a design (SPEC-024 design §18): its pending results newest
 * first (the first shows through a `ProposalAfter` view), the edits applied automatically and still on
 * disk, and the requests on it whose agent is cooking, each with where its bar or marker goes.
 */
export function designResults(specificationId: string, relativePath: string): Promise<DesignResults> {
  return call("design_results", { specification_id: specificationId, relative_path: relativePath });
}

/**
 * `retry_design_request`: Try again (REQ-229.7): discards the request's result and starts one more
 * turn of the same agent context on it; posts no message. Refused while the agent is still cooking.
 */
export function retryDesignRequest(messageId: string): Promise<void> {
  return call("retry_design_request", { message_id: messageId });
}

/**
 * `keep_design_variation`: Keep this on a variation result (REQ-230.4): keeps alternative `variant`
 * (1–3) without another agent turn. `Kept` when it was accepted; `Review` when the re-derived
 * proposal also changes other files or a file changed since, so the change card reviews it first.
 */
export function keepDesignVariation(
  proposalId: string,
  groupDigest: string,
  variant: number,
): Promise<KeptVariation> {
  return call("keep_design_variation", { proposal_id: proposalId, group_digest: groupDigest, variant });
}
