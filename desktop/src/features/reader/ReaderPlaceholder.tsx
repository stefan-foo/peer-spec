import type { SelectedEntry } from "../projects/ProjectSidebar";
import type { HostState } from "../../ipc/appInfo";

/**
 * Reader area placeholder. The sandboxed content frame and the reader are T2.4 and T2.9; this area
 * hosts no renderer. It names the selected project or specification and reports whether the host
 * and its workbench are available.
 */
export function ReaderPlaceholder({ host, selected }: { host: HostState; selected: SelectedEntry | null }) {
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
        </section>
      ) : (
        <section className="reader-selection" aria-label={selected.specification.title}>
          <h1 className="reader-selection-title">{selected.specification.title}</h1>
          <p className="reader-selection-detail">{selected.specification.path}</p>
          {!selected.specification.available && (
            <p className="reader-selection-detail">The folder is not available at its recorded location.</p>
          )}
          <p className="empty-state">Reading specifications is not available in this version yet.</p>
        </section>
      )}
      <p className="host-status" role="status">
        {describeHost(host)}
      </p>
    </main>
  );
}

function describeHost(host: HostState): string {
  switch (host.kind) {
    case "loading":
      return "Connecting to the workbench…";
    case "ready":
      return `${host.info.interface} ${host.info.version}`;
    case "failed":
      return host.failure.message;
    case "ipc_failed":
      return `The workbench could not be reached: ${host.message}`;
    case "no_host":
      return "Running without the desktop host";
  }
}
