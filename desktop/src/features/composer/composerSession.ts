import { type Addressed, addressEdit, answersOnly, chooseCommand, withoutAsk } from "./agentAddressing";
import type {
  AgentActionIntent,
  AgentMode,
  AgentChoice,
  AgentRun,
  CompactionOutcome,
  CompanionState,
  ComposerPreferences,
  ComposerState,
  ConversationSnapshot,
  DiscussionOwner,
  DiscussionVisibility,
  Draft,
  DraftRevision,
  EditingJob,
  FollowUp,
  FollowUpReceipt,
  FollowUpRequest,
  InlineChatDefaults,
  LocatedExtensionCommand,
  LocatedPeerToken,
  LocatedSpecReference,
  LocatedSkillMention,
  Message,
  PersonAgent,
  ProviderKind,
  ScreenOnCanvas,
  SubmitReceipt,
  SubmitRequest,
} from "../../generated/bindings";
import { describeFailure, failureCode } from "../../ipc/host";
import {
  type AttachmentKind,
  addRefusal,
  holdingsOf,
  kindOf,
  pastedName,
  prepareFile,
  refusalText,
} from "./attachmentFiles";
import {
  answersOnly as sendsAnswer,
  attachmentsBlockedReason,
  canResumeConversation,
  resumeIntent,
  steersTurn,
  stoppableRunId,
} from "./composerAdvice";
import { type ComposerRecipient, ownAgent, sameRecipient } from "./recipient";
import {
  type Projection,
  emptyProjection,
  joinProjections,
  locateProjection,
  mayHoldReference,
  mayHoldExtensionCommand,
  projectBody,
  sourceOf,
} from "./mentionProjection";
import { mayHoldPeerToken } from "./peerTokens";
import { submissionDigest } from "./submissionDigest";
import {
  type SubmissionApi,
  type SubmissionOutcome,
  failureWording,
  submitOnce,
  triageFailure,
} from "./submitFlow";

/**
 * What a send does while the discussion's own turn is running: the default keeps the message as a
 * follow-up for the next turn (Enter); `steer` keeps it as a follow-up and hands it to the running
 * turn at once (the primary modifier with Enter, or a queued row's Steer). Without a running turn both send as the mode says.
 */
export type SendKind = "default" | "steer";

/** The commands a composer session uses, so a test can stand in for the host. */
export interface ComposerApi extends SubmissionApi {
  /** Records the canvas target of a prefilled `/design` request before the turn is admitted. */
  submitDesignScreen: (request: SubmitRequest, canvas: ScreenOnCanvas | null) => Promise<SubmitReceipt>;
  /** `queue_follow_up`: keeps the draft for the next turn, or submits it when nothing runs. */
  queueFollowUp: (request: FollowUpRequest) => Promise<FollowUpReceipt>;
  /** `edit_follow_up`: takes a follow-up back into this draft. */
  editFollowUp: (
    followUpId: string,
    expectedVersion: number,
    draftId: string,
    expectedDraftRevision: number,
  ) => Promise<Draft>;
  /** `take_back_queued_edit`: takes a waiting request and its posted message back into this draft. */
  takeBackQueuedEdit: (
    jobId: string,
    version: number,
    draftId: string,
    expectedDraftRevision: number,
  ) => Promise<Draft>;
  saveDraft: (draftId: string, expectedRevision: number, title: string, body: string) => Promise<Draft>;
  /** `add_draft_attachment`: adds one file to the draft as its next revision. */
  addDraftAttachment: (
    draftId: string,
    expectedRevision: number,
    name: string,
    content: Blob,
  ) => Promise<Draft>;
  /** `remove_draft_attachment`: takes one attachment off the draft as its next revision. */
  removeDraftAttachment: (draftId: string, expectedRevision: number, attachmentId: string) => Promise<Draft>;
  /** `add_draft_excerpt_reply`: adds an excerpt reply (chip) to the draft as its next revision. */
  addDraftExcerptReply: (
    draftId: string,
    expectedRevision: number,
    sourceMessageId: string,
    excerpt: string,
    note: string,
  ) => Promise<Draft>;
  /** `update_draft_excerpt_reply_note`: replaces the note of the chip at `index`. */
  updateDraftExcerptReplyNote: (
    draftId: string,
    expectedRevision: number,
    index: number,
    note: string,
  ) => Promise<Draft>;
  /** `remove_draft_excerpt_reply`: takes the chip at `index` off the draft. */
  removeDraftExcerptReply: (draftId: string, expectedRevision: number, index: number) => Promise<Draft>;
  readDraft: (draftId: string) => Promise<Draft>;
  saveComposerPreferences: (draftId: string, preferences: ComposerPreferences) => Promise<unknown>;
  /** `set_draft_visibility`: who can read the discussion an unposted draft starts. */
  setDraftVisibility: (draftId: string, visibility: DiscussionVisibility) => Promise<Draft>;
  composerStateForDraft: (draftId: string) => Promise<ComposerState>;
  /** The discussion with its turn in progress and newest personal run (`active_run_id`, `latest_run_id`). */
  conversationSnapshot: (conversationId: string) => Promise<ConversationSnapshot>;
  /** The newest posted comment of a person: the target of Continue conversation. */
  latestHumanMessage: (conversationId: string) => Promise<Message | null>;
  beginAgentAction: (
    conversationId: string,
    runId: string,
    expectedMessageVersion: number,
    triggerMessageId: string,
    intent: AgentActionIntent,
  ) => Promise<AgentRun>;
  /** `retry_failed_run`: the core runs the failed run's action again as the run `runId`. */
  retryFailedRun: (failedRunId: string, runId: string) => Promise<AgentRun>;
  /** `dismiss_run_failure`: the discussion no longer needs the person for the failed run. */
  dismissRunFailure: (runId: string) => Promise<unknown>;
  /** `reset_agent_context`: the discussion's next turn opens a new agent context. */
  resetAgentContext: (conversationId: string) => Promise<unknown>;
  /** `compact_agent_context`: compacts the discussion's own agent context now, as a long operation. */
  compactAgentContext: (operationId: string, conversationId: string) => Promise<CompactionOutcome>;
  stopAgent: (runId: string) => Promise<unknown>;
  /** `set_second_agent`: brings a second agent into the discussion, or changes its model or level. */
  setSecondAgent: (conversationId: string, choice: InlineChatDefaults) => Promise<unknown>;
  /** `remove_second_agent`: takes the second agent out of the discussion; its messages stay. */
  removeSecondAgent: (conversationId: string) => Promise<unknown>;
  locateSkillMentions: (body: string) => Promise<LocatedSkillMention[]>;
  locateExtensionCommands: (body: string) => Promise<LocatedExtensionCommand[]>;
  locatePeerTokens: (body: string) => Promise<LocatedPeerToken[]>;
  locateReferences: (body: string) => Promise<LocatedSpecReference[]>;
  /** The body as it is sent to `provider`: typed `$name`s of its skills pinned, every selection checked. */
  prepareSkillMentions: (
    operationId: string,
    owner: DiscussionOwner,
    provider: ProviderKind | null,
    body: string,
  ) => Promise<string>;
  refinePrompt: (operationId: string, owner: DiscussionOwner, draft: string) => Promise<string>;
  cancelOperation: (operationId: string) => Promise<unknown>;
}

/** What the attachments need from the page: the files' bytes and previews, so a test can stand in. */
export interface AttachmentFiles {
  /** The bytes to upload for `file`; a big image is shrunk. */
  prepare: (file: File) => Promise<Blob>;
  /** A local address that shows the chosen `file` at once. */
  previewUrl: (file: Blob) => string;
  /** Lets go of an address from {@link previewUrl}. */
  releasePreview: (url: string) => void;
}

/** The page's own files: the browser's canvas and object addresses. */
const browserFiles: AttachmentFiles = {
  prepare: prepareFile,
  previewUrl: (file) => URL.createObjectURL(file),
  releasePreview: (url) => {
    URL.revokeObjectURL(url);
  },
};

/**
 * What a design's selection dialog changes about its composer (SPEC-024 design §24): the core
 * answers `composer_state` for the design (an empty field may send), and Send posts the design
 * request, with the design draft and the open selection, instead of a plain submission. The text,
 * the choices, the saving and the retry identity stay the session's own.
 */
export interface DesignSending {
  /** Reads the composer state for the dialog's inline draft `draftId`. */
  composerState: (draftId: string) => Promise<ComposerState>;
  /**
   * Sends the saved design draft and the open selection (`submit_design_request`). `discussionDraft`
   * is the dialog's inline draft with the revision its text was saved as, or `null` for an empty field.
   */
  submit: (request: SubmitRequest, discussionDraft: DraftRevision | null) => Promise<SubmitReceipt>;
  /** What else the request is made of (the design draft's revision); part of the retry digest. */
  digestContext: string;
}

