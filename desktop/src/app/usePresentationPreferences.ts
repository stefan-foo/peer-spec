import { useEffect, useRef } from "react";

import type { PresentationPreferences } from "../generated/bindings";
import { presentationPreferences } from "../ipc/catalog";
import { describeFailure, hasHost } from "../ipc/host";
import { useSettingsRevision } from "./useSettingsChanged";

/**
 * Reads the saved presentation preferences, once on mount and again whenever they change (a save
 * from any window), and passes each read to `onRead`. A failed read goes to `onFailure` with the
 * failure described; it is never hidden. Nothing is read while there is no host. A read that
 * finishes after the surface unmounted or a newer read started is dropped. The callbacks need not
 * be stable: the latest ones are used.
 */
export function usePresentationPreferences(
  onRead: (saved: PresentationPreferences) => void,
  onFailure: (description: string) => void,
): void {
  const revision = useSettingsRevision("Presentation");
  const latest = useRef({ onRead, onFailure });
  useEffect(() => {
    latest.current = { onRead, onFailure };
  });
  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    presentationPreferences().then(
      (saved) => {
        if (current) latest.current.onRead(saved);
      },
      (error: unknown) => {
        if (current) latest.current.onFailure(describeFailure(error));
      },
    );
    return () => {
      current = false;
    };
  }, [revision]);
}
