import { useEffect, useSyncExternalStore } from "react";

import { useWorkbenchData } from "../../app/workbenchData";
import { specificationReviewFor } from "./specificationReview";

/** Follows one specification's outstanding review only while a reader is mounted and the feed is ready. */
export function useSpecificationReview(specificationId: string) {
  const { cache, ready } = useWorkbenchData();
  const review = specificationReviewFor(cache, specificationId);
  const view = useSyncExternalStore(review.subscribe, review.getSnapshot);
  useEffect(() => {
    if (!ready) return;
    return review.attach();
  }, [ready, review]);
  return { ...view, review };
}
