import { type KeyboardEvent, type RefObject, useCallback, useMemo, useRef, useState } from "react";

import type { CustomProperty, DesignEditElement, DesignPlace } from "../../generated/bindings";
import { currentPlatform } from "../../theme/platform";
import type { BarEdits } from "./DesignBar";
import type { PanelProperty } from "./designValues";
import type { PlaceReports } from "./PlaceOverlay";
import type { PanelTarget, PanelValueActions } from "./PropertiesPanel";
import type { ElementEdits } from "./SelectionMenu";
import { useDesignEdits } from "./useDesignEdits";
import type { DesignSelectionControls } from "./useDesignSelection";
import { elementOf, elementOffset } from "./designSelection";

/** Why Style, Text and Tweaks are off while the design's scripts are (REQ-180.8, D24). */
const scriptsOffReason = "Scripts are off until you trust this project";

/** Why Text and Remove are off on an element the design's script made or the browser added (REQ-179.4). */
const standInEditReason = "Made by the design’s script; ask the agent";

/** Why every direct edit, Undo, Redo and Restore is off while the screen shows an agent's result (D51). */
export const resultShownReason = "Keep or discard the result first";

/** The element a direct edit names (design §25): a stand-in carries its reason, and the core refuses it. */
interface EditTarget extends PanelTarget {
  element: DesignEditElement;
}

/** Where a token's own change is written: the design, or the stylesheet that declares it. */
function writtenFile(token: CustomProperty, design: string): string {
  const { source } = token;
  if (source === "Design" || "Outside" in source) return design;
  if ("Specification" in source) return source.Specification.relative_path;
  // The design system's file is in another specification: it is never the design itself.
  return `${source.DesignSystem.specification_id}/${source.DesignSystem.relative_path}`;
}

/**
 * The direct edits of one shown design (SPEC-024 REQ-180, design §14, §25), as the surface needs
 * them: the elements the properties panel edits (the open selection first, then the places kept on
 * this design at the revision on screen), the panel's and Tweaks' previews and writes, Style and
 * Text of the selection menu, the text field's state, the design bar's Tweaks, Undo and Redo, and the
 * design keys Undo, Redo (Ctrl+Y too outside macOS), Delete and Backspace. Every control is off with
 * its reason for a guest (D60), while the screen shows an agent's result (D51) and while the design's
 * scripts are off (REQ-180.8).
 */
