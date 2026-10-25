import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import { commandShortcutLabel, runForwardedShortcut } from "../../app/appCommands";
import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import { Button, Icon, IconButton, InlineNotice, MenuButton } from "../../components";
import type {
  DesignLink,
  DesignView,
  DesignViewAccounting,
  ProjectRow,
  ReplacedView,
  SpecificationRow,
} from "../../generated/bindings";
import { openedProject } from "../../ipc/catalog";
import {
  checkDesignMessage,
  designViewAccounting,
  endDesignView,
  registerDesignView,
} from "../../ipc/design";
import { describeFailure } from "../../ipc/host";
import { setProjectTrust } from "../../ipc/projects";
import { openExternalLink } from "../../ipc/references";
import { BlockedPopover, BlockedRequests, blockedLabel } from "./BlockedRequests";
import { DesignPopover } from "./DesignPopover";
import { useDesignMode } from "./DesignMode";
import { type DesignLayout, type Room, layoutIn } from "./designSizes";
import { SizeControl } from "./SizeControl";

import "./design.css";

/** How often the blocked-requests count is read while a design is shown (protocol refusals send no message). */
const accountingIntervalMilliseconds = 2_000;

/** The design bar folds its controls into a menu below this width, in CSS pixels. */
const compactBarBelow = 470;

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

  // Messages from the frame: only from its window, and only view state comes out of the core.
  useEffect(() => {
    const onMessage = (event: MessageEvent) => {
      const shown = current.current?.view;
      if (shown === undefined || event.source === null || event.source !== frame.current?.contentWindow) return;
      checkDesignMessage(shown.view_id, event.data, false).then(
        (message) => {
          if (current.current?.view.view_id !== shown.view_id) return;
          if ("Ready" in message || "Blocked" in message) {
            refreshAccounting();
          } else if ("Link" in message) {
            openLink(message.Link.link);
          } else if ("Key" in message) {
            const key = message.Key;
            if (key.key === "Escape") {
              onEscape();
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
  }, [openLink, onEscape, refreshAccounting]);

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

  // Entering or leaving full screen replaces the control that had the focus: keep it in the reader,
  // so Escape and the keys still reach it.
  useEffect(() => {
    if (designMode) surface.current?.focus({ preventScroll: true });
  }, [fullScreen, designMode]);

  const layout: DesignLayout | null = room === null ? null : layoutIn(size, room);
  const scale = layout?.scale ?? 1;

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

  return (
    <div ref={surface} className="design-surface" tabIndex={-1} data-full-screen={fullScreen || undefined}>
      {barShown && (
        <div ref={bar} className="design-bar">
          {controls}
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
      <div ref={stage} className="design-stage" data-fit={size.kind === "fit" || undefined}>
        <span ref={linkAnchor} className="design-link-anchor" tabIndex={-1} aria-hidden="true" />
        {view !== null && layout !== null && (
          <div
            className="design-frame-box"
            style={{ width: layout.width * layout.scale, height: layout.height * layout.scale }}
          >
            <iframe
              key={view.view_id}
              ref={frame}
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
          </div>
        )}
        {designMode && fullScreen && <div className="design-floating-bar">{controls}</div>}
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
