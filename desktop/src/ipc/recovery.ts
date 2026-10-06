import type { RecoveryBlocker, SourceRecoveryAction } from "../generated/bindings";
import { call } from "./host";

/** `recovery_blockers`: every recovery blocker, in the core's order. Reading touches no file. */
export function recoveryBlockers(): Promise<RecoveryBlocker[]> {
  return call("recovery_blockers");
}

/** `resolve_source_operation`: settles a source operation's blocker with a confirmed action. */
export function resolveSourceOperation(operationId: string, action: SourceRecoveryAction): Promise<void> {
  return call("resolve_source_operation", { operation_id: operationId, action });
}

/** `discard_creation`: discards a failed specification creation. */
export function discardCreation(operationId: string): Promise<void> {
  return call("discard_creation", { operation_id: operationId });
}
