import { ChangeFollowingStore } from "../../app/changeFollowingStore";
import type { EntityCache } from "../../app/entityCache";
import { withEntry, without } from "../../app/immutableCollections";
import type {
  ChangeNotice,
  ProposalDetail,
  ProposalPresentation,
  ProposalRow,
  Revertibility,
  TurnUndo,
  UndoChoices,
} from "../../generated/bindings";
import { describeFailure, failureCode } from "../../ipc/host";
import {
  acceptProposalBlock,
  acceptReviewedProposal,
  latestProposal,
  listProposals,
  proposalPresentation,
  proposalRevertibility,
  rejectProposal,
  revertProposal,
  undoTurnChange,
} from "../../ipc/review";
import {
  type Decision,
  type DecisionRequest,
  decisionRefusal,
  decisionRequest,
  isDecided,
  mergedRows,
} from "./reviewModel";

/** The core's page size of `list_proposals`. */
const proposalPageSize = 50;

/** The host calls of a discussion's review; replaced in tests. */
export interface ReviewApi {
  list: (conversationId: string, afterOrdinal: number) => Promise<ProposalRow[]>;
  latest: (conversationId: string) => Promise<ProposalRow | null>;
  presentation: (proposalId: string) => Promise<ProposalPresentation>;
  decide: (request: DecisionRequest) => Promise<ProposalDetail>;
  revertibility: (proposalId: string) => Promise<Revertibility>;
  revert: (proposalId: string) => Promise<ProposalDetail>;
  undo: (proposalId: string, paths: readonly string[], choices: UndoChoices) => Promise<TurnUndo>;
}

const hostApi: ReviewApi = {
  list: listProposals,
  latest: latestProposal,
  presentation: proposalPresentation,
  revertibility: proposalRevertibility,
  revert: revertProposal,
  undo: undoTurnChange,
  decide: (request) => {
    switch (request.kind) {
      case "acceptAll":
        return acceptReviewedProposal(request.shown, request.acceptanceDigest);
      case "acceptBlock":
        return acceptProposalBlock(
          request.shown,
          request.acceptanceDigest,
          request.relativePath,
          request.blockId,
        );
      case "reject":
        return rejectProposal(request.shown);
    }
  },
};

/** What every view of one discussion's suggestions shows. */
export interface ReviewView {
  /** The loaded history and the newest suggestion, in creation order. */
  rows: readonly ProposalRow[];
  hasMore: boolean;
  loadFailure: string | null;
  /** The core's presentation of each suggestion a view asked for, as last read. */
  presentations: ReadonlyMap<string, ProposalPresentation>;
  /** Why the presentation of a suggestion could not be read. */
  readFailures: ReadonlyMap<string, string>;
  /** The suggestion whose decision is in flight; every decision waits for it. */
  deciding: string | null;
  /** A decision's or refresh's failure, for the suggestion it concerns. */
  failure: { proposalId: string; message: string } | null;
  /** Suggestions whose acceptance the core refused as `unavailable`, with its reason (SCN-217). */
  acceptUnavailable: ReadonlyMap<string, string>;
  /**
   * Counts the file-change notices for the specifications of the loaded suggestions. An applied
   * suggestion's Revert asks the core again when it changes, since an edit may make it stale.
   */
  fileGeneration: number;
  /**
   * Undo of a change the agent made in place stopped because these files may hold edits that are
   * not from its turn: the view that asked (`asker`) asks to keep or restore them.
   */
  undoQuestion: UndoQuestion | null;
}

/** An Undo waiting for the person's choice to keep or restore (SPEC-035 D5). */
export interface UndoQuestion {
  proposalId: string;
  /** The files the Undo covers; empty for every file not undone yet. */
  paths: readonly string[];
  /** The files changed after the turn, or perhaps by another agent during it. */
  files: readonly string[];
  /** Those of `files` that did not exist before the turn: restoring deletes them. */
  added: readonly string[];
  /** The view that asked, so only it shows the question. */
  asker: symbol;
}

const noChoices: UndoChoices = { keep_mine: [], restore: [] };

const emptyView: ReviewView = {
  rows: [],
  hasMore: false,
  loadFailure: null,
  presentations: new Map(),
  readFailures: new Map(),
  deciding: null,
  failure: null,
  acceptUnavailable: new Map(),
  fileGeneration: 0,
  undoQuestion: null,
};

