// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount } from "../../components/mountForTest";
import type { ProviderStatus } from "../../generated/bindings";
import { ProviderSignIn } from "./ProviderSignIn";
import type { ProviderSignInControl } from "./useProviderSignIn";

vi.mock("../../ipc/clipboard", () => ({ writeClipboardText: vi.fn() }));

const signedOut: ProviderStatus = {
  provider: "codex",
  display_name: "Codex",
  enabled: true,
  executable_path: "C:\\codex.exe",
  version: "0.143.0",
  state: "NotSignedIn",
  sign_in: "NotSignedIn",
  sign_in_support: { in_app: true, command: null },
  protection: { Sandboxed: { check: "OnRequest" } },
  model_source: "Program",
};

function actions(overrides: Partial<ProviderSignInControl> = {}): ProviderSignInControl {
  return {
    inProgress: false,
    failure: undefined,
    signIn: vi.fn(),
    signOut: vi.fn(),
    cancel: vi.fn(),
    ...overrides,
  };
}

function labels(container: HTMLElement): string[] {
  return [...container.querySelectorAll("button")].map((entry) => entry.textContent.trim());
}

describe("ProviderSignIn", () => {
  it("offers Sign in to a signed-out provider the program can sign in, and Sign out once signed in", () => {
    const calls = actions();
    const view = mount(h(ProviderSignIn, { status: signedOut, signIn: calls }));
    expect(labels(view.container)).toEqual(["Sign in"]);
    click([...view.container.querySelectorAll("button")][0] as HTMLElement);
    expect(calls.signIn).toHaveBeenCalledOnce();
    view.rerender(
      h(ProviderSignIn, {
        status: {
          ...signedOut,
          state: "Ready",
          sign_in: { SignedIn: { method: { Subscription: { plan: "plus" } } } },
        },
        signIn: calls,
      }),
    );
    expect(labels(view.container)).toEqual(["Sign out"]);
    expect(view.container.textContent).toContain("Signed in · ChatGPT plan (Plus)");
    view.unmount();
  });

  it("shows the browser wait with Cancel while the program's sign-in is open", () => {
    const calls = actions({ inProgress: true });
    const view = mount(h(ProviderSignIn, { status: signedOut, signIn: calls }));
    expect(view.container.textContent).toContain("Waiting for the browser…");
    expect(labels(view.container)).toEqual(["Cancel"]);
    view.unmount();
  });

  it("shows no sign-in buttons for a provider the app cannot sign in, only its command", () => {
    const status: ProviderStatus = {
      ...signedOut,
      provider: "claude",
      display_name: "Claude Code",
      sign_in_support: { in_app: false, command: "claude auth login" },
    };
    const view = mount(h(ProviderSignIn, { status, signIn: actions() }));
    expect(labels(view.container)).not.toContain("Sign in");
    expect(view.container.querySelector(".provider-command code")?.textContent).toBe("claude auth login");
    view.unmount();
  });

  it("gives the reason for an unknown sign-in", () => {
    const status: ProviderStatus = {
      ...signedOut,
      state: "Ready",
      sign_in: { Unknown: { reason: "the program did not answer" } },
    };
    const view = mount(h(ProviderSignIn, { status, signIn: actions() }));
    expect(view.container.textContent).toContain("Unknown");
    expect(view.container.querySelector(".ps-info-description")?.textContent).toBe(
      "the program did not answer",
    );
    view.unmount();
  });
});
