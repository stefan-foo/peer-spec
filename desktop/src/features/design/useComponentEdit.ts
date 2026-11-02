import { type RefObject, useCallback, useMemo, useState } from "react";

import type { DesignComponent } from "../../generated/bindings";
import { postToDesignFrame } from "../../ipc/design";
import { galleryFile } from "../canvas/componentsSection";
import { useDesignMode } from "./DesignMode";
import type { ComponentRequest, DialogDesignSystem } from "./SelectionDialog";
import { useDesignSystem } from "./useDesignSystem";

/**
 * The design system's part of a design's selection dialog (SPEC-024 REQ-235.3, D52): the project's
 * design system for Component in the selection menu, Edit of a component of another specification (which
 * opens the design system's gallery in design mode), and, on the gallery, selecting the component
 * once its frame is ready and sending that selection as Edit component. Without a design system
 * with components nothing is offered (D67).
 */
export function useComponentEdit({
  projectId,
  specificationId,
  path,
  frame,
  selectedOffset,
  onOpenDocument,
}: {
  projectId: string | null;
  specificationId: string;
  path: string;
  frame: RefObject<HTMLIFrameElement | null>;
  /** The selected element's place, or `null`. */
  selectedOffset: number | null;
  onOpenDocument: (specificationId: string, path: string) => void;
}): {
  designSystem: DialogDesignSystem | null;
  componentRequest: ComponentRequest | null;
  /** The design's frame is ready: selects the component Edit component waits to select here. */
  frameReady: () => void;
} {
  const system = useDesignSystem(projectId);
  const { editComponent, componentEdit, takeComponentEdit } = useDesignMode();
  // The gallery element Edit component selected here, which Send sends as Edit component.
  const [editing, setEditing] = useState<{ key: string; offset: number; tag: string } | null>(null);
  const key = `${specificationId}\u0000${path}`;

  const designSystem = useMemo<DialogDesignSystem | null>(
    () =>
      system === null || system.components.length === 0
        ? null
        : {
            system,
            onEdit: (component: DesignComponent) => {
              if (component.gallery_offset === null) return;
              editComponent({
                specificationId: system.specification_id,
                path: galleryFile,
                offset: component.gallery_offset,
                tag: component.tag,
              });
              onOpenDocument(system.specification_id, galleryFile);
            },
          },
    [system, editComponent, onOpenDocument],
  );

  const frameReady = useCallback(() => {
    if (componentEdit === null) return;
    const target = frame.current?.contentWindow;
    if (target === null || target === undefined) return;
    takeComponentEdit();
    setEditing({ key, offset: componentEdit.offset, tag: componentEdit.tag });
    // The probe answers with a pick of the element, which opens the dialog like a click.
    postToDesignFrame(target, { name: "select", payload: { offset: componentEdit.offset } });
  }, [componentEdit, frame, takeComponentEdit, key]);

  const componentRequest =
    editing !== null && editing.key === key && editing.offset === selectedOffset
      ? { action: "ComponentEdit" as const, component: editing.tag }
      : null;
  return { designSystem, componentRequest, frameReady };
}