/**
 * One discussion's suggestions (`ProposalReviewSession.swift`), shared by every view of the
 * discussion in a window: the transcript's cards, the full review and the Activity detail. It
 * reads the history while a view is attached and again when the change feed reports a change to
 * the discussion, to a run, editing queue or recovery state of its suggestions, or to an affected
 * file of an outstanding suggestion; reads are coalesced. Presentations are read for the
 * suggestions a view asks for and read again when they may have changed. A decision carries the
 * exact evidence displayed and only when the core's decisions for it allow it; the core
 * revalidates every rule. Nothing polls.
 */
export class DiscussionReview extends ChangeFollowingStore<ReviewView> {
  private pages = 1;
  private readonly presentationReads = new Map<string, Promise<void>>();
  /** The newest started presentation read of each suggestion; older reads' results are ignored. */
  private readonly readSequence = new Map<string, number>();
  /** The core's revertibility answer per suggestion, for the state it was asked in. */
  private readonly revertibilities = new Map<string, { state: string; answer: Promise<Revertibility> }>();
  /** The discussion changed since the presentations were last read again (its messages may have). */
  private discussionChanged = false;

  constructor(
    readonly conversationId: string,
    cache: EntityCache,
    private readonly api: ReviewApi = hostApi,
  ) {
    super(cache, emptyView);
  }

  protected follow(refresh: () => void): () => void {
    const stopReview = this.followNotices((notice) => this.concerns(notice), refresh);
    const stopFiles = this.cache.observeNotices((notices) => {
      if (notices.some((notice) => this.changesDiscussion(notice))) this.discussionChanged = true;
      if (notices.some((notice) => this.changesFiles(notice)))
        this.set({ fileGeneration: this.view.fileGeneration + 1 });
    });
    return () => {
      stopReview();
      stopFiles();
    };
  }

  /** Whether a notice changes this discussion, whose messages may then have changed. */
  private changesDiscussion({ kind }: ChangeNotice): boolean {
    return (
      kind === "Resync" ||
      ("ConversationChanged" in kind && kind.ConversationChanged.conversation_id === this.conversationId)
    );
  }

  /** Whether a notice changes a file of a specification some loaded suggestion edits. */
  private changesFiles({ kind }: ChangeNotice): boolean {
    if (kind === "Resync") return true;
    if (!("DocumentChanged" in kind)) return false;
    const specificationId = kind.DocumentChanged.specification_id;
    return this.view.rows.some((row) => row.specification_id === specificationId);
  }

  /** Whether a notice may change what this discussion's suggestions show. */
  private concerns(notice: ChangeNotice): boolean {
    const { kind } = notice;
    if (kind === "Resync") return true;
    const rows = this.view.rows;
    if ("ConversationChanged" in kind) {
      return kind.ConversationChanged.conversation_id === this.conversationId;
    }
    if ("RunChanged" in kind) {
      const runId = kind.RunChanged.run_id;
      return rows.some((row) => row.run_id === runId);
    }
    if ("EditingChanged" in kind) {
      const specificationId = kind.EditingChanged.specification_id;
      return rows.some((row) => row.specification_id === specificationId);
    }
    if ("RecoveryChanged" in kind) {
      const specificationId = kind.RecoveryChanged.specification_id;
      return rows.some((row) => row.specification_id === specificationId);
    }
    if ("DocumentChanged" in kind) {
      const { specification_id: specificationId, relative_path: path } = kind.DocumentChanged;
      return rows.some(
        (row) =>
          row.is_outstanding && row.specification_id === specificationId && row.affected_paths.includes(path),
      );
    }
    return false;
  }

  /** Loads the next page of older history. */
  nextPage(): void {
    if (!this.view.hasMore) return;
    this.pages += 1;
    void this.refresh();
  }

  /** Loads every history page and outstanding presentation for the specification's reader. */
  async collectOutstanding(): Promise<void> {
    await this.refresh();
    while (this.view.hasMore && this.view.loadFailure === null) {
      this.pages += 1;
      await this.refresh();
    }
    await Promise.all(
      this.view.rows
        .filter((row) => row.is_outstanding && !this.view.presentations.has(row.proposal_id))
        .map((row) => this.readPresentation(row.proposal_id)),
    );
  }

