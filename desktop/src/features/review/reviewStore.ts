import type { EntityCache } from "../../app/entityCache";
import type {
  ChangeNotice,
  ProposalDetail,
  ProposalPresentation,
  ProposalRow,
} from "../../generated/bindings";
import { describeFailure, failureCode } from "../../ipc/host";
import {
  acceptProposalBlock,
  acceptReviewedProposal,
  latestProposal,
  listProposals,
  proposalPresentation,
  rejectProposal,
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
}

const hostApi: ReviewApi = {
  list: listProposals,
  latest: latestProposal,
  presentation: proposalPresentation,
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
}

const emptyView: ReviewView = {
  rows: [],
  hasMore: false,
  loadFailure: null,
  presentations: new Map(),
  readFailures: new Map(),
  deciding: null,
  failure: null,
  acceptUnavailable: new Map(),
};

function withEntry<V>(map: ReadonlyMap<string, V>, key: string, value: V): Map<string, V> {
  const next = new Map(map);
  next.set(key, value);
  return next;
}

function without<V>(map: ReadonlyMap<string, V>, key: string): ReadonlyMap<string, V> {
  if (!map.has(key)) return map;
  const next = new Map(map);
  next.delete(key);
  return next;
}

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
export class DiscussionReview {
  private view: ReviewView = emptyView;
  private readonly listeners = new Set<() => void>();
  private attached = 0;
  private detach: (() => void) | null = null;
  private reading: Promise<void> | null = null;
  private repeat = false;
  private pages = 1;
  private pageRows: ProposalRow[] = [];
  private latest: ProposalRow | null = null;
  private readonly presentationReads = new Map<string, Promise<void>>();

  constructor(
    readonly conversationId: string,
    private readonly cache: EntityCache,
    private readonly api: ReviewApi = hostApi,
  ) {}

  readonly getSnapshot = (): ReviewView => this.view;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  /** Starts following the change feed while a view is mounted; returns the release. */
  attach(): () => void {
    this.attached += 1;
    if (this.attached === 1) {
      this.detach = this.cache.observeNotices((notices) => {
        if (notices.some((notice) => this.concerns(notice))) void this.refresh();
      });
    }
    void this.refresh();
    let released = false;
    return () => {
      if (released) return;
      released = true;
      this.attached -= 1;
      if (this.attached === 0) {
        this.detach?.();
        this.detach = null;
      }
    };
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

  /** Reads the history again (as many pages as are loaded), coalescing with a read in flight. */
  refresh(): Promise<void> {
    if (this.reading !== null) {
      this.repeat = true;
      return this.reading;
    }
    const reading = this.readUntilCurrent().finally(() => {
      this.reading = null;
    });
    this.reading = reading;
    return reading;
  }

  /** Loads the next page of older history. */
  nextPage(): void {
    if (!this.view.hasMore) return;
    this.pages += 1;
    void this.refresh();
  }

  private async readUntilCurrent(): Promise<void> {
    let again = true;
    while (again) {
      this.repeat = false;
      try {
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
        this.pageRows = rows;
        this.latest = await this.api.latest(this.conversationId);
        this.set({ rows: mergedRows(this.pageRows, this.latest), hasMore, loadFailure: null });
        await this.rereadPresentations();
      } catch (error: unknown) {
        this.set({ loadFailure: describeFailure(error) });
      }
      again = this.repeat;
    }
  }

  /**
   * Reads again the presentations views hold: an outstanding suggestion's preview depends on the
   * current files, and a decided one changes only when its recorded state does.
   */
  private async rereadPresentations(): Promise<void> {
    for (const [proposalId, held] of this.view.presentations) {
      const row = this.view.rows.find((candidate) => candidate.proposal_id === proposalId);
      const summary = held.detail.summary;
      const changed =
        row === undefined ||
        row.is_outstanding ||
        row.status !== summary.status ||
        row.operation_status !== summary.operation_status;
      if (changed && this.view.deciding !== proposalId) await this.readPresentation(proposalId);
    }
  }

  /** Reads the suggestion's presentation unless a view already has it or a read is in flight. */
  want(proposalId: string): void {
    if (this.view.presentations.has(proposalId) || this.view.readFailures.has(proposalId)) return;
    void this.readPresentation(proposalId);
  }

  private readPresentation(proposalId: string): Promise<void> {
    const inFlight = this.presentationReads.get(proposalId);
    if (inFlight !== undefined) return inFlight;
    const read = this.api
      .presentation(proposalId)
      .then(
        (presentation) => {
          this.adopt(presentation);
        },
        (error: unknown) => {
          this.set({ readFailures: withEntry(this.view.readFailures, proposalId, describeFailure(error)) });
        },
      )
      .finally(() => {
        this.presentationReads.delete(proposalId);
      });
    this.presentationReads.set(proposalId, read);
    return read;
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
    try {
      this.adopt(await this.api.presentation(proposalId));
    } catch (error: unknown) {
      this.set({ failure: { proposalId, message: describeFailure(error) } });
    }
  }

  /**
   * Sends `decision` on the displayed presentation when the core's decisions for that evidence
   * allow it. Afterwards the presentation is read again, since a decision command returns only the
   * evidence; when the command failed, the read shows whether the decision took effect anyway.
   */
  async decide(displayed: ProposalPresentation, decision: Decision): Promise<void> {
    const request = decisionRequest(displayed, decision);
    const proposalId = displayed.detail.summary.proposal_id;
    const accepting = decision.kind !== "reject";
    if (request === null || this.view.deciding !== null) return;
    if (accepting && this.view.acceptUnavailable.has(proposalId)) return;
    this.set({ deciding: proposalId, failure: null });
    try {
      await this.api.decide(request);
      try {
        this.adopt(await this.api.presentation(proposalId));
      } catch (error: unknown) {
        this.set({
          presentations: without(this.view.presentations, proposalId),
          failure: {
            proposalId,
            message: `The decision was recorded, but the suggestion could not be read again: ${describeFailure(error)}. Review this version again.`,
          },
        });
      }
    } catch (error: unknown) {
      let retained: ProposalDetail | null = null;
      try {
        const read = await this.api.presentation(proposalId);
        this.adopt(read);
        retained = read.detail;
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
      if (refusal.acceptUnavailable !== null) {
        this.set({
          acceptUnavailable: withEntry(this.view.acceptUnavailable, proposalId, refusal.acceptUnavailable),
        });
      }
    } finally {
      this.set({ deciding: null });
    }
    void this.refresh();
  }

  /** Dismisses the shown failure. */
  dismissFailure(): void {
    this.set({ failure: null });
  }

  private set(change: Partial<ReviewView>): void {
    this.view = { ...this.view, ...change };
    for (const listener of [...this.listeners]) listener();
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
