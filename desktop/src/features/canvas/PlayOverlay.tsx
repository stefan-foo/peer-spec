import { type KeyboardEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";

import { Button, Icon, IconButton, useReturnFocusOnClose } from "../../components";
import type { DesignBounds, DesignLink, DesignView } from "../../generated/bindings";
import { postToDesignFrame } from "../../ipc/design";
import { useRoom } from "../design/useRoom";
import { startElementBox } from "./canvasGeometry";
import { type CanvasModel, type DesignScreen, stepSelectors } from "./canvasModel";
import { flowOf, playSteps } from "./canvasPlay";
import { LiveScreen } from "./ScreenFrame";
import { type LiveFrames, useScreenMessages } from "./useScreenMessages";

/** How long a click on nothing outlines the elements that start a step, in milliseconds (design §21). */
const outlineDuration = 600;
/** How far an outline stands off the element it marks, in CSS pixels. */
const outlineGap = 4;
/** The space Play leaves around the shown screen, in CSS pixels. */
const roomPadding = 24;

/** Where a screen's step start elements are, by step, as the screen last reported them. */
type StepStarts = ReadonlyMap<string, DesignBounds | null>;

/**
 * Play (SPEC-024 REQ-233, design §21): covers the canvas with one screen at a time, live at its
 * state, at the largest size that fits (never above its own size), on a dark backdrop. The bar
 * names the screens of the shown screen's section (each one jumps to it), with Back, Restart and
 * Close. A click on an element a step starts from shows the step's target; any other click reaches
 * the design (its tabs, toggles and drawers work) and briefly outlines the elements that start a
 * step; a link to another design the canvas shows goes to that screen; steps without an element to
 * click are buttons under the screen. Esc or Close leaves Play and gives the focus back. View
 * only: Play writes nothing.
 */
export function PlayOverlay({
  model,
  trust,
  start,
  onClose,
}: {
  model: CanvasModel;
  trust: string | null;
  /** The screen Play starts on, which Restart returns to. */
  start: string;
  onClose: () => void;
}) {
  const [history, setHistory] = useState<readonly string[]>([start]);
  const shown = history[history.length - 1] ?? start;
  const [report, setReport] = useState<{ screen: string; starts: StepStarts } | null>(null);
  const starts = report?.screen === shown ? report.starts : null;

  const root = useRef<HTMLDivElement>(null);
  const returnFocus = useReturnFocusOnClose();
  useEffect(() => {
    root.current?.focus({ preventScroll: true });
  }, []);
  const close = useCallback(() => {
    returnFocus();
    onClose();
  }, [returnFocus, onClose]);
  const go = useCallback((id: string) => {
    setHistory((current) => (current[current.length - 1] === id ? current : [...current, id]));
  }, []);
  // The frame names the step; only a step leaving the shown screen to a node of this canvas is followed.
  const follow = useCallback(
    (stepId: string) => {
      const step = model.steps.find((candidate) => candidate.id === stepId && candidate.from_node === shown);
      if (step !== undefined && model.labels.has(step.to_node)) go(step.to_node);
    },
    [model, shown, go],
  );

  // A link of the shown design to another design of the specification goes to the canvas's screen
  // of that file in that state, when the canvas has one; other links do nothing in Play.
  const followLink = useCallback(
    (link: DesignLink) => {
      if (!("Design" in link)) return;
      const { relative_path: file, fragment } = link.Design;
      const from = model.screens.find((candidate) => candidate.id === shown);
      const target = model.screens.find(
        (candidate) =>
          candidate.specificationId === from?.specificationId &&
          candidate.file === file &&
          candidate.state === (fragment === "" ? null : fragment),
      );
      if (target !== undefined) go(target.id);
    },
    [model, shown, go],
  );

  const flow = useMemo(() => flowOf(model, shown), [model, shown]);
  const buttons = useMemo(
    () => playSteps(model, shown, starts).filter((step) => step.needsButton),
    [model, shown, starts],
  );
  const screen = model.screens.find((candidate) => candidate.id === shown) ?? null;
  const standIn =
    screen === null ? (model.standIns.find((candidate) => candidate.id === shown) ?? null) : null;
  const box = model.boxes.get(shown) ?? null;

  const roomRef = useRef<HTMLDivElement>(null);
  const room = useRoom(roomRef);
  const scale =
    room === null || box === null
      ? null
      : Math.min(
          1,
          Math.max(1, room.width - 2 * roomPadding) / Math.max(1, box.width),
          Math.max(1, room.height - 2 * roomPadding) / Math.max(1, box.height),
        );

  // The shown screen's name stays in view in a long flow.
  const flowList = useRef<HTMLOListElement>(null);
  useEffect(() => {
    flowList.current
      ?.querySelector('[aria-current="step"]')
      ?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [shown]);

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== "Escape" || event.defaultPrevented || event.nativeEvent.isComposing) return;
    event.preventDefault();
    event.stopPropagation();
    close();
  };

  return (
    <div
      ref={root}
      className="canvas-play"
      role="region"
      aria-label="Play"
      tabIndex={-1}
      onKeyDown={onKeyDown}
    >
      <div className="design-bar canvas-play-bar">
        <IconButton
          size="small"
          label="Back"
          icon={<Icon name="back" size={14} />}
          disabled={history.length < 2}
          unavailable="This is the first screen"
          onClick={() => {
            setHistory((current) => (current.length > 1 ? current.slice(0, -1) : current));
          }}
        />
        <nav className="canvas-play-flow" aria-label="Screens">
          <ol ref={flowList}>
            {flow.map((item) => (
              <li key={item.id}>
                <button
                  type="button"
                  className="design-bar-text-button canvas-play-flow-screen"
                  data-node-id={item.id}
                  aria-current={item.id === shown ? "step" : undefined}
                  disabled={!item.playable}
                  title={item.playable ? undefined : "This screen can’t be shown"}
                  onClick={() => {
                    go(item.id);
                  }}
                >
                  <span className="canvas-play-flow-name">{item.name}</span>
                  {item.state !== null && <span className="canvas-play-flow-state">{item.state}</span>}
                </button>
              </li>
            ))}
          </ol>
        </nav>
        <div className="design-bar-end">
          <button
            type="button"
            className="design-bar-text-button"
            disabled={history.length < 2}
            title={history.length < 2 ? "Already at the first screen" : undefined}
            onClick={() => {
              setHistory([start]);
            }}
          >
            Restart
          </button>
          <IconButton
            size="small"
            label="Close"
            shortcut="Esc"
            icon={<Icon name="close" size={14} />}
            onClick={close}
          />
        </div>
      </div>
      <div className="canvas-play-room">
        <div ref={roomRef} className="canvas-play-fit">
          {scale !== null && box !== null && screen !== null && (
            <PlayScreen
              key={screen.id}
              model={model}
              screen={screen}
              trust={trust}
              scale={scale}
              onFollow={follow}
              onLink={followLink}
              onReport={(reported) => {
                setReport({ screen: screen.id, starts: reported });
              }}
              onEscape={close}
            />
          )}
          {scale !== null && box !== null && screen === null && (
            <div
              className="canvas-play-stand-in"
              role="status"
              style={{ width: box.width * scale, height: box.height * scale }}
            >
              <span className="canvas-stand-in-title">{standIn?.title ?? "Missing screen"}</span>
              {standIn?.file !== null && standIn?.file !== undefined && (
                <span className="canvas-stand-in-file">{standIn.file}</span>
              )}
            </div>
          )}
        </div>
        {buttons.length > 0 && (
          <div className="canvas-play-steps" role="group" aria-label="Steps">
            {buttons.map(({ step, label, playable }) => {
              const known = model.labels.has(step.to_node);
              return (
                <Button
                  key={step.id}
                  size="small"
                  data-step-id={step.id}
                  disabled={!known}
                  title={known ? (playable ? undefined : "This screen can’t be shown") : "Missing screen"}
                  onClick={() => {
                    go(step.to_node);
                  }}
                >
                  {label} →
                </Button>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}

/**
 * The shown screen in Play: its live frame scaled into the room, holding the `play` tool with the
 * selectors of the steps leaving it. The frame reports clicks on their start elements and misses;
 * a miss outlines the start elements for {@link outlineDuration} (no fade under Reduce Motion).
 */
function PlayScreen({
  model,
  screen,
  trust,
  scale,
  onFollow,
  onLink,
  onReport,
  onEscape,
}: {
  model: CanvasModel;
  screen: DesignScreen;
  trust: string | null;
  scale: number;
  onFollow: (step: string) => void;
  /** A link the person clicked in the design. */
  onLink: (link: DesignLink) => void;
  onReport: (starts: StepStarts) => void;
  onEscape: () => void;
}) {
  const frames = useRef<LiveFrames>(new Map());
  const onFrame = useCallback((id: string, frame: HTMLIFrameElement | null, view: DesignView | null) => {
    if (frame === null || view === null) frames.current.delete(id);
    else frames.current.set(id, { frame, view });
  }, []);
  const [starts, setStarts] = useState<StepStarts>(new Map());
  // A miss counter while the outlines show (a new miss restarts them), `null` otherwise.
  const [miss, setMiss] = useState<number | null>(null);
  useEffect(() => {
    if (miss === null) return;
    const timer = window.setTimeout(() => {
      setMiss(null);
    }, outlineDuration);
    return () => {
      window.clearTimeout(timer);
    };
  }, [miss]);

  const messages = useScreenMessages(
    frames,
    {
      ready: (id) => {
        const frame = frames.current.get(id)?.frame.contentWindow;
        if (frame === null || frame === undefined) return;
        postToDesignFrame(frame, { name: "setTool", payload: { tool: "play" } });
        postToDesignFrame(frame, { name: "setSteps", payload: { steps: stepSelectors(model.steps, id) } });
      },
      stepBoxes: (_id, _view, message) => {
        const reported = new Map(message.steps.map(({ step, bounds }) => [step, bounds]));
        setStarts(reported);
        onReport(reported);
      },
      // A design's script can post a step click; only the person's own click follows a step (D50).
      stepClicked: (_id, step, clicked) => {
        if (clicked) onFollow(step);
      },
      missed: () => {
        setMiss((current) => (current ?? 0) + 1);
      },
      // As with steps, a design's script cannot move Play to another screen by itself (D50).
      link: (_id, link, clicked) => {
        if (clicked) onLink(link);
      },
      key: (_id, key, acting) => {
        if (acting && key.key === "Escape" && !key.shift && !key.alt && !key.control && !key.meta) onEscape();
      },
    },
    true,
  );

  const { width, height } = screen.box;
  return (
    <div
      className="canvas-play-screen"
      data-node-id={screen.id}
      style={{ width: width * scale, height: height * scale }}
    >
      <div className="canvas-play-frame" style={{ width, height, transform: `scale(${String(scale)})` }}>
        <LiveScreen screen={screen} trust={trust} onFrame={onFrame} onLoaded={noLoad} />
      </div>
      {miss !== null && (
        <div key={miss} className="canvas-play-outlines" aria-hidden="true">
          {[...starts].map(([step, bounds]) => {
            const outline = bounds === null ? null : startElementBox({ x: 0, y: 0, width, height }, bounds);
            return outline === null ? null : (
              <span
                key={step}
                className="canvas-play-outline"
                style={{
                  left: outline.x * scale - outlineGap,
                  top: outline.y * scale - outlineGap,
                  width: outline.width * scale + 2 * outlineGap,
                  height: outline.height * scale + 2 * outlineGap,
                }}
              />
            );
          })}
        </div>
      )}
      {messages.failure !== null && (
        <p className="canvas-play-failure" role="status">
          {messages.failure}
        </p>
      )}
    </div>
  );
}

function noLoad(): void {
  // Play waits for the frame's `Ready`; a frame without scripts does not play (Play needs trust).
}
