import { describe, expect, it } from "vitest";

import type { ProviderStatus } from "../../generated/bindings";
import { installStateView, stateLine } from "./providerState";

describe("installStateView", () => {
  it("names each state and guides only the ones that block turns", () => {
    expect(installStateView("claude", "Ready")).toEqual({
      label: "Ready",
      unavailable: false,
      guidance: null,
    });
    expect(installStateView("codex", "Disabled").label).toBe("Off");
    expect(installStateView("codex", "NotInstalled")).toMatchObject({
      label: "Not installed",
      unavailable: true,
    });
    expect(installStateView("claude", "NotSignedIn").guidance).toContain(
      "Sign in through Claude Code itself",
    );
    expect(installStateView("claude", { TooOld: { minimum: "2.1.293" } })).toMatchObject({
      label: "Too old",
      guidance: "Update Claude Code to 2.1.293 or newer, then check again.",
    });
    expect(installStateView("codex", { Unavailable: { reason: "timed out" } }).guidance).toBe("timed out");
  });
});

describe("stateLine", () => {
  const ready: ProviderStatus = {
    provider: "codex",
    enabled: true,
    executable_path: "C:\\codex.exe",
    version: "0.130.0",
    state: "Ready",
    sign_in: { SignedIn: { method: "ApiKey", account: null } },
    sign_in_support: { in_app: false, command: null },
    protection: { Sandboxed: { check: "OnRequest" } },
    model_source: "Program",
  };

  it("shows Checking… until the discovery settles, whatever was known before", () => {
    expect(stateLine(ready, true).text).toBe("Checking…");
    expect(stateLine(undefined, true).text).toBe("Checking…");
    expect(stateLine(undefined, false).text).toBe("Not checked");
  });

  it("adds the version to a provider that can run turns only", () => {
    expect(stateLine(ready, false)).toEqual({ text: "Ready (0.130.0)", unavailable: false });
    expect(stateLine({ ...ready, state: "NotSignedIn" }, false)).toEqual({
      text: "Not signed in",
      unavailable: true,
    });
    expect(stateLine({ ...ready, enabled: false, version: null, state: "Disabled" }, false).text).toBe("Off");
  });
});
