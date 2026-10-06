import { useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import { Button, InlineNotice, useFocusAfterBusy } from "../../components";
import type { SpecificationRow } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { locateSpecification } from "./locateSpecification";

/**
 * "Locate…" for a specification whose folder is not available: the repair flow, offered where the
 * reader names the missing folder. The catalog reloads after a repair, so the specification
 * returns to its project and its documents; a refusal (a different folder) is shown here.
 */
export function LocateSpecificationButton({ specification }: { specification: SpecificationRow }) {
  const { cache } = useWorkbenchData();
  const [locating, setLocating] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  useFocusAfterBusy(locating);

  const locate = async () => {
    setLocating(true);
    setFailure(null);
    try {
      if ((await locateSpecification(specification)) !== null) {
        cache.refresh(entityKeys.catalog);
      }
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    } finally {
      setLocating(false);
    }
  };

  return (
    <>
      <Button disabled={locating} onClick={() => void locate()}>
        Locate…
      </Button>
      {failure !== null && <InlineNotice>{failure}</InlineNotice>}
    </>
  );
}
