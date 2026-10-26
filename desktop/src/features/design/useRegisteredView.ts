import { useCallback, useEffect, useRef, useState } from "react";

import type { DesignView, DesignViewSource, ReplacedView } from "../../generated/bindings";
import { endDesignView, registerDesignView } from "../../ipc/design";
import { describeFailure } from "../../ipc/host";

/** The registered view and the design it shows. */
export interface ShownView {
  view: DesignView;
  specificationId: string;
  path: string;
}

/**
 * Ends a view the core registered for this window. Ending is idempotent and the view lives in the
 * core's memory only, so a failure (the host is closing, the view is already gone) leaves nothing
 * the person could act on.
 */
function releaseView(viewId: string): void {
  endDesignView(viewId).catch(() => undefined);
}

/**
 * How a new registration treats the view shown: `replace` keeps it on screen until the new one is
 * registered and names it as replaced when the design is the same (its blocked list carries
 * over), ending it only for another design or on unmount; `release` ends it and clears the view
 * at once.
 */
export type ViewRenewal = "replace" | "release";

/**
 * One registered view of a design for this window (SPEC-024 design §4): registers `source` of the
 * design at `path` once `ready`, registers a new view when the source, the design or `renew` (the
 * project's trust, which the core decides scripts from) changes, and ends it on unmount.
 * `frameLoaded` is the frame's `load` handler: a `load` after the design's own means the frame
 * navigated away, which registers the view again with the navigation listed as blocked. `reload`
 * registers a new view of the same source (a file the design loads was written).
 */
export function useRegisteredView({
  specificationId,
  path,
  source,
  renewal,
  ready = true,
  renew = null,
  onRegistered,
}: {
  specificationId: string;
  path: string;
  source: DesignViewSource;
  renewal: ViewRenewal;
  ready?: boolean;
  renew?: unknown;
  onRegistered?: (view: DesignView) => void;
}) {
  const [view, setView] = useState<DesignView | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  // The registered view, which the callbacks below read.
  const current = useRef<ShownView | null>(null);
  // The `load` events of the current frame; the first is the design's own.
  const loads = useRef(0);

  // The source arrives as a new object on every render; its content decides a new registration.
  const sourceKey = JSON.stringify(source);
  const register = useCallback(
    (replaces: ReplacedView | null, isCurrent: () => boolean) => {
      registerDesignView({
        specification_id: specificationId,
        relative_path: path,
        source: JSON.parse(sourceKey) as DesignViewSource,
        replaces,
      }).then(
        (registered) => {
          if (!isCurrent()) {
            releaseView(registered.view_id);
            return;
          }
          current.current = { view: registered, specificationId, path };
          loads.current = 0;
          setFailure(null);
          onRegistered?.(registered);
          setView(registered);
        },
        (error: unknown) => {
          if (isCurrent()) setFailure(describeFailure(error));
        },
      );
    },
    [specificationId, path, sourceKey, onRegistered],
  );

  useEffect(() => {
    if (!ready) return;
    let active = true;
    const previous = current.current;
    let replaces: ReplacedView | null = null;
    if (renewal === "replace" && previous !== null) {
      if (previous.specificationId === specificationId && previous.path === path) {
        replaces = { view_id: previous.view.view_id, navigation_blocked: false };
      } else {
        releaseView(previous.view.view_id);
        current.current = null;
      }
    }
    register(replaces, () => active);
    return () => {
      active = false;
      if (renewal === "release") {
        const last = current.current;
        current.current = null;
        if (last !== null) releaseView(last.view.view_id);
        setView(null);
      }
    };
    // `renew` is a dependency on purpose: the core decides scripts from the project's trust.
  }, [register, renewal, specificationId, path, renew, ready]);
  useEffect(
    () => () => {
      const last = current.current;
      current.current = null;
      if (last !== null) releaseView(last.view.view_id);
    },
    [],
  );

  const frameLoaded = useCallback(() => {
    loads.current += 1;
    const shown = current.current;
    if (shown !== null && loads.current > 1) {
      register({ view_id: shown.view.view_id, navigation_blocked: true }, () => current.current === shown);
    }
  }, [register]);

  const reload = useCallback(() => {
    const shown = current.current;
    if (shown !== null) {
      register({ view_id: shown.view.view_id, navigation_blocked: false }, () => current.current === shown);
    }
  }, [register]);

  /** The view registered now, as the callbacks of a later render see it. */
  const shownView = useCallback(() => current.current, []);

  return { view, current, shownView, failure, frameLoaded, reload };
}
