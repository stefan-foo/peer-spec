import { describe, expect, it } from "vitest";

import type { StoreRefusal, WorkbenchFailure } from "../generated/bindings";
import { refusalView } from "./refusalView";

function refused(store_refusal: StoreRefusal): WorkbenchFailure {
  return { code: "store_refused", message: "Local data unavailable", store_refusal };
}

describe("refusalView", () => {
  it("names the holder of a data folder that is in use and offers Retry", () => {
    const view = refusalView(
      refused({
        InUse: {
          path: "C:\\data",
          holder: { interface: "Peer Spec", process_id: 4242, started_at: "2026-10-05T14:02:00Z" },
        },
      }),
    );
    expect(view.title).toBe("Data folder in use");
    expect(view.explanation).toContain("Peer Spec (process 4242");
    expect(view.detail).toEqual(["C:\\data"]);
    expect([view.canRetry, view.canStartFresh]).toEqual([true, false]);
  });

  it("says so when the holder is unknown", () => {
    const view = refusalView(refused({ InUse: { path: "C:\\data", holder: null } }));
    expect(view.explanation).toContain("Another application is using");
  });

  it("offers Start fresh only for earlier data", () => {
    expect(refusalView(refused({ NeedsFreshStart: { path: "p" } })).canStartFresh).toBe(true);
    for (const refusal of [
      { CreatedByNewerVersion: { path: "p" } },
      { CloudProviderRoot: { path: "p" } },
      { NetworkFilesystem: { path: "p" } },
    ] satisfies StoreRefusal[]) {
      const view = refusalView(refused(refusal));
      expect([view.canRetry, view.canStartFresh]).toEqual([false, false]);
    }
  });

  it("shows the core's message when the failure is not a store refusal", () => {
    const view = refusalView({ code: "invalid_input", message: "Unknown option --x.", store_refusal: null });
    expect(view.title).toBe("Peer Spec could not start");
    expect(view.explanation).toBe("Unknown option --x.");
  });
});
