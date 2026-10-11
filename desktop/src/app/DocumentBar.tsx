import { type ReactNode, useCallback } from "react";

import { Button, Icon, IconButton, SegmentedControl, Tooltip } from "../components";
import { useDiscussions } from "../features/discussions/DiscussionsContext";
import type { SelectedEntry } from "../features/projects/ProjectSidebar";
import type { CatalogSelection } from "../features/projects/treeModel";
import { useReaderControls } from "../features/reader/ReaderControls";
import { type ReaderMode, zoomLabel } from "../features/reader/readerState";
import { commandShortcutLabel } from "./appCommands";
import { SpecificationFileStrip } from "./FileStrip";
import { useSpecificationDocuments } from "./useSpecificationDocuments";
import { ViewMenu } from "./ViewMenu";

import "./DocumentBar.css";

const zoomInShortcut = commandShortcutLabel("zoom_in");
const zoomOutShortcut = commandShortcutLabel("zoom_out");
const zoomActualShortcut = commandShortcutLabel("zoom_actual");

const presentationSegments = [
  { value: "read", label: "Read" },
  { value: "source", label: "Source" },
] as const satisfies readonly { value: ReaderMode; label: string }[];

interface DocumentBarProps {
  /** The selected project or specification; the bar is drawn only for a specification. */
  selected: SelectedEntry | null;
  /** Shows a file of the selected specification (a document tab or a Documents entry). */
  onSelect: (selection: CatalogSelection) => void;
  /** The comment control (the pointer-mode control of the reader), drawn before Read | Source. */
  commentControl?: ReactNode;
}

/**
 * The bar under the title bar while a specification is open (REQ-088.3), one row that never wraps:
 * on the left the document tabs with the Documents pop-up, which lists every document of the
 * specification (the navigator shows no document rows); on the right the comment control, Read |
 * Source, zoom and the View menu. The presentation tools are drawn only while a document is shown
 * in Document. Narrow content columns drop the zoom buttons first (the View menu still has zoom) and
 * then shorten the tab labels (DocumentBar.css, FileStrip.css).
 */
export function DocumentBar({ selected, onSelect, commentControl }: DocumentBarProps) {
  const reader = useReaderControls();
  const { view, showView } = useDiscussions();
  const specification = selected?.kind === "specification" ? selected.specification : null;
  const documents = useSpecificationDocuments(specification?.id ?? null);
  const shownPath = selected?.kind === "specification" ? (selected.document?.relative_path ?? null) : null;
  // A file is read in Document, so choosing one from Discussions switches back.
  const openFile = useCallback(
    (path: string) => {
      if (specification === null) return;
      showView("document");
      onSelect({ kind: "document", specificationId: specification.id, path });
    },
    [specification, onSelect, showView],
  );

  if (specification === null) return null;
  return (
    <div className="document-bar">
      {documents.kind === "loaded" && (
        <SpecificationFileStrip
          specificationId={specification.id}
          documents={documents.entries}
          shownPath={shownPath}
          onOpen={openFile}
        />
      )}
      {documents.kind === "failed" && (
        <span className="document-bar-note" title={documents.message}>
          Files unavailable
        </span>
      )}
      {documents.kind === "loading" && <span className="document-bar-tabs-space" />}
      {reader.document !== null && view === "document" && (
        <div className="document-bar-tools">
          {commentControl}
          <SegmentedControl
            label="Presentation"
            size="small"
            segments={presentationSegments}
            value={reader.mode}
            disabled={!reader.canSwitchMode}
            onChange={reader.setMode}
          />
          <div className="document-bar-zoom">
            <IconButton
              variant="toolbar"
              size="small"
              label="Zoom out"
              shortcut={zoomOutShortcut}
              icon={<Icon name="zoomOut" />}
              disabled={!reader.canZoom}
              onClick={reader.zoomOut}
            />
            <Tooltip label="Actual size" shortcut={zoomActualShortcut}>
              {({ ref, describedBy }) => (
                <Button
                  ref={ref}
                  variant="toolbar"
                  size="small"
                  aria-describedby={describedBy}
                  aria-label={`Actual size, ${zoomLabel(reader.zoom)}`}
                  disabled={!reader.canZoom}
                  onClick={reader.zoomActual}
                >
                  {zoomLabel(reader.zoom)}
                </Button>
              )}
            </Tooltip>
            <IconButton
              variant="toolbar"
              size="small"
              label="Zoom in"
              shortcut={zoomInShortcut}
              icon={<Icon name="zoomIn" />}
              disabled={!reader.canZoom}
              onClick={reader.zoomIn}
            />
          </div>
          <ViewMenu selected={selected} />
        </div>
      )}
    </div>
  );
}
