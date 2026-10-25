import { type CSSProperties, type KeyboardEvent, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { useAppCommand } from "../../app/appCommands";
import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import { Button, InlineNotice } from "../../components";
import type { DesignLink, ProjectRow, ShownDesignRequest, SpecificationRow } from "../../generated/bindings";
import { openedProject } from "../../ipc/catalog";
import { type DesignTool, designRequestPlaces, postToDesignFrame } from "../../ipc/design";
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
import { DesignBar } from "./DesignBar";
import { DesignPopover } from "./DesignPopover";
import { useDesignMode } from "./DesignMode";
import { drawnBox, elementOffset } from "./designSelection";
import { type DesignLayout, type Room, layoutIn } from "./designSizes";
import { placeMarks } from "./placeMarks";
import { PlaceOverlay } from "./PlaceOverlay";
import { SelectionDialog } from "./SelectionDialog";
import { Tray } from "./Tray";
import { VersionBar } from "./VersionBar";
import { VersionHistoryPanel } from "./VersionHistoryPanel";
import { useDesignDraft } from "./useDesignDraft";
import { relativeDirection, useDesignFrameMessages } from "./useDesignFrameMessages";
import { useDesignSelection } from "./useDesignSelection";
import { useDesignView } from "./useDesignView";
import { useVersionHistory } from "./useVersionHistory";

import "./design.css";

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
 * design mode the design bar above the frame holds, at its end, the size control, full screen and
 * the blocked-requests shield (D66).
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
    openInBrowserFailure,
    dismissOpenInBrowserFailure,
  } = useDesignMode();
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

  const specificationId = specification.id;
  const onRegistered = useCallback(
    (registered: { declared_viewport_width: number | null }) => {
      declareViewportWidth(specificationId, path, registered.declared_viewport_width);
      setLinkPopover(null);
    },
    [declareViewportWidth, specificationId, path],
  );
  // The kept versions of this design; a chosen one is shown read only instead of the saved file.
  const versions = useVersionHistory({ specificationId, path, revision, open: historyOpen });
  const viewing = versions.version !== null;
  const { view, current, failure, accounting, refreshAccounting, frameLoaded } = useDesignView({
    specificationId,
    path,
    revision,
    ready: projectKnown,
    trust,
    designMode,
    version: versions.version,
    onRegistered,
  });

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
  const draftControls = useDesignDraft(specificationId, path, revision, viewport);
  // Select is on when design mode starts, so a click selects at once.
  const [selectTool, setSelectTool] = useState({ designMode, on: true });
  if (selectTool.designMode !== designMode) setSelectTool({ designMode, on: true });
  const selecting = selectTool.on;
  const focusApp = useCallback(() => {
    surface.current?.focus({ preventScroll: true });
  }, []);
  const selection = useDesignSelection({
    specificationId,
    path,
    revision,
    viewport,
    controls: draftControls,
    onPicked: focusApp,
  });
  // A reattachment waiting for its element takes the pointer too, in view only as well.
  // A kept version is read only: no selection (REQ-240.2).
  const tool: DesignTool =
    !viewing && (selection.reattachWaiting || (designMode && selecting && canComment)) ? "select" : "none";
  const [trayHidden, setTrayHidden] = useState(false);
  const toggleSelect = useCallback(() => {
    setSelectTool((previous) => ({ ...previous, on: !previous.on }));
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
      draftControls.draft?.places.filter((place) => place.specification_id === specificationId && place.screen_path === path) ??
      [],
    [draftControls.draft, specificationId, path],
  );
  const keptCount = draftControls.draft?.places.length ?? 0;
  const selected = selection.selection;
  const selectedOffset = selected?.place.offset ?? null;
  const openShown = openIsDesignRequest && openRequest?.id === openId ? openRequest : null;
  const { marks, offsets } = useMemo(
    () =>
      placeMarks({
        specificationId,
        path,
        revision,
        selectedOffset,
        keptCount,
        keptHere,
        openShown,
        discussionAnchors,
        openDiscussion,
      }),
    [specificationId, path, revision, selectedOffset, keptCount, keptHere, openShown, discussionAnchors, openDiscussion],
  );
  const offsetsKey = offsets.join(",");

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
  const messages = useDesignFrameMessages(frame, current, {
    tool,
    selection,
    designMode,
    canComment,
    syncFrame,
    onEscape,
    toggleSelect,
    cancelReattach,
    refreshAccounting,
    openLink,
    shell: () => surface.current?.closest<HTMLElement>(".shell") ?? null,
  });
  const { hover, reports, moveSelection } = messages;
  const notShown = keptHere.filter((place) => {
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

  const bar = (floating: boolean) => (
    <DesignBar
      floating={floating}
      canComment={canComment}
      toolsDisabled={viewing}
      selecting={selecting}
      onToggleSelect={toggleSelect}
      size={size}
      scale={scale}
      onSizeChange={setSize}
      fullScreen={fullScreen}
      onToggleFullScreen={() => {
        setFullScreen(!fullScreen);
      }}
      accounting={accounting}
    />
  );
  const scriptsOff = view !== null && !view.scripts;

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
      {designMode && !fullScreen && bar(false)}
      {versions.version !== null && (
        <VersionBar
          recordedAt={versions.version.recordedAt}
          working={versions.working}
          onBack={versions.backToCurrent}
          onRestore={versions.restore}
        />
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
      {selection.failure !== null && (
        <InlineNotice title="Couldn’t select the element" onDismiss={selection.dismissFailure}>
          {selection.failure}
        </InlineNotice>
      )}
      <div
        ref={stage}
        className="design-stage"
        data-fit={size.kind === "fit" || undefined}
        data-history={historyOpen || undefined}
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
            specificationId={specificationId}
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
            onSelectParent={() => {
              moveSelection("[");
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
        {designMode && fullScreen && bar(true)}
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