/** What a session needs from its surroundings. */
export interface ComposerDeps {
  api: ComposerApi;
  /** The page's files; the browser's own unless a test stands in. */
  attachmentFiles?: AttachmentFiles;
  /** A fresh UUID, for submission and operation identities. */
  newId: () => string;
  /** Runs `action` after `milliseconds`; returns what cancels it. */
  later: (action: () => void, milliseconds: number) => () => void;
  /** Told about every submission the core recorded, whether or not a view still shows the composer. */
  posted?: (draftId: string, receipt: SubmitReceipt) => void;
  /** Told about every turn the core admitted for an explicit action on a posted comment. */
  admitted?: (draftId: string, run: AgentRun) => void;
}

/**
 * How long typing must pause before the draft is saved; every change restarts the wait, so typing
 * does not write on every keystroke. Leaving the composer and quitting save at once.
 */
export const autosaveMilliseconds = 1000;

/**
 * Who a composer's draft belongs to: its specification, or its project for a project discussion.
 * The core keeps exactly one of the two owner columns set.
 */
export function draftOwner(draft: Draft): DiscussionOwner {
  if (draft.specification_id !== null) return { Specification: { specification_id: draft.specification_id } };
  if (draft.project_id !== null) return { Project: { project_id: draft.project_id } };
  throw new Error("The draft names neither a specification nor a project.");
}

/** The state of the prompt refinement of the draft. */
export type RefinementState =
  | { kind: "idle" }
  | { kind: "running" }
  // The draft was replaced by its refinement; `original` is what Undo puts back.
  | { kind: "done"; original: Projection };

/**
 * A file the person chose that the core has not stored yet: its tile shows the chosen file at once
 * and a quiet busy state, and is replaced by the stored attachment's tile.
 */
export interface PendingAttachment {
  /** Names the file in this session; the stored attachment gets its own id from the core. */
  key: string;
  name: string;
  kind: AttachmentKind;
  bytes: number;
  /** A local address of the chosen image; `null` for any other file. */
  previewUrl: string | null;
}

/** A composer's state for its view. A new object whenever anything in it changed. */
export interface ComposerSnapshot {
  /** The mentions of the saved text were located; before that the text is not shown. */
  loaded: boolean;
  /** The draft as the core last confirmed it; its revision is the save's compare-and-set token. */
  draft: Draft;
  projection: Projection;
  /** Who the next message goes to (the To chip), saved with the discussion's choices (REQ-128.3). */
  to: ComposerRecipient;
  /**
   * `/ask`: the next message is answered, never turned into a change (D2). Always whether the text
   * holds `/ask` (`answersOnly`), so it is saved and posted with the message.
   */
  answerOnly: boolean;
  /** The canvas and node of Add ▸ New screen… (REQ-237.2), whose proposal adds the screen's node too. */
  screenCanvas: ScreenOnCanvas | null;
  /**
   * The other people's agents the core last offered (`agents`), with why one cannot take a
   * message. They do not depend on the choices, so they stay shown while a changed choice is read.
   */
  agents: ReadonlyArray<PersonAgent>;
  /** The discussion’s own model choice; `null` follows the Settings defaults. */
  model: InlineChatDefaults | null;
  /** The discussion’s own mode; `null` follows the default of its model’s provider. */
  mode: AgentMode | null;
  /** What the core last said about the next turn’s permission mode; `null` until it has said. */
  knownAccess: KnownAccess | null;
  /**
   * The discussion allows commands where no sandbox confines them (“Allow for this discussion”).
   * Only an approval card turns it on; the composer can only turn it off.
   */
  commandsAllowed: boolean;
  /** A screenshot approval granted app-window capture for this chat; this control can revoke it. */
  appScreenshotsAllowed: boolean;
  /** The core's answer for the choices shown now; `null` while unknown (not yet read, or a choice just changed). */
  state: ComposerState | null;
  /** Why the core's answer could not be read. */
  stateFailure: string | null;
  /** The discussion’s own turn in progress, which the next Ask or Agent message steers. */
  activeRunId: string | null;
  /** The discussion’s own newest run of any status, which the run area shows. */
  latestRunId: string | null;
  /** The person dismissed the failure of the newest run, so its notice is not shown. */
  latestRunFailureDismissed: boolean;
  /** Retry or Dismiss of the failed run is in flight. */
  runFailureBusy: boolean;
  /** Why the last Continue conversation, or Retry, Start new session or Dismiss of the failed run, did not take effect. */
  runFailureActionFailure: string | null;
  /** The discussion's second agent, or whether it can have one; `null` before the discussion is posted or read. */
  secondAgent: CompanionState | null;
  /** The discussion revision the state was read at; the displayed version an explicit action captures. */
  messageVersion: number | null;
  /** The newest posted comment of a person, the target of Continue conversation. */
  latestHuman: Message | null;
  /** Continue conversation is being admitted by the core. */
  continuing: boolean;
  /** Why the last Stop could not be requested. */
  stopFailure: string | null;
  /** The run whose stop request is in flight; the run's own state then settles it. */
  stoppingRunId: string | null;
  /** Sending or taking a message back owns the draft until the core's new revision is shown. */
  posting: boolean;
  /** A submission whose outcome is not known is retained, so the next send can only replay it. */
  submissionPending: boolean;
  failure: string | null;
  /**
   * Why a steer the running turn could not take yet was refused (stopping, ending, not ready): a
   * notice, not a failure. Nothing was sent and the draft is kept.
   */
  steerRefusal: string | null;
  /** The draft or its choices could not be saved; Retry save tries again. */
  saveFailure: string | null;
  refinement: RefinementState;
  refinementFailure: string | null;
  /** The operation of `/compact` compacting your agent's context, `null` when none runs; Stop cancels it. */
  compactionOperation: string | null;
  /** Text or choices that the core has not confirmed yet. */
  unsaved: boolean;
  /** Files being added, after the draft's stored attachments in the order they were chosen. */
  pendingAttachments: ReadonlyArray<PendingAttachment>;
  /**
   * The local picture of each image just stored, by attachment id: the tile shows it under the stored picture until
   * that has loaded (`releaseAttachmentPreview`), so the swap never flashes empty.
   */
  attachmentPreviews: ReadonlyMap<string, string>;
  /** Why files were not added; shown dismissable until the next addition. */
  attachmentFailure: string | null;
}

/** The behavior of one submission, captured at the click so a later change cannot alter what may have reached the core. */
interface FrozenSubmission {
  to: ComposerRecipient;
  /** `/ask`: the message asks for an answer; what that means for To is the core's rule. */
  answerOnly: boolean;
  /** The message waits for the running turn to end as its follow-up (`queue_follow_up`). */
  followUp: boolean;
  /** Steer now: the follow-up is handed to the running turn at once. */
  steer: boolean;
  choice: AgentChoice | null;
  /** What the core keys a retry on; absent until the first call to the core. */
  identity: { id: string; revision: number; digest: string } | null;
}

/**
 * The core's answer about the next turn's permission mode (`composer_state`), kept
 * while a changed choice is read again so the Access chip stays shown with the core's last answer.
 */
export type KnownAccess = Pick<
  ComposerState,
  | "mode"
  | "mode_overridden"
  | "auto_review_unavailable"
  | "app_screenshots_allowed"
>;

function preferencesKey(preferences: ComposerPreferences): string {
  const { to } = preferences;
  return JSON.stringify([
    to.kind,
    to.kind === "person_agent" ? to.person_id : null,
    preferences.model?.model.provider ?? null,
    preferences.model?.model.model_id ?? null,
    preferences.model?.reasoning_effort ?? null,
    preferences.mode ?? null,
    preferences.commands_allowed ?? false,
    preferences.app_screenshots_allowed ?? false,
  ]);
}

/**
 * One composer: the unsent text and choices of one draft, and everything it does with them. It
 * keeps the text shown (with its skill mentions), saves it through `save_draft` after a pause, and
 * saves the mode and model choice separately so neither changes the other's revision. The core
 * answers what a send would do and whether it is possible (`composer_state`); this class never
 * decides that. A send is one idempotent `submit_and_act` under an identity chosen here, and an
 * uncertain outcome is settled by the core's receipt before anything is sent again.
 *
 * The session outlives the view that shows it (the registry keeps it for the window's lifetime),
 * so unsent text and a running refinement survive navigation; the autosave keeps running when the
 * view is gone. A view reads {@link snapshot} through `subscribe`.
 */
export class ComposerSession {
  private current: ComposerSnapshot;
  private readonly listeners = new Set<() => void>();
  private savedPreferences: ComposerPreferences;
  private saving: Promise<void> | null = null;
  /** The end of the queue of everything that changes the draft's saved revision (see {@link exclusive}). */
  private revisionQueue: Promise<unknown> = Promise.resolve();
  private attachmentKeys = 0;
  private readonly files: AttachmentFiles;
  private cancelAutosave: (() => void) | null = null;
  private replaced = false;
  private frozen: FrozenSubmission | null = null;
  private stateRead: { promise: Promise<void>; again: boolean } | null = null;
  /** Turning the allowance off is unsaved: a state read before the save must not turn it back on. */
  private allowanceTurnedOff = false;
  private screenshotAllowanceTurnedOff = false;
  private stateChoices: string | null = null;
  private state: ComposerState | null = null;
  /** The newest comment of a person as last read, with the discussion revision it was read at. */
  private humanRead: { conversationId: string; version: number; message: Message | null } | null = null;
  private refinementOperation: string | null = null;
  /** Counts edits, so a refinement of older text is never applied over newer text. */
  private edits = 0;
  private posted: ((receipt: SubmitReceipt) => void) | null = null;
  private repairTitle: string | null = null;
  private design: DesignSending | null = null;

