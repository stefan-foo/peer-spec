import type { FreshStarted } from "../generated/bindings";
import { call, hasHost } from "./host";

/**
 * Commands for the startup refusal screens (T2.7). The refusal itself arrives as the failure of
 * `app_info` (see `appInfo.ts`); these act on it.
 */

/** `retry_open`: opens the workbench again; rejects with the core's refusal while it still applies. */
export function retryOpen(): Promise<null> {
  return call("retry_open");
}

/** `start_fresh`: archives the earlier data directory and opens a new one; call it only after the user confirmed. */
export function startFresh(): Promise<FreshStarted> {
  return call("start_fresh");
}

/** `quit_application`: ends the application. Does nothing outside the host. */
export async function quitApplication(): Promise<void> {
  if (hasHost()) {
    await call("quit_application");
  }
}
