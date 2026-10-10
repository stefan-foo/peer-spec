import type { AppInfo, WorkbenchFailure } from "../generated/bindings";
import { CommandError, call, hasHost } from "./host";

/** What the window knows about the host and its workbench. */
export type HostState =
  | { kind: "loading" }
  | { kind: "ready"; info: AppInfo }
  | { kind: "failed"; failure: WorkbenchFailure }
  // The command call itself failed (for example a denied command); not a workbench failure.
  | { kind: "ipc_failed"; message: string }
  // The interface runs outside the Tauri host (a plain browser during interface development).
  | { kind: "no_host" };

/** Asks the host for its version and interface name (`app_info`). */
export async function loadHostState(): Promise<HostState> {
  if (!hasHost()) {
    return { kind: "no_host" };
  }
  try {
    return { kind: "ready", info: await call<AppInfo>("app_info") };
  } catch (error: unknown) {
    if (error instanceof CommandError && error.failure.kind === "workbench") {
      return { kind: "failed", failure: error.failure.failure };
    }
    return { kind: "ipc_failed", message: String(error) };
  }
}