  /**
   * Makes this the composer of a design's selection dialog (or ends it with `null`), and reads
   * the core's answer again. Attach before the first send; a retained submission keeps the
   * behavior it was frozen with.
   */
  attachDesign(design: DesignSending | null): void {
    this.design = design;
    this.requestState();
  }

  /**
   * Has `handler` called after a submission was recorded, with its receipt; the latest handler
   * wins, as the view that shows the composer is the one to refresh. Returns what removes it.
   */
  handlePosted(handler: (receipt: SubmitReceipt) => void): () => void {
    this.posted = handler;
    return () => {
      if (this.posted === handler) this.posted = null;
    };
  }

  constructor(
    draft: Draft,
    private readonly deps: ComposerDeps,
    private readonly owner: DiscussionOwner,
  ) {
    this.files = deps.attachmentFiles ?? browserFiles;
    this.savedPreferences = draft.composer_preferences;
    this.current = {
      loaded: false,
      draft,
      projection: { text: draft.body, mentions: [] },
      to: draft.composer_preferences.to,
      answerOnly:
        draft.composer_preferences.to.kind !== "chat" && answersOnly({ text: draft.body, mentions: [] }),
      screenCanvas: null,
      agents: [],
      model: draft.composer_preferences.model,
      mode: draft.composer_preferences.mode ?? null,
      knownAccess: null,
      commandsAllowed: draft.composer_preferences.commands_allowed ?? false,
      appScreenshotsAllowed: draft.composer_preferences.app_screenshots_allowed ?? false,
      state: null,
      stateFailure: null,
      activeRunId: null,
      latestRunId: null,
      latestRunFailureDismissed: false,
      runFailureBusy: false,
      runFailureActionFailure: null,
      secondAgent: null,
      messageVersion: null,
      latestHuman: null,
      continuing: false,
      stopFailure: null,
      stoppingRunId: null,
      posting: false,
      submissionPending: false,
      failure: null,
      steerRefusal: null,
      saveFailure: null,
      refinement: { kind: "idle" },
      refinementFailure: null,
      compactionOperation: null,
      unsaved: false,
      pendingAttachments: [],
      attachmentPreviews: new Map(),
      attachmentFailure: null,
    };
  }

