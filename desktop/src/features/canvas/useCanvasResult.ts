import { useCallback, useMemo, useState } from "react";

import type {
  CanvasComponents,
  CanvasLayout,
  CanvasProblem,
  CanvasResultScreen,
  DesignResult,
} from "../../generated/bindings";
import { useDesignResults } from "../design/useDesignResults";
import { type CanvasModel, canvasModel } from "./canvasModel";

/** Which side of a canvas result the canvas shows (REQ-238.2). */
export type ResultSide = "before" | "after";

/** How a screen of the shown side is outlined: changed by the result, or added by it (dashed). */
export type ResultMark = "changed" | "new";

/**
 * `model` with the screens whose file the result changes shown from its after side (`proposal`),
 * at their after revision; a screen whose file the result deletes becomes a "File not found"
 * stand-in.
 */
function afterSide(
  model: CanvasModel,
  proposal: string,
  specificationId: string,
  files: ReadonlyMap<string, CanvasResultScreen>,
): CanvasModel {
  const screens = model.screens.flatMap((screen) => {
    const changed = screen.specificationId === specificationId ? files.get(screen.file) : undefined;
    if (changed === undefined) return [screen];
    return changed.revision === null
      ? []
      : [{ ...screen, revision: changed.revision, dependenciesRevision: null, proposal }];
  });
  const deleted = model.screens.flatMap((screen) =>
    screen.specificationId === specificationId && files.get(screen.file)?.revision === null
      ? [{ id: screen.id, box: screen.box, title: "File not found", file: screen.file }]
      : [],
  );
  return { ...model, screens, standIns: [...model.standIns, ...deleted] };
}

/**
 * The agent's newest pending result on a canvas (SPEC-024 REQ-238, D63, design §18) and the side
 * the canvas shows: After (the default for each result) shows the canvas as the proposal leaves it,
 * its changed and added screens from the proposal's after side; Before shows the saved canvas. On
 * either side the screens the result changes are outlined "Changed", and on After those it adds are
 * outlined dashed "New". A canvas the result leaves unable to parse shows as the saved layout with
 * its problem (`afterProblem`). Read again as `useDesignResults` reads a design's results.
 */
export function useCanvasResult({
  specificationId,
  path,
  revision,
  components,
  model,
}: {
  specificationId: string;
  path: string;
  revision: string;
  /** The saved canvas's Components section, which either side shows. */
  components: CanvasComponents | null;
  /** The saved canvas as drawn; `null` while it is read. */
  model: CanvasModel | null;
}) {
  const reading = useDesignResults(specificationId, path, revision);
  const { results, cooking } = reading.results;
  const shown: DesignResult | null = results[0] ?? null;
  const proposal = shown?.summary.proposal_id ?? null;
  const [chosen, setChosen] = useState<{ proposal: string | null; side: ResultSide }>({
    proposal: null,
    side: "after",
  });
  const side: ResultSide = chosen.proposal === proposal ? chosen.side : "after";
  const setSide = useCallback(
    (next: ResultSide) => {
      setChosen({ proposal, side: next });
    },
    [proposal],
  );

  const onCanvas = shown?.canvas ?? null;
  const after = onCanvas?.after ?? null;
  const afterLayout: CanvasLayout | null =
    after !== null && "Arranged" in after ? (after.Arranged ?? null) : null;
  const afterProblem: CanvasProblem | null =
    after !== null && "Invalid" in after ? (after.Invalid ?? null) : null;
  const files = useMemo(
    () => new Map((onCanvas?.screens ?? []).map((screen) => [screen.file, screen])),
    [onCanvas],
  );
  const afterModel = useMemo(() => {
    if (proposal === null || onCanvas === null || model === null) return null;
    const base = afterLayout === null ? model : canvasModel(afterLayout, specificationId, components);
    return afterSide(base, proposal, specificationId, files);
  }, [proposal, onCanvas, model, afterLayout, specificationId, components, files]);
  const shownModel = side === "after" && afterModel !== null ? afterModel : model;

  const marks = useMemo(() => {
    const found = new Map<string, ResultMark>();
    if (shownModel === null) return found;
    for (const screen of shownModel.screens) {
      const changed = screen.specificationId === specificationId ? files.get(screen.file) : undefined;
      if (changed === undefined) continue;
      if (!changed.added) found.set(screen.id, "changed");
      else if (side === "after") found.set(screen.id, "new");
    }
    return found;
  }, [shownModel, files, side, specificationId]);

  return {
    /** The newest pending result on this canvas, which the bar decides. */
    shown,
    older: results.slice(1),
    side,
    setSide,
    /** The canvas as the chosen side shows it; the saved one without a result. */
    model: shownModel,
    marks,
    /**
     * Why the canvas the result leaves cannot be shown (it does not parse), or `null`: After then
     * shows the saved layout with the problem, and Keep reviews the change first.
     */
    afterProblem,
    /** The result changes the canvas file itself: arranging waits until it is decided. */
    changesCanvas: after !== null,
    /** A turn of the shown result's discussion runs (a follow-up revises it). */
    stillCooking:
      shown !== null && cooking.some((request) => request.conversation_id === shown.summary.conversation_id),
    /** A request sent from this canvas is being cooked and has no result yet. */
    cooking: shown === null && cooking.length > 0,
    failure: reading.failure,
    refresh: reading.refresh,
  };
}

export type CanvasResult = ReturnType<typeof useCanvasResult>;
