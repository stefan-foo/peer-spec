import { type CSSProperties, type KeyboardEvent, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { commandShortcutLabel, runForwardedShortcut, useAppCommand } from "../../app/appCommands";
import { focusNextRegion } from "../../app/regionCycle";
import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import { Button, Icon, IconButton, InlineNotice, MenuButton } from "../../components";
import type {
  AnchorAttachment,
  DesignLink,
  DesignView,
  DesignViewAccounting,
  DiscussionAnchor,
  PlaceBounds,
  ProjectRow,
  ReplacedView,
  ShownDesignRequest,
  SpecificationRow,
} from "../../generated/bindings";
import { openedProject } from "../../ipc/catalog";
import {
  type DesignTool,
  checkDesignMessage,
  designRequestPlaces,
  designViewAccounting,
  endDesignView,
  postToDesignFrame,
  registerDesignView,
} from "../../ipc/design";
import { describeFailure } from "../../ipc/host";
import { setProjectTrust } from "../../ipc/projects";
import { openExternalLink } from "../../ipc/references";
import {
  useDiscussionActions,
  useDiscussionAnchors,
  useDiscussionScope,
  useOpenDiscussionId,
} from "../discussions/DiscussionsContext";
import { markDesignFrame } from "../reader/contentFrame";
import { BlockedPopover, BlockedRequests, blockedLabel } from "./BlockedRequests";
import { DesignPopover } from "./DesignPopover";
import { useDesignMode } from "./DesignMode";
import { type DrawnBox, drawnBox, elementOffset, maximumPlaces } from "./designSelection";
import { type DesignLayout, type Room, layoutIn } from "./designSizes";
import { type PlaceMark, PlaceOverlay, type PlaceReports } from "./PlaceOverlay";
import { SelectionDialog } from "./SelectionDialog";
import { SizeControl } from "./SizeControl";
import { Tray } from "./Tray";
import { useDesignDraft } from "./useDesignDraft";
import { useDesignSelection } from "./useDesignSelection";

import "./design.css";

/** How often the blocked-requests count is read while a design is shown (protocol refusals send no message). */
const accountingIntervalMilliseconds = 2_000;

/** The design bar folds its controls into a menu below this width, in CSS pixels. */
const compactBarBelow = 470;

/** The room the tray takes at the bottom of the stage, which the dialog keeps clear of, in CSS pixels. */
const trayReserve = 96;

/** The keys of the tools that arrive with later increments (Area and Play). */
const futureToolKeys: ReadonlySet<string> = new Set(["r", "p", "Enter"]);

/** `[` selects the parent of the selected element, `]` its first child (REQ-179.1). */
function relativeDirection(key: string): "parent" | "child" | null {
  if (key === "[") return "parent";
  return key === "]" ? "child" : null;
}

/** Where a discussion's anchor is in the current saved design, or `null` when it is not attached. */
function attachedAt(anchor: DiscussionAnchor): AnchorAttachment | null {
  const { current } = anchor;
  return "Located" in current && "Attached" in current.Located ? current.Located.Attached : null;
}

/** What the frame reported about its places, by the offset of each. */
function reportsOf(places: readonly PlaceBounds[]): PlaceReports {
  return new Map(places.map((place) => [place.offset, { bounds: place.bounds, visible: place.visible }]));
}

/** What a clicked link in the frame asks for, when it is not a fragment (the frame scrolls those itself). */
type LinkPopover = { kind: "external"; url: string } | { kind: "other"; url: string };

/**
 * The design in its frame (SPEC-024 REQ-172.2, REQ-173, REQ-175): view only, with its scripts
 * running unless the project is not trusted. The surface registers a view with the core, loads the
 * view's URL into an opaque-origin frame (`sandbox="allow-scripts"`, or an empty sandbox without
 * scripts), scales a fixed size down to the room it has, and reloads the design (a new view that
 * replaces the old) when the shown revision changes. It trusts nothing the frame says: every
 * message goes through the core first (`check_design_message`) and only view state is acted on.
 * A navigation the frame made despite the protocol's 204 answers shows as an extra `load` event,
 * which re-registers the view and lists "Navigation blocked" (design §4). In design mode the
 * design bar above the frame holds, at its end, the size control, full screen and the blocked-requests shield (D66).
 */
export function DesignSurface({
  specification,
  path,
  revision,
  title,
  onOpenDocument,
  onEscape,
}: {
  specification: SpecificationRow;
  /** The design's path in the specification. */
  path: string;
  /** The saved revision shown; a new one reloads the frame. */
  revision: string;
  title: string;
  onOpenDocument: (specificationId: string, path: string) => void;
  /** An Escape the frame forwarded; the reader decides what it ends. */
  onEscape: () => void;
}) {
  const { designMode, fullScreen, setFullScreen, size,
    setSize,
    declareViewportWidth,
    openInBrowserFailure,
    dismissOpenInBrowserFailure,
  } = useDesignMode();
  const [view, setView] = useState<DesignView | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [accounting, setAccounting] = useState<DesignViewAccounting | null>(null);
  const [room, setRoom] = useState<Room | null>(null);
  const [linkPopover, setLinkPopover] = useState<LinkPopover | null>(null);
  // The specification's project as last read; `row` is null for a specification with no open project.
  const [read, setRead] = useState<{ projectId: string | null; row: ProjectRow | null } | null>(null);
  const [trustFailure, setTrustFailure] = useState<string | null>(null);
  const [linkFailure, setLinkFailure] = useState<string | null>(null);
  const surface = useRef<HTMLDivElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const linkAnchor = useRef<HTMLSpanElement>(null);
  const frame = useRef<HTMLIFrameElement>(null);
  // The registered view and the design it shows, which the callbacks below read.
  const current = useRef<{ view: DesignView; path: string } | null>(null);
  // The `load` events of the current frame; the first is the design's own.
  const loads = useRef(0);
  const { cache } = useWorkbenchData();

  // The project's trust, read again when the catalog changes (Trust… and the Add project sheet change it).
  const projectId = specification.project_id;
  useEffect(() => {
    if (projectId === null) return;
    let active = true;
    const readProject = () => {
      openedProject(projectId).then(
        (row) => {
          if (active) setRead({ projectId, row });
        },
        // Unreadable: the design is shown without a Trust… offer; the core still decides scripts.
        () => {
          if (active) setRead({ projectId, row: null });
        },
      );
    };
    readProject();
    const unsubscribe = cache.subscribe(entityKeys.catalog, readProject);
    return () => {
      active = false;
      unsubscribe();
    };
  }, [cache, projectId]);
  // The design is registered once the trust is known, so a trusted project loads once.
  const projectKnown = projectId === null || read?.projectId === projectId;
  const trust = projectId === null || read?.projectId !== projectId ? null : (read.row?.trust ?? null);

  const register = useCallback(
    (replaces: ReplacedView | null, isCurrent: () => boolean) => {
      registerDesignView({
        specification_id: specification.id,
        relative_path: path,
        source: { Live: { expected_revision: revision } },
        replaces,
      }).then(
        (registered) => {
          if (!isCurrent()) {
            endDesignView(registered.view_id).catch(() => undefined);
            return;
          }
          current.current = { view: registered, path };
          declareViewportWidth(specification.id, path, registered.declared_viewport_width);
          loads.current = 0;
          setFailure(null);
          setLinkPopover(null);
          setView(registered);
        },
        (error: unknown) => {
          if (isCurrent()) setFailure(describeFailure(error));
        },
      );
    },
    [specification.id, path, revision, declareViewportWidth],
  );

  // A new revision, another design or a change of trust registers a new view; a view of the same
  // design is replaced (its blocked list carries over), one of another design is ended.
  useEffect(() => {
    if (!projectKnown) return;
    let active = true;
    const previous = current.current;
    let replaces: ReplacedView | null = null;
    if (previous !== null) {
      if (previous.path === path) replaces = { view_id: previous.view.view_id, navigation_blocked: false };
      else endDesignView(previous.view.view_id).catch(() => undefined);
    }
    register(replaces, () => active);
    return () => {
      active = false;
    };
    // `trust` is a dependency on purpose: the core decides scripts from it.
  }, [register, path, trust, projectKnown]);
  useEffect(
    () => () => {
      const last = current.current;
      current.current = null;
      if (last !== null) endDesignView(last.view.view_id).catch(() => undefined);
    },
    [],
  );

  const refreshAccounting = useCallback(() => {
    const shown = current.current?.view.view_id;
    if (shown === undefined) return;
    designViewAccounting(shown).then(
      (next) => {
        if (current.current?.view.view_id === shown) setAccounting(next);
      },
      () => undefined,
    );
  }, []);
  useEffect(() => {
    if (view === null) return;
    refreshAccounting();
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") refreshAccounting();
    }, accountingIntervalMilliseconds);
    return () => {
      window.clearInterval(timer);
    };
  }, [view, refreshAccounting]);

  // A `load` after the design's own one means the frame navigated away: undo it and list it.
  const frameLoaded = useCallback(() => {
    loads.current += 1;
    const shown = current.current;
    if (shown !== null && loads.current > 1) {
      register({ view_id: shown.view.view_id, navigation_blocked: true }, () => current.current === shown);
    }
    refreshAccounting();
  }, [register, refreshAccounting]);

  const openLink = useCallback(
    (link: DesignLink) => {
      if ("Design" in link) {
        onOpenDocument(specification.id, link.Design.relative_path);
      } else if ("External" in link) {
        setLinkPopover({ kind: "external", url: link.External.url });
      } else if ("NotOpenable" in link) {
        setLinkPopover({ kind: "other", url: link.NotOpenable.url });
      }
      // A fragment link: the frame scrolls to it itself.
    },
    [specification.id, onOpenDocument],
  );

  // The room the design is shown in.
  useLayoutEffect(() => {
    const element = stage.current;
    if (element === null) return;
    const measure = () => {
      const { width, height } = element.getBoundingClientRect();
      const style = getComputedStyle(element);
      const horizontal = parseFloat(style.paddingLeft) + parseFloat(style.paddingRight);
      const vertical = parseFloat(style.paddingTop) + parseFloat(style.paddingBottom);
      setRoom({ width: Math.max(0, width - horizontal), height: Math.max(0, height - vertical) });
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [size.kind, designMode, fullScreen]);

  const layout: DesignLayout | null = room === null ? null : layoutIn(size, room);
  const scale = layout?.scale ?? 1;

  // --- selection, places and the tray (SPEC-024 REQ-178 to REQ-181) ---------------------------------
  const { canComment } = useDiscussionScope();
  const { cancelReattach, openDiscussion } = useDiscussionActions();
  const discussionAnchors = useDiscussionAnchors();
  const openId = useOpenDiscussionId();
  const viewport = useMemo(
    () => ({
      width: Math.round(layout?.width ?? 0),
      height: Math.round(layout?.height ?? 0),
      name: size.kind === "fixed" ? size.name : null,
    }),
    [layout?.width, layout?.height, size],
  );
  const draftControls = useDesignDraft(specification.id, path, revision, viewport);
  // Select is on when design mode starts, so a click selects at once.
  const [selectTool, setSelectTool] = useState({ designMode, on: true });
  if (selectTool.designMode !== designMode) setSelectTool({ designMode, on: true });
  const selecting = selectTool.on;
  const focusApp = useCallback(() => {
    surface.current?.focus({ preventScroll: true });
  }, []);
  const selection = useDesignSelection({
    specificationId: specification.id,
    path,
    revision,
    viewport,
    controls: draftControls,
    onPicked: focusApp,
  });
  // A reattachment waiting for its element takes the pointer too, in view only as well.
  const tool: DesignTool = selection.reattachWaiting || (designMode && selecting && canComment) ? "select" : "none";
  const [hover, setHover] = useState<DrawnBox | null>(null);
  const [reports, setReports] = useState<PlaceReports>(new Map());
  const [trayHidden, setTrayHidden] = useState(false);
  const toggleSelect = useCallback(() => {
    setSelectTool((current) => ({ ...current, on: !current.on }));
  }, []);

  // The places of the open discussion, when it is a design request: its numbers are drawn on the design.
  const openIsDesignRequest =
    openId !== null && (discussionAnchors.summaries.get(openId)?.design_request ?? null) !== null;
  const [openRequest, setOpenRequest] = useState<{ id: string; shown: ShownDesignRequest } | null>(null);
  useEffect(() => {
    if (openId === null || !openIsDesignRequest) return;
    let active = true;
    designRequestPlaces(openId).then(
      (shown) => {
        if (active) setOpenRequest(shown === null ? null : { id: openId, shown });
      },
      () => {
        if (active) setOpenRequest(null);
      },
    );
    return () => {
      active = false;
    };
  }, [openId, openIsDesignRequest, discussionAnchors.anchors, revision]);

  const keptHere = useMemo(
    () =>
      draftControls.draft?.places.filter(
        (place) => place.specification_id === specification.id && place.screen_path === path,
      ) ?? [],
    [draftControls.draft, specification.id, path],
  );
  const keptCount = draftControls.draft?.places.length ?? 0;
  const selected = selection.selection;
  const openShown = openIsDesignRequest && openRequest?.id === openId ? openRequest : null;
  const { marks, offsets } = useMemo(() => {
    const listed: PlaceMark[] = [];
    if (selected !== null) {
      listed.push({
        key: "selection",
        offset: selected.place.offset,
        kind: "selection",
        ...(keptCount > 0 ? { number: keptCount + 1 } : {}),
        label: "Selected element",
      });
    }
    for (const place of keptHere) {
      const offset = elementOffset(place);
      if (offset === null || place.not_found || place.source_revision !== revision) continue;
      listed.push({
        key: `kept-${String(place.number)}`,
        offset,
        kind: "kept",
        number: place.number,
        label: `Place ${String(place.number)}`,
      });
    }
    if (openShown !== null) {
      for (const place of openShown.shown.places) {
        const located = attachedAt(place.anchor);
        if (place.specification_id !== specification.id || place.screen_path !== path || located === null) continue;
        if (located.revision !== revision) continue;
        listed.push({
          key: `discussion-${String(place.number)}`,
          offset: located.range.start,
          kind: "discussion",
          number: place.number,
          label: `Open discussion, place ${String(place.number)}`,
          onOpen: () => {
            openDiscussion(openShown.id);
          },
        });
      }
    }
    for (const [id, anchor] of discussionAnchors.anchors) {
      const summary = discussionAnchors.summaries.get(id);
      const located = attachedAt(anchor);
      if (
        id === openShown?.id ||
        summary?.resolved === true ||
        anchor.original.relative_path !== path ||
        anchor.original.element?.scope !== "Element" ||
        located === null ||
        located.relative_path !== path ||
        located.revision !== revision
      ) {
        continue;
      }
      listed.push({
        key: `marker-${id}`,
        offset: located.range.start,
        kind: "marker",
        label: `Open discussion ${summary?.title ?? ""}`.trim(),
        onOpen: () => {
          openDiscussion(id);
        },
      });
    }
    const wanted = new Set<number>();
    for (const mark of listed) {
      if (wanted.size < maximumPlaces) wanted.add(mark.offset);
    }
    return { marks: listed, offsets: [...wanted] };
  }, [selected, keptCount, keptHere, openShown, discussionAnchors, revision, specification.id, path, openDiscussion]);
  const offsetsKey = offsets.join(",");
  const notShown = keptHere.filter((place) => {
    const offset = elementOffset(place);
    return offset !== null && reports.get(offset)?.visible === false;
  }).length;

  // The frame holds the tool and the places the interface set; a reloaded frame knows neither, and says so with `Ready`.
  const syncFrame = useCallback(() => {
    const target = frame.current?.contentWindow;
    if (target === null || target === undefined) return;
    postToDesignFrame(target, { name: "setTool", payload: { tool } });
    postToDesignFrame(target, {
      name: "setPlaces",
      payload: { offsets: offsetsKey === "" ? [] : offsetsKey.split(",").map(Number) },
    });
  }, [tool, offsetsKey]);
  useEffect(() => {
    syncFrame();
  }, [syncFrame, view]);
  const cancelSelection = selection.cancel;
  useEffect(() => {
    if (tool === "none") cancelSelection();
  }, [tool, cancelSelection]);

  // The tray of kept places: Ctrl+J shows or hides it; keeping another place shows it again.
  const trayShown = designMode && draftControls.draft !== null && keptCount > 0 && !trayHidden;
  const toggleTray = useCallback(() => {
    setTrayHidden((hidden) => !hidden);
  }, []);
  useAppCommand("toggle_design_tray", toggleTray, designMode && keptCount > 0);
  const keptBefore = useRef(keptCount);
  useEffect(() => {
    if (keptCount > keptBefore.current) setTrayHidden(false);
    keptBefore.current = keptCount;
  }, [keptCount]);

  // What the message handler needs is the latest at the time of the message.
  const latest = useRef({ tool, selection, syncFrame, onEscape, toggleSelect, cancelReattach, designMode, canComment });
  useLayoutEffect(() => {
    latest.current = { tool, selection, syncFrame, onEscape, toggleSelect, cancelReattach, designMode, canComment };
  });

  /** `[` or `]`: asks the frame for the parent or first child of the selected element. */
  const moveSelection = useCallback((key: string) => {
    const target = frame.current?.contentWindow;
    const open = latest.current.selection.selection;
    const direction = relativeDirection(key);
    if (target === null || target === undefined || open === null || direction === null) return;
    postToDesignFrame(target, { name: "selectRelative", payload: { offset: open.place.offset, direction } });
  }, []);

  // Messages from the frame: only from its window, and only view state comes out of the core.
  useEffect(() => {
    const onMessage = (event: MessageEvent) => {
      const shown = current.current?.view;
      if (shown === undefined || event.source === null || event.source !== frame.current?.contentWindow) return;
      checkDesignMessage(shown.view_id, event.data, latest.current.tool !== "none").then(
        (message) => {
          if (current.current?.view.view_id !== shown.view_id) return;
          const now = latest.current;
          if ("Ready" in message) {
            refreshAccounting();
            now.syncFrame();
          } else if ("Blocked" in message) {
            refreshAccounting();
          } else if ("Link" in message) {
            openLink(message.Link.link);
          } else if ("Hover" in message) {
            setHover(now.tool === "select" ? drawnBox(message.Hover.bounds) : null);
          } else if ("Pick" in message) {
            now.selection.pick(message.Pick.pick);
          } else if ("Clear" in message) {
            now.selection.clear(message.Clear.shift);
          } else if ("Boxes" in message) {
            setReports(reportsOf(message.Boxes.places));
          } else if ("Key" in message) {
            const key = message.Key;
            const plain = !key.control && !key.meta && !key.alt && !key.shift;
            if (key.key === "Escape") {
              if (now.selection.selection !== null) now.selection.cancel();
              else if (now.selection.reattachWaiting) now.cancelReattach();
              else now.onEscape();
            } else if (key.key === "F6") {
              const shell = surface.current?.closest<HTMLElement>(".shell");
              if (shell !== null && shell !== undefined) focusNextRegion(shell, key.shift ? -1 : 1);
            } else if (plain && key.key.toLowerCase() === "v") {
              if (now.designMode && now.canComment) now.toggleSelect();
            } else if (plain && relativeDirection(key.key) !== null) {
              moveSelection(key.key);
            } else if (plain && futureToolKeys.has(key.key)) {
              // The tools these keys choose arrive with their increments.
            } else {
              runForwardedShortcut({
                key: key.key,
                code: key.code,
                shiftKey: key.shift,
                altKey: key.alt,
                ctrlKey: key.control,
                metaKey: key.meta,
              });
            }
          }
          // Dropped and rejected messages are acted on by nobody.
        },
        () => undefined,
      );
    };
    window.addEventListener("message", onMessage);
    return () => {
      window.removeEventListener("message", onMessage);
    };
  }, [openLink, refreshAccounting, moveSelection]);

  // Keys pressed with the focus in the application: V chooses Select, Escape ends a selection.
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || event.nativeEvent.isComposing) {
      return;
    }
    const target = event.target;
    if (
      target instanceof Element &&
      target.closest("input, textarea, select, [contenteditable]:not([contenteditable='false']), [role='textbox']")
    ) {
      return;
    }
    if (event.key === "Escape") {
      if (selection.selection !== null) {
        event.preventDefault();
        selection.cancel();
      } else if (selection.reattachWaiting) {
        event.preventDefault();
        cancelReattach();
      }
    } else if (relativeDirection(event.key) !== null && !event.shiftKey && selection.selection !== null) {
      event.preventDefault();
      moveSelection(event.key);
    } else if (event.key.toLowerCase() === "v" && !event.shiftKey && designMode && canComment) {
      event.preventDefault();
      toggleSelect();
    }
  };

  // Entering or leaving full screen replaces the control that had the focus: keep it in the reader,
  // so Escape and the keys still reach it.
  useEffect(() => {
    if (designMode) surface.current?.focus({ preventScroll: true });
  }, [fullScreen, designMode]);

  const trustProject = useCallback(() => {
    if (projectId === null) return;
    setProjectTrust(projectId, "Trusted").then(
      () => {
        setTrustFailure(null);
      },
      (error: unknown) => {
        setTrustFailure(describeFailure(error));
      },
    );
  }, [projectId]);

  // A bar too narrow for every control folds the blocked requests and full screen into a menu
  // (REQ-178.1) and drops a device's name, so nothing is clipped.
  const bar = useRef<HTMLDivElement>(null);
  const moreAnchor = useRef<HTMLSpanElement>(null);
  const [barWidth, setBarWidth] = useState<number | null>(null);
  const [moreOpen, setMoreOpen] = useState(false);
  const [blockedOpen, setBlockedOpen] = useState(false);
  const barShown = designMode && !fullScreen;
  useLayoutEffect(() => {
    const element = bar.current;
    if (!barShown || element === null) return;
    const measure = () => {
      setBarWidth(element.getBoundingClientRect().width);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [barShown]);
  const compact = barShown && barWidth !== null && barWidth < compactBarBelow;
  const hasBlocked = accounting !== null && accounting.blocked_count > 0;
  const fullScreenLabel = fullScreen ? "Exit full screen" : "Full screen";
  const toggleFullScreen = () => {
    setFullScreen(!fullScreen);
  };
  const controls = compact ? (
    <>
      <SizeControl size={size} scale={scale} compact onChange={setSize} />
      <span ref={moreAnchor} className="design-bar-more">
        <MenuButton
          label="More design controls"
          icon={<Icon name="more" size={14} />}
          variant="toolbar"
          size="small"
          open={moreOpen}
          onOpenChange={setMoreOpen}
          actions={[
            ...(accounting !== null && hasBlocked
              ? [
                  {
                    label: `${blockedLabel(accounting)}…`,
                    onSelect: () => {
                      setBlockedOpen(true);
                    },
                  },
                ]
              : []),
            {
              label: fullScreenLabel,
              shortcut: commandShortcutLabel("toggle_design_full_screen"),
              onSelect: toggleFullScreen,
            },
          ]}
        />
      </span>
      {blockedOpen && accounting !== null && (
        <BlockedPopover
          accounting={accounting}
          anchor={moreAnchor}
          onClose={() => {
            setBlockedOpen(false);
          }}
        />
      )}
    </>
  ) : (
    <>
      <SizeControl size={size} scale={scale} onChange={setSize} />
      <IconButton
        size="small"
        label={fullScreenLabel}
        shortcut={commandShortcutLabel("toggle_design_full_screen")}
        icon={<Icon name={fullScreen ? "collapse" : "expand"} size={14} />}
        onClick={toggleFullScreen}
      />
      <BlockedRequests accounting={accounting} />
    </>
  );
  const scriptsOff = view !== null && !view.scripts;
  // The tools at the start of the bar; only who may start discussions has them (REQ-178.5).
  const tools = canComment ? (
    <IconButton
      size="small"
      label="Select"
      shortcut="V"
      icon={<Icon name="select" size={14} />}
      aria-pressed={selecting}
      onClick={toggleSelect}
    />
  ) : null;

  // Where the dialog goes: the selected element's box in the stage's own pixels.
  const frameBox = useRef<HTMLDivElement>(null);
  const [placement, setPlacement] = useState<{
    origin: { left: number; top: number };
    stage: { width: number; height: number };
    /** The width at the stage's right edge that the floating Discussions panel covers. */
    covered: number;
  } | null>(null);
  useLayoutEffect(() => {
    const measure = () => {
      const box = frameBox.current?.getBoundingClientRect();
      const area = stage.current?.getBoundingClientRect();
      if (box === undefined || area === undefined) return;
      // The Discussions panel floats over the design in design mode: the dialog and the tray stay clear of it.
      const panel = document.getElementById("shell-panel");
      const panelBox = panel === null || panel.dataset.state !== "overlay" ? null : panel.getBoundingClientRect();
      const covered = panelBox === null ? 0 : Math.max(0, Math.min(area.width, area.right - panelBox.left));
      const next = {
        origin: { left: box.left - area.left, top: box.top - area.top },
        stage: { width: area.width, height: area.height },
        covered,
      };
      setPlacement((previous) =>
        previous !== null &&
        previous.origin.left === next.origin.left &&
        previous.origin.top === next.origin.top &&
        previous.stage.width === next.stage.width &&
        previous.stage.height === next.stage.height &&
        previous.covered === next.covered
          ? previous
          : next,
      );
    };
    measure();
    const panel = document.getElementById("shell-panel");
    if (panel === null) return;
    const observer = new ResizeObserver(measure);
    observer.observe(panel);
    return () => {
      observer.disconnect();
    };
  }, [layout?.width, layout?.height, layout?.scale, room?.width, room?.height, view, designMode, fullScreen]);
  const selectedBox =
    selected === null
      ? null
      : (drawnBox(reports.get(selected.place.offset)?.bounds ?? null) ?? drawnBox(selected.place.input.details.bounds));

  return (
    <div
      ref={surface}
      className="design-surface"
      tabIndex={-1}
      data-full-screen={fullScreen || undefined}
      onKeyDown={onKeyDown}
    >
      {barShown && (
        <div ref={bar} className="design-bar">
          {tools}
          <div className="design-bar-end">{controls}</div>
        </div>
      )}
      {scriptsOff && (
        <div className="design-note" role="status">
          <span>Scripts are off until you trust this project</span>
          {trust === "Untrusted" && (
            <Button size="small" onClick={trustProject}>
              Trust…
            </Button>
          )}
        </div>
      )}
      {trustFailure !== null && (
        <InlineNotice
          title="Couldn’t trust the project"
          onDismiss={() => {
            setTrustFailure(null);
          }}
        >
          {trustFailure}
        </InlineNotice>
      )}
      {linkFailure !== null && (
        <InlineNotice
          title="Link couldn’t be opened"
          onDismiss={() => {
            setLinkFailure(null);
          }}
        >
          {linkFailure}
        </InlineNotice>
      )}
      {openInBrowserFailure !== null && (
        <InlineNotice title="Couldn’t open the design in the browser" onDismiss={dismissOpenInBrowserFailure}>
          {openInBrowserFailure}
        </InlineNotice>
      )}
      {failure !== null && <InlineNotice title="Couldn’t show the design">{failure}</InlineNotice>}
      {draftControls.failure !== null && (
        <InlineNotice title="Couldn’t keep the request" onDismiss={draftControls.dismissFailure}>
          {draftControls.failure}
        </InlineNotice>
      )}
      {selection.failure !== null && (
        <InlineNotice title="Couldn’t select the element" onDismiss={selection.dismissFailure}>
          {selection.failure}
        </InlineNotice>
      )}
      <div
        ref={stage}
        className="design-stage"
        data-fit={size.kind === "fit" || undefined}
        style={{ "--design-covered": `${String(placement?.covered ?? 0)}px` } as CSSProperties}
      >
        <span ref={linkAnchor} className="design-link-anchor" tabIndex={-1} aria-hidden="true" />
        {view !== null && layout !== null && (
          <div
            ref={frameBox}
            className="design-frame-box"
            style={{ width: layout.width * layout.scale, height: layout.height * layout.scale }}
          >
            <iframe
              key={view.view_id}
              ref={(node) => {
                frame.current = node;
                if (node?.contentWindow) markDesignFrame(node.contentWindow);
              }}
              className="design-frame"
              title={title}
              src={view.url}
              sandbox={view.scripts ? "allow-scripts" : ""}
              referrerPolicy="no-referrer"
              style={{
                width: layout.width,
                height: layout.height,
                transform: layout.scale === 1 ? undefined : `scale(${String(layout.scale)})`,
              }}
              onLoad={frameLoaded}
            />
            <PlaceOverlay marks={marks} reports={reports} hover={tool === "select" ? hover : null} scale={layout.scale} />
          </div>
        )}
        {selected !== null && view !== null && placement !== null && selectedBox !== null && layout !== null && (
          <SelectionDialog
            key={selected.draft.id}
            selection={selected}
            screenLabel={title}
            specificationId={specification.id}
            path={path}
            viewId={view.view_id}
            controls={draftControls}
            placement={{
              anchor: {
                left: placement.origin.left + selectedBox.x * layout.scale,
                top: placement.origin.top + selectedBox.y * layout.scale,
                right: placement.origin.left + (selectedBox.x + selectedBox.width) * layout.scale,
                bottom: placement.origin.top + (selectedBox.y + selectedBox.height) * layout.scale,
              },
              stage: { width: placement.stage.width - placement.covered, height: placement.stage.height },
              reservedBottom: trayShown ? trayReserve : 0,
            }}
            onCancel={() => {
              // The field that had the focus is gone: the keys stay in the application.
              selection.cancel();
              focusApp();
            }}
            onAnotherPlace={() => {
              selection.anotherPlace();
              focusApp();
            }}
            onPosted={selection.posted}
          />
        )}
        {trayShown && draftControls.draft !== null && view !== null && (
          <Tray
            key={draftControls.draft.id}
            draft={draftControls.draft}
            controls={draftControls}
            viewId={view.view_id}
            notShown={notShown}
            onPosted={selection.posted}
          />
        )}
        {designMode && fullScreen && (
          <div className="design-floating-bar">
            {tools}
            {controls}
          </div>
        )}
      </div>
      {linkPopover !== null && (
        <DesignPopover
          label="Link"
          anchor={linkAnchor}
          align="center"
          onClose={() => {
            setLinkPopover(null);
          }}
        >
          <p className="design-link-target">{linkPopover.url}</p>
          {linkPopover.kind === "external" && (
            <Button
              size="small"
              onClick={() => {
                setLinkFailure(null);
                openExternalLink(linkPopover.url).catch((error: unknown) => {
                  setLinkFailure(describeFailure(error));
                });
                setLinkPopover(null);
              }}
            >
              Open in browser
            </Button>
          )}
        </DesignPopover>
      )}
    </div>
  );
}
