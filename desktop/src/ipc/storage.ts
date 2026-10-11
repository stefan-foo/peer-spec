import type { StorageCleanupResult, StorageUsage } from "../generated/bindings";
import { call } from "./host";

/** `storage_usage`: measures the data directory; cancellable under `operationId`. */
export function storageUsage(operationId: string): Promise<StorageUsage> {
  return call("storage_usage", { operation_id: operationId });
}

/** `clear_temporary_storage`: removes disposable files; cancellable under `operationId`. */
export function clearTemporaryStorage(operationId: string): Promise<StorageCleanupResult> {
  return call("clear_temporary_storage", { operation_id: operationId });
}
