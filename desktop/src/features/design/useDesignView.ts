import { useCallback, useEffect, useRef, useState } from "react";

import type { DesignView, DesignViewAccounting, HistorySide, ReplacedView } from "../../generated/bindings";
import { designViewAccounting, endDesignView, registerDesignView } from "../../ipc/design";
import { describeFailure } from "../../ipc/host";

/** How often the blocked-requests count is read while a design is shown in design mode (protocol refusals send no message). */
const accountingIntervalMilliseconds = 2_000;

/** The registered view and the design it shows. */
interface ShownView {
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
 * The view of one design in this window (SPEC-024 REQ-172.2, design §4): registers it once the
 * project's trust is known, registers a new view when the saved revision or the trust changes (a
 * view of the same design is replaced and its blocked list carries over; one of another design is
 * ended), ends it when the surface closes, and reads what it blocked. A `version` shows that kept
 * version of the design instead of the saved file (SPEC-024 REQ-240.2), and otherwise a `proposal`
 * shows that agent result's version of it (its after side, REQ-229.1), one alternative of it for a
 * variation result (`variant`, REQ-230.3). `frameLoaded` is the frame's
 * `load` handler: a `load` after the design's own means the frame navigated away.
 */
export function useDesignView({
  specificationId,
  path,
  revision,
  ready,
  trust,
  designMode,
  version,
  proposal,
  variant,
  onRegistered,
}: {
  specificationId: string;
  path: string;
  revision: string;
  /** The project's trust is known, so a trusted project loads once. */
  ready: boolean;
  /** The trust the core decides scripts from; a change registers a new view. */
  trust: string | null;
  /** The blocked-requests count is polled only in design mode, where it is shown. */
  designMode: boolean;
  /** The kept version to show, or `null` for the saved design. */
  version: { entryId: number; side: HistorySide } | null;
  /** The pending agent result to show, or `null` for the saved design. */
  proposal: string | null;
  /** The alternative (1–3) of a variation result to show, or `null`. */
  variant: number | null;
  onRegistered: (view: DesignView) => void;
}) {
  const [view, setView] = useState<DesignView | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [accounting, setAccounting] = useState<DesignViewAccounting | null>(null);
  // The registered view, which the callbacks below read.
  const current = useRef<ShownView | null>(null);
  // The `load` events of the current frame; the first is the design's own.
  const loads = useRef(0);

  const versionEntryId = version?.entryId;
  const versionSide = version?.side;
  const register = useCallback(
    (replaces: ReplacedView | null, isCurrent: () => boolean) => {
      registerDesignView({
        specification_id: specificationId,
        relative_path: path,
        source:
          versionEntryId !== undefined && versionSide !== undefined
            ? { HistoryVersion: { entry_id: versionEntryId, side: versionSide } }
            : proposal !== null
              ? { ProposalAfter: { proposal_id: proposal, variant } }
              : { Live: { expected_revision: revision } },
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
          onRegistered(registered);
          setView(registered);
        },
        (error: unknown) => {
          if (isCurrent()) setFailure(describeFailure(error));
        },
      );
    },
    [specificationId, path, revision, versionEntryId, versionSide, proposal, variant, onRegistered],
  );

  useEffect(() => {
    if (!ready) return;
    let active = true;
    const previous = current.current;
    let replaces: ReplacedView | null = null;
    if (previous !== null) {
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
    };
    // `trust` is a dependency on purpose: the core decides scripts from it.
  }, [register, specificationId, path, trust, ready]);
  useEffect(
    () => () => {
      const last = current.current;
      current.current = null;
      if (last !== null) releaseView(last.view.view_id);
    },
    [],
  );

  const refreshAccounting = useCallback(() => {
    const shown = current.current?.view.view_id;
    if (shown === undefined) return;
    designViewAccounting(shown).then(
      (next) => {
        if (current.current?.view.view_id === shown) setAccounting(next);
      },
      () => {
        // The next read (a message, a load or the timer) asks again; the shield keeps its last count meanwhile.
      },
    );
  }, []);
  useEffect(() => {
    if (view === null || !designMode) return;
    refreshAccounting();
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") refreshAccounting();
    }, accountingIntervalMilliseconds);
    return () => {
      window.clearInterval(timer);
    };
  }, [view, designMode, refreshAccounting]);

  /** The frame's `load`: a second one means it navigated away, which is undone and listed. */
  const frameLoaded = useCallback(() => {
    loads.current += 1;
    const shown = current.current;
    if (shown !== null && loads.current > 1) {
      register({ view_id: shown.view.view_id, navigation_blocked: true }, () => current.current === shown);
    }
    refreshAccounting();
  }, [register, refreshAccounting]);

  /** Registers the view again, as a new view of the same revision: a file the design loads was written. */
  const reload = useCallback(() => {
    const shown = current.current;
    if (shown !== null) register({ view_id: shown.view.view_id, navigation_blocked: false }, () => current.current === shown);
  }, [register]);

  return { view, current, failure, accounting, refreshAccounting, frameLoaded, reload };
}
