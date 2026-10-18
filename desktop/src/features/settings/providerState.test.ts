import { describe, expect, it } from "vitest";

import type { ProviderStatus, SignInState } from "../../generated/bindings";
import { installStateView, providerRowSummary, signInLabel, termsText } from "./providerState";

const ready: ProviderStatus = {
  provider: "Codex",
  enabled: true,
  executable_path: "C:\\codex.exe",
  version: "0.130.0",
  state: "Ready",
  sign_in: { SignedIn: { method: { Subscription: { plan: "plus" } }, account: null } },
  sign_in_support: { in_app: true, command: null },
  protection: { Sandboxed: { check: "OnRequest" } },
};

describe("installStateView", () => {
  it("names each state and guides only the ones that block turns", () => {
    expect(installStateView("ClaudeCode", "Ready")).toEqual({
      label: "Ready",
      unavailable: false,
      guidance: null,
    });
    expect(installStateView("Codex", "Disabled").label).toBe("Off");
    expect(installStateView("Codex", "NotInstalled")).toMatchObject({
      label: "Not installed",
      unavailable: true,
    });
    expect(installStateView("ClaudeCode", { TooOld: { minimum: "2.1.293" } })).toMatchObject({
      label: "Too old",
      guidance: "Update Claude Code to 2.1.293 or newer, then check again.",
    });
    expect(installStateView("Codex", { Unavailable: { reason: "timed out" } }).guidance).toBe("timed out");
  });

  it("leaves the sign-in guidance to the sign-in block", () => {
    expect(installStateView("ClaudeCode", "NotSignedIn")).toEqual({
      label: "Not signed in",
      unavailable: true,
      guidance: null,
    });
  });
});

describe("signInLabel", () => {
  it("words each method the way the program reported it", () => {
    expect(signInLabel("Codex", ready.sign_in)).toEqual({ text: "ChatGPT plan (Plus)", tone: "plain" });
    const claude = (method: SignInState): string => signInLabel("ClaudeCode", method).text;
    expect(claude({ SignedIn: { method: { Subscription: { plan: null } }, account: null } })).toBe(
      "Claude subscription",
    );
    expect(
      claude({ SignedIn: { method: { CloudProvider: { name: "Amazon Bedrock" } }, account: null } }),
    ).toBe("Amazon Bedrock");
    expect(claude({ SignedIn: { method: { Other: { label: "Corporate SSO" } }, account: null } })).toBe(
      "Corporate SSO",
    );
    expect(claude("NotRequired")).toBe("No sign-in needed");
  });

  it("marks an API key as billing and an unread sign-in as unknown, never as signed in", () => {
    expect(signInLabel("ClaudeCode", { SignedIn: { method: "ApiKey", account: null } })).toEqual({
      text: "API key",
      tone: "billing",
    });
    expect(signInLabel("ClaudeCode", { Unknown: { reason: "the program did not answer" } })).toEqual({
      text: "Sign-in unknown",
      tone: "unknown",
    });
  });
});

describe("providerRowSummary", () => {
  it("shows state, version and sign-in for a ready provider", () => {
    expect(providerRowSummary(ready, false)).toEqual({
      state: "Ready",
      unavailable: false,
      version: "0.130.0",
      signIn: { text: "ChatGPT plan (Plus)", tone: "plain" },
    });
  });

  it("shows only Off for a provider that is off and Checking… while a check runs", () => {
    const off: ProviderStatus = { ...ready, enabled: false, version: null, state: "Disabled" };
    expect(providerRowSummary(off, false)).toMatchObject({ state: "Off", version: null, signIn: null });
    expect(providerRowSummary(ready, true)).toMatchObject({
      state: "Checking…",
      version: null,
      signIn: null,
    });
  });

  it("does not repeat the sign-in beside a state that already blocks turns", () => {
    const signedOut: ProviderStatus = { ...ready, state: "NotSignedIn", sign_in: "NotSignedIn" };
    expect(providerRowSummary(signedOut, false)).toMatchObject({
      state: "Not signed in",
      unavailable: true,
      signIn: null,
    });
    const missing: ProviderStatus = { ...ready, state: "NotInstalled", version: null, executable_path: null };
    expect(providerRowSummary(missing, false)).toMatchObject({ state: "Not installed", version: null });
  });
});

describe("termsText", () => {
  it("states the user's own sign-in and the vendor's terms in plain text", () => {
    expect(termsText("ClaudeCode")).toBe("Uses your own Claude Code sign-in. Anthropic's terms apply.");
    expect(termsText("Codex")).toBe("Uses your own Codex sign-in. OpenAI's terms apply.");
  });
});
