import { type ReactNode, useCallback } from "react";

import { SegmentedControl } from "../components";
import { DesignButton } from "../features/design/DesignButton";
import { useSharedCopy } from "../features/collaboration/useSharing";
import type { SelectedEntry } from "../features/projects/ProjectSidebar";
import type { CatalogSelection } from "../features/projects/treeModel";
import { useReaderControls } from "../features/reader/ReaderControls";
import { type ReaderMode, zoomLabel } from "../features/reader/readerState";
import { DocumentVariants } from "./DocumentVariants";
import { SpecificationFileStrip } from "./FileStrip";
import { useSpecificationDocuments } from "./useSpecificationDocuments";
import { ViewMenu } from "./ViewMenu";

import "./DocumentBar.css";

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
 * specification, and the variant switch when the shown file exists in sibling folders; on the right the comment control, Read |
 * Source (for a design the Design button replaces the comment control), the zoom value and the View menu (which holds the zoom steps and Find). A local copy of a
 * joined specification in the checkout on its host's code is marked Read only after the tabs, with
 * the reason as its tooltip (the core refuses its edits). The presentation
 * tools are drawn only while a document is shown. Narrow content columns drop the zoom value first
 * and then shorten the tab labels (DocumentBar.css, FileStrip.css).
 */
export function DocumentBar({ selected, onSelect, commentControl }: DocumentBarProps) {
  const reader = useReaderControls();
  const specification = selected?.kind === "specification" ? selected.specification : null;
  const documents = useSpecificationDocuments(specification?.id ?? null);
  const copy = useSharedCopy(specification?.id ?? null);
  const shownPath = selected?.kind === "specification" ? (selected.document?.relative_path ?? null) : null;
  const openFile = useCallback(
    (path: string) => {
      if (specification === null) return;
      onSelect({ kind: "document", specificationId: specification.id, path });
    },
    [specification, onSelect],
  );

  if (specification === null) return null;
  return (
    <div className="document-bar">
      {documents.kind === "loaded" && (
        <>
          <SpecificationFileStrip
            specificationId={specification.id}
            documents={documents.entries}
            shownPath={shownPath}
            onOpen={openFile}
          />
          <DocumentVariants
            specificationId={specification.id}
            documents={documents.entries}
            shownPath={shownPath}
            onOpen={openFile}
          />
        </>
      )}
      {documents.kind === "failed" && (
        <span className="document-bar-note" title={documents.message}>
          Files unavailable
        </span>
      )}
      {documents.kind === "loading" && <span className="document-bar-tabs-space" />}
      {copy !== null && (
        <span
          className="document-bar-marker"
          title={`A copy of ${copy.host_label}'s shared specification on their code. Suggest changes in the shared specification.`}
        >
          Read only
        </span>
      )}
      {reader.document !== null && (
        <div className="document-bar-tools">
          {/* A design has the Design button where a Markdown document has the pointer control (REQ-174.1). */}
          {reader.document.kind === "Design" ? <DesignButton /> : commentControl}
          <SegmentedControl
            label="Presentation"
            size="small"
            segments={presentationSegments}
            value={reader.mode}
            disabled={!reader.canSwitchMode}
            onChange={reader.setMode}
          />
          {/* The magnification as a quiet value (prototype `.zoom`); Ctrl+ and Ctrl− and the View menu change it.
              A canvas shows its own zoom in its bar. */}
          {!reader.zoomOverridden && (
            <span className="document-bar-zoom" title="Zoom">
              {zoomLabel(reader.zoom)}
            </span>
          )}
          <ViewMenu selected={selected} />
        </div>
      )}
    </div>
  );
}
