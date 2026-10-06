import { useEffect, useRef } from "react";

import type { SettingsArea } from "../generated/bindings";
import { entityKeys } from "./entityCache";
import { useWorkbenchData } from "./workbenchData";

/**
 * Calls `onChanged` whenever the saved settings of `area` change: a save from any window of this
 * person's interface, or a resynchronization after missed notices. The window's own saves also
 * call it, so `onChanged` only reads again; it never writes. A page that holds unsaved text keeps
 * its draft and takes only the stored value from the read.
 */
export function useSettingsChanged(area: SettingsArea, onChanged: () => void): void {
  const { cache } = useWorkbenchData();
  const latest = useRef(onChanged);
  useEffect(() => {
    latest.current = onChanged;
  });
  useEffect(
    () =>
      cache.subscribe(entityKeys.settings(area), () => {
        latest.current();
      }),
    [cache, area],
  );
}
