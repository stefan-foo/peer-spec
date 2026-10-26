import {
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { Button, InlineNotice, LoadingStatus, MenuPopup } from "../../components";
import type {
  CanvasProblem,
  CanvasStep,
  DesignBounds,
  DesignView,
  SpecificationRow,
} from "../../generated/bindings";
import { postToDesignFrame } from "../../ipc/design";
import { useDesignMode } from "../design/DesignMode";
import { TweaksPopover } from "../design/TweaksPopover";
import { useProjectTrust } from "../design/useProjectTrust";
import { useReaderControls } from "../reader/ReaderControls";
import { CanvasBar } from "./CanvasBar";
import { type Box, boundsOf, liveScreens } from "./canvasGeometry";
import {
  type CanvasModel,
  type CanvasSection,
  canvasModel,
  liveCandidates,
  stepSelectors,
} from "./canvasModel";
import { CanvasOverlay, type StepStarts } from "./CanvasOverlay";
import { playStart } from "./canvasPlay";
import { galleryFile } from "./componentsSection";
import { PlayOverlay } from "./PlayOverlay";
import { ScreenFrame } from "./ScreenFrame";
import { TokensFrame } from "./TokensFrame";
import { useCanvasDocument } from "./useCanvasDocument";
import { useCanvasPictures } from "./useCanvasPictures";
import { useCanvasTweaks } from "./useCanvasTweaks";
import { useCanvasView } from "./useCanvasView";
import { type LiveFrames, useScreenMessages } from "./useScreenMessages";

import "../design/design.css";
import "./canvas.css";

/** A screen without scripts sends no `Ready`: it counts as rendered this long after its `load`, in milliseconds. */
const renderedAfterLoad = 300;

/** The canvases (by specification, path and revision) this window already switched to Source for being invalid. */
const switchedToSource = new Set<string>();

/** "‹message› (line L, column C)": a canvas problem with its position when it has one (REQ-231.4). */
export function canvasProblemText(problem: CanvasProblem): string {
  if (problem.line === null) return problem.message;
  return problem.column === null
    ? `${problem.message} (line ${String(problem.line)})`
    : `${problem.message} (line ${String(problem.line)}, column ${String(problem.column)})`;
}

/**
 * A canvas in Read (SPEC-024 REQ-232.1–.3, design §20): view only. Sections and screens sit at
 * their positions in a stage moved and scaled by the canvas view (`useCanvasView`); screens near the
 * view at a readable size run live in their own registered views (at most 12), the others show the
 * picture of their last render (`useCanvasPictures`), and `CanvasOverlay` draws the labels and steps
 * at constant size. Each live screen gets the selectors of the steps leaving it and reports where
 * their start elements are. A canvas that does not parse shows its problem with Open as source,
 * and the first time a revision is found invalid the reader switches to Source (REQ-231.4).
 * Play (REQ-233) covers the canvas with one screen at a time; while it shows, no screen of the
 * canvas runs live. When the screens link the project's design system, its Components section
 * follows the canvas's own nodes (REQ-235.2) and Tweaks edits its tokens (REQ-180.5), the only
 * write; otherwise nothing is written but the picture cache.
 */
export function CanvasSurface({
  specification,
  path,
  revision,
  onShowSource,
  onOpenDocument,
}: {
  specification: SpecificationRow;
  path: string;
  /** The canvas's saved revision; a new one reads the canvas again. */
  revision: string;
  onShowSource: () => void;
  /** Opens a document, here the design system's gallery for Edit component. */
  onOpenDocument: (specificationId: string, path: string) => void;
}) {
  const specificationId = specification.id;
  const reading = useCanvasDocument(specificationId, path, revision);
  const canvas = reading.kind === "loaded" ? reading.canvas : null;
  const layout = canvas !== null && "Arranged" in canvas.content ? (canvas.content.Arranged ?? null) : null;
  const problem = canvas !== null && "Invalid" in canvas.content ? (canvas.content.Invalid ?? null) : null;
  const components = canvas?.components ?? null;
  const model = useMemo(
    () => (layout === null ? null : canvasModel(layout, specificationId, components)),
    [layout, specificationId, components],
  );

  // An invalid canvas opens in Source, once per revision: coming back to Read shows the problem.
  const invalidKey =
    problem === null || canvas === null ? null : `${specificationId}\u0000${path}\u0000${canvas.revision}`;
  useEffect(() => {
    if (invalidKey === null || switchedToSource.has(invalidKey)) return;
    switchedToSource.add(invalidKey);
    onShowSource();
  }, [invalidKey, onShowSource]);

  if (reading.kind === "failed") {
    return (
      <div className="canvas-surface">
        <InlineNotice title="Couldn’t open the canvas">{reading.message}</InlineNotice>
      </div>
    );
  }
  if (problem !== null) {
    return (
      <div className="canvas-surface">
        <div className="canvas-problem" role="status">
          <p className="canvas-problem-title">This canvas can’t be shown</p>
          <p className="canvas-problem-detail">{canvasProblemText(problem)}</p>
          <Button size="small" onClick={onShowSource}>
            Open as source
          </Button>
        </div>
      </div>
    );
  }
  return (
    <CanvasView
      specification={specification}
      path={path}
      model={model}
      problems={layout?.problems ?? noProblems}
      onOpenDocument={onOpenDocument}
    />
  );
}

/** Whether canvas point `point` lies in `box`. */
function inside(point: { x: number; y: number }, box: Box): boolean {
  return (
    point.x >= box.x && point.x <= box.x + box.width && point.y >= box.y && point.y <= box.y + box.height
  );
}

/**
 * The canvas drawn: the canvas bar, the stage with the sections, screens and stand-ins, and the
 * overlay. Mounted only while the canvas can be shown (`model` is `null` while it is read), so its
 * stage and the listeners on it start afresh when an invalid canvas becomes valid.
 */
function CanvasView({
  specification,
  path,
  model,
  problems,
  onOpenDocument,
}: {
  specification: SpecificationRow;
  path: string;
  model: CanvasModel | null;
  problems: string[];
  onOpenDocument: (specificationId: string, path: string) => void;
}) {
  const specificationId = specification.id;
  const { known, trust } = useProjectTrust(specification.project_id);
  const content = useMemo(() => (model === null ? null : boundsOf([...model.boxes.values()])), [model]);
  const stage = useRef<HTMLDivElement>(null);
  const view = useCanvasView(stage, content, `${specificationId}\u0000${path}`);
  const { room, transform, settled, zoomStep, zoomTo, fit, show } = view;

  // Ctrl+, Ctrl− and Ctrl+0 (and the View menu) zoom the canvas while it is shown.
  const { setZoomOverride } = useReaderControls();
  useEffect(() => {
    setZoomOverride((request) => {
      if (request === "in") zoomStep(1);
      else if (request === "out") zoomStep(-1);
      else zoomTo(1);
    });
    return () => {
      setZoomOverride(null);
    };
  }, [setZoomOverride, zoomStep, zoomTo]);

  // Play: the screen it started on while it shows. The canvas keeps its transform underneath.
  const [playing, setPlaying] = useState<string | null>(null);
  const firstScreen = model === null ? null : playStart(model);
  const playUnavailable =
    model === null || !known
      ? "Loading canvas…"
      : trust !== "Trusted"
        ? "Scripts are off until you trust this project"
        : firstScreen === null
          ? "This canvas has no screens to play"
          : null;
  const play = useCallback(
    (from: string | null) => {
      if (playUnavailable === null && from !== null) setPlaying(from);
    },
    [playUnavailable],
  );
  // The context menu of a screen (Play from here) or of a component's frame (Edit component).
  const [screenMenu, setScreenMenu] = useState<{
    id: string;
    x: number;
    y: number;
    component: string | null;
  } | null>(null);
  const screenMenuAnchor = useRef<HTMLSpanElement>(null);

  const candidates = useMemo(() => (model === null ? noScreens : liveCandidates(model)), [model]);
  const live = useMemo(
    () =>
      model === null || room === null || settled === null || playing !== null
        ? new Set<string>()
        : liveScreens(candidates, settled, room),
    [model, candidates, room, settled, playing],
  );
  const designSystem = model?.components?.designSystem ?? null;
  // A change of the design system's files changes how every screen linking them looks: they run again.
  const systemRevision =
    designSystem === null
      ? ""
      : `${designSystem.tokens_revision ?? ""}:${designSystem.components_revision ?? ""}`;

  // The live screens' frames and views, which the messages and the pictures read.
  const frames = useRef<LiveFrames>(new Map());
  const onFrame = useCallback((id: string, frame: HTMLIFrameElement | null, shown: DesignView | null) => {
    if (frame === null || shown === null) frames.current.delete(id);
    else frames.current.set(id, { frame, view: shown });
  }, []);
  const scripts = trust === "Trusted";
  const tweaks = useCanvasTweaks({ designSystem, frames, scripts: trust === "Trusted" });
  const tweaksAnchor = useRef<HTMLSpanElement>(null);
  const { editComponent } = useDesignMode();
  const pictures = useCanvasPictures({
    screens: candidates,
    scripts,
    known,
    stage,
    frames,
    settled,
    dragging: view.dragging,
  });
  const { markRendered } = pictures;

  // Where each screen's step start elements are, by the revision the screen reported them for; a
  // screen that stops running live keeps its last report.
  const [reports, setReports] = useState<
    ReadonlyMap<string, { revision: string; steps: ReadonlyMap<string, DesignBounds | null> }>
  >(new Map());
  const steps = model?.steps ?? noSteps;
  const messages = useScreenMessages(frames, {
    ready: (id, shown, fontsReady) => {
      const frame = frames.current.get(id)?.frame.contentWindow;
      if (frame !== null && frame !== undefined) {
        postToDesignFrame(frame, { name: "setSteps", payload: { steps: stepSelectors(steps, id) } });
      }
      if (fontsReady) markRendered(id, shown.view_id);
    },
    stepBoxes: (id, shown, message) => {
      setReports((current) =>
        new Map(current).set(id, {
          revision: shown.revision,
          steps: new Map(message.steps.map(({ step, bounds }) => [step, bounds])),
        }),
      );
    },
  });
  const onLoaded = useCallback(
    (id: string) => {
      const shown = frames.current.get(id)?.view;
      if (shown === undefined || shown.scripts) return;
      window.setTimeout(() => {
        if (frames.current.get(id)?.view.view_id === shown.view_id) markRendered(id, shown.view_id);
      }, renderedAfterLoad);
    },
    [markRendered],
  );
  const starts = useMemo<StepStarts>(() => {
    const merged = new Map<string, DesignBounds | null>();
    for (const screen of model?.screens ?? []) {
      const report = reports.get(screen.id);
      if (report?.revision !== screen.revision) continue;
      for (const [step, bounds] of report.steps) merged.set(step, bounds);
    }
    return merged;
  }, [model, reports]);

  const showSection = useCallback(
    (section: CanvasSection) => {
      show(section.box);
    },
    [show],
  );
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.defaultPrevented || event.nativeEvent.isComposing) return;
    if (
      (event.key === "p" || event.key === "P") &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      !event.shiftKey
    ) {
      event.preventDefault();
      play(firstScreen);
      return;
    }
    if (view.onKeyDown(event)) event.preventDefault();
  };
  const onContextMenu = (event: MouseEvent<HTMLDivElement>) => {
    // The browser's own context menu has nothing for the canvas.
    event.preventDefault();
    const element = stage.current;
    if (model === null || element === null) return;
    const rect = element.getBoundingClientRect();
    const x = event.clientX - rect.left;
    const y = event.clientY - rect.top;
    const point = { x: (x - transform.x) / transform.scale, y: (y - transform.y) / transform.scale };
    // The topmost screen under the pointer: the last one drawn.
    const hit = [...model.screens].reverse().find(({ box }) => inside(point, box));
    if (hit !== undefined) {
      setScreenMenu({ id: hit.id, x, y, component: null });
      return;
    }
    const frame = model.components?.screens.find(({ box }) => inside(point, box));
    const component = frame === undefined ? undefined : model.components?.componentOf.get(frame.id);
    setScreenMenu(frame === undefined || component === undefined ? null : { id: frame.id, x, y, component });
  };
  /** Edit component from its frame (REQ-235.3): the gallery opens in design mode with it selected. */
  const editFromFrame = (tag: string) => {
    const component = designSystem?.components.find((candidate) => candidate.tag === tag) ?? null;
    if (designSystem === null || component === null || component.gallery_offset === null) return;
    editComponent({
      specificationId: designSystem.specification_id,
      path: galleryFile,
      offset: component.gallery_offset,
      tag,
    });
    onOpenDocument(designSystem.specification_id, galleryFile);
  };

  const scale = transform.scale;
  return (
    <div className="canvas-surface">
      <CanvasBar
        sections={model?.sections ?? noSections}
        scale={scale}
        onShowSection={showSection}
        onZoomStep={zoomStep}
        onZoomTo={zoomTo}
        onFit={fit}
        playUnavailable={playUnavailable}
        onPlay={() => {
          play(firstScreen);
        }}
        tweaks={designSystem === null ? null : tweaks}
        tweaksAnchor={tweaksAnchor}
      />
      {tweaks.failure !== null && (
        <InlineNotice title="Couldn’t change the design system" onDismiss={tweaks.dismissFailure}>
          {tweaks.failure}
        </InlineNotice>
      )}
      {known && trust === "Untrusted" && (
        <div className="design-note" role="status">
          <span>Scripts are off until you trust this project</span>
        </div>
      )}
      {problems.length > 0 && (
        <InlineNotice severity="warning" title="Parts of the canvas can’t be followed">
          {problems.join(" ")}
        </InlineNotice>
      )}
      {messages.failure !== null && (
        <InlineNotice title="Couldn’t read a screen" onDismiss={messages.dismissFailure}>
          {messages.failure}
        </InlineNotice>
      )}
      <div
        ref={stage}
        className="canvas-stage"
        tabIndex={0}
        aria-label="Canvas"
        data-dragging={view.dragging || undefined}
        data-space={view.spaceHeld || undefined}
        style={
          {
            "--canvas-scale": String(scale),
            "--canvas-x": `${String(transform.x)}px`,
            "--canvas-y": `${String(transform.y)}px`,
          } as CSSProperties
        }
        onKeyDown={onKeyDown}
        onKeyUp={view.onKeyUp}
        onBlur={view.onBlur}
        onContextMenu={onContextMenu}
        {...view.stageHandlers}
      >
        {model === null && <LoadingStatus>Loading canvas…</LoadingStatus>}
        {model !== null && model.boxes.size === 0 && (
          <p className="empty-state canvas-empty">This canvas is empty</p>
        )}
        {model !== null && (
          <div
            className="canvas-world"
            style={{
              transform: `translate(${String(transform.x)}px, ${String(transform.y)}px) scale(${String(scale)})`,
            }}
          >
            {model.sections.map((section) => (
              <div
                key={section.id}
                className="canvas-section"
                data-color={section.color ?? undefined}
                style={{
                  left: section.box.x,
                  top: section.box.y,
                  width: section.box.width,
                  height: section.box.height,
                  ...(section.color?.startsWith("#") === true
                    ? { "--canvas-section-color": section.color }
                    : {}),
                }}
              />
            ))}
            {model.standIns.map((standIn) => (
              <div
                key={standIn.id}
                className="canvas-stand-in"
                data-node-id={standIn.id}
                data-placeholder={standIn.file === null || undefined}
                style={{
                  left: standIn.box.x,
                  top: standIn.box.y,
                  width: standIn.box.width,
                  height: standIn.box.height,
                }}
              />
            ))}
            {model.components?.tokens != null && (
              <TokensFrame frame={model.components.tokens} previews={tweaks.previews} />
            )}
            {known &&
              candidates.map((screen) => (
                <ScreenFrame
                  key={`${screen.id}\u0000${systemRevision}`}
                  screen={screen}
                  live={live.has(screen.id)}
                  trust={trust}
                  picture={pictures.pictureOf(screen)}
                  onFrame={onFrame}
                  onLoaded={onLoaded}
                />
              ))}
          </div>
        )}
        {model !== null && room !== null && (
          <CanvasOverlay model={model} transform={transform} room={room} starts={starts} />
        )}
        {screenMenu !== null && (
          <span
            ref={screenMenuAnchor}
            className="canvas-menu-anchor"
            style={{ left: screenMenu.x, top: screenMenu.y }}
          />
        )}
      </div>
      {screenMenu !== null && (
        <MenuPopup
          label={screenMenu.component === null ? "Screen" : "Component"}
          actions={
            screenMenu.component === null
              ? [
                  {
                    label: "Play from here",
                    disabled: playUnavailable !== null,
                    title: playUnavailable ?? undefined,
                    onSelect: () => {
                      play(screenMenu.id);
                    },
                  },
                ]
              : [
                  {
                    label: `Edit ${screenMenu.component}…`,
                    onSelect: () => {
                      if (screenMenu.component !== null) editFromFrame(screenMenu.component);
                    },
                  },
                ]
          }
          anchor={screenMenuAnchor}
          align="start"
          onDismiss={() => {
            setScreenMenu(null);
          }}
          onCloseAll={() => {
            setScreenMenu(null);
            stage.current?.focus({ preventScroll: true });
          }}
        />
      )}
      {playing !== null && model !== null && (
        <PlayOverlay
          model={model}
          trust={trust}
          start={playing}
          onClose={() => {
            setPlaying(null);
          }}
        />
      )}
      {tweaks.open && (
        <TweaksPopover
          anchor={tweaksAnchor}
          tokens={tweaks.tokens}
          disabled={tweaks.busy}
          onPreview={tweaks.onPreview}
          onRevert={tweaks.onRevert}
          onApply={tweaks.onApply}
          onClose={tweaks.close}
        />
      )}
    </div>
  );
}

const noScreens: never[] = [];
const noSteps: CanvasStep[] = [];
const noSections: CanvasSection[] = [];
const noProblems: string[] = [];
