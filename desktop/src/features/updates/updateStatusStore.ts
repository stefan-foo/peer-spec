import { useSyncExternalStore } from "react";

import type { AvailableUpdate, UpdateStatus } from "../../generated/bindings";
import { listenUpdateStatus, updateStatus } from "../../ipc/updates";

/**
 * The window's view of the updater (SPEC-013 §6). The host owns the state; this holds the last
 * status it reported: the first `update_status` read, then each `update-status` event, and the
 * answer of each command. It listens only while a view is attached. `null` until the first status
 * arrives, and when the host cannot report one (a plain browser during development): views then
 * show no update controls.
 */
class UpdateStatusStore {
  private status: UpdateStatus | null = null;
  private readonly listeners = new Set<() => void>();
  private stopListening: (() => void) | null = null;
  private attachment = 0;

  readonly getSnapshot = (): UpdateStatus | null => this.status;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    if (this.listeners.size === 1) this.attach();
    return () => {
      this.listeners.delete(listener);
      if (this.listeners.size === 0) this.detach();
    };
  };

  /**
   * Takes a status the host reported, from an event or from the answer of a command, unless a
   * newer one (a higher revision) already arrived.
   */
  accept(status: UpdateStatus): void {
    if (this.status !== null && status.revision < this.status.revision) return;
    this.status = status;
    for (const listener of [...this.listeners]) listener();
  }

  private attach(): void {
    const attachment = ++this.attachment;
    void listenUpdateStatus((status) => {
      this.accept(status);
    }).then(
      (stop) => {
        if (this.attachment === attachment && this.listeners.size > 0) {
          this.stopListening = stop;
        } else {
          stop();
        }
      },
      () => undefined, // No event channel: the first read still shows the status.
    );
    updateStatus().then(
      (status) => {
        if (this.attachment === attachment) this.accept(status);
      },
      () => undefined, // The host has no updater to ask: the views show nothing.
    );
  }

  private detach(): void {
    this.attachment += 1;
    this.stopListening?.();
    this.stopListening = null;
  }
}

/** The one store of this window. */
export const updateStatusStore = new UpdateStatusStore();

/** The updater's status, or `null` while it is unknown. */
export function useUpdateStatus(): UpdateStatus | null {
  return useSyncExternalStore(updateStatusStore.subscribe, updateStatusStore.getSnapshot);
}

/**
 * The update the title bar offers: one the status carries and the person has not postponed
 * (Later), else `null`.
 */
export function offeredUpdate(status: UpdateStatus | null): AvailableUpdate | null {
  const update = carriedUpdate(status);
  return update !== null && update.version !== status?.postponed_version ? update : null;
}

/** The update the status carries in any state (Settings shows it also after Later), else `null`. */
export function carriedUpdate(status: UpdateStatus | null): AvailableUpdate | null {
  if (status === null) return null;
  switch (status.state.kind) {
    case "available":
    case "downloading":
    case "ready":
    case "installing":
      return status.state.update;
    case "failed":
      return status.state.update;
    case "idle":
    case "checking":
    case "up_to_date":
      return null;
  }
}