  /**
   * Reads the history again (as many pages as are loaded). The newest suggestion is read apart
   * only when older history is not loaded completely; otherwise it is among the rows read.
   */
  protected async read(): Promise<void> {
    try {
      // Started with the first page when the last read left history unloaded, so the two reads
      // overlap; otherwise it is read afterwards, only if this read finds history unloaded.
      const [{ rows, hasMore }, early] = await Promise.all([
        this.readPages(),
        this.view.hasMore ? this.api.latest(this.conversationId) : null,
      ]);
      const latest = hasMore ? (early ?? (await this.api.latest(this.conversationId))) : null;
      this.set({ rows: mergedRows(rows, latest), hasMore, loadFailure: null });
      await this.rereadPresentations();
    } catch (error: unknown) {
      this.set({ loadFailure: describeFailure(error) });
    }
  }

  /** The loaded pages of the history in creation order, and whether more history follows them. */
  private async readPages(): Promise<{ rows: ProposalRow[]; hasMore: boolean }> {
    const rows: ProposalRow[] = [];
    let after = 0;
    let hasMore = false;
    for (let page = 0; page < this.pages; page += 1) {
      const read = await this.api.list(this.conversationId, after);
      rows.push(...read);
      hasMore = read.length === proposalPageSize;
      const last = read.at(-1);
      if (!hasMore || last === undefined) break;
      after = last.ordinal;
    }
    return { rows, hasMore };
  }

  /**
   * Reads again the presentations views hold: an outstanding suggestion's preview depends on the
   * current files, and a decided one changes only when its recorded state does, except that an
   * accepted one whose card is open is read again when the discussion changed, because a person's
   * new message folds it (SPEC-020 D8). A suggestion whose read failed is tried again. A shown
   * unavailable acceptance is cleared, so the core is asked again against what the files are now.
   */
  private async rereadPresentations(): Promise<void> {
    const discussionChanged = this.discussionChanged;
    this.discussionChanged = false;
    const ids = new Set([...this.view.presentations.keys(), ...this.view.readFailures.keys()]);
    const stale = [...ids].filter((proposalId) => {
      const held = this.view.presentations.get(proposalId);
      const row = this.view.rows.find((candidate) => candidate.proposal_id === proposalId);
      const summary = held?.detail.summary;
      const changed =
        held === undefined ||
        summary === undefined ||
        row === undefined ||
        row.is_outstanding ||
        row.status !== summary.status ||
        row.operation_status !== summary.operation_status ||
        (row.reverted_by ?? null) !== (summary.reverted_by ?? null) ||
        (discussionChanged && summary.status === "Accepted" && !held.transcript.starts_collapsed);
      return changed && this.view.deciding !== proposalId;
    });
    for (const proposalId of stale) {
      this.set({
        acceptUnavailable: without(this.view.acceptUnavailable, proposalId),
        readFailures: without(this.view.readFailures, proposalId),
      });
    }
    await Promise.all(stale.map((proposalId) => this.readPresentation(proposalId)));
  }

  /** Reads the suggestion's presentation unless a view already has it or a read is in flight. */
  want(proposalId: string): void {
    if (this.view.presentations.has(proposalId) || this.view.readFailures.has(proposalId)) return;
    void this.readPresentation(proposalId);
  }

  /**
   * Reads the suggestion's presentation, joining a read in flight unless `fresh` asks for a new
   * one. A failure is kept in `readFailures`; neither result is applied once a newer read started.
   */
  private readPresentation(proposalId: string, fresh = false): Promise<void> {
    const inFlight = this.presentationReads.get(proposalId);
    if (inFlight !== undefined && !fresh) return inFlight;
    const reading = this.fetchPresentation(proposalId);
    const sequence = this.readSequence.get(proposalId);
    const read: Promise<void> = reading
      .then(
        () => undefined,
        (error: unknown) => {
          if (this.readSequence.get(proposalId) !== sequence) return;
          this.set({ readFailures: withEntry(this.view.readFailures, proposalId, describeFailure(error)) });
        },
      )
      .finally(() => {
        if (this.presentationReads.get(proposalId) === read) this.presentationReads.delete(proposalId);
      });
    this.presentationReads.set(proposalId, read);
    return read;
  }

