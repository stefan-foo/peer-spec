import { type ReactNode, useCallback } from "react";

import { DesignButton } from "../features/design/DesignButton";
import { useSharedCopy } from "../features/collaboration/useSharing";
import type { SelectedEntry } from "../features/projects/ProjectSidebar";
import type { CatalogSelection } from "../features/projects/treeModel";
import { useReaderControls } from "../features/reader/ReaderControls";
import { SpecificationFileStrip } from "./FileStrip";
import { useSpecificationDocuments } from "./useSpecificationDocuments";
import { ViewMenu } from "./ViewMenu";

import "./DocumentBar.css";

interface DocumentBarProps {
  /** The selected project or specification; the bar is drawn only for a specification. */
  selected: SelectedEntry | null;
  /** Shows a file of the selected specification (a document tab or a Documents entry). */
  onSelect: (selection: CatalogSelection) => void;
  /** The comment control (the pointer-mode control of the reader), drawn before the View menu. */
  commentControl?: ReactNode;
}

/**
 * The bar under the title bar while a specification is open (REQ-088.3), one row that never wraps:
 * on the left the document tabs with the Documents pop-up, which lists every document of the
 * specification (the navigator shows no document rows); on the right the comment control (for a
 * design the Design button replaces it) and the View menu, which holds Read and Source, the zoom
 * steps with the current zoom and Find. A local copy of a joined specification in the checkout on
 * its host's code is marked Read only after the tabs (the core refuses its edits). The tools are
 * drawn only while a document is shown. Narrow content columns shorten the tab labels
 * (FileStrip.css).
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
          <ViewMenu selected={selected} />
        </div>
      )}
    </div>
  );
}
