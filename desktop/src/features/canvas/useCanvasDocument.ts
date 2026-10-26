import { useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useEntityRevision } from "../../app/useEntityRevision";
import type { CanvasDocument } from "../../generated/bindings";
import { openCanvas } from "../../ipc/canvas";
import { describeFailure } from "../../ipc/host";

/** The canvas as last read, or why it could not be read. */
export type CanvasReading =
  | { kind: "loading" }
  | { kind: "loaded"; canvas: CanvasDocument }
  | { kind: "failed"; message: string };

/**
 * The canvas `path` of a specification as the core resolves it (`open_canvas`), read again when the
 * canvas's revision changes or any document of the specification changes (a screen's design was
 * written, so its revision and its live view change). The last canvas stays shown while it is read
 * again. Reads only.
 */
export function useCanvasDocument(specificationId: string, path: string, revision: string): CanvasReading {
  const documents = useEntityRevision(entityKeys.documents(specificationId));
  const [reading, setReading] = useState<{ key: string; reading: CanvasReading } | null>(null);
  const key = `${specificationId}\u0000${path}`;
  useEffect(() => {
    let active = true;
    openCanvas(specificationId, path).then(
      (canvas) => {
        if (active) setReading({ key, reading: { kind: "loaded", canvas } });
      },
      (error: unknown) => {
        if (active) setReading({ key, reading: { kind: "failed", message: describeFailure(error) } });
      },
    );
    return () => {
      active = false;
    };
  }, [specificationId, path, key, revision, documents]);
  return reading?.key === key ? reading.reading : { kind: "loading" };
}
