import type { HostState } from "../../ipc/appInfo";

/**
 * Reader area placeholder. The sandboxed content frame is T2.4; this area hosts no renderer.
 * Until then it reports whether the host and its workbench are available.
 */
export function ReaderPlaceholder({ host }: { host: HostState }) {
  return (
    <main className="reader" aria-label="Reader">
      <p className="empty-state">Select a specification to read it</p>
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
