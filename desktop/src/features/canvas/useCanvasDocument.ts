import { useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useEntityRevision } from "../../app/useEntityRevision";
import type { CanvasDocument } from "../../generated/bindings";
import { openCanvas } from "../../ipc/canvas";
import { describeFailure } from "../../ipc/host";

/** The canvas as last read, or why it could not be read. */
export type CanvasReading =
  { kind: "loading" } | { kind: "loaded"; canvas: CanvasDocument } | { kind: "failed"; message: string };

/** The design system's specification a canvas shows in its Components section, if any. */
export function shownDesignSystem(canvas: CanvasDocument | null): string | null {
  const components = canvas?.components ?? null;
  return components !== null && typeof components === "object" && "Shown" in components
    ? components.Shown.design_system.specification_id
    : null;
}

/**
 * The canvas `path` of a specification as the core resolves it (`open_canvas`), read again when the
 * canvas's revision changes, any document of the specification changes (a screen's design was
 * written, so its revision and its live view change), the catalog changes (the project chose or
 * dropped its design system, REQ-235) or a document of the shown design system changes (its
 * tokens, components or gallery). The last canvas stays shown while it is read again. Reads only.
 */
export function useCanvasDocument(specificationId: string, path: string, revision: string): CanvasReading {
  const [reading, setReading] = useState<{ key: string; reading: CanvasReading } | null>(null);
  const key = `${specificationId}\u0000${path}`;
  const current = reading?.key === key ? reading.reading : null;
  const designSystem = shownDesignSystem(current?.kind === "loaded" ? current.canvas : null);
  const documents = useEntityRevision(
    entityKeys.documents(specificationId),
    entityKeys.catalog,
    ...(designSystem === null || designSystem === specificationId
      ? []
      : [entityKeys.documents(designSystem)]),
  );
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
  return current ?? { kind: "loading" };
}
