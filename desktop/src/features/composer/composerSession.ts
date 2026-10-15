import { type Addressed, addressEdit, agentTokenOwner, leadWithAgentToken } from "./agentAddressing";
import { type AgentAction, type AgentTag, modeOfTag, tagOfDraft } from "./agentTag";
import type {
  AgentActionIntent,
  AgentChoice,
  AgentRequestFor,
  AgentRun,
  ComposerPreferences,
  ComposerState,
  ConversationSnapshot,
  DiscussionComposerMode,
  DiscussionOwner,
  DiscussionVisibility,
  Draft,
  EncodedPeerToken,
  FollowUp,
  FollowUpMode,
  FollowUpReceipt,
  FollowUpRequest,
  InlineChatDefaults,
  LocatedPeerToken,
  LocatedSpecReference,
  LocatedSkillMention,
  Message,
  PeerTokenKind,
  PersonRef,
  SubmitMode,
  SubmitReceipt,
  SubmitRequest,
} from "../../generated/bindings";
import { describeFailure, failureCode } from "../../ipc/host";
import { canResumeConversation, resumeIntent, steersTurn } from "./composerAdvice";
import {
  type Projection,
  joinProjections,
  locateProjection,
  mayHoldReference,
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
 * turn at once (Ctrl+Enter, Steer now). Without a running turn both send as the mode says.
 */
export type SendKind = "default" | "steer";

/** The commands a composer session uses, so a test can stand in for the host. */
export interface ComposerApi extends SubmissionApi {
  /** `queue_follow_up`: keeps the draft for the next turn, or submits it when nothing runs. */
  queueFollowUp: (request: FollowUpRequest) => Promise<FollowUpReceipt>;
  /** `edit_follow_up`: takes a follow-up back into this draft. */
  editFollowUp: (
    followUpId: string,
    expectedVersion: number,
    draftId: string,
    expectedDraftRevision: number,
  ) => Promise<Draft>;
  saveDraft: (draftId: string, expectedRevision: number, title: string, body: string) => Promise<Draft>;
  readDraft: (draftId: string) => Promise<Draft>;
  saveComposerPreferences: (draftId: string, preferences: ComposerPreferences) => Promise<unknown>;
  /** `set_draft_visibility`: who can read the discussion an unposted draft starts. */
  setDraftVisibility: (draftId: string, visibility: DiscussionVisibility) => Promise<Draft>;
  composerState: (conversationId: string) => Promise<ComposerState>;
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
  /** The run with this identity, or `null`; an error is not absence. */
  findAgentRun: (runId: string) => Promise<AgentRun | null>;
  stopAgent: (runId: string) => Promise<unknown>;
  locateSkillMentions: (body: string) => Promise<LocatedSkillMention[]>;
  locatePeerTokens: (body: string) => Promise<LocatedPeerToken[]>;
  locateReferences: (body: string) => Promise<LocatedSpecReference[]>;
  encodePeerToken: (kind: PeerTokenKind, personId: string) => Promise<EncodedPeerToken>;
  validateSkillMentions: (operationId: string, owner: DiscussionOwner, body: string) => Promise<unknown>;
  refinePrompt: (operationId: string, owner: DiscussionOwner, draft: string) => Promise<string>;
  cancelOperation: (operationId: string) => Promise<unknown>;
}

/** What a session needs from its surroundings. */
export interface ComposerDeps {
  api: ComposerApi;
  /** A fresh UUID, for submission and operation identities. */
  newId: () => string;
  /** Runs `action` after `milliseconds`; returns what cancels it. */
  later: (action: () => void, milliseconds: number) => () => void;
  /** Told about every submission the core recorded, whether or not a view still shows the composer. */
  posted?: (draftId: string, receipt: SubmitReceipt) => void;
  /** Told about every turn the core admitted for an explicit action on a posted comment. */
  admitted?: (draftId: string, run: AgentRun) => void;
}

/** How long typing pauses before the draft is saved (the native composer's 200 ms). */
export const autosaveMilliseconds = 200;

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
 * An explicit action on a posted comment (Continue conversation), retained under its own run
 * identity until the core acknowledges it, so a retry can never start a second run. It has no
 * draft: it acts on a comment that is already posted.
 */
export interface PendingAgentAction {
  /** The identity the core admits the run under (a UUID chosen here, kept across retries). */
  runId: string;
  conversationId: string;
  /** The discussion revision displayed when the action was chosen; the core refuses a stale one. */
  expectedMessageVersion: number;
  triggerMessageId: string;
  intent: AgentActionIntent;
  /** A request is in flight. */
  admitting: boolean;
  /** The action is known not to have reached the core, so it can be retired and chosen again. */
  mayRetire: boolean;
  /** Why the action is still pending; `null` while it is being admitted. */
  notice: { text: string; severity: "error" | "information" } | null;
}

/** A composer's state for its view. A new object whenever anything in it changed. */
export interface ComposerSnapshot {
  /** The mentions of the saved text were located; before that the text is not shown. */
  loaded: boolean;
  /** The draft as the core last confirmed it; its revision is the save's compare-and-set token. */
  draft: Draft;
  projection: Projection;
  mode: DiscussionComposerMode;
  /**
   * The Ask / Edit choice a plain draft shows greyed and tagging restores (the tag of `mode` otherwise);
   * the action of a request for another person's agent.
   */
  untaggedAction: AgentAction;
  /**
   * Whose agent the next message is a request for (REQ-115.2); `null` when it is for your own agent or
   * plain. Such a message is stored and posted as a plain one (`mode` `comment`), so the tag outlives the
   * stored mode: it stays after sending and leaves with ✕, a deleted token or tagging another agent.
   */
  requestOwner: PersonRef | null;
  /** Other people whose agents are introduced in the discussion, the only ones that can be tagged (REQ-115.1). */
  introducedAgents: ReadonlyArray<PersonRef>;
  /**
   * The newest transcript ordinal when the person last sent, removed or toggled the tag; a newer
   * message of another person dims the tag (`isTagStale`). Not saved.
   */
  tagAcknowledged: number | null;
  /** The discussion’s own model choice; `null` follows the Settings defaults. */
  model: InlineChatDefaults | null;
  /** The core's answer for the choices shown now; `null` while unknown (not yet read, or a choice just changed). */
  state: ComposerState | null;
  /** Why the core's answer could not be read. */
  stateFailure: string | null;
  /** The discussion’s own turn in progress, which the next Ask or Agent message steers. */
  activeRunId: string | null;
  /** The discussion’s own newest run of any status, which the run area shows. */
  latestRunId: string | null;
  /** The discussion revision the state was read at; the displayed version an explicit action captures. */
  messageVersion: number | null;
  /** The newest posted comment of a person, the target of Continue conversation. */
  latestHuman: Message | null;
  /** The explicit action on a posted comment that the core has not acknowledged, if any. */
  pendingAction: PendingAgentAction | null;
  /** Why the last Stop could not be requested. */
  stopFailure: string | null;
  /** A stop request is in flight; the run's own state then settles it. */
  stopping: boolean;
  posting: boolean;
  /** A submission whose outcome is not known is retained, so the next send can only replay it. */
  submissionPending: boolean;
  failure: string | null;
  /** The draft or its choices could not be saved; Retry save tries again. */
  saveFailure: string | null;
  refinement: RefinementState;
  refinementFailure: string | null;
  /** Text or choices that the core has not confirmed yet. */
  unsaved: boolean;
}

/** The behavior of one submission, captured at the click so a later change cannot alter what may have reached the core. */
interface FrozenSubmission {
  mode: SubmitMode;
  /** The message waits for the running turn to end as a follow-up of this mode (`queue_follow_up`). */
  followUp: FollowUpMode | null;
  /** Steer now: the follow-up is handed to the running turn at once. */
  steer: boolean;
  choice: AgentChoice | null;
  /** The message is a `Post` marked for another person's agent (REQ-115.2). */
  requestFor: AgentRequestFor | null;
  /** What the core keys a retry on; absent until the first call to the core. */
  identity: { id: string; revision: number; digest: string } | null;
}

/** What the core submits for a stored mode: a plain message is a Post, Ask an Ask, Edit an Agent request. */
function submitModeOf(mode: DiscussionComposerMode): SubmitMode {
  switch (mode) {
    case "comment":
      return "Post";
    case "ask":
      return "Ask";
    case "agent":
      return "Agent";
  }
}

/** The follow-up mode of an agent mode; a comment is never a follow-up. */
function followUpModeOf(mode: DiscussionComposerMode): FollowUpMode | null {
  switch (mode) {
    case "comment":
      return null;
    case "ask":
      return "Ask";
    case "agent":
      return "Agent";
  }
}

function preferencesKey(preferences: ComposerPreferences): string {
  return JSON.stringify([
    preferences.mode,
    preferences.model?.model.provider ?? null,
    preferences.model?.model.model_id ?? null,
    preferences.model?.reasoning_effort ?? null,
    preferences.automatically_apply_edits,
    preferences.request_action ?? null,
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
  private cancelAutosave: (() => void) | null = null;
  private frozen: FrozenSubmission | null = null;
  private submitting = false;
  private stateRead: { promise: Promise<void>; again: boolean } | null = null;
  private stateChoices: string | null = null;
  private state: ComposerState | null = null;
  /** The newest comment of a person as last read, with the discussion revision it was read at. */
  private humanRead: { conversationId: string; version: number; message: Message | null } | null = null;
  private enteredCoreAdmission = false;
  private refinementOperation: string | null = null;
  /** Counts edits, so a refinement of older text is never applied over newer text. */
  private edits = 0;

  /**
   * Your agent's token as the core encoded it; `null` until first needed (encoding it creates your
   * device key, so it is read only once the person starts addressing by `@` or `/`, or a send
   * leads with it).
   */
  private agentToken: EncodedPeerToken | null = null;
  private agentTokenRead: Promise<void> | null = null;
  private posted: ((receipt: SubmitReceipt) => void) | null = null;
  private repairTitle: string | null = null;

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
    this.savedPreferences = draft.composer_preferences;
    this.current = {
      loaded: false,
      draft,
      projection: { text: draft.body, mentions: [] },
      mode: draft.composer_preferences.mode,
      untaggedAction: "ask",
      requestOwner: null,
      introducedAgents: [],
      tagAcknowledged: null,
      model: draft.composer_preferences.model,
      state: null,
      stateFailure: null,
      activeRunId: null,
      latestRunId: null,
      messageVersion: null,
      latestHuman: null,
      pendingAction: null,
      stopFailure: null,
      stopping: false,
      posting: false,
      submissionPending: false,
      failure: null,
      saveFailure: null,
      refinement: { kind: "idle" },
      refinementFailure: null,
      unsaved: false,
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
   * Shows the saved text with its skill mentions, agent and person tokens and `#` references,
   * which only the core's codecs can find.
   */
  async load(): Promise<void> {
    const body = this.current.draft.body;
    let located: LocatedSkillMention[] = [];
    let peers: LocatedPeerToken[] = [];
    let references: LocatedSpecReference[] = [];
    let failure: string | null = null;
    if (body.trim() !== "") {
      try {
        located = await this.deps.api.locateSkillMentions(body);
        if (mayHoldPeerToken(body)) peers = await this.deps.api.locatePeerTokens(body);
        if (mayHoldReference(body)) references = await this.deps.api.locateReferences(body);
      } catch (error: unknown) {
        failure = `The draft’s skill selections, tags and references could not be read: ${describeFailure(error)} They are shown as text.`;
      }
    }
    if (this.current.loaded) return;
    const typed = this.current.projection.text !== body;
    const projection = typed ? this.current.projection : projectBody(body, located, peers, references);
    const taggedAgent = agentTokenOwner(projection);
    const restoresRequest =
      taggedAgent !== null && taggedAgent !== "own" && this.current.requestOwner === null;
    this.patch({
      loaded: true,
      failure,
      // Text typed before the mentions were located stays as it is.
      ...(typed ? {} : { projection }),
      // A saved draft that tags another person's agent keeps the tag (the text holds its token).
      // and the Edit or Ask it was saved with.
      ...(restoresRequest
        ? {
            requestOwner: taggedAgent,
            untaggedAction: this.savedPreferences.request_action === "edit" ? "edit" : "ask",
          }
        : {}),
    });
    this.requestState();
  }

  // --- text and choices ---------------------------------------------------------------------

  /**
   * The person edited the text, or a skill or a paste was inserted. Cancels a refinement of older
   * text. Returns whether the text changed: an edit while the message is being posted is ignored.
   */
  setProjection(projection: Projection): boolean {
    if (this.current.posting || projection === this.current.projection) return false;
    const previous = this.addressed(this.current.projection);
    this.edits += 1;
    this.cancelRunningRefinement();
    this.patch({
      projection,
      refinement: { kind: "idle" },
      ...(this.current.saveFailure === null ? {} : { saveFailure: null }),
    });
    this.scheduleSave();
    // Typed `@agent`, `/ask` and `/edit` and a deleted agent token change the tag (SPEC-018 §4.1).
    const addressed = addressEdit(previous, projection);
    if (addressed.projection !== this.current.projection) this.patch({ projection: addressed.projection });
    this.applyTag(addressed.tag);
    if (this.agentToken === null && (projection.text.includes("@") || projection.text.startsWith("/"))) {
      void this.readAgentToken().then(() => {
        // What was typed while the token was read (a whole `@agent` or `/edit `) becomes it now.
        const current = this.current.projection;
        if (this.agentToken !== null && !this.current.posting) {
          this.address(() => addressEdit(this.addressed(current), current));
        }
      });
    }
    return true;
  }

  /** Reads your agent's token from the core once; a failure is shown and the next need tries again. */
  private readAgentToken(): Promise<void> {
    this.agentTokenRead ??= this.deps.api.encodePeerToken("agent", "self").then(
      (token) => {
        this.agentToken = token;
      },
      (error: unknown) => {
        this.agentTokenRead = null;
        this.patch({ failure: `Your agent can’t be tagged in the text: ${describeFailure(error)}` });
      },
    );
    return this.agentTokenRead;
  }

  /** The draft's agent tag: its mode's, or another person's agent held beside it. */
  get tag(): AgentTag {
    return tagOfDraft(this.current.mode, this.current.untaggedAction, this.current.requestOwner);
  }

  /**
   * Applies a change of the text and the tag together (a suggestion chosen, the chip, ✕, Alt+1–3;
   * see `agentAddressing.ts`). Returns whether it was applied: nothing changes while a message is
   * being sent or a send is retained.
   */
  address(change: (state: Addressed) => Addressed): boolean {
    if (this.current.posting || this.current.submissionPending) return false;
    const before = this.current.projection;
    const next = change(this.addressed(before));
    if (next.projection !== before) this.replaceProjection(next.projection);
    this.applyTag(next.tag);
    return true;
  }

  private addressed(projection: Projection): Addressed {
    return { projection, tag: this.tag, agentToken: this.agentToken };
  }

  /** Shows `projection` in place of the text: an edit that cancels a refinement of older text and is saved. */
  private replaceProjection(projection: Projection): void {
    this.edits += 1;
    this.cancelRunningRefinement();
    this.patch({ projection, refinement: { kind: "idle" } });
    this.scheduleSave();
  }

  /** Remembers that the tag was confirmed with the transcript at `ordinal`, which clears its dimming. */
  acknowledgeTag(ordinal: number | null): void {
    if (ordinal !== this.current.tagAcknowledged) this.patch({ tagAcknowledged: ordinal });
  }

  private applyTag(tag: AgentTag): void {
    if (tag.action !== this.current.untaggedAction) this.patch({ untaggedAction: tag.action });
    const requestOwner = tag.tagged ? (tag.owner ?? null) : null;
    if (requestOwner?.id !== this.current.requestOwner?.id) this.patch({ requestOwner });
    // The action of a request for another person's agent is a saved choice.
    this.scheduleSave();
    this.setMode(modeOfTag(tag));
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

  setMode(mode: DiscussionComposerMode): void {
    if (this.current.posting || this.current.submissionPending) return;
    // Your own agent chosen directly replaces another person's.
    if (mode !== "comment" && this.current.requestOwner !== null) this.patch({ requestOwner: null });
    if (mode === this.current.mode) return;
    this.patch({ mode });
    this.scheduleSave();
    this.requestState();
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
        mode: changed.composer_preferences.mode,
        model: changed.composer_preferences.model,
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
    this.setMode("agent");
    this.setModel(model);
    return true;
  }

  // --- saving -------------------------------------------------------------------------------

  private preferences(): ComposerPreferences {
    // The edit approval is not chosen here; the saved value is kept as it is.
    const approval = this.savedPreferences.automatically_apply_edits;
    return {
      mode: this.current.mode,
      model: this.current.model,
      ...(approval === undefined ? {} : { automatically_apply_edits: approval }),
      // A request for another person's agent is stored as a plain message, so Edit is kept beside the mode.
      request_action:
        this.current.requestOwner !== null && this.current.untaggedAction === "edit" ? "edit" : null,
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
    this.patch({ unsaved: this.hasUnsaved() });
    if (this.cancelAutosave !== null || !this.hasUnsaved()) return;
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
    this.cancelAutosave?.();
    this.cancelAutosave = null;
    this.saving ??= this.saveUntilSettled().finally(() => {
      this.saving = null;
    });
    return this.saving;
  }

  private async saveUntilSettled(): Promise<void> {
    const { api } = this.deps;
    while (this.hasUnsaved()) {
      const preferences = this.preferences();
      if (preferencesKey(preferences) !== preferencesKey(this.savedPreferences)) {
        try {
          await api.saveComposerPreferences(this.draftId, preferences);
          this.savedPreferences = preferences;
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
    const choices = preferencesKey(this.savedPreferences);
    const conversationId = this.current.draft.conversation_id;
    try {
      const [state, discussion] = await Promise.all([
        conversationId === null ? api.composerStateForDraft(this.draftId) : api.composerState(conversationId),
        conversationId === null ? Promise.resolve(null) : api.conversationSnapshot(conversationId),
      ]);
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
      this.stateChoices = choices;
      this.patch({
        stateFailure: null,
        activeRunId: discussion?.active_run_id ?? null,
        latestRunId: discussion?.latest_run_id ?? null,
        introducedAgents: discussion?.introduced_agents ?? [],
        messageVersion: discussion?.conversation.message_version ?? null,
        latestHuman,
      });
    } catch (error: unknown) {
      this.state = null;
      this.stateChoices = null;
      this.patch({ stateFailure: `Send availability could not be read: ${describeFailure(error)}` });
    }
  }

  // --- sending ------------------------------------------------------------------------------

  /**
   * Posts the draft and acts on it as the mode says. The behavior is frozen at the call, the text
   * is saved first, pinned skill selections are checked, and the submission goes to the core once
   * under its own identity; a draft that moved on is submitted once more with its current text.
   * While the discussion's own turn runs, the draft becomes a follow-up of the next turn, which
   * `steer` hands to the running turn at once ({@link SendKind}). A retained submission is
   * replayed as it was frozen, whichever kind is asked. `leadWithAgent` first puts your agent's
   * token at the start of the text unless it holds one. Resolves when the attempt has settled; the
   * outcome is in the snapshot.
   */
  async submit(kind: SendKind = "default", leadWithAgent = false): Promise<void> {
    if (this.submitting) return;
    this.submitting = true;
    // The message that brings your agent into a shared discussion starts with its token (REQ-114.3c);
    // a retained submission is replayed as it was.
    if (leadWithAgent && this.frozen === null && !this.current.posting) {
      if (this.agentToken === null) await this.readAgentToken();
      if (this.agentToken === null) {
        // Not sent without the token; the failure to read it is shown.
        this.submitting = false;
        return;
      }
      const led = leadWithAgentToken(this.current.projection, this.agentToken);
      if (led !== this.current.projection) {
        this.edits += 1;
        this.patch({ projection: led });
      }
    }
    this.cancelRunningRefinement();
    this.patch({ posting: true, failure: null, refinement: { kind: "idle" } });
    try {
      this.frozen ??= this.freeze(kind);
      await this.save();
      if (this.hasUnsaved()) {
        this.patch({ failure: "Message not sent: the draft could not be saved. Your draft is kept." });
        return;
      }
      const checked = await this.checkSkills();
      if (!checked) return;
      await this.submitFrozen();
    } finally {
      if (this.frozen?.identity === null) this.frozen = null;
      this.submitting = false;
      this.patch({ posting: false, submissionPending: this.frozen !== null });
      this.scheduleSave();
    }
  }

  private freeze(kind: SendKind): FrozenSubmission {
    const { mode, model } = this.current;
    // While the discussion's own turn is in progress the message is its follow-up, handed to it at
    // once when asked to steer; the core submits it now if the turn has just ended.
    const duringTurn = steersTurn(this.current);
    const { requestOwner, untaggedAction } = this.current;
    return {
      mode: submitModeOf(mode),
      requestFor: requestOwner === null ? null : { person_id: requestOwner.id, action: untaggedAction },
      followUp: duringTurn ? followUpModeOf(mode) : null,
      steer: duringTurn && kind === "steer",
      choice:
        mode === "comment" || model === null
          ? null
          : { model: model.model, reasoning_effort: model.reasoning_effort, integrations: null },
      identity: null,
    };
  }

  /** Pinned skill selections must still match the provider's current discovery (a damaged or changed one is refused). */
  private async checkSkills(): Promise<boolean> {
    const body = this.current.draft.body;
    try {
      const located = await this.deps.api.locateSkillMentions(body);
      if (located.length > 0) {
        await this.deps.api.validateSkillMentions(this.deps.newId(), this.owner, body);
      }
      return true;
    } catch (error: unknown) {
      this.patch({
        failure: `Skill selection could not be validated: ${describeFailure(error)} Your draft is retained; select the skill again.`,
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
        digest: await submissionDigest(draft.body, frozen.mode),
      };
      frozen.identity = identity;
      const request: SubmitRequest = {
        draft_id: draft.id,
        draft_revision: identity.revision,
        submission_id: identity.id,
        content_digest: identity.digest,
        mode: frozen.mode,
        choice: frozen.choice,
        refinement_id: null,
        request_for: frozen.requestFor,
      };
      const outcome =
        frozen.followUp === null
          ? await submitOnce(this.deps.api, request)
          : await this.queueOnce(request, frozen.followUp, frozen.steer);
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
            if (head.body.trim() === "" || attempt === 1) {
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
      this.patch({ failure: `Message not sent: ${outcome.message} Your draft is kept.` });
      return;
    }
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
    mode: FollowUpMode,
    steer: boolean,
  ): Promise<SubmissionOutcome | { kind: "queued" }> {
    try {
      const receipt = await this.deps.api.queueFollowUp({
        draft_id: request.draft_id,
        draft_revision: request.draft_revision,
        submission_id: request.submission_id,
        content_digest: request.content_digest,
        mode,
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
    this.patch({ failure: null });
    this.requestState();
  }

  /**
   * Takes a follow-up back into this draft, after its text (Edit on a follow-up, or Up in an empty
   * composer). The text is saved first, because the core appends to the saved revision. Returns
   * whether the follow-up was taken back; a refusal is shown as the composer's failure.
   */
  async editFollowUp(followUp: FollowUp): Promise<boolean> {
    if (this.current.posting || this.submitting) return false;
    await this.save();
    if (this.hasUnsaved()) {
      this.patch({ failure: "The follow-up was not taken back: the draft could not be saved." });
      return false;
    }
    try {
      const head = await this.deps.api.editFollowUp(
        followUp.id,
        followUp.version,
        this.draftId,
        this.current.draft.revision,
      );
      await this.adoptHead(head);
      this.patch({ failure: null });
      return true;
    } catch (error: unknown) {
      this.patch({ failure: `The follow-up could not be edited: ${failureWording(error)}` });
      return false;
    }
  }

  /** Shows a draft head that another editor of the same composer saved. */
  private async adoptHead(head: Draft): Promise<void> {
    this.repairTitle = null;
    const projection = await this.projectSource(head.body);
    this.edits += 1;
    this.patch({ draft: head, projection, unsaved: false });
  }

  /** A committed submission: the cleared draft, then whoever shows the discussion refreshes it. */
  private async adopt(receipt: SubmitReceipt): Promise<void> {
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
    this.patch({ failure: null });
    this.requestState();
    this.deps.posted?.(this.draftId, receipt);
    this.posted?.(receipt);
  }

  // --- the turn in progress: stop ------------------------------------------------------------------

  /** Requests a stop of the discussion's turn in progress and returns at once; the outcome is a run change. */
  async stopRun(): Promise<void> {
    const { activeRunId, stopping } = this.current;
    if (activeRunId === null || stopping) return;
    this.patch({ stopping: true, stopFailure: null });
    try {
      await this.deps.api.stopAgent(activeRunId);
      this.requestState();
    } catch (error: unknown) {
      this.patch({ stopFailure: describeFailure(error) });
    } finally {
      this.patch({ stopping: false });
    }
  }

  /** Dismisses the failure of the last Stop. */
  dismissStopFailure(): void {
    this.patch({ stopFailure: null });
  }

  // --- Continue conversation: an explicit action on a posted comment ----------------------------------

  /**
   * Asks Codex about the newest posted comment with an empty draft: there is no draft to submit,
   * so the explicit action goes to the core under its own retained run identity. The comment and
   * the discussion revision are those displayed now; the core refuses a stale revision.
   */
  continueConversation(): void {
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
    this.enteredCoreAdmission = false;
    this.patch({
      pendingAction: {
        runId: this.deps.newId(),
        conversationId,
        expectedMessageVersion: messageVersion,
        triggerMessageId: latestHuman.id,
        intent: resumeIntent(snapshot.mode),
        admitting: false,
        mayRetire: false,
        notice: null,
      },
    });
    void this.admitPendingAction();
  }

  /** Retries only the retained action identity; it can neither post another comment nor capture a newer one. */
  retryAgentAction(): void {
    const pending = this.current.pendingAction;
    if (pending === null || pending.admitting) return;
    void this.admitPendingAction();
  }

  /** Retires an action known not to have reached the core, so a later click can capture newer state. */
  retireAgentAction(): void {
    const pending = this.current.pendingAction;
    if (pending === null || !pending.mayRetire || pending.admitting) return;
    this.enteredCoreAdmission = false;
    this.patch({ pendingAction: null });
  }

  private patchPending(change: Partial<PendingAgentAction>): void {
    const pending = this.current.pendingAction;
    if (pending !== null) this.patch({ pendingAction: { ...pending, ...change } });
  }

  private async admitPendingAction(): Promise<void> {
    const pending = this.current.pendingAction;
    if (pending === null || pending.admitting) return;
    this.patchPending({ admitting: true, notice: null });
    const { api } = this.deps;
    if (!this.enteredCoreAdmission) {
      // The core resolves the provider choice from the discussion's saved model, so it is saved first.
      await this.save();
      if (this.hasUnsaved()) {
        this.patchPending({ admitting: false, mayRetire: true });
        return;
      }
    }
    this.enteredCoreAdmission = true;
    let admitted: AgentRun;
    try {
      admitted = await api.beginAgentAction(
        pending.conversationId,
        pending.runId,
        pending.expectedMessageVersion,
        pending.triggerMessageId,
        pending.intent,
      );
    } catch (error: unknown) {
      const message = describeFailure(error);
      // A persisted identity may be the exact admission; only the core's confirmed absence makes the
      // action known not to have reached it.
      const absent = await api.findAgentRun(pending.runId).then(
        (found) => found === null,
        () => false,
      );
      this.patchPending(
        absent
          ? {
              admitting: false,
              mayRetire: true,
              notice: {
                text: `Agent action was refused: ${message} Retire it, then choose an action again.`,
                severity: "error",
              },
            }
          : {
              admitting: false,
              mayRetire: false,
              notice: {
                text: `Agent action was not confirmed: ${message} Retry its retained identity to reconcile it.`,
                severity: "error",
              },
            },
      );
      return;
    }
    this.enteredCoreAdmission = false;
    this.patch({ pendingAction: null });
    this.requestState();
    this.deps.admitted?.(this.draftId, admitted);
  }

  /** Canonical text as shown, with the skill mentions and tokens the core finds in it; as text when it can't. */
  private async projectSource(body: string): Promise<Projection> {
    const { api } = this.deps;
    try {
      return await locateProjection(body, {
        skills: (text) => api.locateSkillMentions(text),
        peers: (text) => api.locatePeerTokens(text),
        references: (text) => api.locateReferences(text),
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
    this.patch({ failure: null });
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
    this.current = { ...this.current, state: this.currentState() };
    for (const listener of this.listeners) listener();
  }
}
