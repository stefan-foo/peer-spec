import { useState } from "react";

import { Icon, MenuButton } from "../components";
import type { SelectedEntry } from "../features/projects/ProjectSidebar";
import { useReaderControls } from "../features/reader/ReaderControls";
import { zoomLabel } from "../features/reader/readerState";
import { useExternalOpening } from "../features/reader/useExternalOpening";
import { exportDocumentPdf, printDocument } from "../ipc/pages";
import { currentPlatform, fileManagerLabel } from "../theme/platform";
import { commandShortcutLabel, isAppCommandAvailable, runAppCommand } from "./appCommands";
import { usePageExport } from "./usePageExport";

const readShortcut = commandShortcutLabel("read_mode");
const sourceShortcut = commandShortcutLabel("source_mode");
const zoomInShortcut = commandShortcutLabel("zoom_in");
const zoomOutShortcut = commandShortcutLabel("zoom_out");
const zoomActualShortcut = commandShortcutLabel("zoom_actual");
const findShortcut = commandShortcutLabel("find_in_document");

/**
 * The title bar's View menu (the `…` button, desktop/DESIGN.md improvements 65 and 81): the shown
 * document's presentation (Read and Source, the current one checked: the Read | Source control
 * leaves the bar in a narrow window, and this is where it stays reachable), its magnification (its
 * value, Zoom out, Zoom in, Actual size, which keep the menu open so a step can be repeated), Find in
 * document (the Ctrl+F command, offered while it can act) and the external actions Open in editor
 * and Reveal in the platform's file manager, and for a Markdown document Export as PDF and Print
 * (SPEC-034 D9), which the host renders without the application around it. It acts through
 * the same reader controls and the same core-checked opening as the keyboard shortcuts it lists.
 * It is drawn only while a document is shown.
 */
export function ViewMenu({ selected }: { selected: SelectedEntry | null }) {
  const reader = useReaderControls();
  const opening = useExternalOpening(selected);
  const [open, setOpen] = useState(false);
  const markdown =
    selected?.kind === "specification" && selected.document?.kind === "Markdown"
      ? { specificationId: selected.specification.id, path: selected.document.relative_path }
      : null;
  const page = usePageExport(
    markdown === null ? null : () => exportDocumentPdf(markdown.specificationId, markdown.path),
    markdown === null ? null : () => printDocument(markdown.specificationId, markdown.path),
    "Couldn’t export the document",
  );
  return (
    <>
      <MenuButton
        variant="toolbar"
        size="regular"
        label="View"
        icon={<Icon name="more" />}
        open={open}
        onOpenChange={setOpen}
        actions={[
          {
            label: "Read",
            shortcut: readShortcut,
            checked: reader.mode === "read",
            disabled: !reader.canSwitchMode,
            onSelect: () => {
              reader.setMode("read");
            },
          },
          {
            label: "Source",
            shortcut: sourceShortcut,
            checked: reader.mode === "source",
            disabled: !reader.canSwitchMode,
            onSelect: () => {
              reader.setMode("source");
            },
          },
          // The current value, as a title row; it cannot be chosen.
          {
            label: "Zoom",
            detail: zoomLabel(reader.zoom),
            separated: true,
            disabled: true,
            onSelect: () => undefined,
          },
          {
            label: "Zoom out",
            shortcut: zoomOutShortcut,
            disabled: !reader.canZoom,
            keepOpen: true,
            onSelect: reader.zoomOut,
          },
          {
            label: "Zoom in",
            shortcut: zoomInShortcut,
            disabled: !reader.canZoom,
            keepOpen: true,
            onSelect: reader.zoomIn,
          },
          {
            label: "Actual size",
            shortcut: zoomActualShortcut,
            disabled: !reader.canZoom,
            keepOpen: true,
            onSelect: reader.zoomActual,
          },
          {
            label: "Find in document",
            shortcut: findShortcut,
            separated: true,
            disabled: !isAppCommandAvailable("find_in_document"),
            onSelect: () => {
              runAppCommand("find_in_document");
            },
          },
          ...(markdown === null
            ? []
            : [
                {
                  label: "Export as PDF…",
                  separated: true,
                  disabled: page.pdf.disabled,
                  title: page.pdf.unavailable ?? undefined,
                  onSelect: page.pdf.onSelect,
                },
                {
                  label: "Print…",
                  disabled: page.print.disabled,
                  title: page.print.unavailable ?? undefined,
                  onSelect: page.print.onSelect,
                },
              ]),
          {
            label: "Open in editor",
            separated: true,
            disabled: !opening.canOpen,
            onSelect: () => {
              opening.open(false);
            },
          },
          {
            label: fileManagerLabel(currentPlatform),
            disabled: !opening.canOpen,
            onSelect: () => {
              opening.open(true);
            },
          },
        ]}
      />
      {opening.failureDialog}
      {page.failureDialog}
    </>
  );
}