  /** The draft’s identity. */
  get draftId(): string {
    return this.current.draft.id;
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  readonly getSnapshot = (): ComposerSnapshot => this.current;

  /** The text as shown, for the text input that edits it. */
  readonly getProjection = (): Projection => this.current.projection;

  /**
   * Shows the saved text with its skill mentions, person tokens and `#` references, which only the
   * core's codecs can find.
   */
  async load(): Promise<void> {
    const body = this.current.draft.body;
    let located: LocatedSkillMention[] = [];
    let peers: LocatedPeerToken[] = [];
    let references: LocatedSpecReference[] = [];
    let commands: LocatedExtensionCommand[] = [];
    let failure: string | null = null;
    if (body.trim() !== "") {
      try {
        located = await this.deps.api.locateSkillMentions(body);
        if (mayHoldPeerToken(body)) peers = await this.deps.api.locatePeerTokens(body);
        if (mayHoldReference(body)) references = await this.deps.api.locateReferences(body);
        if (mayHoldExtensionCommand(body)) commands = await this.deps.api.locateExtensionCommands(body);
      } catch (error: unknown) {
        failure = `The draft’s selections, tags and references could not be read: ${describeFailure(error)} They are shown as text.`;
      }
    }
    if (this.current.loaded) return;
    const typed = this.current.projection.text !== body;
    this.patch({
      loaded: true,
      failure: failure ?? this.current.failure,
      // Text typed before the mentions were located stays as it is.
      ...(typed ? {} : { projection: projectBody(body, located, peers, references, commands) }),
    });
    this.requestState();
  }

  /** Reopens a newer saved global draft without overwriting edits made in this window. */
  async reopen(head: Draft): Promise<void> {
    const canAdopt = () =>
      head.id === this.draftId &&
      head.revision > this.current.draft.revision &&
      !this.replaced &&
      !this.hasUnsaved() &&
      !this.current.posting &&
      !this.current.submissionPending &&
      this.current.pendingAttachments.length === 0 &&
      this.refinementOperation === null;
    if (!canAdopt()) return;
    const edits = this.edits;
    const projection = await this.projectSource(head.body);
    if (this.edits !== edits || !canAdopt()) return;
    this.edits += 1;
    const preferences = head.composer_preferences;
    this.savedPreferences = preferences;
    this.patch({
      draft: head,
      projection,
      loaded: true,
      unsaved: false,
      saveFailure: null,
      refinement: { kind: "idle" },
      refinementFailure: null,
      screenCanvas: null,
      to: preferences.to,
      model: preferences.model,
      mode: preferences.mode ?? null,
      commandsAllowed: preferences.commands_allowed ?? false,
      appScreenshotsAllowed: preferences.app_screenshots_allowed ?? false,
      answerOnly: preferences.to.kind !== "chat" && answersOnly(projection),
    });
    this.requestState();
  }

  // --- text and choices ---------------------------------------------------------------------

  /**
   * The person edited the text, or a skill or a paste was inserted. Cancels a refinement of older
   * text. Returns whether the text changed: an edit while the message is being posted is ignored.
   */
  setProjection(projection: Projection): boolean {
    if (this.replaced || this.current.posting || projection === this.current.projection) return false;
    const previous = this.addressed(this.current.projection);
    this.edits += 1;
    this.cancelRunningRefinement();
    this.patch({
      projection,
      refinement: { kind: "idle" },
      ...(this.current.saveFailure === null ? {} : { saveFailure: null }),
    });
    this.scheduleSave();
    // Addressing commands set To; the built-in `/design` command remains visible.
    const addressed = addressEdit(previous, projection);
    if (addressed.projection !== this.current.projection) this.patch({ projection: addressed.projection });
    this.applyAddressed(addressed);
    return true;
  }

  /**
   * Applies a change of the text and To together (a suggestion chosen, Alt+1; see
   * `agentAddressing.ts`). Returns whether it was applied: nothing changes while a message is being
   * sent or a send is retained.
   */
  address(change: (state: Addressed) => Addressed): boolean {
    if (this.current.posting || this.current.submissionPending) return false;
    const before = this.current.projection;
    const next = change(this.addressed(before));
    if (next.projection !== before) this.replaceProjection(next.projection);
    this.applyAddressed(next);
    return true;
  }

  private addressed(projection: Projection): Addressed {
    return { projection, to: this.current.to, answerOnly: this.current.answerOnly };
  }

  private applyAddressed(addressed: Addressed): void {
    this.setTo(addressed.to);
  }

  /** Shows `projection` in place of the text: an edit that cancels a refinement of older text and is saved. */
  private replaceProjection(projection: Projection): void {
    this.edits += 1;
    this.cancelRunningRefinement();
    this.patch({ projection, refinement: { kind: "idle" } });
    this.scheduleSave();
  }

  /**
   * Puts the text of a request taken back out of the queue (Edit on a pending request) into the
   * draft, before any text the input already holds, so nothing typed is lost; its skill mentions
   * show as names again. Ignored while a message is being posted.
   */
  async restoreQueued(instruction: string): Promise<void> {
    const restored = await this.projectSource(instruction);
    const current = this.current.projection;
    this.setProjection(current.text.trim() === "" ? restored : joinProjections(restored, "\n\n", current));
  }

  /** Chooses who the next message goes to; the choice is saved with the discussion and stays until changed. */
  setTo(to: ComposerRecipient): void {
    if (this.current.posting || this.current.submissionPending) return;
    if (sameRecipient(to, this.current.to)) return;
    // Chat has no `/ask`.
    if (to.kind === "chat" && this.current.answerOnly)
      this.replaceProjection(withoutAsk(this.current.projection));
    this.patch({ to });
    this.scheduleSave();
    this.requestState();
  }

  /**
   * Prefills the built-in `/design` command, with the canvas and selected node when Add asks for
   * a new screen. The command and target remain in the saved draft and posted message.
   */
  requestScreen(canvas: ScreenOnCanvas | null = null, latest: Draft = this.current.draft): void {
    const { draft, projection, pendingAttachments, posting, submissionPending } = this.current;
    const holdsContent = (saved: Draft) =>
      saved.body.trim() !== "" ||
      saved.title.trim() !== "" ||
      saved.attachments.length > 0 ||
      saved.excerpt_replies.length > 0 ||
      saved.viewer_contexts.length > 0;
    if (
      posting ||
      submissionPending ||
      pendingAttachments.length > 0 ||
      projection.text.trim() !== "" ||
      holdsContent(draft) ||
      (latest.revision > draft.revision && holdsContent(latest))
    ) {
      this.patch({
        failure: "Your existing discussion draft is open. Send or clear it before starting a new screen.",
      });
      return;
    }
    this.patch({ screenCanvas: canvas, failure: null });
    const target =
      canvas === null
        ? ""
        : `Add a screen to the canvas ${JSON.stringify(canvas.canvas_path)}${canvas.beside === null ? "" : ` beside node ${JSON.stringify(canvas.beside)}`}. `;
    this.setProjection({ text: `/design ${target}`, mentions: [] });
  }

  /** Turns `/ask` (answer only) on or off for the next message: adds it at the start or removes it from the text. */
  setAnswerOnly(answerOnly: boolean): void {
    if (this.current.posting || this.current.submissionPending || answerOnly === this.current.answerOnly)
      return;
    this.address((state) =>
      answerOnly ? chooseCommand(state, "ask", 0, 0) : { ...state, projection: withoutAsk(state.projection) },
    );
  }

  /**
   * Chooses who can read the discussion this unposted draft starts (SPEC-018 REQ-116.1). What is
   * unsaved is saved first; the core then gives the draft its new audience's tag default
   * (REQ-114.4, REQ-116.2), which the composer shows. A failure keeps the draft as it was.
   */
  async setVisibility(visibility: DiscussionVisibility): Promise<void> {
    const { posting, submissionPending, draft } = this.current;
    if (posting || submissionPending || draft.visibility === visibility) return;
    await this.save();
    if (this.current.saveFailure !== null) return;
    try {
      const changed = await this.deps.api.setDraftVisibility(this.draftId, visibility);
      this.savedPreferences = changed.composer_preferences;
      this.patch({
        draft: changed,
        to: changed.composer_preferences.to,
        model: changed.composer_preferences.model,
        mode: changed.composer_preferences.mode ?? null,
        commandsAllowed: changed.composer_preferences.commands_allowed ?? false,
        appScreenshotsAllowed: changed.composer_preferences.app_screenshots_allowed ?? false,
        failure: null,
      });
      this.patch({ unsaved: this.hasUnsaved() });
      this.requestState();
    } catch (error: unknown) {
      this.patch({ failure: `Visibility not changed: ${describeFailure(error)}` });
    }
  }

  /** Chooses the model and reasoning effort of this discussion without changing the Settings defaults. */
  setModel(model: InlineChatDefaults): void {
    if (this.current.posting) return;
    this.patch({ model });
    this.scheduleSave();
    this.requestState();
  }

  /** Brings a second agent into the discussion, or gives its part to another model or level. */
  setSecondAgent(choice: InlineChatDefaults): Promise<void> {
    return this.changeSecondAgent("The second agent was not changed", (conversationId) =>
      this.deps.api.setSecondAgent(conversationId, choice),
    );
  }

  /** Takes the second agent out of the discussion; its messages stay. */
  removeSecondAgent(): Promise<void> {
    return this.changeSecondAgent("The second agent was not removed", (conversationId) =>
      this.deps.api.removeSecondAgent(conversationId),
    );
  }

  private async changeSecondAgent(
    failure: string,
    change: (conversationId: string) => Promise<unknown>,
  ): Promise<void> {
    const conversationId = this.current.draft.conversation_id;
    if (conversationId === null) return;
    try {
      await change(conversationId);
      this.requestState();
    } catch (error: unknown) {
      this.patch({ failure: `${failure}: ${describeFailure(error)}` });
    }
  }

  /** Chooses the mode of this discussion’s next turns; other discussions keep following their defaults. */
  setMode(mode: AgentMode): void {
    this.chooseAccess({ mode });
  }

  /** Makes this discussion follow the defaults again (Use default): its provider’s mode and the default specification changes. */
  followDefaults(): void {
    this.chooseAccess({ mode: null });
  }

  /**
   * Saves the choice at once: the Access chip shows only the core's answer, which is read again
   * once the choice is saved.
   */
  private chooseAccess(change: Pick<Partial<ComposerSnapshot>, "mode">): void {
    if (this.current.posting) return;
    this.patch(change);
    this.patch({ unsaved: this.hasUnsaved() });
    void this.save();
  }

  /** Turns the discussion’s commands allowance off; only an approval card can turn it on. */
  turnOffCommandsAllowed(): void {
    if (this.current.posting || !this.current.commandsAllowed) return;
    this.allowanceTurnedOff = true;
    this.patch({ commandsAllowed: false });
    this.scheduleSave();
    this.requestState();
  }

  /** Revokes the app-window screenshot grant; only a capture approval can grant it. */
  turnOffAppScreenshotsAllowed(): void {
    if (this.current.posting || !this.current.appScreenshotsAllowed) return;
    this.screenshotAllowanceTurnedOff = true;
    this.patch({ appScreenshotsAllowed: false });
    this.patch({ unsaved: this.hasUnsaved() });
    void this.save();
  }

  /** Prepares an empty, unposted inline composer for the explicitly requested diagram repair.
   * Its title, prompt and choices use the ordinary save and durable submission path; failures
   * retain the input, and an existing request or a person's text is never replaced.
   */
  prepareDiagramRepair(error: string, model: InlineChatDefaults): boolean {
    if (
      this.current.draft.scope !== "Inline" ||
      this.current.draft.conversation_id !== null ||
      this.current.projection.text.trim() !== "" ||
      this.current.posting ||
      this.current.submissionPending
    )
      return false;
    this.repairTitle = "Fix Mermaid diagram";
    this.setProjection({
      text:
        "Fix the anchored Mermaid diagram so it renders. Preserve its intended meaning and propose the smallest source change for review. The renderer reported this error:\n\n" +
        error,
      mentions: [],
    });
    this.setTo(ownAgent);
    this.setModel(model);
    return true;
  }

  // --- saving -------------------------------------------------------------------------------

  private preferences(): ComposerPreferences {
    return {
      ...this.savedPreferences,
      to: this.current.to,
      model: this.current.model,
      mode: this.current.mode,
      commands_allowed: this.current.commandsAllowed,
      app_screenshots_allowed: this.current.appScreenshotsAllowed,
    };
  }

  private hasUnsaved(): boolean {
    return (
      (this.repairTitle !== null && this.repairTitle !== this.current.draft.title) ||
      sourceOf(this.current.projection) !== this.current.draft.body ||
      preferencesKey(this.preferences()) !== preferencesKey(this.savedPreferences)
    );
  }

  private scheduleSave(): void {
    if (this.replaced) return;
    this.patch({ unsaved: this.hasUnsaved() });
    this.cancelAutosave?.();
    this.cancelAutosave = null;
    if (!this.hasUnsaved()) return;
    this.cancelAutosave = this.deps.later(() => {
      this.cancelAutosave = null;
      void this.save();
    }, autosaveMilliseconds);
  }

  /** Retries a save that failed. */
  retrySave(): void {
    this.patch({ saveFailure: null });
    void this.save();
  }

  /** Saves what is unsaved now; resolves when nothing is left or a save failed (shown as `saveFailure`). */
  save(): Promise<void> {
    if (this.replaced) return Promise.resolve();
    this.cancelAutosave?.();
    this.cancelAutosave = null;
    this.saving ??= this.exclusive(() => this.saveUntilSettled()).finally(() => {
      this.saving = null;
    });
    return this.saving;
  }

  /** Stops autosaving after the core has replaced this unposted composer. */
  replace(): void {
    this.replaced = true;
    this.cancelAutosave?.();
    this.cancelAutosave = null;
    this.cancelRunningRefinement();
  }

  /**
   * Runs `task` after everything queued before it. A text save, adding a file and removing one all
   * move the draft's revision, each from the revision the one before it left, so they run one at a
   * time here and never conflict with each other.
   */
  private exclusive<T>(task: () => Promise<T>): Promise<T> {
    const run = this.revisionQueue.then(task, task);
    this.revisionQueue = run.catch(() => undefined);
    return run;
  }

  private async saveUntilSettled(): Promise<void> {
    const { api } = this.deps;
    while (!this.replaced && this.hasUnsaved()) {
      const preferences = this.preferences();
      if (preferencesKey(preferences) !== preferencesKey(this.savedPreferences)) {
        try {
          await api.saveComposerPreferences(this.draftId, preferences);
          this.savedPreferences = preferences;
          this.allowanceTurnedOff = false;
          this.screenshotAllowanceTurnedOff = false;
          this.patch({ saveFailure: null, unsaved: this.hasUnsaved() });
          this.requestState();
        } catch (error: unknown) {
          this.patch({
            saveFailure: `Discussion choices not saved: ${describeFailure(error)} Your choices are retained.`,
          });
          return;
        }
      }
      const body = sourceOf(this.current.projection);
      const title = this.repairTitle ?? this.current.draft.title;
      if (body === this.current.draft.body && title === this.current.draft.title) continue;
      const expected = this.current.draft.revision;
      try {
        const saved = await api.saveDraft(this.draftId, expected, title, body);
        this.patch({ draft: saved, saveFailure: null, unsaved: this.hasUnsaved() });
      } catch (error: unknown) {
        // A save whose answer was lost may still have landed: the draft’s head decides.
        try {
          const head = await api.readDraft(this.draftId);
          if (head.revision === expected + 1 && head.body === body && head.title === title) {
            this.patch({ draft: head, saveFailure: null, unsaved: this.hasUnsaved() });
            continue;
          }
          this.patch({ saveFailure: `Draft not saved: ${describeFailure(error)}` });
        } catch (readError: unknown) {
          this.patch({
            saveFailure: `Draft save could not be reconciled: ${describeFailure(readError)} Your input is retained.`,
          });
        }
        return;
      }
    }
    this.patch({ unsaved: false });
  }

  // --- attachments -------------------------------------------------------------------------------

  /**
   * Adds the chosen `files` to the draft: each shows as a tile at once and is stored through the
   * same queue as the text saves (see {@link exclusive}), so none conflicts with another or loses
   * typed text. `pasted` names a pasted screenshot `image.png`, `image-1.png`, … Files the limits
   * refuse are named in `attachmentFailure` and the rest are added. Nothing is added in a discussion
   * the core says takes none, or while a message is being sent.
   */
  addAttachments(files: readonly File[], pasted: boolean): void {
    if (files.length === 0 || this.current.posting || this.current.submissionPending) return;
    const blocked = attachmentsBlockedReason(this.current);
    if (blocked !== null) {
      this.patch({ attachmentFailure: blocked });
      return;
    }
    const { draft, pendingAttachments } = this.current;
    const taken = new Set([...draft.attachments, ...pendingAttachments].map((item) => item.name));
    const refusals: string[] = [];
    const accepted: { entry: PendingAttachment; file: File }[] = [];
    const held = holdingsOf(draft.attachments);
    let count = draft.attachments.length + pendingAttachments.length;
    for (const file of files) {
      const kind = kindOf(file);
      const name = pasted ? pastedName(file, taken) : file.name;
      const reason = addRefusal({ count, bytes: held.bytes }, kind, file.size);
      if (reason !== null) {
        refusals.push(refusalText(name, reason));
        continue;
      }
      taken.add(name);
      count += 1;
      accepted.push({
        entry: {
          key: `pending-${String((this.attachmentKeys += 1))}`,
          name,
          kind,
          bytes: file.size,
          previewUrl: kind === "image" ? this.files.previewUrl(file) : null,
        },
        file,
      });
    }
    this.patch({
      attachmentFailure: refusals.length === 0 ? null : refusals.join(" "),
      pendingAttachments: [...pendingAttachments, ...accepted.map(({ entry }) => entry)],
    });
    for (const { entry, file } of accepted) {
      void this.exclusive(() => this.storeAttachment(entry, file));
    }
  }

  /**
   * Prepares one pending file (a big image is decoded and shrunk here, so only one image is decoded at a time),
   * stores it, then shows the stored attachment's tile in its place. The chosen image's local picture stays under
   * the stored one until the tile has loaded it.
   */
  private async storeAttachment(entry: PendingAttachment, file: File): Promise<void> {
    const { api } = this.deps;
    let stored: Draft | null = null;
    let preview: [string, string] | null = null;
    try {
      const blob = await this.files.prepare(file);
      stored = await this.atHead((revision) =>
        api.addDraftAttachment(this.draftId, revision, entry.name, blob),
      );
      const added = stored.attachments.at(-1);
      if (added !== undefined && entry.previewUrl !== null) preview = [added.id, entry.previewUrl];
    } catch (error: unknown) {
      this.addFailure(refusalText(entry.name, failureWording(error)));
    }
    if (entry.previewUrl !== null && preview === null) this.files.releasePreview(entry.previewUrl);
    this.patch({
      ...(stored === null ? {} : { draft: stored }),
      ...(preview === null
        ? {}
        : { attachmentPreviews: new Map([...this.current.attachmentPreviews, preview]) }),
      pendingAttachments: this.current.pendingAttachments.filter((item) => item.key !== entry.key),
    });
    this.patch({ unsaved: this.hasUnsaved() });
  }

  /** Lets go of the local picture of the stored attachment `attachmentId`, once its tile shows the stored one. */
  releaseAttachmentPreview(attachmentId: string): void {
    const url = this.current.attachmentPreviews.get(attachmentId);
    if (url === undefined) return;
    this.files.releasePreview(url);
    const kept = new Map(this.current.attachmentPreviews);
    kept.delete(attachmentId);
    this.patch({ attachmentPreviews: kept });
  }

  /** Takes the attachment `attachmentId` off the draft; a refusal is shown with the other attachment failures. */
  removeAttachment(attachmentId: string): void {
    if (this.current.posting || this.current.submissionPending) return;
    void this.exclusive(async () => {
      try {
        const removed = await this.atHead((revision) =>
          this.deps.api.removeDraftAttachment(this.draftId, revision, attachmentId),
        );
        this.patch({ draft: removed });
        this.patch({ unsaved: this.hasUnsaved() });
      } catch (error: unknown) {
        this.addFailure(`The attachment was not removed: ${failureWording(error)}`);
      }
    });
  }

  // --- excerpt replies (chips) ---------------------------------------------------------------------

  /**
   * Adds an excerpt of the message `sourceMessageId` with its `note` (which may be empty) as a chip.
   * Resolves once the core stored it; a refusal (the 20-chip limit, a source outside the discussion)
   * is shown with the attachment failures and rejects no one.
   */
  addExcerptReply(sourceMessageId: string, excerpt: string, note: string): Promise<void> {
    return this.changeExcerptReplies("The excerpt was not added", (revision) =>
      this.deps.api.addDraftExcerptReply(this.draftId, revision, sourceMessageId, excerpt, note),
    );
  }

  /** Replaces the note of the chip at `index`. */
  updateExcerptReplyNote(index: number, note: string): Promise<void> {
    return this.changeExcerptReplies("The note was not changed", (revision) =>
      this.deps.api.updateDraftExcerptReplyNote(this.draftId, revision, index, note),
    );
  }

  /** Takes the chip at `index` off the draft. */
  removeExcerptReply(index: number): Promise<void> {
    return this.changeExcerptReplies("The excerpt was not removed", (revision) =>
      this.deps.api.removeDraftExcerptReply(this.draftId, revision, index),
    );
  }

  private changeExcerptReplies(failure: string, change: (revision: number) => Promise<Draft>): Promise<void> {
    if (this.current.posting || this.current.submissionPending) return Promise.resolve();
    return this.exclusive(async () => {
      try {
        const changed = await this.atHead(change);
        this.patch({ draft: changed });
        this.patch({ unsaved: this.hasUnsaved() });
      } catch (error: unknown) {
        this.addFailure(`${failure}: ${failureWording(error)}`);
      }
    });
  }

  /**
   * Changes the draft's attachments from its head revision. A conflict means another editor of the
   * draft saved first: the change continues from that head, and the text typed here stays and is
   * saved over it.
   */
  private async atHead(change: (revision: number) => Promise<Draft>): Promise<Draft> {
    try {
      return await change(this.current.draft.revision);
    } catch (error: unknown) {
      if (failureCode(error) !== "conflict") throw error;
      const head = await this.deps.api.readDraft(this.draftId);
      this.patch({ draft: head });
      return change(head.revision);
    }
  }

  private addFailure(text: string): void {
    const earlier = this.current.attachmentFailure;
    this.patch({ attachmentFailure: earlier === null ? text : `${earlier} ${text}` });
  }

  /** Dismisses the notice about files that were not added. */
  dismissAttachmentFailure(): void {
    this.patch({ attachmentFailure: null });
  }

  // --- the core's answer ----------------------------------------------------------------------

  /** Reads what the composer offers and whether a send is possible, once however many requests arrive. */
  requestState(): void {
    if (this.stateRead !== null) {
      this.stateRead.again = true;
      return;
    }
    const read = { promise: Promise.resolve(), again: false };
    this.stateRead = read;
    read.promise = this.readState().finally(() => {
      this.stateRead = null;
      if (read.again) this.requestState();
    });
  }

  private async readState(): Promise<void> {
    const { api } = this.deps;
    const saved = this.savedPreferences;
    const conversationId = this.current.draft.conversation_id;
    const { design } = this;
    try {
      const [state, discussion] = await Promise.all([
        design === null ? api.composerStateForDraft(this.draftId) : design.composerState(this.draftId),
        conversationId === null ? Promise.resolve(null) : api.conversationSnapshot(conversationId),
      ]);
      // An answer for another design attachment says nothing about this one: the read that
      // `attachDesign` asked for follows.
      if (design !== this.design) return;
      // The newest comment of a person changes only with the discussion's messages.
      let latestHuman: Message | null = null;
      if (conversationId !== null && discussion !== null) {
        const version = discussion.conversation.message_version;
        if (this.humanRead?.conversationId !== conversationId || this.humanRead.version !== version) {
          this.humanRead = {
            conversationId,
            version,
            message: await api.latestHumanMessage(conversationId),
          };
        }
        latestHuman = this.humanRead.message;
      }
      this.state = state;
      // The allowance changes in the core when an approval card is answered, so the answer
      // describes the stored choices with the allowance it states.
      this.stateChoices = preferencesKey({
        ...saved,
        commands_allowed: state.commands_allowed,
        app_screenshots_allowed: state.app_screenshots_allowed,
      });
      // A turn-off still waiting to be saved is the person’s newer word.
      if (!this.allowanceTurnedOff && state.commands_allowed !== this.current.commandsAllowed) {
        this.savedPreferences = { ...this.savedPreferences, commands_allowed: state.commands_allowed };
        this.patch({ commandsAllowed: state.commands_allowed });
      }
      if (
        !this.screenshotAllowanceTurnedOff &&
        state.app_screenshots_allowed !== this.current.appScreenshotsAllowed
      ) {
        this.savedPreferences = {
          ...this.savedPreferences,
          app_screenshots_allowed: state.app_screenshots_allowed,
        };
        this.patch({ appScreenshotsAllowed: state.app_screenshots_allowed });
      }
      this.patch({
        knownAccess: state,
        stateFailure: null,
        agents: state.agents,
        activeRunId: discussion?.active_run_id ?? null,
        latestRunId: discussion?.latest_run_id ?? null,
        latestRunFailureDismissed: discussion?.latest_run_failure_dismissed ?? false,
        // Why Retry or Dismiss failed belongs to the run it was for; why a Stop failed, to the turn it was for.
        ...(discussion?.latest_run_id === this.current.latestRunId ? {} : { runFailureActionFailure: null }),
        ...(discussion?.active_run_id === this.current.activeRunId ? {} : { stopFailure: null }),
        secondAgent: discussion?.companion ?? null,
        messageVersion: discussion?.conversation.message_version ?? null,
        latestHuman,
      });
      this.adoptMovedRecipient(state);
    } catch (error: unknown) {
      if (design !== this.design) return;
      this.state = null;
      this.stateChoices = null;
      this.patch({ stateFailure: `Send availability could not be read: ${describeFailure(error)}` });
    }
  }

  /**
   * The core answered an empty composer whose saved To is out of reach with your agent (D10): To
   * moves there, saved like any choice, without a notice (SPEC-035 A12). Only an answer
   * for the saved choices and text counts, so text typed meanwhile keeps To. A second agent that is
   * gone, removed in any window, leaves To to your agent whatever is written, as in the core.
   */
  private adoptMovedRecipient(state: ComposerState): void {
    if (this.current.to.kind === "second_agent" && this.current.secondAgent?.companion === null) {
      this.setTo(ownAgent);
      return;
    }
    if (state.to_notice === null || this.current.state !== state || this.hasUnsaved()) return;
    if (sameRecipient(state.to, this.current.to)) return;
    this.setTo(state.to);
  }

  // --- sending ------------------------------------------------------------------------------

  /**
   * Posts the draft and acts on it as To says (SPEC-020 D2). The behavior is frozen at the call, the
   * text is saved first, pinned skill selections are checked, and the submission goes to the core
   * once under its own identity; a draft that moved on is submitted once more with its current
   * text. While the discussion's own turn runs, a message to your agent becomes a follow-up of the
   * next turn, which `steer` hands to the running turn at once ({@link SendKind}). A retained
   * submission is replayed as it was frozen, whichever kind is asked. Resolves when the attempt has
   * settled; the outcome is in the snapshot.
   */
  async submit(kind: SendKind = "default"): Promise<void> {
    if (this.replaced || this.current.posting || this.current.pendingAttachments.length > 0) return;
    this.cancelRunningRefinement();
    this.patch({
      posting: true,
      failure: null,
      steerRefusal: null,
      refinement: { kind: "idle" },
    });
    try {
      // Keep the choices at the click. Its model may still be waiting for its matching core
      // capability read, especially on the first message immediately after a model change.
      const atClick = this.current;
      await this.save();
      if (this.hasUnsaved()) {
        this.patch({ failure: "Message not sent: the draft could not be saved. Your draft is kept." });
        return;
      }
      if (this.frozen === null) {
        let snapshot = atClick;
        if (snapshot.to.kind === "own_agent" && snapshot.state === null) {
          // composer_state_for_draft reads local state and cached discovery only. The preference
          // save above schedules a fresh read after any already in flight for the previous model.
          if (this.current.state === null && this.stateRead === null) this.requestState();
          while (this.current.state === null && this.stateRead !== null) await this.stateRead.promise;
          if (this.current.state === null) return;
          snapshot = { ...snapshot, state: this.current.state };
        }
        this.frozen = this.freeze(kind, snapshot);
      }
      const checked = await this.prepareSelections();
      if (!checked) return;
      await this.submitFrozen();
    } finally {
      if (this.frozen?.identity === null) this.frozen = null;
      this.patch({ posting: false, submissionPending: this.frozen !== null });
      this.scheduleSave();
    }
  }

  private freeze(kind: SendKind, snapshot: ComposerSnapshot): FrozenSubmission {
    const { to, model } = snapshot;
    // While the discussion's own turn is in progress the message is its follow-up, handed to it at
    // once when asked to steer; the core submits it now if the turn has just ended.
    const duringTurn = steersTurn(snapshot);
    return {
      to,
      answerOnly: to.kind === "own_agent" ? sendsAnswer(snapshot) : snapshot.answerOnly,
      followUp: duringTurn,
      steer: duringTurn && kind === "steer",
      choice:
        to.kind !== "own_agent" || model === null
          ? null
          : { model: model.model, reasoning_effort: model.reasoning_effort, integrations: null },
      identity: null,
    };
  }

  /**
   * Pinned skill selections must still match the provider's current discovery (a damaged or changed one is
   * refused). A message to your agent with a typed `$name` of one of the model's skills takes that skill as a
   * selection, saved into the draft before it is sent, so it shows in the transcript like a chosen one.
   * Extension commands are validated and canonicalized by the same core preparation call without
   * discovering provider skills for a command-only body.
   */
  private async prepareSelections(): Promise<boolean> {
    const body = this.current.draft.body;
    try {
      const located = await this.deps.api.locateSkillMentions(body);
      const mayType = this.frozen?.to.kind === "own_agent" && body.includes("$");
      const mayInvokeCommand = this.frozen?.to.kind === "own_agent" && body.includes("/");
      if (located.length === 0 && !mayType && !mayInvokeCommand) return true;
      // The provider the message is sent to: the explicit choice, else the one the core would use (as the `$` list shows).
      const provider = this.current.model?.model.provider ?? this.state?.selection?.model.provider ?? null;
      const prepared = await this.deps.api.prepareSkillMentions(
        this.deps.newId(),
        this.owner,
        provider,
        body,
      );
      if (prepared === body) return true;
      this.edits += 1;
      this.patch({ projection: await this.projectSource(prepared) });
      await this.save();
      if (this.hasUnsaved()) {
        this.patch({ failure: "Message not sent: the draft could not be saved. Your draft is kept." });
        return false;
      }
      return true;
    } catch (error: unknown) {
      this.patch({
        failure: `A selection could not be validated: ${describeFailure(error)} Your draft is retained; select it again.`,
      });
      return false;
    }
  }

  private async submitFrozen(): Promise<void> {
    for (let attempt = 0; attempt < 2; attempt += 1) {
      const frozen = this.frozen;
      if (frozen === null) return;
      const { draft } = this.current;
      const identity = frozen.identity ?? {
        id: this.deps.newId(),
        revision: draft.revision,
        digest: await submissionDigest(
          this.design === null ? draft.body : `${this.design.digestContext}\u0000${draft.body}`,
          frozen.to,
          frozen.answerOnly,
          draft.attachments.map((item) => item.digest),
          draft.excerpt_replies,
        ),
      };
      frozen.identity = identity;
      const request: SubmitRequest = {
        draft_id: draft.id,
        draft_revision: identity.revision,
        submission_id: identity.id,
        content_digest: identity.digest,
        to: frozen.to,
        answer_only: frozen.answerOnly,
        choice: frozen.choice,
        refinement_id: null,
      };
      const outcome = frozen.followUp
        ? await this.queueOnce(request, frozen.steer)
        : await submitOnce(this.submissionApi(draft), request);
      if (outcome.kind === "queued") {
        await this.adoptQueued();
        return;
      }
      if (outcome.kind === "committed") {
        await this.adopt(outcome.receipt);
        return;
      }
      if (outcome.kind === "unconfirmed") {
        this.patch({ failure: outcome.message });
        return;
      }
      // A typed refusal rolled everything back: nothing was posted, so no identity is kept.
      if (outcome.code === "conflict") {
        try {
          const head = await this.deps.api.readDraft(draft.id);
          if (head.revision !== identity.revision) {
            frozen.identity = null;
            await this.adoptHead(head);
            if (
              (head.body.trim() === "" &&
                head.attachments.length === 0 &&
                head.excerpt_replies.length === 0) ||
              attempt === 1
            ) {
              this.frozen = null;
              this.patch({ failure: null });
              return;
            }
            continue;
          }
        } catch (error: unknown) {
          this.frozen = null;
          this.patch({
            failure: `Message not sent: ${outcome.message} The draft could not be re-read: ${describeFailure(error)} Your draft is kept.`,
          });
          return;
        }
      }
      this.frozen = null;
      // The core refused to hand the message to the turn now (it is stopping, ending or not ready):
      // nothing is wrong with the message, so this is a notice, and Enter still queues it.
      if (frozen.steer && outcome.code === "conflict") {
        this.patch({ steerRefusal: `${outcome.message} Your draft is kept.` });
        return;
      }
      this.patch({ failure: `Message not sent: ${outcome.message} Your draft is kept.` });
      return;
    }
  }

  /** The calls a submission makes: the design request for a selection dialog, else the draft's own. */
  private submissionApi(draft: Draft): SubmissionApi {
    const { api } = this.deps;
    const { design } = this;
    if (design === null) {
      const { screenCanvas } = this.current;
      return screenCanvas !== null && /^\/design(?:\s|$)/u.test(draft.body)
        ? {
            submissionReceipt: api.submissionReceipt,
            submitAndAct: (request) => api.submitDesignScreen(request, screenCanvas),
          }
        : api;
    }
    // An empty field has no inline draft to take; the core makes one.
    const hasContent =
      draft.body.trim() !== "" || draft.attachments.length > 0 || draft.excerpt_replies.length > 0;
    return {
      submissionReceipt: api.submissionReceipt,
      submitAndAct: (request) =>
        design.submit(request, hasContent ? { draft_id: draft.id, revision: request.draft_revision } : null),
    };
  }

  /**
   * Keeps the saved draft as a follow-up once (`queue_follow_up`), handed to the running turn at
   * once when it `steer`s; a steer the turn cannot take is refused and keeps the draft. The core replays the same
   * identity, so after a failure that may have taken effect the identity is kept and the next send
   * replays it instead of keeping the text twice. A core that found nothing running submitted the
   * text instead, and its receipt is adopted as a submission's.
   */
  private async queueOnce(
    request: SubmitRequest,
    steer: boolean,
  ): Promise<SubmissionOutcome | { kind: "queued" }> {
    try {
      const receipt = await this.deps.api.queueFollowUp({
        draft_id: request.draft_id,
        draft_revision: request.draft_revision,
        submission_id: request.submission_id,
        content_digest: request.content_digest,
        answer_only: request.answer_only,
        choice: request.choice,
        steer,
      });
      return "Submitted" in receipt
        ? { kind: "committed", receipt: receipt.Submitted.receipt }
        : { kind: "queued" };
    } catch (error: unknown) {
      const failure = triageFailure(error);
      return failure.kind === "refused"
        ? failure
        : {
            kind: "unconfirmed",
            message: `Follow-up not confirmed: ${failure.message} Your draft is kept; send again to check it.`,
          };
    }
  }

  /** A kept follow-up: the cleared draft is shown; the follow-ups' own notice refreshes their list. */
  private async adoptQueued(): Promise<void> {
    try {
      await this.adoptHead(await this.deps.api.readDraft(this.draftId));
    } catch (error: unknown) {
      this.patch({
        failure: `Follow-up kept, but the draft could not be refreshed: ${describeFailure(error)} Send again to refresh it.`,
      });
      return;
    }
    this.frozen = null;
    this.patch({ failure: null, screenCanvas: null });
    this.requestState();
  }

  /**
   * Takes a follow-up back into this draft, after its text (Edit on a follow-up, or Up in an empty
   * composer). The text is saved first, because the core appends to the saved revision. Returns
   * whether the follow-up was taken back; a refusal is shown as the composer's failure.
   */
  editFollowUp(followUp: FollowUp): Promise<boolean> {
    return this.takeBack("follow-up", (revision) =>
      this.deps.api.editFollowUp(followUp.id, followUp.version, this.draftId, revision),
    );
  }

  /**
   * Takes a waiting request back into this draft (Edit on a pending request): the core withdraws
   * it and removes its posted message, so sending again posts the text once. The text is saved
   * first, as for {@link editFollowUp}. Returns whether the request was taken back; a refusal is
   * shown as the composer's failure.
   */
  takeBackQueued(job: EditingJob): Promise<boolean> {
    return this.takeBack("request", (revision) =>
      this.deps.api.takeBackQueuedEdit(job.job_id, job.version, this.draftId, revision),
    );
  }

  /** Keep the input read-only while the core appends to the saved text and we project its reply. */
  private async takeBack(
    kind: "follow-up" | "request",
    withdraw: (revision: number) => Promise<Draft>,
  ): Promise<boolean> {
    if (this.replaced || this.current.posting || this.current.submissionPending) return false;
    this.patch({ posting: true });
    try {
      if (this.refinementOperation !== null) this.cancelRefinement();
      await this.save();
      if (this.hasUnsaved()) {
        this.patch({ failure: `The ${kind} was not taken back: the draft could not be saved.` });
        return false;
      }
      await this.adoptHead(await withdraw(this.current.draft.revision));
      this.patch({ failure: null });
      return true;
    } catch (error: unknown) {
      this.patch({ failure: `The ${kind} could not be edited: ${failureWording(error)}` });
      return false;
    } finally {
      this.patch({ posting: false });
    }
  }

  /** Shows a draft head that another editor of the same composer saved. */
  private async adoptHead(head: Draft): Promise<void> {
    this.repairTitle = null;
    const projection = await this.projectSource(head.body);
    this.edits += 1;
    this.patch({
      draft: head,
      projection,
      unsaved: false,
      refinement: { kind: "idle" },
      refinementFailure: null,
    });
  }

  /** A committed submission: the cleared draft, then whoever shows the discussion refreshes it. */
  private async adopt(receipt: SubmitReceipt): Promise<void> {
    if (this.design !== null) {
      // The core posted the dialog's draft and cleared it. The posted discussion's reply composer
      // takes this session for that draft, so it must show the cleared head, not the sent words.
      // A draft the core made for an empty field has no session here.
      // The submission is committed either way, so it is not replayed; a draft that could not be
      // re-read is said so until the person dismisses it.
      let failure: string | null = null;
      if (receipt.draft_id === this.draftId) {
        try {
          await this.adoptHead(await this.deps.api.readDraft(this.draftId));
        } catch (error: unknown) {
          failure = `Request sent, but the draft could not be refreshed: ${describeFailure(error)}`;
        }
      }
      this.frozen = null;
      this.patch({ failure, screenCanvas: null });
      this.requestState();
      this.deps.posted?.(this.draftId, receipt);
      this.posted?.(receipt);
      return;
    }
    try {
      const head = await this.deps.api.readDraft(this.draftId);
      await this.adoptHead(head);
    } catch (error: unknown) {
      // The submission is committed and its identity stays, so the next send replays this receipt.
      this.patch({
        failure: `Message sent, but the draft could not be refreshed: ${describeFailure(error)} Send again to refresh it.`,
      });
      return;
    }
    this.frozen = null;
    this.patch({ failure: null, screenCanvas: null });
    this.requestState();
    this.deps.posted?.(this.draftId, receipt);
    this.posted?.(receipt);
  }

  // --- the turn in progress: stop ------------------------------------------------------------------

  /** Requests a stop of `runId`, else of the run Stop ends, and returns at once; the outcome is a run change. */
  async stopRun(runId = stoppableRunId(this.current)): Promise<void> {
    if (runId === null || this.current.stoppingRunId === runId) return;
    this.patch({ stoppingRunId: runId, stopFailure: null });
    try {
      await this.deps.api.stopAgent(runId);
      this.requestState();
    } catch (error: unknown) {
      this.patch({ stopFailure: describeFailure(error) });
    } finally {
      if (this.current.stoppingRunId === runId) this.patch({ stoppingRunId: null });
    }
  }

  /** Dismisses the failure of the last Stop. */
  dismissStopFailure(): void {
    this.patch({ stopFailure: null });
  }

  /** Dismisses the notice of the last Continue conversation, Retry, Start new session or Dismiss that failed. */
  dismissRunFailureActionFailure(): void {
    this.patch({ runFailureActionFailure: null });
  }

  // --- Continue conversation: an explicit action on a posted comment ----------------------------------

  /**
   * Play (SPEC-020 D4): your agent responds to what was written since its last turn, with an empty
   * draft. There is no draft to submit, so the explicit action on the newest posted comment goes to
   * the core under its own retained run identity; the core sends the agent the messages it has not
   * seen. The comment and the discussion revision are those displayed now; the core refuses a stale
   * revision.
   */
  continueConversation(): void {
    void this.continueNow();
  }

  private async continueNow(): Promise<void> {
    const snapshot = this.current;
    const { latestHuman, messageVersion } = snapshot;
    const conversationId = snapshot.draft.conversation_id;
    if (
      !canResumeConversation(snapshot) ||
      latestHuman === null ||
      messageVersion === null ||
      conversationId === null
    ) {
      return;
    }
    this.patch({ continuing: true, runFailureActionFailure: null });
    try {
      // The core resolves the provider choice from the discussion's saved composer model, so it is saved first.
      await this.save();
      if (this.hasUnsaved()) {
        this.patch({ runFailureActionFailure: "The composer’s choices are not saved." });
        return;
      }
      const admitted = await this.deps.api.beginAgentAction(
        conversationId,
        this.deps.newId(),
        messageVersion,
        latestHuman.id,
        resumeIntent(snapshot),
      );
      this.deps.admitted?.(this.draftId, admitted);
    } catch (error: unknown) {
      // Nothing waits here to be admitted later: the core's state says whether a turn runs.
      this.patch({ runFailureActionFailure: describeFailure(error) });
    } finally {
      this.patch({ continuing: false });
      this.requestState();
    }
  }

  /**
   * Retry on the discussion's own failed run: the core runs the action that run was admitted for
   * (its comment and intent) again under a new run identity, resending the person's words, unless
   * the discussion went on after it. A queued request is retried by its receipt.
   */
  async retryFailedRun(runId: string): Promise<void> {
    if (this.current.draft.conversation_id === null || this.current.runFailureBusy) return;
    this.patch({ runFailureBusy: true, runFailureActionFailure: null });
    try {
      const admitted = await this.deps.api.retryFailedRun(runId, this.deps.newId());
      this.deps.admitted?.(this.draftId, admitted);
    } catch (error: unknown) {
      this.patch({ runFailureActionFailure: describeFailure(error) });
    } finally {
      this.patch({ runFailureBusy: false });
      this.requestState();
    }
  }

  /**
   * Dismiss on the discussion's own failed run: it no longer needs the person; the run stays in the
   * history. The failed run of a queued request runs again and its queue resumes (the core decides).
   */
  async dismissRunFailure(runId: string): Promise<void> {
    if (this.current.runFailureBusy) return;
    this.patch({ runFailureBusy: true, runFailureActionFailure: null });
    try {
      await this.deps.api.dismissRunFailure(runId);
      this.requestState();
    } catch (error: unknown) {
      this.patch({
        runFailureActionFailure: describeFailure(error),
      });
    } finally {
      this.patch({ runFailureBusy: false });
    }
  }

  /**
   * Start new session on the discussion's own failed run whose agent context cannot continue: the
   * discussion's next turn opens a new context, and the failure, which a retry would only repeat,
   * no longer needs the person. A queued request then runs again in the new context and its queue
   * resumes, by the core's dismissal.
   */
  async startNewSession(runId: string, conversationId: string): Promise<void> {
    if (this.current.runFailureBusy) return;
    this.patch({ runFailureBusy: true, runFailureActionFailure: null });
    try {
      await this.deps.api.resetAgentContext(conversationId);
    } catch (error: unknown) {
      this.patch({
        runFailureActionFailure: describeFailure(error),
        runFailureBusy: false,
      });
      return;
    }
    // The new session is set up; only the failure's dismissal remains.
    try {
      await this.deps.api.dismissRunFailure(runId);
    } catch (error: unknown) {
      this.patch({
        runFailureActionFailure: describeFailure(error),
      });
    } finally {
      this.requestState();
      this.patch({ runFailureBusy: false });
    }
  }

  /** Canonical text as shown, with the skill mentions and tokens the core finds in it; as text when it can't. */
  private async projectSource(body: string): Promise<Projection> {
    const { api } = this.deps;
    try {
      return await locateProjection(body, {
        skills: (text) => api.locateSkillMentions(text),
        peers: (text) => api.locatePeerTokens(text),
        references: (text) => api.locateReferences(text),
        commands: (text) => api.locateExtensionCommands(text),
      });
    } catch {
      return projectBody(body, []);
    }
  }

  // --- prompt refinement ------------------------------------------------------------------------

  /**
   * Rewrites the draft with the person's global refinement instructions. The rewrite replaces the
   * text only when it was not edited meanwhile, and Undo puts the original back until the next edit.
   */
  refine(): void {
    const { projection, posting, refinement } = this.current;
    const text = sourceOf(projection);
    if (posting || refinement.kind === "running" || text.trim() === "") return;
    const operation = this.deps.newId();
    const edits = this.edits;
    this.refinementOperation = operation;
    this.patch({ refinement: { kind: "running" }, refinementFailure: null });
    this.deps.api.refinePrompt(operation, this.owner, text).then(
      async (refined) => {
        if (this.refinementOperation !== operation || this.edits !== edits) return;
        const shown = await this.projectSource(refined);
        if (this.refinementOperation !== operation || this.edits !== edits) return;
        this.refinementOperation = null;
        this.edits += 1;
        this.patch({
          projection: shown,
          refinement: { kind: "done", original: projection },
        });
        this.scheduleSave();
      },
      (error: unknown) => {
        if (this.refinementOperation !== operation) return;
        this.refinementOperation = null;
        this.patch({
          refinement: { kind: "idle" },
          ...(failureCode(error) === "cancelled" ? {} : { refinementFailure: failureWording(error) }),
        });
      },
    );
  }

  /** Cancels the running refinement and keeps the draft. */
  cancelRefinement(): void {
    this.cancelRunningRefinement();
    this.patch({ refinement: { kind: "idle" } });
  }

  private cancelRunningRefinement(): void {
    const operation = this.refinementOperation;
    if (operation === null) return;
    this.refinementOperation = null;
    this.deps.api.cancelOperation(operation).catch((error: unknown) => {
      this.patch({ refinementFailure: `The refinement could not be cancelled: ${describeFailure(error)}` });
    });
  }

  /** Puts back the text the refinement replaced. */
  undoRefinement(): void {
    const { refinement } = this.current;
    if (refinement.kind !== "done" || this.current.posting) return;
    this.edits += 1;
    this.patch({ projection: refinement.original, refinement: { kind: "idle" } });
    this.scheduleSave();
  }

  /** Dismisses the failure of the last send. */
  dismissFailure(): void {
    this.patch({ failure: null, steerRefusal: null });
  }

  // --- compact now -----------------------------------------------------------------------------

  /**
   * `/compact` sent: does what the core decides for discussion `conversationId`, as its own long
   * operation: compacts your agent's context now, outside a turn, or in One session sets "Compact
   * before next request". The command's text leaves the draft and nothing is posted;
   * {@link ComposerSnapshot.compactionOperation} holds until the core settles it, and success adds
   * nothing else. A refusal or failure is the composer's failure; {@link cancelCompaction} stops it.
   */
  async compactContext(conversationId: string): Promise<void> {
    const { posting, submissionPending, compactionOperation } = this.current;
    if (posting || submissionPending || compactionOperation !== null) return;
    const operation = this.deps.newId();
    this.replaceProjection(emptyProjection);
    this.patch({ compactionOperation: operation, failure: null, steerRefusal: null });
    try {
      await this.deps.api.compactAgentContext(operation, conversationId);
    } catch (error: unknown) {
      if (failureCode(error) !== "cancelled") {
        this.patch({ failure: `Your agent's context was not compacted. ${failureWording(error)}` });
      }
    } finally {
      this.patch({ compactionOperation: null });
      // What `/compact` does now changed with it, and the re-read admits an action that waited for it.
      this.requestState();
    }
  }

  /** Stop while compacting: cancels the compaction, which then settles as cancelled. */
  cancelCompaction(): void {
    const operation = this.current.compactionOperation;
    if (operation === null) return;
    this.deps.api.cancelOperation(operation).catch((error: unknown) => {
      this.patch({ failure: `The compaction could not be stopped: ${describeFailure(error)}` });
    });
  }

  /** Dismisses the refinement's failure. */
  dismissRefinementFailure(): void {
    this.patch({ refinementFailure: null });
  }

  // --- internals ----------------------------------------------------------------------------

  /** The core's answer, only while it describes the choices shown now. */
  private currentState(): ComposerState | null {
    return this.stateChoices === preferencesKey(this.preferences()) ? this.state : null;
  }

  private patch(change: Partial<ComposerSnapshot>): void {
    this.current = { ...this.current, ...change };
    this.current = {
      ...this.current,
      // Chat has no mode, whatever the text holds.
      answerOnly: this.current.to.kind !== "chat" && answersOnly(this.current.projection),
      state: this.currentState(),
      attachmentPreviews: this.withoutStalePreviews(),
    };
    for (const listener of this.listeners) listener();
  }

  /** The local pictures of attachments the draft still lists; the others (removed, or posted) are let go. */
  private withoutStalePreviews(): ReadonlyMap<string, string> {
    const { attachmentPreviews, draft } = this.current;
    const listed = new Set(draft.attachments.map((item) => item.id));
    const stale = [...attachmentPreviews].filter(([id]) => !listed.has(id));
    if (stale.length === 0) return attachmentPreviews;
    for (const [, url] of stale) this.files.releasePreview(url);
    return new Map([...attachmentPreviews].filter(([id]) => listed.has(id)));
  }
}
