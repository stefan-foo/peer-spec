import { useCallback, useMemo, useState } from "react";

import { useSpecificationDocuments } from "../../app/useSpecificationDocuments";
import { useDiscussionActions } from "../discussions/DiscussionsContext";
import type { CanvasBarAdd } from "./CanvasBar";
import { type AddNear, freePlace, newScreenSize, newSectionSize, placeInSection } from "./canvasAdd";
import type { Box, Room, StageTransform } from "./canvasGeometry";
import type { CanvasModel } from "./canvasModel";
import type { CanvasArrange } from "./useCanvasArrange";

/** Why New screen… is off for someone who may not ask an agent here. */
const askUnavailable = "Not available for guests";

/**
 * Add on a canvas (SPEC-024 REQ-237, REQ-187.4, D65): New screen… opens a Design a screen request
 * from this canvas, naming the selected screen or section the new screen goes beside, so the
 * agent's proposal adds the file and its node; Section and Existing HTML file… are arrangement
 * edits (REQ-234) placed in free space, next to the selected screen or inside the selected
 * section; Existing HTML file… chooses among the specification's designs not on the canvas yet.
 * Nothing is added while the canvas cannot be arranged (with the reason) or, for a section or an
 * existing file, while the agent's result changes the canvas file.
 */
export function useCanvasAdd({
  specificationId,
  path,
  model,
  arrange,
  arrangeUnavailable,
  canAsk,
  transform,
  room,
  show,
}: {
  specificationId: string;
  path: string;
  /** The saved canvas as drawn; `null` while it is read. */
  model: CanvasModel | null;
  arrange: CanvasArrange;
  /** Why arranging is off (a guest, a pending result of the canvas file); `null` when it is on. */
  arrangeUnavailable: string | null;
  /** The person may ask an agent here (start a discussion). */
  canAsk: boolean;
  transform: StageTransform;
  room: Room | null;
  /** Brings a box of the canvas into view. */
  show: (box: Box) => void;
}) {
  const { designScreen } = useDiscussionActions();
  const documents = useSpecificationDocuments(specificationId);
  const [choosing, setChoosing] = useState(false);

  // The designs of the specification no node of the canvas shows yet.
  const designs = useMemo(() => {
    if (documents.kind !== "loaded" || model === null) return [];
    const shown = new Set([
      ...model.screens.flatMap((screen) => (screen.specificationId === specificationId ? [screen.file] : [])),
      ...model.standIns.flatMap((standIn) => (standIn.file === null ? [] : [standIn.file])),
    ]);
    return documents.entries
      .filter((entry) => entry.kind === "Design" && !shown.has(entry.relative_path))
      .map((entry) => entry.relative_path);
  }, [documents, model, specificationId]);

  /** The selected screen or section a new node goes by. */
  const nearSelection = (): { id: string; near: AddNear } | null => {
    const only = arrange.selectedNodes.size === 1 ? [...arrange.selectedNodes][0] : undefined;
    const box = only === undefined ? undefined : model?.boxes.get(only);
    if (only === undefined || box === undefined || model === null) return null;
    if (model.screenNodes.has(only)) return { id: only, near: { kind: "screen", box } };
    if (model.sections.some((section) => section.id === only))
      return { id: only, near: { kind: "section", box } };
    return null;
  };
  const view = (): Box | null =>
    room === null
      ? null
      : {
          x: -transform.x / transform.scale,
          y: -transform.y / transform.scale,
          width: room.width / transform.scale,
          height: room.height / transform.scale,
        };

  const newScreen = useCallback(() => {
    if (!canAsk) return;
    designScreen(specificationId, { canvas_path: path, beside: nearSelection()?.id ?? null });
    // `nearSelection` reads the selection at the moment of the choice.
  }, [canAsk, designScreen, specificationId, path, arrange.selectedNodes, model]); // eslint-disable-line react-hooks/exhaustive-deps

  const addSection = () => {
    if (model === null) return;
    const by = nearSelection()?.near ?? null;
    const size = newSectionSize(model);
    const place = freePlace(model, size, by?.kind === "screen" ? by : null, view(), true);
    const box = { ...place, ...size };
    const label = `Section ${String(model.sections.filter((section) => model.ownNodes.has(section.id)).length + 1)}`;
    arrange.write([{ AddSection: { label, ...box } }]);
    show(box);
  };

  const addExisting = (file: string) => {
    setChoosing(false);
    if (model === null) return;
    const size = newScreenSize(model);
    const near = nearSelection();
    if (near?.near?.kind === "section") {
      const { place, grown } = placeInSection(model, size, near.id, near.near.box);
      const box = { ...place, ...size };
      arrange.write([
        ...(grown === null ? [] : [{ ResizeNode: { id: near.id, ...grown } }]),
        { AddScreen: { file, state: null, ...box } },
      ]);
      show(box);
      return;
    }
    const place = freePlace(model, size, near?.near ?? null, view());
    const box = { ...place, ...size };
    arrange.write([{ AddScreen: { file, state: null, ...box } }]);
    show(box);
  };

  const editUnavailable = arrangeUnavailable ?? (arrange.busy ? "Saving the canvas…" : null);
  const bar: CanvasBarAdd = {
    newScreen: { unavailable: canAsk ? null : askUnavailable, onSelect: newScreen },
    section: { unavailable: editUnavailable, onSelect: addSection },
    existing: {
      unavailable:
        editUnavailable ??
        (documents.kind === "loaded" && designs.length === 0 ? "Every design is on this canvas" : null),
      onSelect: () => {
        setChoosing(true);
      },
    },
  };

  return {
    bar,
    newScreen,
    /** Why "Add a screen" is off, or `null`. */
    newScreenUnavailable: canAsk ? null : askUnavailable,
    choosing,
    designs,
    addExisting,
    cancelChoosing: () => {
      setChoosing(false);
    },
  };
}
