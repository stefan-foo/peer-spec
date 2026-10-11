import { useEffect, useSyncExternalStore } from "react";

import { useWorkbenchData } from "../../app/workbenchData";
import { type DiscussionReview, type ReviewView, noReview, reviewStoreFor } from "./reviewStore";

const nothing = (): (() => void) => () => undefined;

/** A discussion's suggestions and the review that acts on them; see {@link DiscussionReview}. */
export interface ReviewState extends ReviewView {
  /** The shared review; `null` while no discussion is given. */
  review: DiscussionReview | null;
}

/**
 * Follows the suggestions of discussion `conversationId` (`null` for none) once the change feed is
 * ready. Every view of the same discussion in this window shares one review.
 */
export function useDiscussionReview(conversationId: string | null): ReviewState {
  const { cache, ready } = useWorkbenchData();
  const review = conversationId === null ? null : reviewStoreFor(cache).of(conversationId);
  const view = useSyncExternalStore(review?.subscribe ?? nothing, review?.getSnapshot ?? (() => noReview));
  useEffect(() => {
    if (!ready || review === null) return;
    return review.attach();
  }, [ready, review]);
  return { ...view, review };
}
