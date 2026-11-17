import { LocateSpecificationButton } from "../projects/LocateSpecificationButton";
import { RecoveryBlockerList } from "../recovery/RecoveryBlockerList";
import type { SelectedEntry } from "../projects/ProjectSidebar";
import type { HostState } from "../../ipc/appInfo";
import { DocumentReader } from "./DocumentReader";

import "./reader.css";

/**
 * Reader area. A document selected in the sidebar opens in the reader (T2.4, T2.9). Otherwise it
 * names the selected specification, with Locate… while its folder is unavailable, and reports
 * whether the host and its workbench are available. `onOpenDocument` selects a document a link in the shown document points to.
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
        <DocumentReader
          key={selected.specification.id}
          specification={selected.specification}
          document={selected.document}
          documents={selected.documents}
          onOpenDocument={onOpenDocument}
        />
      </main>
    );
  }
  return (
    <main className="reader" aria-label="Reader">
      {selected?.kind === "specification" && (
        <section className="reader-selection" aria-label={selected.specification.title}>
          <h1 className="reader-selection-title">{selected.specification.title}</h1>
          {!selected.specification.available && (
            <LocateSpecificationButton specification={selected.specification} />
          )}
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
