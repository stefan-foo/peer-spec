import {
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import {
  Button,
  InlineNotice,
  LoadingStatus,
  type MenuAction,
  type MenuItemAction,
  MenuPopup,
} from "../../components";
import type {
  CanvasProblem,
  CanvasStep,
  DesignBounds,
  DesignView,
  SpecificationRow,
} from "../../generated/bindings";
import { postToDesignFrame } from "../../ipc/design";
import { currentPlatform } from "../../theme/platform";
import { useDesignMode } from "../design/DesignMode";
import { TweaksPopover } from "../design/TweaksPopover";
import { useProjectTrust } from "../design/useProjectTrust";
import { VersionHistoryPanel } from "../design/VersionHistoryPanel";
import { useDiscussionActions } from "../discussions/DiscussionsContext";
import { useReaderControls } from "../reader/ReaderControls";
import { ArrangeLayer } from "./ArrangeLayer";
import { dragThreshold, inside, nodeAt } from "./canvasArrange";
import { CanvasBar } from "./CanvasBar";
import { boundsOf, liveScreens } from "./canvasGeometry";
import { CanvasLabelDialog } from "./CanvasLabelDialog";
import {
  type CanvasModel,
  type CanvasSection,
  canvasModel,
  liveCandidates,
  stepSelectors,
} from "./canvasModel";
import { CanvasOverlay, type OverlayArranging, type StepStarts } from "./CanvasOverlay";
import { CanvasVersionBar } from "./CanvasVersionBar";
import { playStart } from "./canvasPlay";
import { galleryFile } from "./componentsSection";
import { PlayOverlay } from "./PlayOverlay";
import { ScreenFrame } from "./ScreenFrame";
import { TokensFrame } from "./TokensFrame";
import { useCanvasArrange } from "./useCanvasArrange";
import { useCanvasDocument } from "./useCanvasDocument";
import { useCanvasHistory } from "./useCanvasHistory";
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
 * A canvas in Read (SPEC-024 REQ-232–REQ-234, design §20, §22). Sections and screens sit at their
 * positions in a stage moved and scaled by the canvas view (`useCanvasView`); screens near the
 * view at a readable size run live in their own registered views (at most 12), the others show the
 * picture of their last render (`useCanvasPictures`), and `CanvasOverlay` draws the labels and steps
 * at constant size. Each live screen gets the selectors of the steps leaving it and reports where
 * their start elements are. A canvas that does not parse shows its problem with Open as source,
 * and the first time a revision is found invalid the reader switches to Source (REQ-231.4).
 * Play (REQ-233) covers the canvas with one screen at a time; while it shows, no screen of the
 * canvas runs live. When the screens link the project's design system, its Components section
 * follows the canvas's own nodes (REQ-235.2) and Tweaks edits its tokens (REQ-180.5). Arranging
 * (REQ-234: moving and resizing by labels and handles, steps from a screen's round handle, Set
 * start, renaming and removing) writes the canvas file as the person's own change, with Undo, Redo
 * and Version history (REQ-239, REQ-240); none of it on a guest's device (D60).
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
      canvasRevision={layout === null ? null : (canvas?.revision ?? null)}
      model={model}
      problems={layout?.problems ?? noProblems}
      onOpenDocument={onOpenDocument}
    />
  );
}

/** What a right click on the canvas opened its menu on. */
type CanvasMenu = { x: number; y: number } & (
  | { kind: "screen"; id: string }
  | { kind: "component"; id: string; component: string }
  | { kind: "section"; id: string }
  | { kind: "step"; id: string }
  | { kind: "canvas" }
);

/** The sheet that names a section or labels a step. */
type LabelEdit = { kind: "section" | "step"; id: string; initial: string };

/** Whether `event` is the platform's primary modifier with `key` (Ctrl on Windows and Linux, Cmd on macOS). */
function primaryKey(event: KeyboardEvent, key: string): boolean {
  const primary =
    currentPlatform === "macos" ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  return primary && !event.altKey && event.key.toLowerCase() === key;
}

/** Whether a key press comes from a text field, which keeps its own editing keys. */
function inTextField(target: EventTarget): boolean {
  return (
    target instanceof Element &&
    target.closest(
      "input, textarea, select, [contenteditable]:not([contenteditable='false']), [role='textbox']",
    ) !== null
  );
}

/**
 * The canvas drawn: the canvas bar, the stage with the sections, screens and stand-ins, the
 * overlay and the arranging layer, and the Version history panel. Mounted only while the canvas
 * can be shown (`model` is `null` while it is read), so its stage and the listeners on it start
 * afresh when an invalid canvas becomes valid.
 */
