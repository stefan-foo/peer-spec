import { useEffect, useSyncExternalStore } from "react";

import { ChangeFollowingStore } from "../../app/changeFollowingStore";
import type { EntityCache } from "../../app/entityCache";
import { withEntry, without } from "../../app/immutableCollections";
import { useWorkbenchData } from "../../app/workbenchData";
import type { ChangeNotice, CreationProposalDetail, CreationProposalSummary } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { listCreationProposals, readCreationProposal } from "../../ipc/review";

/** The host reads of a discussion's creation proposals; replaced in tests. */
export interface CreationApi {
  list: (conversationId: string) => Promise<CreationProposalSummary[]>;
  read: (proposalId: string) => Promise<CreationProposalDetail>;
}

const hostApi: CreationApi = { list: listCreationProposals, read: readCreationProposal };

/** What every view of one discussion's creation proposals shows. */
export interface CreationView {
  /** The core's list, decided proposals included, in creation order. */
  rows: readonly CreationProposalSummary[];
  /** The list has been read once, so an empty `rows` means the discussion has no proposals. */
  loaded: boolean;
  loadFailure: string | null;
  /** The detail (files and plan) of each proposal a view asked for, as last read. */
  details: ReadonlyMap<string, CreationProposalDetail>;
  /** Why the detail of a proposal could not be read. */
  readFailures: ReadonlyMap<string, string>;
}

const emptyView: CreationView = {
  rows: [],
  loaded: false,
  loadFailure: null,
  details: new Map(),
  readFailures: new Map(),
};

/**
 * One discussion's creation proposals (SPEC-014 T8), shared by its thread's cards and the
 * creation review in a window. It reads the list while a view is attached and again on
 * `CreationProposalChanged` for this discussion (publication, supersede, reject, create) or a
 * `Resync`; nothing polls. Details are read for the proposals a view asks for and read again when
 * the list shows that a proposal's status changed: the evidence itself never changes.
 */
export class DiscussionCreations extends ChangeFollowingStore<CreationView> {
  private readonly reads = new Map<string, Promise<void>>();

  constructor(
    readonly conversationId: string,
    cache: EntityCache,
    private readonly api: CreationApi = hostApi,
  ) {
    super(cache, emptyView);
  }

  protected follow(refresh: () => void): () => void {
    return this.followNotices((notice) => this.concerns(notice), refresh);
  }

  private concerns(notice: ChangeNotice): boolean {
    const { kind } = notice;
    if (kind === "Resync") return true;
    return (
      "CreationProposalChanged" in kind &&
      kind.CreationProposalChanged.conversation_id === this.conversationId
    );
  }

  protected async read(): Promise<void> {
    try {
      const rows = await this.api.list(this.conversationId);
      this.set({ rows, loaded: true, loadFailure: null });
    } catch (error: unknown) {
      this.set({ loadFailure: describeFailure(error) });
      return;
    }
    const stale = [...this.view.details.values()]
      .filter((detail) => this.statusOf(detail.summary.proposal_id) !== detail.status)
      .map((detail) => detail.summary.proposal_id);
    await Promise.all([...stale, ...this.view.readFailures.keys()].map((id) => this.readDetail(id)));
  }

  private statusOf(proposalId: string): string | undefined {
    return this.view.rows.find((row) => row.proposal_id === proposalId)?.status;
  }

  /** Reads the proposal's detail unless a view already has it, its read failed or one is in flight. */
  want(proposalId: string): void {
    if (this.view.details.has(proposalId) || this.view.readFailures.has(proposalId)) return;
    void this.readDetail(proposalId);
  }

  /** Reads the proposal's detail again (Try again after a failed read). */
  reread(proposalId: string): Promise<void> {
    this.set({ readFailures: without(this.view.readFailures, proposalId) });
    return this.readDetail(proposalId);
  }

  private readDetail(proposalId: string): Promise<void> {
    const inFlight = this.reads.get(proposalId);
    if (inFlight !== undefined) return inFlight;
    const read = this.api
      .read(proposalId)
      .then(
        (detail) => {
          this.set({
            details: withEntry(this.view.details, proposalId, detail),
            readFailures: without(this.view.readFailures, proposalId),
          });
        },
        (error: unknown) => {
          this.set({ readFailures: withEntry(this.view.readFailures, proposalId, describeFailure(error)) });
        },
      )
      .finally(() => {
        this.reads.delete(proposalId);
      });
    this.reads.set(proposalId, read);
    return read;
  }
}

/** The creation proposals of one window, one store per discussion, created when first asked for. */
export class CreationStore {
  private readonly stores = new Map<string, DiscussionCreations>();

  constructor(
    private readonly cache: EntityCache,
    private readonly api: CreationApi = hostApi,
  ) {}

  of(conversationId: string): DiscussionCreations {
    let store = this.stores.get(conversationId);
    if (store === undefined) {
      store = new DiscussionCreations(conversationId, this.cache, this.api);
      this.stores.set(conversationId, store);
    }
    return store;
  }
}

const stores = new WeakMap<EntityCache, CreationStore>();

function creationStoreFor(cache: EntityCache): CreationStore {
  let store = stores.get(cache);
  if (store === undefined) {
    store = new CreationStore(cache);
    stores.set(cache, store);
  }
  return store;
}

/**
 * Follows the creation proposals of discussion `conversationId` once the change feed is ready.
 * Every view of the same discussion in this window shares one store.
 */
export function useDiscussionCreations(
  conversationId: string,
): CreationView & { store: DiscussionCreations } {
  const { cache, ready } = useWorkbenchData();
  const store = creationStoreFor(cache).of(conversationId);
  const view = useSyncExternalStore(store.subscribe, store.getSnapshot);
  useEffect(() => {
    if (!ready) return;
    return store.attach();
  }, [ready, store]);
  return { ...view, store };
}
