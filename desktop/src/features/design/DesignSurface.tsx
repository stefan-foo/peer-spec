import { type CSSProperties, type KeyboardEvent, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { useAppCommand } from "../../app/appCommands";
import { inTextField } from "../../app/textFields";
import { usePageExport } from "../../app/usePageExport";
import { Button, InlineNotice } from "../../components";
import type {
  DesignLink,
  OwnChangeReceipt,
  ShownDesignRequest,
  SpecificationRow,
} from "../../generated/bindings";
import {
  type DesignTool,
  designRequestPlaces,
  exportDesignPicture,
  postToDesignFrame,
} from "../../ipc/design";
import { describeFailure } from "../../ipc/host";
import { setProjectTrust } from "../../ipc/projects";
import { exportDesignPdf, printDesign } from "../../ipc/pages";
import { openExternalLink } from "../../ipc/references";
import {
  useDiscussionActions,
  useDiscussionAnchors,
  useDiscussionScope,
  useOpenDiscussionId,
} from "../discussions/DiscussionsContext";
import { markDesignFrame } from "../reader/contentFrame";
import { AreaLayer } from "./AreaLayer";
import { type BarTool, DesignBar } from "./DesignBar";
import { DesignPopover } from "./DesignPopover";
import { useDesignMode } from "./DesignMode";
import { type PictureSending, closeUpClip, maximumPictures, pictureClip, withControlsHidden } from "./designPictures";
import { DesignResultLayer, useShownResult } from "./DesignResultLayer";
import { AppliedChip, steppedVariant } from "./ResultBar";
import {
  areaRegion,
  drawnBox,
  elementOffset,
  maximumPlaces,
  placePoint,
  pointAt,
  regionBox,
} from "./designSelection";
import { type DesignLayout, layoutIn } from "./designSizes";
import { placeMarks } from "./placeMarks";
import { type MarkPosition, PlaceOverlay } from "./PlaceOverlay";
import { PropertiesPanel } from "./PropertiesPanel";
import { SelectionDialog } from "./SelectionDialog";
import { sidePanelLayout } from "./sidePanel";
import { TextField } from "./TextField";
import { Tray } from "./Tray";
import { TweaksPopover } from "./TweaksPopover";
import { VersionBar } from "./VersionBar";
import { VersionHistoryPanel } from "./VersionHistoryPanel";
import { useDesignDraft } from "./useDesignDraft";
import { resultShownReason, useDesignEditing } from "./useDesignEditing";
import { useDesignResults } from "./useDesignResults";
import { relativeDirection, useDesignFrameMessages } from "./useDesignFrameMessages";
import { useDesignSelection } from "./useDesignSelection";
import { useDesignView } from "./useDesignView";
import { useProjectTrust } from "./useProjectTrust";
import { useRoom } from "./useRoom";
import { useStagePlacement } from "./useStagePlacement";
import { useVersionHistory } from "./useVersionHistory";
import { useComponentEdit } from "./useComponentEdit";

import "./design.css";

/** The radius of a point's pin, which the selection dialog keeps clear of, in the frame's CSS pixels. */
const pinRadius = 8;

/** The room the tray takes at the bottom of the stage, which the dialog keeps clear of, in CSS pixels. */
const trayReserve = 96;

/** What a clicked link in the frame asks for, when it is not a fragment (the frame scrolls those itself). */
type LinkPopover = { kind: "external"; url: string } | { kind: "other"; url: string };

/**
 * The design in its frame (SPEC-024 REQ-172.2, REQ-173, REQ-175): view only, with its scripts
 * running unless the project is not trusted. The surface registers a view with the core
 * (`useDesignView`), loads the view's URL into an opaque-origin frame (`sandbox="allow-scripts"`,
 * or an empty sandbox without scripts), scales a fixed size down to the room it has, and reloads
 * the design (a new view that replaces the old) when the shown revision changes. It trusts nothing
 * the frame says: every message goes through the core first (`useDesignFrameMessages`) and only
 * view state is acted on. A navigation the frame made despite the protocol's 204 answers shows as
 * an extra `load` event, which re-registers the view and lists "Navigation blocked" (design §4). In
 * design mode the design bar above the frame holds Select, Area, Tweaks, Undo and Redo and, at its end,
 * the size control, full screen and the blocked-requests shield (D66). Direct edits (§25) come from
 * `useDesignEditing`; the properties panel and Version history share one side panel slot. An agent's
 * pending result shows in place of the saved file with its bar (`DesignResultLayer`, REQ-229), and
 * direct edits wait until it is kept or discarded (D51).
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
  const {
    designMode,
    fullScreen,
    setFullScreen,
    size,
    setSize,
    declareViewportWidth,
    historyOpen,
    closeHistory,
    propertiesOpen,
    openProperties,
    closeProperties,
    ownChanges,
    registerExport,
    openInBrowserFailure,
    dismissOpenInBrowserFailure,
  } = useDesignMode();
  const [linkPopover, setLinkPopover] = useState<LinkPopover | null>(null);
  const [trustFailure, setTrustFailure] = useState<string | null>(null);
  const [linkFailure, setLinkFailure] = useState<string | null>(null);
  const [exporting, setExporting] = useState(false);
  const [exportFailure, setExportFailure] = useState<string | null>(null);
  const surface = useRef<HTMLDivElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const linkAnchor = useRef<HTMLSpanElement>(null);
  const frame = useRef<HTMLIFrameElement>(null);

  // The design is registered once the project's trust is known, so a trusted project loads once.
  const projectId = specification.project_id;
  const { known: projectKnown, trust } = useProjectTrust(projectId);

  const specificationId = specification.id;
  const onRegistered = useCallback(
    (registered: { declared_viewport_width: number | null }) => {
      declareViewportWidth(specificationId, path, registered.declared_viewport_width);
      setLinkPopover(null);
    },
    [declareViewportWidth, specificationId, path],
  );
  // A restore goes on the design's undo stack, which the edits below own.
  const restoredRef = useRef<(receipt: OwnChangeReceipt) => void>(() => undefined);
  const onRestored = useCallback((receipt: OwnChangeReceipt) => {
    restoredRef.current(receipt);
  }, []);
  // The kept versions of this design; a chosen one is shown read only instead of the saved file.
  const versions = useVersionHistory({ specificationId, path, revision, open: historyOpen, onRestored });
  const viewing = versions.version !== null;
  // The agent's results on this screen (REQ-229): the newest pending one is shown instead of the file.
  const designResults = useDesignResults(specificationId, path, revision);
  const newestResult = viewing ? null : (designResults.results.results[0] ?? null);
  const resultProposal = newestResult?.summary.proposal_id ?? null;
  // The alternative shown of a variation result (REQ-230.3), 1 until the person flips.
  const [chosenVariant, setChosenVariant] = useState<{ proposal: string; variant: number } | null>(null);
  const variant =
    newestResult?.variation !== "Variations"
      ? null
      : chosenVariant?.proposal === resultProposal
        ? chosenVariant.variant
        : 1;
  const showVariant = useCallback(
    (next: number) => {
      if (resultProposal !== null) setChosenVariant({ proposal: resultProposal, variant: next });
    },
    [resultProposal],
  );
  const { view, current, failure, accounting, refreshAccounting, frameLoaded, reload } = useDesignView({
    specificationId,
    path,
    revision,
    ready: projectKnown && designResults.loaded,
    trust,
    designMode,
    version: versions.version,
    proposal: resultProposal,
    variant,
    onRegistered,
  });
  // The revision on screen: a shown result's after side, where places are kept and drawn (REQ-229.3).
  const shownRevision = resultProposal !== null && view !== null ? view.revision : revision;

  const openLink = useCallback(
    (link: DesignLink) => {
      if ("Design" in link) {
        onOpenDocument(specificationId, link.Design.relative_path);
      } else if ("External" in link) {
        setLinkPopover({ kind: "external", url: link.External.url });
      } else if ("NotOpenable" in link) {
        setLinkPopover({ kind: "other", url: link.NotOpenable.url });
      }
      // A fragment link: the frame scrolls to it itself.
    },
    [specificationId, onOpenDocument],
  );

  // The room the design is shown in: the stage's padding changes with the size kind and the modes.
  const room = useRoom(stage, { insidePadding: true, remeasureOn: `${size.kind}|${String(designMode)}|${String(fullScreen)}` });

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
  const draftControls = useDesignDraft(specificationId, path, shownRevision, viewport);
  // Select is on when design mode starts, so a click selects at once.
  const [barTool, setBarTool] = useState<{ designMode: boolean; on: BarTool | null }>({ designMode, on: "select" });
  if (barTool.designMode !== designMode) setBarTool({ designMode, on: "select" });
  const activeTool = barTool.on;
  const focusApp = useCallback(() => {
    surface.current?.focus({ preventScroll: true });
  }, []);
  // A double click on the selected element edits its text, which the edits below own.
  const startTextRef = useRef<() => void>(() => undefined);
  const onDoubleClick = useCallback(() => {
    startTextRef.current();
  }, []);
  const selectionScreen = useMemo(
    () => ({ path, revision: shownRevision, viewport, node: null }),
    [path, shownRevision, viewport],
  );
  const selection = useDesignSelection({
    specificationId,
    // The variants of a result share a revision: the one shown is part of what is selected.
    scope: `${path}\u0000${shownRevision}\u0000${String(variant ?? "")}`,
    screen: selectionScreen,
    controls: draftControls,
    onPicked: focusApp,
    onDoubleClick,
  });
  // A reattachment waiting for its element takes the pointer too, in view only as well. With Area
  // the application's layer takes the pointer above the frame, which holds the inert tool.
  // A kept version is read only: no selection (REQ-240.2).
  const designTool = !viewing && designMode && canComment ? activeTool : null;
  const tool: DesignTool =
    !viewing && selection.reattachWaiting ? "select" : designTool === "select" ? "select" : designTool === "area" ? "inert" : "none";
  const drawingArea = tool === "inert";
  const [trayHidden, setTrayHidden] = useState(false);
  const toggleTool = useCallback((chosen: BarTool) => {
    setBarTool((previous) => ({ ...previous, on: previous.on === chosen ? null : chosen }));
  }, []);
  const toggleSelect = useCallback(() => {
    toggleTool("select");
  }, [toggleTool]);
  const toggleArea = useCallback(() => {
    toggleTool("area");
  }, [toggleTool]);

  // The places of the open discussion, when it is a design request: its numbers are drawn on the design.
  const openIsDesignRequest =
    openId !== null && (discussionAnchors.summaries.get(openId)?.design_request ?? null) !== null;
  const [openRequest, setOpenRequest] = useState<{ id: string; shown: ShownDesignRequest } | null>(null);
  const [requestPlacesFailure, setRequestPlacesFailure] = useState<string | null>(null);
  useEffect(() => {
    if (openId === null || !openIsDesignRequest) return;
    let active = true;
    designRequestPlaces(openId).then(
      (shown) => {
        if (!active) return;
        setRequestPlacesFailure(null);
        setOpenRequest(shown === null ? null : { id: openId, shown });
      },
      (error: unknown) => {
        if (!active) return;
        setRequestPlacesFailure(describeFailure(error));
        setOpenRequest(null);
      },
    );
    return () => {
      active = false;
    };
  }, [openId, openIsDesignRequest, discussionAnchors.anchors, revision]);

  const keptHere = useMemo(
    () =>
      draftControls.draft?.places.filter((place) => place.specification_id === specificationId && place.screen_path === path) ??
      [],
    [draftControls.draft, specificationId, path],
  );
  const keptCount = draftControls.draft?.places.length ?? 0;
  const selected = selection.selection;
  const selectedElement =
    selected === null ||
    selected.place.kind === "point" ||
    selected.place.kind === "area" ||
    selected.place.kind === "screen"
      ? null
      : selected.place;
  const selectedRegion = selected?.place.kind === "area" ? selected.place.box : null;
  const selectedPoint = selected?.place.kind === "point" ? selected.place.point : null;
  const selectedOffset = selectedElement?.offset ?? null;
  const selectedAt = useMemo<MarkPosition | null>(
    () =>
      selectedRegion !== null
        ? { area: selectedRegion }
        : selectedPoint !== null
          ? { point: selectedPoint }
          : selectedOffset !== null
            ? { offset: selectedOffset }
            : null,
    [selectedRegion, selectedPoint, selectedOffset],
  );
  const openShown = openIsDesignRequest && openRequest?.id === openId ? openRequest : null;
  const { marks, offsets } = useMemo(
    () =>
      placeMarks({
        specificationId,
        path,
        revision: shownRevision,
        viewport,
        selected: selectedAt,
        keptCount,
        keptHere,
        openShown,
        discussionAnchors,
        openDiscussion,
      }),
    [specificationId, path, shownRevision, viewport, selectedAt, keptCount, keptHere, openShown, discussionAnchors, openDiscussion],
  );
  // The shown result's outlines and the places of its bar and of the cooking markers are measured too.
  // The applied proposal whose chip's popover is open; its edits are outlined meanwhile (SPEC-034 D6).
  const [appliedOpenFor, setAppliedOpenFor] = useState<string | null>(null);
  const appliedOpen = appliedOpenFor !== null && designResults.results.applied?.summary.proposal_id === appliedOpenFor;
  const results = useShownResult(designResults.results, viewing, appliedOpen);
  const offsetsKey = [...new Set([...offsets, ...results.offsets])].slice(0, maximumPlaces).join(",");
  const titleOf = useCallback(
    (conversationId: string) => discussionAnchors.summaries.get(conversationId)?.title ?? "Earlier result",
    [discussionAnchors],
  );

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

  // Messages from the frame: only from its window, checked by the core, applied in order.
  const frameReady = useRef<{ ready: () => void; restoredPick: (offset: number) => boolean }>({
    ready: () => undefined,
    restoredPick: () => false,
  });
  const messages = useDesignFrameMessages(frame, current, {
    tool,
    selection,
    designMode,
    canComment,
    syncFrame,
    frameReady: () => {
      frameReady.current.ready();
    },
    restoredPick: (offset) => frameReady.current.restoredPick(offset),
    onEscape,
    toggleSelect,
    toggleArea,
    cancelReattach,
    refreshAccounting,
    openLink,
    shell: () => surface.current?.closest<HTMLElement>(".shell") ?? null,
    scrollKey: `${specificationId}\u0000${path}`,
  });
  const { hover, reports, moveSelection } = messages;
  const scriptsOff = view !== null && !view.scripts;
  const editing = useDesignEditing({
    specificationId,
    path,
    revision,
    frame,
    reloadView: reload,
    designMode,
    viewing,
    resultShown: results.shown !== null,
    scriptsOff,
    ownChanges,
    selection,
    keptHere,
    reports,
    openProperties,
  });
  const { edits } = editing;
  // The design system's Component actions, and Edit component arriving on its gallery (REQ-235.3).
  const components = useComponentEdit({
    projectId,
    specificationId,
    path,
    frame,
    selectedOffset,
    onOpenDocument,
  });
  useLayoutEffect(() => {
    restoredRef.current = edits.restored;
    startTextRef.current = editing.startText;
    frameReady.current = {
      ready: () => {
        edits.frameReady();
        components.frameReady();
      },
      restoredPick: edits.restoredPick,
    };
  });
  // An area is drawn only at the size it was drawn at.
  const notShown = keptHere.filter((place) => {
    const region = areaRegion(place);
    if (region !== null) return regionBox(region, viewport) === null;
    const point = placePoint(place);
    if (point !== null) return pointAt(point, viewport) === null;
    const offset = elementOffset(place);
    return offset !== null && reports.get(offset)?.visible === false;
  }).length;

  // The tray of kept places: Ctrl+J shows or hides it; keeping another place shows it again.
  const trayShown = designMode && !viewing && draftControls.draft !== null && keptCount > 0 && !trayHidden;
  const toggleTray = useCallback(() => {
    setTrayHidden((hidden) => !hidden);
  }, []);
  useAppCommand("toggle_design_tray", toggleTray, designMode && keptCount > 0);
  const keptBefore = useRef(keptCount);
  useEffect(() => {
    if (keptCount > keptBefore.current) setTrayHidden(false);
    keptBefore.current = keptCount;
  }, [keptCount]);

  // Keys pressed with the focus in the application and not in a field (design §14): Undo, Redo and
  // Delete act on the design, V chooses Select, A or R chooses pointing, Escape ends a selection. A held review decision's
  // Ctrl+Z was taken by the reader before it reaches here.
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const target = event.target;
    if (
      event.defaultPrevented ||
      event.nativeEvent.isComposing ||
      inTextField(target)
    ) {
      return;
    }
    // Select all with the focus on the surface would select the application's own text around the
    // design, which Select's clicks in the frame cannot clear.
    if ((event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey && event.key.toLowerCase() === "a") {
      event.preventDefault();
      return;
    }
    if (editing.onKey(event)) {
      event.preventDefault();
      return;
    }
    // Alt+← and Alt+→ flip the variations of the shown result, unless a selection dialog is open.
    if (
      event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.shiftKey &&
      (event.key === "ArrowLeft" || event.key === "ArrowRight") &&
      variant !== null &&
      results.shown !== null &&
      selection.selection === null
    ) {
      event.preventDefault();
      showVariant(steppedVariant(variant, event.key === "ArrowLeft" ? -1 : 1));
      return;
    }
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.key === "Escape") {
      // Escape also drops any text selection left in the application document.
      window.getSelection()?.removeAllRanges();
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
    } else if (
      (event.key.toLowerCase() === "r" || event.key.toLowerCase() === "a") &&
      !event.shiftKey &&
      designMode &&
      canComment
    ) {
      event.preventDefault();
      toggleArea();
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

  const bar = (floating: boolean) => (
    <DesignBar
      floating={floating}
      canComment={canComment}
      toolsDisabled={viewing}
      activeTool={activeTool}
      onToggleTool={toggleTool}
      size={size}
      scale={scale}
      onSizeChange={setSize}
      fullScreen={fullScreen}
      onToggleFullScreen={() => {
        setFullScreen(!fullScreen);
      }}
      accounting={accounting}
      edits={editing.bar}
      tweaksAnchor={editing.tweaks.anchor}
      applied={
        results.applied !== null && (
          <AppliedChip
            applied={results.applied}
            open={appliedOpen}
            onOpenChange={(open) => {
              setAppliedOpenFor(open ? (results.applied?.summary.proposal_id ?? null) : null);
            }}
            onChanges={openDiscussion}
          />
        )
      }
    />
  );

  // Where the dialog and the text field go: the selected element's box in the stage's own pixels.
  const frameBox = useRef<HTMLDivElement>(null);
  // A request's picture is of this screen as the window shows it when the request is sent (REQ-183),
  // with a close-up of each of its points and areas on this screen (SPEC-034 D8).
  const shown = useRef({ scale, occupied: 0, viewport });
  const readDraft = draftControls.read;
  const pictures = useCallback<PictureSending>(
    (current, send) => {
      const stageNode = stage.current;
      const box = frameBox.current;
      if (stageNode === null) return send([]);
      // No frame box (the design is not shown): an empty clip, so the message says the screen was not visible.
      const frame = box?.getBoundingClientRect() ?? new DOMRect();
      const clip = pictureClip(path, frame, stageNode.getBoundingClientRect(), shown.current.occupied, shown.current.scale);
      // The request numbers its kept places as kept and the open selection after them.
      const kept = readDraft()?.places ?? [];
      const places = [...kept, ...(current === null ? [] : [{ ...current, number: kept.length + 1 }])];
      const closeUps = places
        .filter((place) => place.specification_id === specificationId && place.screen_path === path)
        .map((place) => closeUpClip(clip, frame, shown.current.viewport, place, place.number))
        .filter((closeUp) => closeUp !== null);
      return withControlsHidden(stageNode, () => send([clip, ...closeUps].slice(0, maximumPictures)));
    },
    [path, specificationId, readDraft],
  );
  const exportPicture = async () => {
    if (view === null || exporting) return;
    setExporting(true);
    setExportFailure(null);
    const stageNode = stage.current;
    try {
      if (stageNode === null) throw new Error("The design is not visible.");
      stageNode.setAttribute("data-exporting", "");
      await pictures(null, async (clips) => {
        const clip = clips[0];
        if (clip === undefined) throw new Error("The design is not visible.");
        await exportDesignPicture(view.view_id, clip);
      });
    } catch (error: unknown) {
      setExportFailure(describeFailure(error));
    } finally {
      stageNode?.removeAttribute("data-exporting");
      setExporting(false);
    }
  };
  // The Design menu of the document bar offers PNG…, PDF… and Print… of the shown design.
  const viewId = view?.view_id ?? null;
  const page = usePageExport(
    viewId === null ? null : () => exportDesignPdf(viewId),
    viewId === null ? null : () => printDesign(viewId),
    "Couldn’t export the design",
  );
  const exportNow = useRef({ png: exportPicture, pdf: page.pdf.onSelect, print: page.print.onSelect });
  useLayoutEffect(() => {
    exportNow.current = { png: exportPicture, pdf: page.pdf.onSelect, print: page.print.onSelect };
  });
  const pngDisabled = view === null || exporting;
  const pngReason = exporting ? "Exporting the design" : null;
  const { pdf: pdfExport, print: printExport } = page;
  useEffect(() => {
    registerExport({
      png: {
        disabled: pngDisabled,
        unavailable: pngReason,
        onSelect: () => {
          void exportNow.current.png();
        },
      },
      pdf: {
        disabled: pdfExport.disabled,
        unavailable: pdfExport.unavailable,
        onSelect: () => {
          exportNow.current.pdf();
        },
      },
      print: {
        disabled: printExport.disabled,
        unavailable: printExport.unavailable,
        onSelect: () => {
          exportNow.current.print();
        },
      },
    });
  }, [registerExport, pngDisabled, pngReason, pdfExport.disabled, pdfExport.unavailable, printExport.disabled, printExport.unavailable]);
  useEffect(
    () => () => {
      registerExport(null);
    },
    [registerExport],
  );
  const placement = useStagePlacement(frameBox, stage, [
    layout?.width,
    layout?.height,
    layout?.scale,
    room?.width,
    room?.height,
    view,
    designMode,
    fullScreen,
  ]);
  const selectedBox =
    selectedRegion ??
    (selectedPoint !== null
      ? { x: selectedPoint.x - pinRadius, y: selectedPoint.y - pinRadius, width: pinRadius * 2, height: pinRadius * 2 }
      : null) ??
    (selectedElement === null
      ? null
      : (drawnBox(reports.get(selectedElement.offset)?.bounds ?? null) ?? drawnBox(selectedElement.input.details.bounds)));
  const selectedArea =
    selectedBox === null || placement === null || layout === null
      ? null
      : {
          left: placement.origin.left + selectedBox.x * layout.scale,
          top: placement.origin.top + selectedBox.y * layout.scale,
          width: selectedBox.width * layout.scale,
          height: selectedBox.height * layout.scale,
        };
  // The properties panel and Version history share the side slot, left of the floating Discussions panel.
  const propertiesShown = propertiesOpen && !viewing;
  const side =
    placement !== null && (historyOpen || propertiesShown) ? sidePanelLayout(placement.stage.width, placement.covered) : null;
  // A panel that overlays the design (too narrow to dock) leaves the design and its dialog their width.
  const occupied = side?.docked === true ? side.occupied : (placement?.covered ?? 0);
  useLayoutEffect(() => {
    shown.current = { scale, occupied, viewport };
  });

  return (
    <div
      ref={surface}
      className="design-surface"
      tabIndex={-1}
      data-full-screen={fullScreen || undefined}
      onKeyDown={onKeyDown}
    >
      {designMode && !fullScreen && bar(false)}
      {versions.version !== null && (
        <VersionBar
          recordedAt={versions.version.recordedAt}
          working={versions.working}
          restoreUnavailable={designResults.results.results.length > 0 ? resultShownReason : null}
          onBack={versions.backToCurrent}
          onRestore={versions.restore}
        />
      )}
      {scriptsOff && trust === "Untrusted" && (
        <div className="design-note">
          <Button
            size="small"
            title="Scripts in this design are off until you trust the project"
            onClick={trustProject}
          >
            Trust project…
          </Button>
        </div>
      )}
      {page.failureDialog}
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
      {requestPlacesFailure !== null && (
        <InlineNotice
          title="Couldn’t show the request’s places"
          onDismiss={() => {
            setRequestPlacesFailure(null);
          }}
        >
          {requestPlacesFailure}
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
        <InlineNotice title="Couldn’t open the design" onDismiss={dismissOpenInBrowserFailure}>
          {openInBrowserFailure}
        </InlineNotice>
      )}
      {exportFailure !== null && (
        <InlineNotice
          title="Couldn’t export the design"
          onDismiss={() => {
            setExportFailure(null);
          }}
        >
          {exportFailure}
        </InlineNotice>
      )}
      {failure !== null && <InlineNotice title="Couldn’t show the design">{failure}</InlineNotice>}
      {designResults.failure !== null && (
        <InlineNotice title="Couldn’t read your agent’s results">{designResults.failure}</InlineNotice>
      )}
      {messages.failure !== null && (
        <InlineNotice title="Couldn’t read the design" onDismiss={messages.dismissFailure}>
          {messages.failure}
        </InlineNotice>
      )}
      {draftControls.failure !== null && (
        <InlineNotice title="Couldn’t keep the request" onDismiss={draftControls.dismissFailure}>
          {draftControls.failure}
        </InlineNotice>
      )}
      {edits.failure !== null && (
        <InlineNotice title="Couldn’t change the design" onDismiss={edits.dismissFailure}>
          {edits.failure}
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
        data-side-panel={side === null ? undefined : side.docked ? "docked" : "overlay"}
        style={
          {
            "--design-covered": `${String(occupied)}px`,
            ...(side === null
              ? {}
              : { "--side-panel-width": `${String(side.width)}px`, "--side-panel-end": `${String(side.end)}px` }),
          } as CSSProperties
        }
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
            {drawingArea && (
              <AreaLayer
                scale={layout.scale}
                width={layout.width}
                height={layout.height}
                // A box or a pin always adds to the request (SPEC-034 D8).
                onDrawn={(box) => {
                  selection.selectArea(box, true);
                }}
                onPoint={(point) => {
                  messages.pointAt(point);
                }}
                onClear={selection.clear}
              />
            )}
            <PlaceOverlay
              marks={results.marks.length === 0 ? marks : [...marks, ...results.marks]}
              reports={reports}
              hover={tool === "select" ? hover : null}
              scale={layout.scale}
            />
          </div>
        )}
        {view !== null && layout !== null && placement !== null && (
          <DesignResultLayer
            cooking={results.cooking}
            stillCooking={results.stillCooking}
            shown={results.shown}
            older={results.older}
            reports={reports}
            viewport={viewport}
            scale={layout.scale}
            placement={placement}
            titleOf={titleOf}
            onChanges={openDiscussion}
            onDecided={designResults.refresh}
            variant={variant}
            onVariant={showVariant}
          />
        )}
        {selected !== null && view !== null && placement !== null && selectedArea !== null && (
          <SelectionDialog
            key={selected.draft.id}
            selection={selected}
            screenLabel={title}
            specificationId={specificationId}
            path={path}
            viewIds={() => [view.view_id]}
            controls={draftControls}
            placement={{
              anchor: {
                left: selectedArea.left,
                top: selectedArea.top,
                right: selectedArea.left + selectedArea.width,
                bottom: selectedArea.top + selectedArea.height,
              },
              stage: { width: placement.stage.width - occupied, height: placement.stage.height },
              reservedBottom: trayShown ? trayReserve : 0,
            }}
            edits={editing.elementEdits}
            onCancel={() => {
              // The field that had the focus is gone: the keys stay in the application.
              selection.cancel();
              focusApp();
            }}
            onAnotherPlace={() => {
              selection.anotherPlace();
              focusApp();
            }}
            onSelectParent={() => {
              moveSelection("[");
            }}
            onSelectChild={() => {
              moveSelection("]");
            }}
            onPosted={selection.posted}
            pictures={pictures}
            designSystem={components.designSystem}
            componentRequest={components.componentRequest}
          />
        )}
        {editing.textOpen && selectedElement?.text != null && selectedArea !== null && layout !== null && (
          <TextField
            key={selectedElement.offset}
            text={selectedElement.text}
            box={selectedArea}
            fontSize={(parseFloat(selectedElement.styles.font_size) || 16) * layout.scale}
            onApply={editing.applyText}
            onCancel={() => {
              editing.closeText();
              focusApp();
            }}
          />
        )}
        {trayShown && draftControls.draft !== null && view !== null && (
          <Tray
            key={draftControls.draft.id}
            draft={draftControls.draft}
            controls={draftControls}
            viewIds={() => [view.view_id]}
            notShown={notShown}
            onPosted={selection.posted}
            pictures={pictures}
          />
        )}
        {designMode && fullScreen && bar(true)}
        {propertiesShown && (
          <PropertiesPanel
            targets={editing.targets}
            tokens={editing.tokens}
            unavailable={editing.panelUnavailable}
            busy={edits.busy}
            actions={editing.panelActions}
            onDuplicate={editing.duplicate}
            onRemove={editing.remove}
            onClose={closeProperties}
          />
        )}
        {historyOpen && (
          <VersionHistoryPanel
            documentName={title}
            history={versions.history}
            viewed={versions.version}
            failure={versions.failure}
            onSelect={versions.select}
            onOpenDiscussion={openDiscussion}
            onClear={versions.clear}
            onClose={closeHistory}
            onDismissFailure={versions.dismissFailure}
          />
        )}
      </div>
      {editing.tweaks.open && (
        <TweaksPopover
          anchor={editing.tweaks.anchor}
          tokens={editing.tweaks.tokens}
          disabled={editing.tweaks.disabled}
          onPreview={editing.tweaks.onPreview}
          onRevert={editing.tweaks.onRevert}
          onApply={editing.tweaks.onApply}
          onClose={editing.tweaks.onClose}
        />
      )}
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
