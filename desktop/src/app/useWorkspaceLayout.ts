import {
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import { type LayoutPreferences, layoutPreferencesOf, updateLayoutPreferences } from "../ipc/catalog";
import { describeFailure, hasHost } from "../ipc/host";
import { type MoveDuration, type RegionPositions, first, play } from "./panelMotion";
import { usePresentationPreferences } from "./usePresentationPreferences";
import {
  type EffectiveLayout,
  type SideRegionChoice,
  clampWidth,
  effectiveLayout,
  navigatorWidth,
  panelWidth,
} from "./windowLayout";

/** How long width changes rest before they are saved: a drag saves once, keys save after a pause. */
const widthSaveDelayMilliseconds = 400;

/** The saved layout fields this window uses. */
type SavedLayout = Pick<
  LayoutPreferences,
  | "navigator_pinned"
  | "navigator_width"
  | "inline_chat_rail_docked"
  | "inline_chat_rail_expanded"
  | "discussions_panel_width"
>;

/** The core's defaults (`preferences.rs`), used outside the host and when the saved file can't be read. */
const defaultLayout: SavedLayout = {
  navigator_pinned: true,
  navigator_width: navigatorWidth.default,
  inline_chat_rail_docked: true,
  inline_chat_rail_expanded: true,
  discussions_panel_width: panelWidth.default,
};

function subscribeToResize(onChange: () => void): () => void {
  window.addEventListener("resize", onChange);
  return () => {
    window.removeEventListener("resize", onChange);
  };
}

function windowWidth(): number {
  return window.innerWidth;
}

/** The elements whose moves are animated, in document order (an ancestor before its descendants). */
export interface LayoutRegions {
  navigator: RefObject<HTMLDivElement | null>;
  main: RefObject<HTMLDivElement | null>;
  panel: RefObject<HTMLElement | null>;
}

/** The window's layout state and what changes it (SPEC-015 DD-01). */
export interface WorkspaceLayout {
  /** The side regions this window's width allows; `null` until the saved layout was read. */
  effective: EffectiveLayout | null;
  /** The navigator is shown: pinned and open, or opened over the content. */
  navigatorVisible: boolean;
  /** The saved choice: the navigator is pinned. */
  navigatorPinned: boolean;
  /** The Discussions panel is open (saved). */
  panelOpen: boolean;
  /** The saved choice: the panel is pinned. */
  panelPinned: boolean;
  /** The open thread takes the document area (REQ-086.4). */
  expanded: boolean;
  /** The window shows a specification, so it has a panel. */
  panelAvailable: boolean;
  /** Why the saved layout could not be read or saved, or `null`. */
  failure: string | null;
  dismissFailure: () => void;
  /** The window's width, which the dividers limit their drags with. */
  windowWidth: number;
  toggleNavigator: () => void;
  /** Opens an unpinned navigator over the content (the edge hover). */
  peekNavigator: () => void;
  /** Closes an unpinned navigator that is open over the content. */
  closeNavigatorPeek: () => void;
  setNavigatorPinned: (pinned: boolean) => void;
  togglePanel: () => void;
  openPanel: () => void;
  closePanel: () => void;
  setPanelPinned: (pinned: boolean) => void;
  /** Floats the panel without changing the saved pin, and gives it back (design mode, SPEC-024 REQ-178.6). */
  floatPanel: (floated: boolean) => void;
  toggleExpanded: () => void;
  setExpanded: (expanded: boolean) => void;
  /** Takes a width a divider settled on: shown at once, saved after a pause. */
  commitNavigatorWidth: (width: number) => void;
  commitPanelWidth: (width: number) => void;
}

/**
 * Holds the window's layout (SPEC-015 DD-01, REQ-086): the saved choices of the presentation
 * preferences (pins, widths, whether the panel is open), this window's own state (the pinned
 * navigator shown or hidden, the unpinned navigator open over the content, the expanded thread),
 * and what the window's width allows of them (`effectiveLayout`, which never saves). Each choice
 * the person makes is shown at once and saved; widths are saved once a drag or a run of key
 * presses settles. A change the person asked for moves the regions with FLIP (`panelMotion`);
 * a window resize never animates. Focus on a toggle stays on the toggle of the same kind when the
 * move redraws it elsewhere (elements marked `data-focus-key`). `regions` are the elements the
 * caller draws the regions in, which the moves measure.
 */
export function useWorkspaceLayout(panelAvailable: boolean, regions: LayoutRegions): WorkspaceLayout {
  const [saved, setSaved] = useState<SavedLayout | null>(hasHost() ? null : defaultLayout);
  const [failure, setFailure] = useState<string | null>(null);
  const [navigatorShown, setNavigatorShown] = useState(true);
  const [peek, setPeek] = useState(false);
  const [expanded, setExpandedState] = useState(false);
  const [panelFloated, setPanelFloated] = useState(false);
  const width = useSyncExternalStore(subscribeToResize, windowWidth);
  const { navigator: navigatorRegion, main: mainRegion, panel: panelRegion } = regions;
  const pendingMove = useRef<{
    positions: RegionPositions;
    duration: MoveDuration;
    focusKey: string | null;
  } | null>(null);
  const pendingWidths = useRef<Partial<SavedLayout>>({});
  const widthTimer = useRef<number | null>(null);

  usePresentationPreferences(
    (preferences) => {
      const layout = layoutPreferencesOf(preferences);
      setSaved({ ...layout, ...pendingWidths.current });
    },
    (description) => {
      setFailure(`The window layout could not be read, so the default layout is shown: ${description}`);
      setSaved((existing) => existing ?? defaultLayout);
    },
  );

  const save = useCallback((change: Partial<SavedLayout>) => {
    if (!hasHost()) return;
    updateLayoutPreferences(change).catch((error: unknown) => {
      setFailure(`The window layout could not be saved: ${describeFailure(error)}`);
    });
  }, []);
  useEffect(
    () => () => {
      if (widthTimer.current !== null) window.clearTimeout(widthTimer.current);
    },
    [],
  );

  const navigatorChoice: SideRegionChoice | null =
    saved === null
      ? null
      : { pinned: saved.navigator_pinned, open: navigatorShown, width: saved.navigator_width };
  const panelChoice: SideRegionChoice | null =
    saved === null
      ? null
      : {
          pinned: saved.inline_chat_rail_docked,
          open: saved.inline_chat_rail_expanded && panelAvailable,
          width: saved.discussions_panel_width,
        };
  const effective =
    navigatorChoice === null || panelChoice === null
      ? null
      : effectiveLayout(width, navigatorChoice, panelChoice, panelFloated);
  const navigatorPinnedNow = effective?.navigator.pinned ?? true;
  const navigatorVisible = navigatorPinnedNow ? navigatorShown : peek;
  // An overlay closes when the navigator is pinned again, so it is not open behind the column.
  if (navigatorPinnedNow && peek) setPeek(false);
  if (!panelAvailable && expanded) setExpandedState(false);

  /** Notes where the regions are drawn before a change the person asked for, so it animates. */
  const move = useCallback(
    (duration: MoveDuration = "--dur-panel") => {
      const active = document.activeElement;
      const focusKey = active instanceof HTMLElement ? (active.dataset["focusKey"] ?? null) : null;
      pendingMove.current = {
        positions: first([navigatorRegion.current, mainRegion.current, panelRegion.current]),
        duration,
        focusKey,
      };
    },
    [navigatorRegion, mainRegion, panelRegion],
  );
  useLayoutEffect(() => {
    const pending = pendingMove.current;
    if (pending === null) return;
    pendingMove.current = null;
    play(pending.positions, pending.duration);
    if (
      pending.focusKey !== null &&
      !(
        document.activeElement instanceof HTMLElement &&
        document.activeElement.dataset["focusKey"] === pending.focusKey
      )
    ) {
      const candidates = document.querySelectorAll<HTMLElement>(`[data-focus-key="${pending.focusKey}"]`);
      const visible = Array.from(candidates).find(
        (element) => element.closest("[inert], [data-hidden-region]") === null,
      );
      visible?.focus({ preventScroll: true });
    }
  });

  const toggleNavigator = useCallback(() => {
    move();
    if (navigatorPinnedNow) setNavigatorShown((shown) => !shown);
    else setPeek((open) => !open);
  }, [move, navigatorPinnedNow]);
  const peekNavigator = useCallback(() => {
    if (navigatorPinnedNow) return;
    move();
    setPeek(true);
  }, [move, navigatorPinnedNow]);
  const closeNavigatorPeek = useCallback(() => {
    move();
    setPeek(false);
  }, [move]);
  const setNavigatorPinned = useCallback(
    (pinned: boolean) => {
      move();
      setSaved((existing) => (existing === null ? existing : { ...existing, navigator_pinned: pinned }));
      setNavigatorShown(true);
      setPeek(false);
      save({ navigator_pinned: pinned });
    },
    [move, save],
  );

  const setPanelOpen = useCallback(
    (open: boolean) => {
      if (saved === null || saved.inline_chat_rail_expanded === open) return;
      move();
      setSaved({ ...saved, inline_chat_rail_expanded: open });
      if (!open) setExpandedState(false);
      save({ inline_chat_rail_expanded: open });
    },
    [saved, move, save],
  );
  const togglePanel = useCallback(() => {
    if (saved !== null) setPanelOpen(!saved.inline_chat_rail_expanded);
  }, [saved, setPanelOpen]);
  const openPanel = useCallback(() => {
    setPanelOpen(true);
  }, [setPanelOpen]);
  const closePanel = useCallback(() => {
    setPanelOpen(false);
  }, [setPanelOpen]);
  const setPanelPinned = useCallback(
    (pinned: boolean) => {
      move();
      setSaved((existing) =>
        existing === null
          ? existing
          : { ...existing, inline_chat_rail_docked: pinned, inline_chat_rail_expanded: true },
      );
      save({ inline_chat_rail_docked: pinned, inline_chat_rail_expanded: true });
    },
    [move, save],
  );
  const floatPanel = useCallback(
    (floated: boolean) => {
      if (floated === panelFloated) return;
      move();
      setPanelFloated(floated);
    },
    [panelFloated, move],
  );
  const setExpanded = useCallback(
    (next: boolean) => {
      if (next === expanded) return;
      move("--dur-slow");
      setExpandedState(next);
    },
    [expanded, move],
  );
  const toggleExpanded = useCallback(() => {
    setExpanded(!expanded);
  }, [expanded, setExpanded]);

  const commitWidth = useCallback(
    (field: "navigator_width" | "discussions_panel_width", value: number) => {
      const limits = field === "navigator_width" ? navigatorWidth : panelWidth;
      const next = Math.round(clampWidth(value, limits));
      setSaved((existing) => (existing === null ? existing : { ...existing, [field]: next }));
      pendingWidths.current = { ...pendingWidths.current, [field]: next };
      if (widthTimer.current !== null) window.clearTimeout(widthTimer.current);
      widthTimer.current = window.setTimeout(() => {
        widthTimer.current = null;
        const change = pendingWidths.current;
        pendingWidths.current = {};
        save(change);
      }, widthSaveDelayMilliseconds);
    },
    [save],
  );
  const commitNavigatorWidth = useCallback(
    (value: number) => {
      commitWidth("navigator_width", value);
    },
    [commitWidth],
  );
  const commitPanelWidth = useCallback(
    (value: number) => {
      commitWidth("discussions_panel_width", value);
    },
    [commitWidth],
  );
  const dismissFailure = useCallback(() => {
    setFailure(null);
  }, []);

  return {
    effective,
    navigatorVisible,
    navigatorPinned: saved?.navigator_pinned ?? true,
    panelOpen: (saved?.inline_chat_rail_expanded ?? false) && panelAvailable,
    panelPinned: saved?.inline_chat_rail_docked ?? true,
    expanded,
    panelAvailable,
    failure,
    dismissFailure,
    windowWidth: width,
    toggleNavigator,
    peekNavigator,
    closeNavigatorPeek,
    setNavigatorPinned,
    togglePanel,
    openPanel,
    closePanel,
    setPanelPinned,
    floatPanel,
    toggleExpanded,
    setExpanded,
    commitNavigatorWidth,
    commitPanelWidth,
  };
}