  /**
   * Starts a presentation read and shows its result unless a newer read of the suggestion started
   * meanwhile. Returns what the core presented; rejects with the read's failure.
   */
  private async fetchPresentation(proposalId: string): Promise<ProposalPresentation> {
    const sequence = (this.readSequence.get(proposalId) ?? 0) + 1;
    this.readSequence.set(proposalId, sequence);
    const presentation = await this.api.presentation(proposalId);
    if (this.readSequence.get(proposalId) === sequence) this.adopt(presentation);
    return presentation;
  }

  /** Shows a presentation and keeps the loaded rows in step with its summary. */
  private adopt(presentation: ProposalPresentation): void {
    const summary = presentation.detail.summary;
    const id = summary.proposal_id;
    this.set({
      presentations: withEntry(this.view.presentations, id, presentation),
      readFailures: without(this.view.readFailures, id),
      rows: this.view.rows.map((row) =>
        row.proposal_id === id
          ? {
              ...row,
              status: summary.status,
              operation_status: summary.operation_status,
              reverted_by: summary.reverted_by ?? null,
              diagnostic: summary.diagnostic,
              is_outstanding: !isDecided(presentation),
            }
          : row,
      ),
    });
  }

  /**
   * Recalculates the suggestion against the current files (a fresh presentation read), without
   * accepting anything. Clears a shown unavailable acceptance so the core is asked again.
   */
  async refreshPresentation(proposalId: string): Promise<void> {
    if (this.view.deciding !== null) return;
    this.set({
      failure: null,
      acceptUnavailable: without(this.view.acceptUnavailable, proposalId),
      readFailures: without(this.view.readFailures, proposalId),
    });
    await this.readPresentation(proposalId, true);
    // A shown suggestion keeps its last presentation, so the failure is shown as a notice.
    const message = this.view.readFailures.get(proposalId);
    if (message !== undefined && this.view.presentations.has(proposalId)) {
      this.set({
        readFailures: without(this.view.readFailures, proposalId),
        failure: { proposalId, message },
      });
    }
  }

  /**
   * Sends `decision` on the displayed presentation when the core's decisions for that evidence
   * allow it. Afterwards the presentation is read again, since a decision command returns only the
   * evidence; when the command failed, the read shows whether the decision took effect anyway.
   * Returns true only after a successful command and read; callers stop bulk work on any refusal
   * or uncertain reply, even if a follow-up read reconciles its outcome.
   */
  async decide(displayed: ProposalPresentation, decision: Decision): Promise<boolean> {
    const request = decisionRequest(displayed, decision);
    const proposalId = displayed.detail.summary.proposal_id;
    const accepting = decision.kind !== "reject";
    if (request === null || this.view.deciding !== null) return false;
    if (accepting && this.view.acceptUnavailable.has(proposalId)) return false;
    let confirmed = false;
    this.set({ deciding: proposalId, failure: null });
    try {
      await this.api.decide(request);
      this.set({ acceptUnavailable: without(this.view.acceptUnavailable, proposalId) });
      try {
        await this.fetchPresentation(proposalId);
        confirmed = true;
      } catch (error: unknown) {
        // The shown evidence is out of date, so it is not shown; the failure offers another read.
        this.set({
          presentations: without(this.view.presentations, proposalId),
          readFailures: withEntry(
            this.view.readFailures,
            proposalId,
            `The decision was recorded, but the suggestion could not be read again: ${describeFailure(error)}`,
          ),
        });
      }
    } catch (error: unknown) {
      let retained: ProposalDetail | null = null;
      try {
        retained = (await this.fetchPresentation(proposalId)).detail;
      } catch (readError: unknown) {
        this.set({
          failure: {
            proposalId,
            message: `Decision could not be reconciled: ${describeFailure(readError)}. Review this version again before retrying.`,
          },
        });
      }
      const refusal = decisionRefusal(
        decision,
        failureCode(error),
        describeFailure(error),
        displayed.detail,
        retained,
      );
      if (retained !== null) {
        this.set({ failure: refusal.failure === null ? null : { proposalId, message: refusal.failure } });
      }
      this.set({
        acceptUnavailable:
          refusal.acceptUnavailable === null
            ? without(this.view.acceptUnavailable, proposalId)
            : withEntry(this.view.acceptUnavailable, proposalId, refusal.acceptUnavailable),
      });
    } finally {
      this.set({ deciding: null });
    }
    void this.refresh();
    return confirmed;
  }

