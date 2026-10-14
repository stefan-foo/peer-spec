import { LocateSpecificationButton } from "../projects/LocateSpecificationButton";
import { RecoveryBlockerList } from "../recovery/RecoveryBlockerList";
import type { SelectedEntry } from "../projects/ProjectSidebar";
import type { HostState } from "../../ipc/appInfo";
import { NewFileOffer } from "../review/NewFileOffer";
import { DocumentReader } from "./DocumentReader";

import "./reader.css";

/**
 * Reader area. A document selected in the sidebar opens in the reader (T2.4, T2.9). Otherwise it
 * names the selected project or specification and reports whether the host and its workbench are
 * available. `onOpenDocument` selects a document a link in the shown document points to.
 */
export function ReaderPlaceholder({
  host,
  selected,
  onOpenDocument,
}: {
  host: HostState;
  selected: SelectedEntry | null;
  onOpenDocument: (specificationId: string, path: string) => void;
}) {
  if (host.kind === "ready" && selected?.kind === "specification" && selected.document !== undefined) {
    return (
      <main className="reader reader-document" aria-label="Reader">
        <RecoveryBlockerList
          placement={{ kind: "specification", id: selected.specification.id }}
          layout="bar"
          showsReadFailure
        />
        <NewFileOffer specificationId={selected.specification.id} onOpen={onOpenDocument} />
        <DocumentReader
          key={selected.specification.id}
          specification={selected.specification}
          document={selected.document}
          onOpenDocument={onOpenDocument}
        />
      </main>
    );
  }
  return (
    <main className="reader" aria-label="Reader">
      {selected === null ? (
        <p className="empty-state">Select a specification to read it</p>
      ) : selected.kind === "project" ? (
        <section className="reader-selection" aria-label={selected.project.label}>
          <h1 className="reader-selection-title">{selected.project.label}</h1>
          <p className="reader-selection-detail">{selected.project.path}</p>
          <p className="reader-selection-detail">
            {selected.project.specifications.length === 1
              ? "1 specification"
              : `${String(selected.project.specifications.length)} specifications`}
          </p>
          {host.kind === "ready" && (
            <RecoveryBlockerList
              placement={{ kind: "project", id: selected.project.id }}
              layout="summary"
              showsReadFailure
            />
          )}
        </section>
      ) : (
        <section className="reader-selection" aria-label={selected.specification.title}>
          <h1 className="reader-selection-title">{selected.specification.title}</h1>
          <p className="reader-selection-detail">{selected.specification.path}</p>
          {!selected.specification.available && (
            <>
              <p className="reader-selection-detail">The folder is not available at its recorded location.</p>
              <LocateSpecificationButton specification={selected.specification} />
            </>
          )}
          {selected.specification.available && <p className="empty-state">Select a document to read it</p>}
          <NewFileOffer specificationId={selected.specification.id} onOpen={onOpenDocument} />
          {host.kind === "ready" && (
            <RecoveryBlockerList
              placement={{ kind: "specification", id: selected.specification.id }}
              layout="summary"
              showsReadFailure
            />
          )}
        </section>
      )}
      {host.kind !== "ready" && (
        <p className="host-status" role="status">
          {describeHost(host)}
        </p>
      )}
    </main>
  );
}

/** What is wrong with the host; a working host needs no line (About lists the versions). */
function describeHost(host: Exclude<HostState, { kind: "ready" }>): string {
  switch (host.kind) {
    case "loading":
      return "Connecting to the workbench…";
    case "failed":
      return host.failure.message;
    case "ipc_failed":
      return `The workbench could not be reached: ${host.message}`;
    case "no_host":
      return "Running without the desktop host";
  }
}