function CanvasView({
  specification,
  path,
  canvasRevision,
  model,
  problems,
  onOpenDocument,
}: {
  specification: SpecificationRow;
  path: string;
  /** The revision of the canvas `model` was read from, which arranging expects. */
  canvasRevision: string | null;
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

  const [playing, setPlaying] = useState<string | null>(null);
  const candidates = useMemo(() => (model === null ? noScreens : liveCandidates(model)), [model]);
  const live = useMemo(
    () =>
      model === null || room === null || settled === null || playing !== null
        ? new Set<string>()
        : liveScreens(candidates, settled, room),
    [model, candidates, room, settled, playing],
  );
  const scripts = trust === "Trusted";
  // A screen of the canvas's own specification that runs live with its scripts can hold Select
  // while it is the selected screen, so an element of it can start a new step (REQ-234.1).
  const pickable = useMemo(
    () =>
      new Set(
        scripts && model !== null
          ? model.screens.flatMap((screen) =>
              screen.specificationId === specificationId && live.has(screen.id) ? [screen.id] : [],
            )
          : [],
      ),
    [scripts, model, live, specificationId],
  );

  // Own changes: the canvas's undo stack and Version history, and arranging (none for a guest, D60).
  const { editComponent, ownChanges } = useDesignMode();
  const history = useCanvasHistory({ specificationId, path, revision: canvasRevision });
  const arrange = useCanvasArrange({
    specificationId,
    path,
    revision: canvasRevision,
    model,
    transform,
    stage,
    available: ownChanges.available,
    pickable,
    record: history.record,
  });
  // The canvas as drawn: with the move or resize being dragged; the live screens follow `model`.
  const shown = arrange.shown ?? model;
  const { openDiscussion } = useDiscussionActions();
  const versions = history.versions;

  // Play: the screen it started on while it shows. The canvas keeps its transform underneath.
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
  const [menu, setMenu] = useState<CanvasMenu | null>(null);
  const menuAnchor = useRef<HTMLSpanElement>(null);
  const [labelEdit, setLabelEdit] = useState<LabelEdit | null>(null);

  const designSystem = model?.components?.designSystem ?? null;
  // A change of the design system's files changes how every screen linking them looks: they run again.
  const systemRevision =
    designSystem === null
      ? ""
      : `${designSystem.tokens_revision ?? ""}:${designSystem.components_revision ?? ""}`;

  // The live screens' frames and views, which the messages and the pictures read.
  const frames = useRef<LiveFrames>(new Map());
  const onFrame = useCallback((id: string, frame: HTMLIFrameElement | null, shownView: DesignView | null) => {
    if (frame === null || shownView === null) frames.current.delete(id);
    else frames.current.set(id, { frame, view: shownView });
  }, []);
  const tweaks = useCanvasTweaks({ designSystem, frames, scripts, onWritten: history.record });
  const tweaksAnchor = useRef<HTMLSpanElement>(null);
  const pictures = useCanvasPictures({
    screens: candidates,
    scripts,
    known,
    stage,
    frames,
    settled,
    // Picturing hides the labels and handles for a moment: not while something is selected or moved.
    dragging:
      view.dragging ||
      arrange.shown !== model ||
      arrange.selectedNodes.size > 0 ||
      arrange.selectedStep !== null,
  });
  const { markRendered } = pictures;

  // The selected screen holds Select (when it can); the canvas's other screens stay view only.
  const pickingScreen = arrange.pickingScreen;
  const postTool = useCallback((id: string, tool: "select" | "none") => {
    const frame = frames.current.get(id)?.frame.contentWindow;
    if (frame !== null && frame !== undefined)
      postToDesignFrame(frame, { name: "setTool", payload: { tool } });
  }, []);
  useEffect(() => {
    if (pickingScreen === null) return;
    postTool(pickingScreen, "select");
    return () => {
      postTool(pickingScreen, "none");
    };
  }, [pickingScreen, postTool]);

  // Where each screen's step start elements are, by the revision the screen reported them for; a
  // screen that stops running live keeps its last report.
  const [reports, setReports] = useState<
    ReadonlyMap<string, { revision: string; steps: ReadonlyMap<string, DesignBounds | null> }>
  >(new Map());
  const steps = model?.steps ?? noSteps;
  // Steps added, removed or changed by arranging reach the screens that already run live (a screen
  // that starts running gets them when it is ready).
  useEffect(() => {
    for (const [id, { frame }] of frames.current) {
      const target = frame.contentWindow;
      if (target !== null)
        postToDesignFrame(target, { name: "setSteps", payload: { steps: stepSelectors(steps, id) } });
    }
  }, [steps]);
  const messages = useScreenMessages(
    frames,
    {
      ready: (id, readyView, fontsReady) => {
        const frame = frames.current.get(id)?.frame.contentWindow;
        if (frame !== null && frame !== undefined) {
          postToDesignFrame(frame, { name: "setSteps", payload: { steps: stepSelectors(steps, id) } });
          if (id === pickingScreen)
            postToDesignFrame(frame, { name: "setTool", payload: { tool: "select" } });
        }
        if (fontsReady) markRendered(id, readyView.view_id);
      },
      stepBoxes: (id, boxesView, message) => {
        setReports((current) =>
          new Map(current).set(id, {
            revision: boxesView.revision,
            steps: new Map(message.steps.map(({ step, bounds }) => [step, bounds])),
          }),
        );
      },
      hover: (id, _view, bounds) => {
        if (id === pickingScreen) arrange.hovered(id, bounds);
      },
      pick: (id, pickView, pick) => {
        if (id === pickingScreen) arrange.picked(id, pickView.revision, pick);
      },
      clear: (id) => {
        arrange.pickCleared(id);
      },
    },
    pickingScreen !== null,
  );
  const onLoaded = useCallback(
    (id: string) => {
      const loaded = frames.current.get(id)?.view;
      if (loaded === undefined || loaded.scripts) return;
      window.setTimeout(() => {
        if (frames.current.get(id)?.view.view_id === loaded.view_id) markRendered(id, loaded.view_id);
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
  const arrangeUnavailable = ownChanges.unavailable;
  const editLabel = useCallback(
    (kind: LabelEdit["kind"], id: string) => {
      if (!arrange.available || model === null) return;
      const initial =
        kind === "section"
          ? (model.sections.find((section) => section.id === id)?.label ?? "")
          : (model.steps.find((step) => step.id === id)?.label ?? "");
      setLabelEdit({ kind, id, initial });
    },
    [arrange.available, model],
  );
  const overlayArranging: OverlayArranging | null = arrange.available
    ? {
        kind: "arrange",
        selectedStep: arrange.selectedStep,
        onNodePointerDown: arrange.onNodePointerDown,
        onNodeOpen: (id) => {
          // A double click on a section's title names it.
          if (model?.sections.some((section) => section.id === id) === true) editLabel("section", id);
        },
        onStepPointerDown: arrange.onStepPointerDown,
        onStepOpen: (step) => {
          editLabel("step", step);
        },
      }
    : arrangeUnavailable === null
      ? null
      : { kind: "unavailable", reason: arrangeUnavailable };

  // A click on empty canvas space (not a drag, which moves the canvas) clears the selection.
  const pressed = useRef<{ x: number; y: number } | null>(null);
  const stageHandlers = {
    ...view.stageHandlers,
    onPointerDown: (event: PointerEvent<HTMLDivElement>) => {
      pressed.current = event.button === 0 ? { x: event.clientX, y: event.clientY } : null;
      view.stageHandlers.onPointerDown(event);
    },
    onPointerUp: (event: PointerEvent<HTMLDivElement>) => {
      const at = pressed.current;
      pressed.current = null;
      if (at !== null && Math.hypot(event.clientX - at.x, event.clientY - at.y) < dragThreshold) {
        arrange.clearSelection();
      }
      view.stageHandlers.onPointerUp(event);
    },
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.defaultPrevented || event.nativeEvent.isComposing) return;
    const plain = !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
    if ((event.key === "p" || event.key === "P") && plain) {
      event.preventDefault();
      play(firstScreen);
      return;
    }
    if (plain && (event.key === "Delete" || event.key === "Backspace")) {
      if (arrange.removeSelection()) event.preventDefault();
      return;
    }
    if (
      plain &&
      event.key === "Escape" &&
      (arrange.selectedNodes.size > 0 || arrange.selectedStep !== null)
    ) {
      event.preventDefault();
      arrange.clearSelection();
      return;
    }
    if (view.onKeyDown(event)) event.preventDefault();
  };
  // Undo and Redo act with the focus anywhere in the canvas but a text field (design §14, D50).
  const onSurfaceKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (
      event.defaultPrevented ||
      event.nativeEvent.isComposing ||
      !history.available ||
      inTextField(event.target)
    ) {
      return;
    }
    if (primaryKey(event, "z")) {
      event.preventDefault();
      if (event.shiftKey) history.redo();
      else history.undo();
    } else if (primaryKey(event, "y") && !event.shiftKey && currentPlatform !== "macos") {
      event.preventDefault();
      history.redo();
    }
  };

  const onContextMenu = (event: MouseEvent<HTMLDivElement>) => {
    // The browser's own context menu has nothing for the canvas.
    event.preventDefault();
    const element = stage.current;
    if (model === null || element === null) return;
    const rect = element.getBoundingClientRect();
    const x = event.clientX - rect.left;
    const y = event.clientY - rect.top;
    const opened = (target: CanvasMenu) => {
      if (arrange.available && target.kind !== "canvas" && target.kind !== "component") {
        if (target.kind === "step") arrange.selectStep(target.id);
        else arrange.selectNode(target.id);
      }
      setMenu(target);
    };
    // A label or a step under the pointer names what the menu is for.
    const labelled =
      event.target instanceof Element ? event.target.closest("[data-node-id], [data-step-id]") : null;
    const stepId =
      labelled instanceof HTMLElement || labelled instanceof SVGElement ? labelled.dataset.stepId : undefined;
    const nodeId = labelled instanceof HTMLElement ? labelled.dataset.nodeId : undefined;
    if (stepId !== undefined && model.steps.some((step) => step.id === stepId)) {
      opened({ kind: "step", id: stepId, x, y });
      return;
    }
    if (nodeId !== undefined && model.ownNodes.has(nodeId)) {
      const section = model.sections.some((candidate) => candidate.id === nodeId);
      opened({ kind: section ? "section" : "screen", id: nodeId, x, y });
      return;
    }
    const point = { x: (x - transform.x) / transform.scale, y: (y - transform.y) / transform.scale };
    // The topmost screen under the pointer: the last one drawn.
    const screen = nodeAt(model, model.screenNodes, point);
    if (screen !== null) {
      opened({ kind: "screen", id: screen, x, y });
      return;
    }
    const frame = model.components?.screens.find(({ box }) => inside(point, box));
    const component = frame === undefined ? undefined : model.components?.componentOf.get(frame.id);
    if (frame !== undefined && component !== undefined) {
      opened({ kind: "component", id: frame.id, component, x, y });
      return;
    }
    const section = nodeAt(
      model,
      model.sections.flatMap(({ id }) => (model.ownNodes.has(id) ? [id] : [])),
      point,
    );
    if (section !== null) {
      opened({ kind: "section", id: section, x, y });
      return;
    }
    setMenu(history.available ? { kind: "canvas", x, y } : null);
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

  /** A menu entry that arranges: off with the reason on a guest's device, and while a write is saved. */
  const arranging = (
    label: string,
    onSelect: () => void,
    extra: Partial<MenuItemAction> = {},
  ): MenuItemAction => ({
    label,
    disabled: !arrange.available || arrange.busy,
    title: arrangeUnavailable ?? undefined,
    onSelect,
    ...extra,
  });
  const menuActions = (target: CanvasMenu): MenuAction[] => {
    switch (target.kind) {
      case "screen": {
        const playable = model?.screens.some((screen) => screen.id === target.id) === true;
        return [
          ...(playable
            ? [
                {
                  label: "Play from here",
                  disabled: playUnavailable !== null,
                  title: playUnavailable ?? undefined,
                  onSelect: () => {
                    play(target.id);
                  },
                },
              ]
            : []),
          arranging(
            "Set as start",
            () => {
              arrange.write([{ SetStart: { node: target.id } }]);
            },
            model?.start === target.id ? { disabled: true, title: "This is the start screen" } : {},
          ),
          arranging(
            "Remove from canvas",
            () => {
              arrange.write([{ RemoveNode: { id: target.id } }]);
            },
            { separated: true },
          ),
        ];
      }
      case "section":
        return [
          arranging("Rename section…", () => {
            editLabel("section", target.id);
          }),
          arranging(
            "Remove section",
            () => {
              arrange.write([{ RemoveNode: { id: target.id } }]);
            },
            { separated: true },
          ),
        ];
      case "step":
        return [
          arranging("Edit label…", () => {
            editLabel("step", target.id);
          }),
          arranging(
            "Remove step",
            () => {
              arrange.write([{ RemoveStep: { id: target.id } }]);
            },
            { separated: true },
          ),
        ];
      case "component":
        return [
          {
            label: `Edit ${target.component}…`,
            onSelect: () => {
              editFromFrame(target.component);
            },
          },
        ];
      case "canvas":
        return [{ label: "Version history…", onSelect: history.toggleHistory }];
    }
  };

  const scale = transform.scale;
  const failure = arrange.failure ?? history.failure;
  return (
    <div className="canvas-surface" onKeyDown={onSurfaceKeyDown}>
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
        history={
          history.undoControl === null || history.redoControl === null
            ? null
            : {
                undo: history.undoControl,
                redo: history.redoControl,
                onVersionHistory: history.toggleHistory,
              }
        }
      />
      {versions.version !== null && (
        <CanvasVersionBar
          recordedAt={versions.version.recordedAt}
          working={versions.working}
          onCancel={versions.backToCurrent}
          onRestore={versions.restore}
        />
      )}
      {failure !== null && (
        <InlineNotice
          title="Couldn’t change the canvas"
          onDismiss={() => {
            arrange.dismissFailure();
            history.dismissFailure();
          }}
        >
          {failure}
        </InlineNotice>
      )}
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
      <div className="canvas-body">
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
          {...stageHandlers}
        >
          {shown === null && <LoadingStatus>Loading canvas…</LoadingStatus>}
          {shown !== null && shown.boxes.size === 0 && (
            <p className="empty-state canvas-empty">This canvas is empty</p>
          )}
          {shown !== null && (
            <div
              className="canvas-world"
              style={{
                transform: `translate(${String(transform.x)}px, ${String(transform.y)}px) scale(${String(scale)})`,
              }}
            >
              {shown.sections.map((section) => (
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
              {shown.standIns.map((standIn) => (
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
              {shown.components?.tokens != null && (
                <TokensFrame frame={shown.components.tokens} previews={tweaks.previews} />
              )}
              {known &&
                candidates.map((screen) => {
                  const box = shown.boxes.get(screen.id) ?? screen.box;
                  return (
                    <ScreenFrame
                      key={`${screen.id}\u0000${systemRevision}`}
                      screen={box === screen.box ? screen : { ...screen, box }}
                      live={live.has(screen.id)}
                      picking={screen.id === pickingScreen}
                      trust={trust}
                      picture={pictures.pictureOf(screen)}
                      onFrame={onFrame}
                      onLoaded={onLoaded}
                    />
                  );
                })}
            </div>
          )}
          {shown !== null && room !== null && (
            <CanvasOverlay
              model={shown}
              transform={transform}
              room={room}
              starts={starts}
              arranging={overlayArranging}
            />
          )}
          {shown !== null && room !== null && arrange.available && (
            <ArrangeLayer model={shown} transform={transform} room={room} arrange={arrange} />
          )}
          {menu !== null && (
            <span ref={menuAnchor} className="canvas-menu-anchor" style={{ left: menu.x, top: menu.y }} />
          )}
        </div>
        {history.historyOpen && (
          <VersionHistoryPanel
            documentName={path}
            history={versions.history}
            viewed={versions.version}
            failure={versions.failure}
            onSelect={versions.select}
            onOpenDiscussion={openDiscussion}
            onClear={versions.clear}
            onClose={history.closeHistory}
            onDismissFailure={versions.dismissFailure}
          />
        )}
      </div>
      {menu !== null && (
        <MenuPopup
          label={menuLabels[menu.kind]}
          actions={menuActions(menu)}
          anchor={menuAnchor}
          align="start"
          onDismiss={() => {
            setMenu(null);
          }}
          onCloseAll={() => {
            setMenu(null);
            stage.current?.focus({ preventScroll: true });
          }}
        />
      )}
      {labelEdit !== null && (
        <CanvasLabelDialog
          title={labelEdit.kind === "section" ? "Rename section" : "Edit step label"}
          fieldLabel={labelEdit.kind === "section" ? "Name" : "Label"}
          initial={labelEdit.initial}
          required={labelEdit.kind === "section"}
          onCancel={() => {
            setLabelEdit(null);
          }}
          onSave={(value) => {
            arrange.write([
              labelEdit.kind === "section"
                ? { RenameSection: { id: labelEdit.id, label: value } }
                : { RelabelStep: { id: labelEdit.id, label: value === "" ? null : value } },
            ]);
            setLabelEdit(null);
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

const menuLabels: Readonly<Record<CanvasMenu["kind"], string>> = {
  screen: "Screen",
  component: "Component",
  section: "Section",
  step: "Step",
  canvas: "Canvas",
};

const noScreens: never[] = [];
const noSteps: CanvasStep[] = [];
const noSections: CanvasSection[] = [];
const noProblems: string[] = [];
