import { ChangeFollowingStore } from "../../app/changeFollowingStore";
import type { EntityCache } from "../../app/entityCache";
import type { DiscussionPage, DocumentEntry, ProposalPresentation } from "../../generated/bindings";
import { discussionSummaries } from "../../ipc/discussions";
import { listDocuments } from "../../ipc/documents";
import { describeFailure } from "../../ipc/host";
import { isDecided } from "./reviewModel";
import { type DiscussionReview, type ReviewStore, reviewStoreFor } from "./reviewStore";

/** One displayed proposal and the shared session that owns its decisions and errors. */
export interface OutstandingSuggestion {
  presentation: ProposalPresentation;
  review: DiscussionReview;
}

/** Current core previews, inventory and read/decision errors for one mounted specification reader. */
export interface SpecificationReviewView {
  suggestions: readonly OutstandingSuggestion[];
  documents: readonly DocumentEntry[];
  failures: readonly string[];
  loading: boolean;
  readFailure: string | null;
}

/** Existing discovery reads; tests replace these without introducing a new host contract. */
export interface SpecificationReviewApi {
  discussions: (specificationId: string, cursor: string | null) => Promise<DiscussionPage>;
  documents: (specificationId: string) => Promise<DocumentEntry[]>;
}

const hostApi: SpecificationReviewApi = {
  discussions: (id, cursor) => discussionSummaries(id, null, "NeedsAttention", "LatestActivity", cursor),
  documents: listDocuments,
};

/**
 * Window-local collector for a specification. Reads every attention page, then the shared reviews
 * of Review-attention discussions; core rows decide what is outstanding. No document is read to
 * discover proposals. Child snapshots propagate decisions immediately; notices coalesce reads.
 */
export class SpecificationReview extends ChangeFollowingStore<SpecificationReviewView> {
  private readonly children = new Map<string, { review: DiscussionReview; unsubscribe: () => void }>();
  private lifecycle = 0;

  constructor(
    readonly specificationId: string,
    cache: EntityCache,
    private readonly reviews: ReviewStore = reviewStoreFor(cache),
    private readonly api: SpecificationReviewApi = hostApi,
  ) {
    super(cache, { suggestions: [], documents: [], failures: [], loading: true, readFailure: null });
  }

  protected follow(refresh: () => void): () => void {
    const release = this.followNotices(({ kind }) => {
      if (kind === "Resync") return true;
      if ("ConversationChanged" in kind || "RunChanged" in kind || "CatalogChanged" in kind) return true;
      if ("DiscussionAttentionChanged" in kind)
        return kind.DiscussionAttentionChanged.specification_id === this.specificationId;
      if ("DocumentChanged" in kind) return kind.DocumentChanged.specification_id === this.specificationId;
      if ("EditingChanged" in kind) return kind.EditingChanged.specification_id === this.specificationId;
      if ("RecoveryChanged" in kind) return kind.RecoveryChanged.specification_id === this.specificationId;
      return false;
    }, refresh);
    return () => {
      this.lifecycle += 1;
      release();
      for (const child of this.children.values()) child.unsubscribe();
      this.children.clear();
    };
  }

  protected async read(): Promise<void> {
    const lifecycle = this.lifecycle;
    this.set({ loading: true });
    try {
      const [ids, documents] = await Promise.all([
        this.readDiscussionIds(),
        this.api.documents(this.specificationId),
      ]);
      if (lifecycle !== this.lifecycle) return;
      for (const [id, child] of this.children) {
        if (!ids.has(id)) {
          child.unsubscribe();
          this.children.delete(id);
        }
      }
      for (const id of ids) {
        if (this.children.has(id)) continue;
        const review = this.reviews.of(id);
        this.children.set(id, {
          review,
          unsubscribe: review.subscribe(() => {
            this.publish();
          }),
        });
      }
      this.set({ documents, readFailure: null });
      await Promise.all([...this.children.values()].map(({ review }) => review.collectOutstanding()));
      if (lifecycle !== this.lifecycle) return;
      this.publish();
    } catch (error: unknown) {
      const message = describeFailure(error);
      this.set({ readFailure: message, failures: [message] });
    } finally {
      this.set({ loading: false });
    }
  }

  private async readDiscussionIds(): Promise<Set<string>> {
    const ids = new Set<string>();
    let cursor: string | null = null;
    do {
      const page = await this.api.discussions(this.specificationId, cursor);
      for (const discussion of page.items) if (discussion.attention === "Review") ids.add(discussion.id);
      cursor = page.has_more ? page.next_cursor : null;
    } while (cursor !== null);
    return ids;
  }

  private publish(): void {
    const suggestions: OutstandingSuggestion[] = [];
    const failures: string[] = this.view.readFailure === null ? [] : [this.view.readFailure];
    for (const { review } of this.children.values()) {
      const view = review.getSnapshot();
      if (view.loadFailure !== null) failures.push(view.loadFailure);
      failures.push(...view.readFailures.values());
      if (view.failure !== null) failures.push(view.failure.message);
      failures.push(...view.acceptUnavailable.values());
      for (const row of view.rows) {
        const presentation = view.presentations.get(row.proposal_id);
        if (row.is_outstanding && presentation !== undefined && !isDecided(presentation))
          suggestions.push({ presentation, review });
      }
    }
    this.set({ suggestions, failures });
  }
}

const collectors = new WeakMap<EntityCache, Map<string, SpecificationReview>>();

export function specificationReviewFor(cache: EntityCache, id: string): SpecificationReview {
  let map = collectors.get(cache);
  if (map === undefined) {
    map = new Map();
    collectors.set(cache, map);
  }
  let review = map.get(id);
  if (review === undefined) {
    review = new SpecificationReview(id, cache);
    map.set(id, review);
  }
  return review;
}
