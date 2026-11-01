import { type RefObject, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import type {
  DesignBounds,
  DesignPick,
  DesignPlaceInput,
  DesignView,
  PlaceBounds,
} from "../../generated/bindings";
import { postToDesignFrame } from "../../ipc/design";
import type { BarTool } from "../design/DesignBar";
import { type PictureSending, pictureClip, withControlsHidden } from "../design/designPictures";
import {
  type DrawnBox,
  areaRegion,
  drawnBox,
  elementOf,
  elementOffset,
  maximumPlaces,
  regionBox,
} from "../design/designSelection";
import { type MarkPosition, type PlaceMark, type PlaceReports, reportsOf } from "../design/PlaceOverlay";
import { useDesignDraft } from "../design/useDesignDraft";
import { useDesignSelection } from "../design/useDesignSelection";
import { type StageTransform, onScreen } from "./canvasGeometry";
import type { CanvasModel, DesignScreen } from "./canvasModel";
import { areaParts, canvasQuote, placeScreenOf } from "./screenPlaces";
import type { LiveFrames } from "./useScreenMessages";

/** Most pictures one request carries (REQ-183.1). */
const maximumPictures = 8;

/** Where a place with `input` is drawn on `screen`: its element, its region at the node's size, or the whole screen. */
function positionOn(input: Pick<DesignPlaceInput, "target">, screen: DesignScreen): MarkPosition | null {
  if (input.target === "Screen")
    return { area: { x: 0, y: 0, width: screen.box.width, height: screen.box.height } };
  const region = areaRegion(input);
  if (region !== null) {
    const area = regionBox(region, {
      width: Math.round(screen.box.width),
      height: Math.round(screen.box.height),
    });
    return area === null ? null : { area };
  }
  const offset = elementOffset(input);
  return offset === null ? null : { offset };
}

/**
 * Selection, places and requests across the screens of a canvas (SPEC-024 REQ-232.5, REQ-179,
 * REQ-183, REQ-236.1): the canvas bar's Select and Area tools, the canvas's design draft (one per
 * canvas; its places name their screens and nodes) and the selection dialog's selection. With
 * Select, the live screens of the canvas's own specification hold the frame's Select tool, so a
 * click picks an element there and Shift-click adds one on any screen; a click on a screen's label
 * selects the whole screen (SCN-490). With Area, a drag over the stage selects one region per
 * screen it covers. The places are drawn over each screen (`marks`) from the boxes its frame
 * measures; a request's pictures are one per screen (at most 8), each the screen's live frame as
 * the window shows it, and its views are those frames' views. Labels keep arranging: only a
 * click on one, with Select on, also selects the screen as a whole.
 */
export function useCanvasSelection({
  specificationId,
  path,
  model,
  screens,
  frames,
  live,
  scripts,
  canComment,
  transform,
  stage,
  body,
  onOpenScreen,
}: {
  specificationId: string;
  /** The canvas, whose draft holds the places. */
  path: string;
  model: CanvasModel | null;
  /** The design screens as shown (the open screen with its chosen state and size). */
  screens: readonly DesignScreen[];
  frames: RefObject<LiveFrames>;
  live: ReadonlySet<string>;
  /** The project is trusted: the screens' frames run their scripts and the picking probe. */
  scripts: boolean;
  canComment: boolean;
  transform: StageTransform;
  stage: RefObject<HTMLDivElement | null>;
  /** The element holding the stage and the dialog, whose floating controls a picture hides. */
  body: RefObject<HTMLDivElement | null>;
  /** A double click on the selected element opens its screen (REQ-232.4). */
  onOpenScreen: (node: string) => void;
}) {
  const [tool, setTool] = useState<BarTool | null>(null);
  const activeTool = canComment ? tool : null;
  const toggleTool = useCallback((chosen: BarTool) => {
    setTool((current) => (current === chosen ? null : chosen));
  }, []);

  // Places are made on the screens of the canvas's own specification (one per request, D52).
  const ownScreens = useMemo(
    () => screens.filter((screen) => screen.specificationId === specificationId),
    [screens, specificationId],
  );
  const screenById = useMemo(() => new Map(ownScreens.map((screen) => [screen.id, screen])), [ownScreens]);
  const selecting = useMemo(
    () =>
      new Set(
        activeTool === "select" && scripts
          ? ownScreens.flatMap((screen) => (live.has(screen.id) ? [screen.id] : []))
          : [],
      ),
    [activeTool, scripts, ownScreens, live],
  );

  const revisions = useMemo(
    () => new Map(ownScreens.map((screen) => [screen.file, screen.revision])),
    [ownScreens],
  );
  const scope = useMemo(
    () => [path, ...ownScreens.map((screen) => `${screen.id}:${screen.revision}`)].join("\u0000"),
    [path, ownScreens],
  );
  const firstScreen = ownScreens[0];
  const viewport = useMemo(
    () =>
      firstScreen === undefined
        ? { width: 393, height: 852, name: null }
        : placeScreenOf(firstScreen).viewport,
    [firstScreen],
  );
  const controls = useDesignDraft(specificationId, path, "", viewport, revisions);

  const focusStage = useCallback(() => {
    stage.current?.focus({ preventScroll: true });
  }, [stage]);
  const openSelected = useRef<() => void>(() => undefined);
  const onDoubleClick = useCallback(() => {
    openSelected.current();
  }, []);
  const selection = useDesignSelection({
    specificationId,
    scope,
    screen: null,
    controls,
    onPicked: focusStage,
    onDoubleClick,
  });
  const open = selection.selection;
  useLayoutEffect(() => {
    openSelected.current = () => {
      const node = selection.selection?.place.input.screen_node ?? null;
      if (node !== null) onOpenScreen(node);
    };
  });
  // The tools off, the dialog closes.
  const cancelSelection = selection.cancel;
  useEffect(() => {
    if (activeTool === null) cancelSelection();
  }, [activeTool, cancelSelection]);

  const [hover, setHover] = useState<{ screen: string; box: DrawnBox } | null>(null);
  const [reports, setReports] = useState<ReadonlyMap<string, PlaceReports>>(new Map());
  const kept = useMemo(() => controls.draft?.places ?? [], [controls.draft]);

  // The elements each live screen measures for the marks: the selection and the kept places.
  const offsets = useMemo(() => {
    const found = new Map<string, number[]>();
    const add = (node: string | null, offset: number | null, revision: string) => {
      const screen = node === null ? undefined : screenById.get(node);
      if (screen === undefined || offset === null || screen.revision !== revision) return;
      const list = found.get(screen.id) ?? [];
      if (list.length < maximumPlaces && !list.includes(offset)) list.push(offset);
      found.set(screen.id, list);
    };
    if (open !== null) {
      const element = elementOf(open.place);
      add(open.place.input.screen_node, element?.offset ?? null, open.place.input.source_revision);
    }
    for (const place of kept) add(place.screen_node, elementOffset(place), place.source_revision);
    return found;
  }, [open, kept, screenById]);
  const offsetsKey = JSON.stringify([...offsets]);

  const offsetsNow = useRef(offsets);
  useLayoutEffect(() => {
    offsetsNow.current = offsets;
  });
  /** Sends screen `id` the places to measure, as they are now (a screen that just became ready). */
  const syncScreen = (id: string) => {
    const target = frames.current.get(id)?.frame.contentWindow;
    if (target === null || target === undefined) return;
    postToDesignFrame(target, { name: "setPlaces", payload: { offsets: offsetsNow.current.get(id) ?? [] } });
  };
  useEffect(() => {
    for (const [id, { frame }] of frames.current) {
      const target = frame.contentWindow;
      if (target !== null)
        postToDesignFrame(target, {
          name: "setPlaces",
          payload: { offsets: offsetsNow.current.get(id) ?? [] },
        });
    }
    // `offsetsKey` names the offsets by value.
  }, [offsetsKey, live, frames]);

  /** The marks of each screen: the selection (an area's other parts too) and the kept places, numbered. */
  const marks = useMemo(() => {
    const found = new Map<string, PlaceMark[]>();
    const push = (node: string | null, mark: PlaceMark) => {
      if (node === null || !screenById.has(node)) return;
      found.set(node, [...(found.get(node) ?? []), mark]);
    };
    const keptCount = kept.length;
    if (open !== null) {
      const parts = [...open.companions, open.place.input];
      const numbered = keptCount + parts.length > 1;
      parts.forEach((input, index) => {
        const screen = input.screen_node === null ? undefined : screenById.get(input.screen_node);
        const at = screen === undefined ? null : positionOn(input, screen);
        if (at === null) return;
        push(input.screen_node, {
          key: `selection-${String(index)}`,
          at,
          kind: "selection",
          ...(numbered ? { number: keptCount + index + 1 } : {}),
          label: "area" in at ? "Selected area" : "Selected element",
        });
      });
    }
    for (const place of kept) {
      const screen = place.screen_node === null ? undefined : screenById.get(place.screen_node);
      if (screen === undefined || place.not_found || place.source_revision !== screen.revision) continue;
      const at = positionOn(place, screen);
      if (at === null) continue;
      push(place.screen_node, {
        key: `kept-${String(place.number)}`,
        at,
        kind: "kept",
        number: place.number,
        label: `Place ${String(place.number)}`,
      });
    }
    return found;
  }, [open, kept, screenById]);

  const selectionNow = useRef(open);
  const transformNow = useRef(transform);
  useLayoutEffect(() => {
    selectionNow.current = open;
    transformNow.current = transform;
  });
  /** The places of the request as it would be sent now: the kept ones, an area's other parts and the selection. */
  const requestPlaces = useCallback((): DesignPlaceInput[] => {
    const now = selectionNow.current;
    const keptNow = controls.read()?.places ?? [];
    return now === null ? keptNow : [...keptNow, ...now.companions, now.place.input];
  }, [controls]);

  /** One picture per screen of the request's places (REQ-183.1): its live frame as the window shows it. */
  const pictures = useCallback<PictureSending>(
    (send) => {
      const holder = body.current;
      const stageNode = stage.current;
      if (holder === null || stageNode === null) return send([]);
      const screensOf = new Map<string, string | null>();
      for (const place of requestPlaces()) {
        if (!screensOf.has(place.screen_path)) screensOf.set(place.screen_path, place.screen_node);
      }
      const clips = [...screensOf].slice(0, maximumPictures).map(([screenPath, node]) => {
        const frame = node === null ? undefined : frames.current.get(node)?.frame;
        // A screen that does not run live has no frame: an empty clip says it was not visible.
        return pictureClip(
          screenPath,
          frame?.getBoundingClientRect() ?? new DOMRect(),
          stageNode.getBoundingClientRect(),
          0,
          transformNow.current.scale,
        );
      });
      return withControlsHidden(holder, () => send(clips));
    },
    [body, stage, frames, requestPlaces],
  );

  /** The views of the live screens of the request's places, whose blocked requests and loaded files go with it. */
  const viewIds = useCallback((): string[] => {
    const found = new Set<string>();
    for (const place of requestPlaces()) {
      const view =
        place.screen_node === null ? undefined : frames.current.get(place.screen_node)?.view.view_id;
      if (view !== undefined) found.add(view);
    }
    return [...found].slice(0, maximumPlaces);
  }, [frames, requestPlaces]);

  const nameOf = useCallback(
    (node: string | null) => (node === null ? "" : (model?.labels.get(node)?.name ?? node)),
    [model],
  );
  const quote = useMemo(
    () => (open === null ? null : canvasQuote([...kept, ...open.companions, open.place.input], nameOf)),
    [open, kept, nameOf],
  );

  /** Where the dialog's selection is on the stage: its element, area or screen. */
  const anchor = useMemo(() => {
    if (open === null) return null;
    const node = open.place.input.screen_node;
    const screen = node === null ? undefined : screenById.get(node);
    if (screen === undefined) return null;
    const element = elementOf(open.place);
    const box: DrawnBox | null =
      element !== null
        ? (drawnBox(reports.get(screen.id)?.get(element.offset)?.bounds ?? null) ??
          drawnBox(element.input.details.bounds))
        : open.place.kind === "area"
          ? open.place.box
          : { x: 0, y: 0, width: screen.box.width, height: screen.box.height };
    if (box === null) return null;
    const shown = onScreen(screen.box, transform);
    const left = shown.x + box.x * transform.scale;
    const top = shown.y + box.y * transform.scale;
    return {
      left,
      top,
      right: left + box.width * transform.scale,
      bottom: top + box.height * transform.scale,
    };
  }, [open, screenById, reports, transform]);

  // The frames' messages, for the screens holding Select (the caller routes them here).
  const hovered = useCallback((id: string, bounds: DesignBounds | null) => {
    const box = drawnBox(bounds);
    setHover(box === null ? null : { screen: id, box });
  }, []);
  const picked = useCallback(
    (id: string, view: DesignView, pick: DesignPick) => {
      const screen = screenById.get(id);
      if (screen === undefined) return;
      selection.pick(pick, false, { ...placeScreenOf(screen), revision: view.revision });
    },
    [screenById, selection],
  );
  const boxes = useCallback((id: string, places: PlaceBounds[]) => {
    setReports((current) => new Map(current).set(id, reportsOf(places)));
  }, []);

  /** An area drawn over the stage with Area, in the area layer's pixels at the stage's scale. */
  const areaDrawn = useCallback(
    (box: DrawnBox, shift: boolean) => {
      const { scale, x, y } = transformNow.current;
      const parts = areaParts(
        { x: box.x - x / scale, y: box.y - y / scale, width: box.width, height: box.height },
        ownScreens,
      );
      const last = parts.at(-1);
      if (last === undefined) selection.clear(shift);
      else selection.selectArea(last.box, shift, parts);
    },
    [ownScreens, selection],
  );

  /** A click on a screen's label with Select on: the whole screen (SCN-490). */
  const screenChosen = useCallback(
    (node: string, shift: boolean) => {
      const screen = screenById.get(node);
      if (activeTool === "select" && screen !== undefined)
        selection.selectScreen(placeScreenOf(screen), shift);
    },
    [activeTool, screenById, selection],
  );

  /**
   * The screen menu's Variations…: Select on and screen `node` selected as a whole, so the selection
   * dialog opens on it with Variations (a whole screen is the one place a canvas varies, REQ-230).
   */
  const selectWholeScreen = useCallback(
    (node: string) => {
      const screen = screenById.get(node);
      if (!canComment || screen === undefined) return;
      setTool("select");
      selection.selectScreen(placeScreenOf(screen), false);
    },
    [canComment, screenById, selection],
  );

  const notShown = kept.filter((place) => {
    const offset = elementOffset(place);
    return (
      place.screen_node !== null &&
      offset !== null &&
      reports.get(place.screen_node)?.get(offset)?.visible === false
    );
  }).length;

  return {
    activeTool,
    toggleTool,
    setTool,
    controls,
    selection,
    /** The live screens holding the frame's Select for places. */
    selecting,
    syncScreen,
    hover: activeTool === "select" && hover !== null && selecting.has(hover.screen) ? hover : null,
    reports,
    marks,
    quote,
    screenLabel: open === null ? "" : nameOf(open.place.input.screen_node),
    anchor,
    pictures,
    viewIds,
    notShown,
    trayShown: canComment && kept.length > 0,
    hovered,
    picked,
    boxes,
    areaDrawn,
    screenChosen,
    selectWholeScreen,
  };
}

export type CanvasSelection = ReturnType<typeof useCanvasSelection>;
