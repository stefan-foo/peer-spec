import { type ReactNode, createContext, useCallback, useContext, useMemo, useState } from "react";

import { useAppCommand } from "../../app/appCommands";
import type { PageExportAction } from "../../app/usePageExport";
import { openDesignInBrowser } from "../../ipc/design";
import { describeFailure } from "../../ipc/host";
import { useSharing } from "../collaboration/useSharing";
import { useReaderControls } from "../reader/ReaderControls";
import type { DocumentKey } from "../reader/readerState";
import { type DesignSize, declaredWidthSize, fitWidth } from "./designSizes";
import { type UndoStack, emptyUndoStack } from "./undoStack";

/** What the document bar, the shell and the reader share about the shown design (SPEC-024 REQ-174, REQ-175). */
export interface DesignMode {
  /** The shown document is a design in Read: the button offers Design (or Done). */
  available: boolean;
  /** Design mode is on for the shown design: the design bar shows. */
  designMode: boolean;
  /** Full screen is on: the navigator, document bar and Discussions panel are hidden. */
  fullScreen: boolean;
  enter: () => void;
  /** Leaves design mode, and full screen with it. */
  done: () => void;
  setFullScreen: (on: boolean) => void;
  /** Prepares a checked HTML link's destination for the reader's normal document selection. */
  followLink: (target: DocumentKey, fragment: string | null) => void;
  /** The browser fragment requested by the link to the shown design. */
  linkedFragment: string | null;
  /** Point starts on when entering Design mode from the document bar. */
  startsWithPoint: boolean;
  /**
   * The size of the shown design (REQ-175.2): the one chosen for it while the app runs, in view
   * only too; else the width its viewport meta declares; else the size last used in its
   * specification; else Fit width.
   */
  size: DesignSize;
  setSize: (size: DesignSize) => void;
  /**
   * Whether the person makes own changes to the shown design: direct edits, Tweaks, Undo, Redo and
   * Version history (D60). `unavailable` says why not on a guest's device; both are off while the
   * sharing is not known yet.
   */
  ownChanges: { available: boolean; unavailable: string | null };
  /**
   * The shown design has a Version history: it is a design in Read and this device is not a guest of
   * its specification (D60); Version history… is in the Design menu only then.
   */
  historyAvailable: boolean;
  /**
   * The Version history panel is open for the shown design. It shares one place at the stage's right
   * edge with the properties panel: opening one closes the other.
   */
  historyOpen: boolean;
  /** Opens the panel, or closes it when it is open (Version history… and Ctrl+Shift+H). */
  toggleHistory: () => void;
  closeHistory: () => void;
  /** The properties panel is open (design mode only, REQ-180.2). */
  propertiesOpen: boolean;
  /** Opens the properties panel, or closes it when it is open (Ctrl+Backslash, Cmd+Backslash). */
  toggleProperties: () => void;
  /** Opens the properties panel (Style in the selection menu). */
  openProperties: () => void;
  closeProperties: () => void;
  /** The undo stack of a design, kept while the app runs (design §14). */
  undoStack: (specificationId: string, path: string) => UndoStack;
  updateUndoStack: (specificationId: string, path: string, update: (stack: UndoStack) => UndoStack) => void;
  /** Opens the shown design's saved file in the default web browser (the Design menu). */
  openInBrowser: () => void;
  /**
   * The shown design’s export (the Design menu’s Export), registered by its surface; `null` while no
   * surface shows a design, so the menu has no Export then.
   */
  designExport: DesignExport | null;
  registerExport: (entries: DesignExport | null) => void;
  /** Why opening the saved design failed, or `null`; the design surface shows it. */
  openInBrowserFailure: string | null;
  dismissOpenInBrowserFailure: () => void;
  /** Records the viewport width a design declares (`null` when it declares none), as its view registers. */
  declareViewportWidth: (specificationId: string, path: string, width: number | null) => void;
  /**
   * The size any design opens at, shown or not, by the rule of `size` (REQ-175.2, D66): the one
   * chosen for it while the app runs, else `declaredWidth`, else the size last used in its
   * specification, else Fit width. A rendered review starts at it (REQ-186.1).
   */
  sizeFor: (specificationId: string, path: string, declaredWidth: number | null) => DesignSize;
  /**
   * Edit component (REQ-235.3, D52): the next time the design system's gallery `edit` names is
   * shown, design mode starts on it and its design surface selects the component's element with
   * the request dialog open. The caller opens the gallery.
   */
  editComponent: (edit: ComponentEdit) => void;
  /** The component edit waiting for the shown design to select it, or `null`. */
  componentEdit: ComponentEdit | null;
  /** The shown design selected the component (or gave up): the edit is no longer waiting. */
  takeComponentEdit: () => void;
}