  /**
   * Whether the applied suggestion can be reverted, asked once per `state` (its recorded state and
   * the file generation) and shared by every Revert of it; a failed answer is asked again.
   */
  revertibility(proposalId: string, state: string): Promise<Revertibility> {
    const held = this.revertibilities.get(proposalId);
    if (held?.state === state) return held.answer;
    const answer = this.api.revertibility(proposalId);
    this.revertibilities.set(proposalId, { state, answer });
    answer.catch(() => {
      if (this.revertibilities.get(proposalId)?.answer === answer) this.revertibilities.delete(proposalId);
    });
    return answer;
  }

  /**
   * Reverts the applied suggestion: the core publishes and accepts its inverse. Afterwards the
   * suggestion and the history are read again (it now reads "Reverted"). Returns true when the
   * revert took effect; a refusal shows the core's reason as the suggestion's failure.
   */
  async revert(proposalId: string): Promise<boolean> {
    if (this.view.deciding !== null) return false;
    this.set({ deciding: proposalId, failure: null });
    let reverted = false;
    try {
      await this.api.revert(proposalId);
      reverted = true;
    } catch (error: unknown) {
      this.set({ failure: { proposalId, message: describeFailure(error) } });
    } finally {
      this.set({ deciding: null });
    }
    if (reverted) await this.readPresentation(proposalId, true);
    void this.refresh();
    return reverted;
  }

  /**
   * Undoes a change the agent made in place (SPEC-035 D5): the files `paths` names, or every file
   * not undone yet. When some of them may hold edits not from the turn, nothing is undone and the
   * view `asker` asks to keep or restore them ({@link answerUndo}). Returns true when the Undo took
   * effect; a refusal shows the core's reason as the change's failure.
   */
  async undo(
    proposalId: string,
    paths: readonly string[],
    asker: symbol,
    choices: UndoChoices = noChoices,
  ): Promise<boolean> {
    if (this.view.deciding !== null) return false;
    this.set({ deciding: proposalId, failure: null, undoQuestion: null });
    let undone = false;
    try {
      const outcome = await this.api.undo(proposalId, paths, choices);
      if (outcome.kind === "Changed")
        this.set({ undoQuestion: { proposalId, paths, files: outcome.files, added: outcome.added, asker } });
      else undone = true;
    } catch (error: unknown) {
      this.set({ failure: { proposalId, message: describeFailure(error) } });
    } finally {
      this.set({ deciding: null });
    }
    if (undone) await this.readPresentation(proposalId, true);
    void this.refresh();
    return undone;
  }

  /** Answers the waiting Undo question: keep the person's edits, or restore the earlier text. */
  answerUndo(choice: "keep" | "restore"): Promise<boolean> {
    const question = this.view.undoQuestion;
    if (question === null) return Promise.resolve(false);
    const files = [...question.files];
    return this.undo(
      question.proposalId,
      question.paths,
      question.asker,
      choice === "keep" ? { keep_mine: files, restore: [] } : { keep_mine: [], restore: files },
    );
  }

  /** Cancels the waiting Undo question; nothing is undone. */
  dismissUndoQuestion(): void {
    this.set({ undoQuestion: null });
  }

  /** Dismisses the shown failure. */
  dismissFailure(): void {
    this.set({ failure: null });
  }
}

/** The reviews of one window, one per discussion, created when first asked for. */
export class ReviewStore {
  private readonly reviews = new Map<string, DiscussionReview>();
  constructor(
    private readonly cache: EntityCache,
    private readonly api: ReviewApi = hostApi,
  ) {}

  of(conversationId: string): DiscussionReview {
    let review = this.reviews.get(conversationId);
    if (review === undefined) {
      review = new DiscussionReview(conversationId, this.cache, this.api);
      this.reviews.set(conversationId, review);
    }
    return review;
  }
}

const stores = new WeakMap<EntityCache, ReviewStore>();

/** The window's store: every view of a discussion's suggestions shares one review through its cache. */
export function reviewStoreFor(cache: EntityCache): ReviewStore {
  let store = stores.get(cache);
  if (store === undefined) {
    store = new ReviewStore(cache);
    stores.set(cache, store);
  }
  return store;
}

/** No discussion: nothing to show. */
export const noReview: ReviewView = emptyView;
