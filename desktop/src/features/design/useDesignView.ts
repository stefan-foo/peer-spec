import { useCallback, useEffect, useState } from "react";

import type { DesignView, DesignViewAccounting, HistorySide } from "../../generated/bindings";
import { designViewAccounting } from "../../ipc/design";
import { useRegisteredView } from "./useRegisteredView";

/** How often the blocked-requests count is read while a design is shown in design mode (protocol refusals send no message). */
const accountingIntervalMilliseconds = 2_000;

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
  const {
    view,
    current,
    shownView,
    failure,
    frameLoaded: registeredFrameLoaded,
    reload,
  } = useRegisteredView({
    specificationId,
    path,
    source:
      version !== null
        ? { HistoryVersion: { entry_id: version.entryId, side: version.side } }
        : proposal !== null
          ? { ProposalAfter: { proposal_id: proposal, variant } }
          : { Live: { expected_revision: revision } },
    renewal: "replace",
    ready,
    // A shown version or result is registered again too when the saved file changes.
    renew: JSON.stringify([trust, revision]),
    onRegistered,
  });
  const [accounting, setAccounting] = useState<DesignViewAccounting | null>(null);

  const refreshAccounting = useCallback(() => {
    const shown = shownView()?.view.view_id;
    if (shown === undefined) return;
    designViewAccounting(shown).then(
      (next) => {
        if (shownView()?.view.view_id === shown) setAccounting(next);
      },
      () => {
        // The next read (a message, a load or the timer) asks again; the shield keeps its last count meanwhile.
      },
    );
  }, [shownView]);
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
    registeredFrameLoaded();
    refreshAccounting();
  }, [registeredFrameLoaded, refreshAccounting]);

  return { view, current, failure, accounting, refreshAccounting, frameLoaded, reload };
}
