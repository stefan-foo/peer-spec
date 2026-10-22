import { type InvokeArgs, invoke, isTauri } from "@tauri-apps/api/core";

import type { WorkbenchFailure } from "../generated/bindings";

/**
 * The one place that calls host commands. `ipc/` is the only folder that imports
 * `@tauri-apps/api`; features call the typed wrappers beside this file.
 *
 * The wrappers are written by hand over the generated types in `src/generated/bindings.ts`: no
 * tauri-specta release supports Tauri 3, so command signatures are not generated (T2.2). Each
 * wrapper names the Rust command it calls; argument names are the command's snake_case parameter
 * names (D28).
 */

/** Why a command call failed. */
export type CommandFailure =
  // The core refused or failed the command; presentation is selected by `failure.code`.
  | { kind: "workbench"; failure: WorkbenchFailure }
  // The call itself failed (a denied command, a malformed argument); not a workbench failure.
  | { kind: "ipc"; message: string };

/** A rejected command call, carrying its typed failure. */
export class CommandError extends Error {
  readonly failure: CommandFailure;

  constructor(failure: CommandFailure) {
    super(failure.kind === "workbench" ? failure.failure.message : failure.message);
    this.name = "CommandError";
    this.failure = failure;
  }
}

/** Whether the interface runs inside the desktop host (not a plain browser during development). */
export function hasHost(): boolean {
  return isTauri();
}

function isWorkbenchFailure(value: unknown): value is WorkbenchFailure {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as Record<string, unknown>)["code"] === "string" &&
    typeof (value as Record<string, unknown>)["message"] === "string"
  );
}

/** Calls host command `command` with `args`; rejects with a {@link CommandError}. */
export function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  return invokeChecked<T>(command, args);
}

/**
 * Calls a host command that takes a raw binary body instead of named arguments (Tauri carries it
 * under the Isolation pattern as `application/octet-stream`); rejects with a {@link CommandError}.
 * A command that answers raw bytes resolves to an `ArrayBuffer`.
 */
export function callWithBytes<T>(command: string, body: ArrayBuffer): Promise<T> {
  return invokeChecked<T>(command, body);
}

async function invokeChecked<T>(command: string, args?: InvokeArgs): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error: unknown) {
    throw new CommandError(
      isWorkbenchFailure(error)
        ? { kind: "workbench", failure: error }
        : { kind: "ipc", message: String(error) },
    );
  }
}

/** The stable code of a failed call (`ipc` for a call that never reached the core). */
export function failureCode(error: unknown): string | undefined {
  if (!(error instanceof CommandError)) {
    return undefined;
  }
  return error.failure.kind === "workbench" ? error.failure.failure.code : "ipc";
}

/** A message for people: the core's message, or the call failure. */
export function describeFailure(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