export function useDesignEditing({
  specificationId,
  path,
  revision,
  frame,
  reloadView,
  designMode,
  viewing,
  resultShown,
  scriptsOff,
  ownChanges,
  selection,
  keptHere,
  reports,
  openProperties,
}: {
  specificationId: string;
  path: string;
  revision: string;
  frame: RefObject<HTMLIFrameElement | null>;
  reloadView: () => void;
  designMode: boolean;
  /** A kept version is shown, read only (REQ-240.2). */
  viewing: boolean;
  /** The screen shows an agent's pending result (SPEC-024 D51). */
  resultShown: boolean;
  scriptsOff: boolean;
  ownChanges: { available: boolean; unavailable: string | null };
  selection: DesignSelectionControls;
  /** The design draft's places on this design. */
  keptHere: readonly DesignPlace[];
  reports: PlaceReports;
  openProperties: () => void;
}) {
  const edits = useDesignEdits({ specificationId, path, revision, frame, reloadView });
  const { apply, busy } = edits;
  const tokens = edits.tokens;
  const unavailable =
    ownChanges.unavailable ?? (resultShown ? resultShownReason : null) ?? (scriptsOff ? scriptsOffReason : null);
  const editable = ownChanges.available && !scriptsOff && !viewing && !resultShown;

  // Direct edits act on elements; an area or a whole screen has none (REQ-179.8).
  const open = selection.selection;
  const selected = open === null ? null : elementOf(open.place);
  const targets = useMemo(() => {
    const found: EditTarget[] = [];
    if (selected !== null) {
      found.push({
        offset: selected.offset,
        styles: reports.get(selected.offset)?.styles ?? selected.styles,
        element: { offset: selected.offset, stand_in: selected.reason === "Own" ? null : selected.reason },
      });
    }
    for (const place of keptHere) {
      const offset = elementOffset(place);
      const styles = offset === null ? null : (reports.get(offset)?.styles ?? null);
      if (offset === null || styles === null || place.source_revision !== revision) continue;
      if (found.some((target) => target.offset === offset)) continue;
      const target = place.target;
      const standIn = typeof target === "object" && "Element" in target ? target.Element.stand_in : null;
      found.push({ offset, styles, element: { offset, stand_in: standIn?.reason ?? null } });
    }
    return found;
  }, [selected, keptHere, reports, revision]);

  // The open selection is selected again after an edit that keeps its offset: no target before it moved.
  const selectedOffset = selected?.offset ?? null;
  const keepsSelection = (offsets: readonly number[]) =>
    selectedOffset !== null && offsets.every((offset) => offset >= selectedOffset) ? selectedOffset : undefined;

  const panelActions: PanelValueActions = {
    onPreview: (row: PanelProperty, value: string) => {
      edits.preview(targets.map((target) => ({ offset: target.offset, property: row.css, value })));
    },
    onRevert: edits.revert,
    onApply: (row: PanelProperty, value: string) => {
      void apply(
        { Style: { elements: targets.map((target) => target.element), property: row.property, value } },
        { reselect: keepsSelection(targets.map((target) => target.offset)) },
      );
    },
  };

  const only = targets.length === 1 ? targets[0] : undefined;
  const duplicate = () => {
    if (only !== undefined) void apply({ Duplicate: { element: only.element } }, { reselect: keepsSelection([only.offset]) });
  };
  // A removed element is gone from the written revision: its selection, outline and mark go too.
  const closeSelection = selection.cancel;
  const removeElement = (element: DesignEditElement) => {
    void apply({ Remove: { element } }).then((written) => {
      if (written) closeSelection();
    });
  };
  const remove = () => {
    if (only !== undefined) removeElement(only.element);
  };

  // The text field is open on one element of one revision; another selection closes it.
  const [textOn, setTextOn] = useState<{ offset: number; revision: string } | null>(null);
  const textOpen = textOn !== null && textOn.offset === selectedOffset && textOn.revision === revision;
  const textUnavailable =
    unavailable ??
    (selected === null
      ? null
      : selected.reason !== "Own"
        ? standInEditReason
        : selected.text === null
          ? "Holds more than text; ask the agent"
          : null);
  const startText = useCallback(() => {
    if (selected !== null && editable && textUnavailable === null) {
      setTextOn({ offset: selected.offset, revision });
    }
  }, [selected, editable, textUnavailable, revision]);
  const closeText = useCallback(() => {
    setTextOn(null);
  }, []);
  const applyText = useCallback(
    (text: string) => {
      setTextOn(null);
      if (selected === null) return;
      const element = { offset: selected.offset, stand_in: null };
      void apply({ Text: { element, text } }, { reselect: selected.offset });
    },
    [selected, apply],
  );

  /** Removes the selected element from the file (Delete, and Remove in the selection menu). */
  const removeSelected = () => {
    if (selected === null || !editable) return;
    removeElement({ offset: selected.offset, stand_in: selected.reason === "Own" ? null : selected.reason });
  };

  // The core refuses to remove a stand-in, so the control is off up front with the reason Text gives.
  const removeUnavailable = unavailable ?? (selected !== null && selected.reason !== "Own" ? standInEditReason : null);
  const stripActions: ElementEdits = {
    style: { disabled: !editable, unavailable, onClick: openProperties },
    text: { disabled: !editable || textUnavailable !== null || busy, unavailable: textUnavailable, onClick: startText },
    remove: { disabled: !editable || removeUnavailable !== null || busy, unavailable: removeUnavailable, onClick: removeSelected },
  };

  // Tweaks: a popover under its button in the design bar, closed when design mode ends.
  const tweaksAnchor = useRef<HTMLSpanElement>(null);
  const [tweaksOpen, setTweaksOpen] = useState(false);
  if (tweaksOpen && (!designMode || !editable)) setTweaksOpen(false);
  const tweaksUnavailable =
    unavailable ?? (tokens !== null && tokens.length === 0 ? "No custom properties in this design" : null);
  const closeTweaks = useCallback(() => {
    edits.revert();
    setTweaksOpen(false);
  }, [edits]);
  const tweaks = {
    open: tweaksOpen,
    anchor: tweaksAnchor,
    tokens: tokens ?? [],
    disabled: busy,
    onPreview: (token: CustomProperty, value: string) => {
      edits.tweak([{ name: token.name, value }]);
    },
    onRevert: edits.revert,
    onApply: (token: CustomProperty, value: string) => {
      void apply({ Token: { name: token.name, value } }, { written: writtenFile(token, path) });
    },
    onClose: closeTweaks,
  };

  const { undoStep, redoStep, undo, redo } = edits;
  const step = (stack: typeof undoStep, onClick: () => void) =>
    ownChanges.available
      ? {
          disabled: busy || viewing || resultShown || stack.entry === null || stack.unavailable !== null,
          unavailable: resultShown ? resultShownReason : stack.unavailable,
          onClick,
        }
      : null;
  const bar: BarEdits = {
    tweaks: {
      open: tweaksOpen,
      disabled: !editable || tweaksUnavailable !== null || tokens === null,
      unavailable: tweaksUnavailable,
      onClick: () => {
        if (tweaksOpen) closeTweaks();
        else setTweaksOpen(true);
      },
    },
    undo: step(undoStep, undo),
    redo: step(redoStep, redo),
  };

  /** The design keys of design §14 with the focus in the app and not in a field; whether one acted. */
  const onKey = (event: KeyboardEvent): boolean => {
    if (!designMode || viewing || resultShown || !ownChanges.available || event.altKey) return false;
    const key = event.key.toLowerCase();
    const primary = currentPlatform === "macos" ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
    if (primary && key === "z") {
      (event.shiftKey ? redo : undo)();
      return true;
    }
    if (primary && key === "y" && !event.shiftKey && currentPlatform !== "macos") {
      redo();
      return true;
    }
    if (!event.ctrlKey && !event.metaKey && !event.shiftKey && (key === "delete" || key === "backspace")) {
      if (selected === null || !editable) return false;
      removeSelected();
      return true;
    }
    return false;
  };

  return {
    edits,
    targets,
    tokens: tokens ?? [],
    panelUnavailable: unavailable,
    panelActions,
    duplicate,
    remove,
    textOpen,
    applyText,
    closeText,
    startText,
    stripActions,
    tweaks,
    bar,
    onKey,
  };
}