/** The ways of exporting the shown design, which its surface registers for the Design menu (SPEC-034 D9). */
export interface DesignExport {
  /** PNG…: the picture of the design as the window shows it. */
  png: PageExportAction;
  pdf: PageExportAction;
  print: PageExportAction;
}

/** A component to select in the design system's gallery for Edit component (REQ-235.3). */
export interface ComponentEdit {
  specificationId: string;
  path: string;
  /** The gallery element's place (`data-ps-at`). */
  offset: number;
  /** The component's tag, which the request names. */
  tag: string;
}

const DesignModeContext = createContext<DesignMode | null>(null);

function keyOf(document: { specificationId: string; path: string }): string {
  return `${document.specificationId}\u0000${document.path}`;
}

/** Which panel holds the stage's right edge: Version history or the properties panel. */
type SidePanel = "history" | "properties";

/**
 * Owns the design state of the window: which design is in design mode, full screen, each design's
 * size, the panel at the stage's right edge and each design's undo stack. Design mode and full
 * screen belong to one design in Read; showing another document, or the design's source, leaves
 * them (as pointer mode does). Registers the full screen, Version history and properties panel
 * commands of the keymap. Sizes and undo stacks are interface state like the reader's view state:
 * they last while the app runs.
 */
export function DesignModeProvider({ children }: { children: ReactNode }) {
  const { document, mode, setMode } = useReaderControls();
  const shown = document?.kind === "Design" && mode === "read" ? keyOf(document.key) : null;
  const [active, setActive] = useState<{ key: string; fullScreen: boolean; startsWithPoint: boolean } | null>(null);
  const [link, setLink] = useState<{
    key: string;
    fragment: string | null;
    design: { fullScreen: boolean } | null;
  } | null>(null);
  const [sizes, setSizes] = useState<ReadonlyMap<string, DesignSize>>(new Map());
  const [lastSizes, setLastSizes] = useState<ReadonlyMap<string, DesignSize>>(new Map());
  const [declaredWidths, setDeclaredWidths] = useState<ReadonlyMap<string, number>>(new Map());

  const [sidePanel, setSidePanel] = useState<{ key: string; kind: SidePanel } | null>(null);
  const [undoStacks, setUndoStacks] = useState<ReadonlyMap<string, UndoStack>>(new Map());

  // Edit component waits for the gallery to be shown, and starts design mode on it.
  const [pendingEdit, setPendingEdit] = useState<{ key: string; edit: ComponentEdit } | null>(null);

  // Design links carry Interact forward. Other document and source choices end Design mode.
  const linked = link?.key === shown ? link : null;
  const [shownScope, setShownScope] = useState(shown);
  if (shownScope !== shown) {
    setShownScope(shown);
    if (shown !== null && pendingEdit?.key === shown) {
      setActive({ key: shown, fullScreen: false, startsWithPoint: true });
    } else if (linked?.design != null) {
      setActive({ key: linked.key, fullScreen: linked.design.fullScreen, startsWithPoint: false });
    } else {
      setActive(null);
    }
    if (link !== null && linked === null) setLink(null);
    // Another design shown instead of the gallery: the edit no longer waits.
    if (shown !== null && pendingEdit !== null && pendingEdit.key !== shown) setPendingEdit(null);
    setSidePanel(null);
  }

  const designMode = shown !== null && active?.key === shown;
  const fullScreen = designMode && active.fullScreen;
  const startsWithPoint = !designMode || active.startsWithPoint;
  const linkedFragment = linked?.fragment ?? null;
  const followLink = useCallback(
    (target: DocumentKey, fragment: string | null) => {
      setMode("read", target);
      setLink({ key: keyOf(target), fragment, design: designMode ? { fullScreen } : null });
    },
    [designMode, fullScreen, setMode],
  );

  const enter = useCallback(() => {
    if (document?.kind !== "Design") return;
    setMode("read");
    setActive({ key: keyOf(document.key), fullScreen: false, startsWithPoint: true });
  }, [document, setMode]);
  const done = useCallback(() => {
    setActive(null);
  }, []);
  const setFullScreen = useCallback(
    (on: boolean) => {
      setActive((current) => (current !== null && current.key === shown ? { ...current, fullScreen: on } : current));
    },
    [shown],
  );
  const toggleFullScreen = useCallback(() => {
    setFullScreen(!fullScreen);
  }, [setFullScreen, fullScreen]);
  useAppCommand("toggle_design_full_screen", toggleFullScreen, designMode);

  // A guest makes no own changes and has no Version history, Undo or Restore (D60, REQ-240.6);
  // none is offered until the sharing is known.
  const sharing = useSharing(document?.key.specificationId ?? null).sharing;
  const sharingKnown = sharing !== null;
  const guest = sharing !== null && sharing.replica !== null;
  const ownChanges = useMemo(
    () => ({ available: sharingKnown && !guest, unavailable: guest ? "Not available for guests" : null }),
    [sharingKnown, guest],
  );
  const historyAvailable = shown !== null && ownChanges.available;
  const historyOpen = historyAvailable && sidePanel?.key === shown && sidePanel.kind === "history";
  const propertiesOpen = designMode && sidePanel?.key === shown && sidePanel.kind === "properties";
  const toggleSidePanel = useCallback(
    (kind: SidePanel) => {
      setSidePanel((current) =>
        shown === null || (current?.key === shown && current.kind === kind) ? null : { key: shown, kind },
      );
    },
    [shown],
  );
  const toggleHistory = useCallback(() => {
    toggleSidePanel("history");
  }, [toggleSidePanel]);
  const toggleProperties = useCallback(() => {
    toggleSidePanel("properties");
  }, [toggleSidePanel]);
  const openProperties = useCallback(() => {
    if (shown !== null) setSidePanel({ key: shown, kind: "properties" });
  }, [shown]);
  const closeHistory = useCallback(() => {
    setSidePanel((current) => (current?.kind === "history" ? null : current));
  }, []);
  const closeProperties = useCallback(() => {
    setSidePanel((current) => (current?.kind === "properties" ? null : current));
  }, []);
  useAppCommand("version_history", toggleHistory, historyAvailable);
  useAppCommand("design_properties", toggleProperties, designMode);

  const undoStack = useCallback(
    (specification: string, path: string) =>
      undoStacks.get(keyOf({ specificationId: specification, path })) ?? emptyUndoStack,
    [undoStacks],
  );
  const updateUndoStack = useCallback(
    (specification: string, path: string, update: (stack: UndoStack) => UndoStack) => {
      const key = keyOf({ specificationId: specification, path });
      setUndoStacks((current) => new Map(current).set(key, update(current.get(key) ?? emptyUndoStack)));
    },
    [],
  );

  const [designExport, registerExport] = useState<DesignExport | null>(null);
  const [openInBrowserFailure, setOpenInBrowserFailure] = useState<string | null>(null);
  const openInBrowser = useCallback(() => {
    if (document?.kind !== "Design") return;
    setOpenInBrowserFailure(null);
    openDesignInBrowser(document.key.specificationId, document.key.path).catch((error: unknown) => {
      setOpenInBrowserFailure(describeFailure(error));
    });
  }, [document]);
  const dismissOpenInBrowserFailure = useCallback(() => {
    setOpenInBrowserFailure(null);
  }, []);

  const specificationId = document?.key.specificationId;
  const sizeFor = useCallback(
    (specification: string, path: string, width: number | null) =>
      sizes.get(keyOf({ specificationId: specification, path })) ??
      (width === null ? null : declaredWidthSize(width)) ??
      lastSizes.get(specification) ??
      fitWidth,
    [sizes, lastSizes],
  );
  const size =
    shown === null || document === null
      ? fitWidth
      : sizeFor(document.key.specificationId, document.key.path, declaredWidths.get(shown) ?? null);
  const setSize = useCallback(
    (next: DesignSize) => {
      if (shown === null || specificationId === undefined) return;
      setSizes((current) => new Map(current).set(shown, next));
      setLastSizes((current) => new Map(current).set(specificationId, next));
    },
    [shown, specificationId],
  );
  const declareViewportWidth = useCallback((specification: string, path: string, width: number | null) => {
    const key = keyOf({ specificationId: specification, path });
    setDeclaredWidths((current) => {
      if (current.get(key) === (width ?? undefined)) return current;
      const next = new Map(current);
      if (width === null) next.delete(key);
      else next.set(key, width);
      return next;
    });
  }, []);

  const editComponent = useCallback(
    (edit: ComponentEdit) => {
      const key = keyOf(edit);
      setPendingEdit({ key, edit });
      // Already shown: design mode starts here.
      if (key === shown) setActive({ key, fullScreen: false, startsWithPoint: true });
    },
    [shown],
  );
  const componentEdit = pendingEdit !== null && pendingEdit.key === shown && designMode ? pendingEdit.edit : null;
  const takeComponentEdit = useCallback(() => {
    setPendingEdit(null);
  }, []);

  const value = useMemo<DesignMode>(
    () => ({
      available: shown !== null,
      designMode,
      fullScreen,
      enter,
      done,
      setFullScreen,
      followLink,
      linkedFragment,
      startsWithPoint,
      size,
      setSize,
      ownChanges,
      historyAvailable,
      historyOpen,
      toggleHistory,
      closeHistory,
      propertiesOpen,
      toggleProperties,
      openProperties,
      closeProperties,
      undoStack,
      updateUndoStack,
      openInBrowser,
      designExport,
      registerExport,
      openInBrowserFailure,
      dismissOpenInBrowserFailure,
      declareViewportWidth,
      sizeFor,
      editComponent,
      componentEdit,
      takeComponentEdit,
    }),
    [
      editComponent,
      componentEdit,
      takeComponentEdit,
      shown,
      designMode,
      fullScreen,
      enter,
      done,
      setFullScreen,
      followLink,
      linkedFragment,
      startsWithPoint,
      size,
      setSize,
      ownChanges,
      historyAvailable,
      historyOpen,
      toggleHistory,
      closeHistory,
      propertiesOpen,
      toggleProperties,
      openProperties,
      closeProperties,
      undoStack,
      updateUndoStack,
      openInBrowser,
      designExport,
      registerExport,
      openInBrowserFailure,
      dismissOpenInBrowserFailure,
      declareViewportWidth,
      sizeFor,
    ],
  );
  return <DesignModeContext.Provider value={value}>{children}</DesignModeContext.Provider>;
}

/**
 * The size a design opens at ({@link DesignMode.sizeFor}). A detached discussion window has no
 * design mode, so there it is the declared width's size, else Fit width.
 */
export function useDesignSizeFor(): DesignMode["sizeFor"] {
  const mode = useContext(DesignModeContext);
  return useCallback(
    (specificationId: string, path: string, width: number | null) =>
      mode?.sizeFor(specificationId, path, width) ?? (width === null ? null : declaredWidthSize(width)) ?? fitWidth,
    [mode],
  );
}

/** The shown design's state; use inside a {@link DesignModeProvider}. */
export function useDesignMode(): DesignMode {
  const value = useContext(DesignModeContext);
  if (value === null) {
    throw new Error("useDesignMode needs a DesignModeProvider");
  }
  return value;
}
