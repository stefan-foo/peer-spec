import { describe, expect, it } from "vitest";

import type { InstallState, ProviderStatus, SignInState } from "../../generated/bindings";
import { installStateView, providerRowSummary, signInLabel, termsText } from "./providerState";

const ready: ProviderStatus = {
  provider: "codex",
  display_name: "Codex",
  enabled: true,
  executable_path: "C:\\codex.exe",
  version: "0.130.0",
  state: "Ready",
  sign_in: { SignedIn: { method: { Subscription: { plan: "plus" } } } },
  sign_in_support: { in_app: true, command: null, api_key: "InApp" },
  protection: { Sandboxed: { check: "OnRequest" } },
  model_source: "Program",
};

const names = { codex: "Codex", claude: "Claude Code" } as const;
const stateOf = (provider: "codex" | "claude", state: InstallState) =>
  installStateView({ provider, display_name: names[provider], state });

it("describes OpenCode backend authentication without claiming a verified sign-in", () => {
  expect(signInLabel("opencode", { Unknown: { reason: "Backend-managed credentials" } })).toEqual({
    text: "Managed by OpenCode",
    tone: "plain",
  });
});

describe("installStateView", () => {
  it("names each state and guides only the ones that block turns", () => {
    expect(stateOf("claude", "Ready")).toEqual({
      label: "Ready",
      unavailable: false,
      guidance: null,
    });
    expect(stateOf("codex", "Disabled").label).toBe("Off");
    expect(stateOf("codex", "NotInstalled")).toMatchObject({
      label: "Not installed",
      unavailable: true,
    });
    expect(stateOf("claude", { TooOld: { minimum: "2.1.293" } })).toMatchObject({
      label: "Too old",
      guidance: "Update Claude Code to 2.1.293 or newer, then check again.",
    });
    expect(stateOf("codex", { Unavailable: { reason: "timed out" } }).guidance).toBe("timed out");
  });

  it("leaves the sign-in guidance to the sign-in block", () => {
    expect(stateOf("claude", "NotSignedIn")).toEqual({
      label: "Not signed in",
      unavailable: true,
      guidance: null,
    });
  });
});

describe("signInLabel", () => {
  it("words each method the way the program reported it", () => {
    expect(signInLabel("codex", ready.sign_in)).toEqual({ text: "ChatGPT plan (Plus)", tone: "plain" });
    const claude = (method: SignInState): string => signInLabel("claude", method).text;
    expect(claude({ SignedIn: { method: { Subscription: { plan: null } } } })).toBe("Claude subscription");
    expect(claude({ SignedIn: { method: { CloudProvider: { name: "Amazon Bedrock" } } } })).toBe(
      "Amazon Bedrock",
    );
    expect(claude({ SignedIn: { method: { Other: { label: "Corporate SSO" } } } })).toBe("Corporate SSO");
    expect(claude("NotRequired")).toBe("No sign-in needed");
  });

  it("marks an API key as billing and an unread sign-in as unknown, never as signed in", () => {
    expect(signInLabel("claude", { SignedIn: { method: "ApiKey" } })).toEqual({
      text: "API key",
      tone: "billing",
    });
    expect(signInLabel("claude", { Unknown: { reason: "the program did not answer" } })).toEqual({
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
    expect(termsText({ provider: "claude", display_name: "Claude Code" })).toBe(
      "Uses your own Claude Code sign-in. Anthropic's terms apply.",
    );
    expect(termsText(ready)).toBe("Uses your own Codex sign-in. OpenAI's terms apply.");
  });
});
