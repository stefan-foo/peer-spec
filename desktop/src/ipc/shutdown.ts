import type { ShutdownReport } from "../generated/bindings";
import { call } from "./host";

/**
 * The quit flow's commands (T3.5, `crates/peer-spec-desktop/src/commands/shutdown.rs`). The core
 * decides what counts as work in flight; the interface only words and asks.
 */

/** `prepare_shutdown`: what quitting would stop or interrupt, and the core's answers about it. Changes nothing. */
export function prepareShutdown(): Promise<ShutdownReport> {
  return call("prepare_shutdown");
}

/** `stop_all_agents`: stops every agent without waiting; queues are paused, not cancelled. */
export function stopAllAgents(): Promise<null> {
  return call("stop_all_agents");
}

/**
 * `release_and_quit`: releases the data directory within the core's bound, then exits. Settles
 * only on failure (a worker still stopping); the application then keeps running.
 */
export function releaseAndQuit(): Promise<null> {
  return call("release_and_quit");
}
