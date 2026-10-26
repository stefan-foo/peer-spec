import type { HistoryScope, HistorySide, OwnChangeReceipt, VersionHistory } from "../generated/bindings";
import { call } from "./host";

/**
 * `version_history`: the kept versions of a document on this device, newest first, and the oldest
 * kept version. A version is shown by registering a design view with a `HistoryVersion` source.
 */
export function versionHistory(specificationId: string, relativePath: string): Promise<VersionHistory> {
  return call("version_history", { specification_id: specificationId, relative_path: relativePath });
}

/**
 * `restore_version`: writes one side of a kept version as a new own change. The file must still be at
 * `expectedRevision`; the call is refused with the reason otherwise (no longer in history, not stored).
 */
export function restoreVersion(
  specificationId: string,
  relativePath: string,
  entryId: number,
  side: HistorySide,
  expectedRevision: string,
): Promise<OwnChangeReceipt> {
  return call("restore_version", {
    specification_id: specificationId,
    relative_path: relativePath,
    entry_id: entryId,
    side,
    expected_revision: expectedRevision,
  });
}

/**
 * `clear_local_history`: deletes the entries of one document or of every document after the
 * person's confirmation, and resolves to the bytes of stored copies it frees. Files, discussions and
 * change cards stay.
 */
export function clearLocalHistory(scope: HistoryScope): Promise<number> {
  return call("clear_local_history", { scope });
}

/**
 * `undo_own_change`: writes the before side of the person's own change `entryId` as a new own change.
 * Refused with `changed_since` when the file is no longer as that change left it, and with
 * `no_longer_in_history` when its entry was dropped or cleared.
 */
export function undoOwnChange(entryId: number): Promise<OwnChangeReceipt> {
  return call("undo_own_change", { entry_id: entryId });
}

/** `redo_own_change`: writes the after side of the undone own change `entryId` again, refused as Undo is. */
export function redoOwnChange(entryId: number): Promise<OwnChangeReceipt> {
  return call("redo_own_change", { entry_id: entryId });
}

/** `local_history_size`: the bytes of stored copies only local history keeps. */
export function localHistorySize(): Promise<number> {
  return call("local_history_size");
}
