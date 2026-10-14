import type { ReactElement } from "react";

import { useStoreValue } from "../../app/valueStore";
import { useWorkbenchData } from "../../app/workbenchData";
import { Button, InlineNotice } from "../../components";
import { reviewStoreFor } from "./reviewStore";

/** The most new documents the offer names; more are reachable from the document list. */
const shownFiles = 3;

/**
 * Offers to open the documents an accepted suggestion just created (SPEC-016 REQ-107.2): an added
 * file has no document until it is accepted, so accepting is the first moment it can be read. The
 * offer lasts until it is used or dismissed and concerns one specification.
 */
export function NewFileOffer({
  specificationId,
  onOpen,
}: {
  specificationId: string;
  onOpen: (specificationId: string, path: string) => void;
}): ReactElement | null {
  const { cache } = useWorkbenchData();
  const store = reviewStoreFor(cache).createdFiles;
  const created = useStoreValue(store, (files) => files);
  const paths = created.filter((file) => file.specificationId === specificationId).map((file) => file.path);
  if (paths.length === 0) return null;
  const clear = () => {
    store.update((files) => files.filter((file) => file.specificationId !== specificationId));
  };
  return (
    <InlineNotice
      severity="information"
      title={paths.length === 1 ? "New file" : "New files"}
      onDismiss={clear}
    >
      <span className="review-offer">
        {paths.slice(0, shownFiles).map((path) => (
          <Button
            key={path}
            size="small"
            onClick={() => {
              onOpen(specificationId, path);
              clear();
            }}
          >
            Open {path}
          </Button>
        ))}
        {paths.length > shownFiles && <span>and {paths.length - shownFiles} more</span>}
      </span>
    </InlineNotice>
  );
}
