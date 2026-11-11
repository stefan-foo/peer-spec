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
  type RegionPlacement,
  type RegionSide,
  type SideRegionChoice,
  clampWidth,
  effectiveLayout,
  navigatorWidth,
  oppositeSide,
  panelWidth,
} from "./windowLayout";

/** How long width changes rest before they are saved: a drag saves once, keys save after a pause. */
const widthSaveDelayMilliseconds = 400;

/** The saved layout fields this window uses. */
type SavedLayout = Pick<
  LayoutPreferences,
  "navigator_width" | "inline_chat_rail_expanded" | "discussions_panel_width"
>;

/** The core's defaults (`preferences.rs`), used outside the host and when the saved file can't be read. */
const defaultLayout: SavedLayout = {
  navigator_width: navigatorWidth.default,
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
  /** The opposite edges occupied by the side regions in this window. */
  navigatorPlacement: RegionPlacement;
  panelPlacement: RegionPlacement;
  /** The navigator is shown: beside the document and open, or opened over the content. */
  navigatorVisible: boolean;
  /** The Discussions panel is open (saved) and not set aside for now ({@link setPanelAside}). */
  panelOpen: boolean;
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
  /** Opens a navigator that floats over the content, in a narrow window (the edge hover). */
  peekNavigator: () => void;
  /** Closes a navigator that is open over the content. */
  closeNavigatorPeek: () => void;
  /** Opens or closes the panel; a panel set aside for now is shown again instead, without saving. */
  togglePanel: () => void;
  /** Opens the panel, or shows a panel set aside for now again, without saving. */
  openPanel: () => void;
  closePanel: () => void;
  /**
   * Sets an open panel aside for now, or shows it again: it is hidden without saving and without
   * collapsing an expanded thread (a viewer in full screen). Opening or toggling it shows it again;
   * until it is shown again for good (`false`), closing it only sets it aside again.
   */
  setPanelAside: (aside: boolean) => void;
  toggleExpanded: () => void;
  setExpanded: (expanded: boolean) => void;
  /** Takes a width a divider settled on: shown at once, saved after a pause. */
  commitNavigatorWidth: (width: number) => void;
  commitPanelWidth: (width: number) => void;
}

/**
 * Holds the window's layout (SPEC-015 DD-01, REQ-086): the saved choices of the presentation
 * preferences (widths, whether the panel is open), this window's own state (side placement, the
 * navigator shown or hidden, the navigator open over the content, the expanded thread), and what
 * the window's width allows of them: beside the document or, in a narrow window, over it (`effectiveLayout`, which never saves). Each choice
 * the person makes is shown at once and saved; widths are saved once a drag or a run of key
 * presses settles. A change the person asked for moves the regions with FLIP (`panelMotion`);
 * a window resize never animates. Focus on a toggle stays on the toggle of the same kind when the
 * move redraws it elsewhere (elements marked `data-focus-key`). `regions` are the elements the
 * caller draws the regions in, which the moves measure.
 */
export function useWorkspaceLayout(panelAvailable: boolean, floatPanel: boolean, regions: LayoutRegions): WorkspaceLayout {
  const [saved, setSaved] = useState<SavedLayout | null>(hasHost() ? null : defaultLayout);
  const [failure, setFailure] = useState<string | null>(null);
  const [navigatorShown, setNavigatorShown] = useState(true);
  const [panelSide, setPanelSide] = useState<RegionSide>("right");
  const [peek, setPeek] = useState(false);
  const [expanded, setExpandedState] = useState(false);
  // The panel is hidden for now (`panelAside`), and closing it only hides it for now (`panelHeld`).
  const [panelAside, setPanelAsideNow] = useState(false);
  const [panelHeld, setPanelHeld] = useState(false);
  const setPanelAside = useCallback((aside: boolean) => {
    setPanelHeld(aside);
    setPanelAsideNow(aside);
  }, []);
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
    saved === null ? null : { open: navigatorShown, width: saved.navigator_width };
  const panelChoice: SideRegionChoice | null =
    saved === null
      ? null
      : {
          open: saved.inline_chat_rail_expanded && panelAvailable,
          width: saved.discussions_panel_width,
        };
  const effective =
    navigatorChoice === null || panelChoice === null
      ? null
      : effectiveLayout(width, navigatorChoice, panelChoice, floatPanel);
  const navigatorPinnedNow = effective?.navigator.pinned ?? true;
  const navigatorVisible = navigatorPinnedNow ? navigatorShown : peek;
  // An overlay closes when the navigator fits beside the document again, so it is not open behind the column.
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

  const movePanel = useCallback((side: RegionSide) => {
    if (side === panelSide) return;
    move();
    setPanelSide(side);
  }, [move, panelSide]);
  const moveNavigator = useCallback((side: RegionSide) => {
    movePanel(oppositeSide(side));
  }, [movePanel]);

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

  const setPanelOpen = useCallback(
    (open: boolean) => {
      if (saved === null) return;
      const savedOpen = saved.inline_chat_rail_expanded;
      // Closing a held panel sets it aside again: leaving full screen shows it as it was saved.
      if (panelHeld && savedOpen && !open) {
        if (panelAside) return;
        move();
        setPanelAsideNow(true);
        return;
      }
      if (savedOpen === open && !(open && panelAside)) return;
      move();
      setPanelAsideNow(false);
      // Showing a panel set aside again is not a new choice to save.
      if (savedOpen === open) return;
      setSaved({ ...saved, inline_chat_rail_expanded: open });
      if (!open) setExpandedState(false);
      save({ inline_chat_rail_expanded: open });
    },
    [saved, panelAside, panelHeld, move, save],
  );
  const togglePanel = useCallback(() => {
    if (saved !== null) setPanelOpen(!saved.inline_chat_rail_expanded || panelAside);
  }, [saved, panelAside, setPanelOpen]);
  const openPanel = useCallback(() => {
    setPanelOpen(true);
  }, [setPanelOpen]);
  const closePanel = useCallback(() => {
    setPanelOpen(false);
  }, [setPanelOpen]);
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
    navigatorPlacement: { side: oppositeSide(panelSide), onMove: moveNavigator },
    panelPlacement: { side: panelSide, onMove: movePanel },
    navigatorVisible,
    panelOpen: (saved?.inline_chat_rail_expanded ?? false) && panelAvailable && !panelAside,
    expanded,
    panelAvailable,
    failure,
    dismissFailure,
    windowWidth: width,
    toggleNavigator,
    peekNavigator,
    closeNavigatorPeek,
    togglePanel,
    openPanel,
    closePanel,
    setPanelAside,
    toggleExpanded,
    setExpanded,
    commitNavigatorWidth,
    commitPanelWidth,
  };
}
