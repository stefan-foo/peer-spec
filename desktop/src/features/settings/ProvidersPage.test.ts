// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { click, fire, mount, query, queryOf } from "../../components/mountForTest";
import type { AgentSetup, ProviderStatus } from "../../generated/bindings";
import {
  checkProvider,
  providerProgram,
  refreshSignIn,
  saveProviderProgram,
  signInProvider,
  signOutProvider,
} from "../../ipc/agentSettings";
import { writeClipboardText } from "../../ipc/clipboard";
import { cancelOperation } from "../../ipc/projects";
import { ProvidersPage } from "./ProvidersPage";

const models = vi.hoisted(() => {
  const state: Record<string, unknown> = {};
  return { state };
});

vi.mock("../../app/useSettingsChanged", () => ({ useSettingsRevision: () => 0 }));
vi.mock("../composer/AgentModels", () => ({ useAgentModels: () => models.state }));
vi.mock("../../ipc/agentSettings", () => ({
  checkProvider: vi.fn(),
  refreshSignIn: vi.fn(),
  signInProvider: vi.fn(),
  signOutProvider: vi.fn(),
  providerProgram: vi.fn(),
  saveProviderProgram: vi.fn(),
  chooseProgramFile: vi.fn(),
}));
vi.mock("../../ipc/clipboard", () => ({ writeClipboardText: vi.fn() }));
vi.mock("../../ipc/host", () => ({
  hasHost: () => true,
  describeFailure: (error: unknown) => String(error),
  failureCode: (error: unknown) =>
    error instanceof Error && error.message === "cancelled" ? "cancelled" : undefined,
}));
vi.mock("../../ipc/projects", () => ({
  newOperationId: () => "operation",
  cancelOperation: vi.fn(),
}));
vi.mock("./ProviderLimits", () => ({
  limitsSearchTerms: ["Usage limits"],
  ProviderLimits: ({ provider }: { provider: string }) => h("div", { "data-limits": provider }),
}));
vi.mock("./ProviderCostRow", () => ({ ProviderCostRow: () => null }));
vi.mock("./ProviderOptions", () => ({
  providerOptionsSearchTerms: ["MCP servers"],
  optionSearchTerms: () => ["MCP servers"],
  ProviderOptions: ({ provider }: { provider: string }) => h("div", { "data-options": provider }),
}));
vi.mock("./ProtectionStatus", () => ({ ProtectionStatus: () => h("div", { "data-codex-protection": "" }) }));

const codex: ProviderStatus = {
  provider: "codex",
  display_name: "Codex",
  enabled: true,
  executable_path: "C:\\codex.exe",
  version: "0.143.0",
  state: "Ready",
  sign_in: { SignedIn: { method: { Subscription: { plan: null } } } },
  sign_in_support: { in_app: false, command: null, api_key: "NotOffered" },
  protection: { Sandboxed: { check: "OnRequest" } },
  model_source: "Program",
};

const claude: ProviderStatus = {
  provider: "claude",
  display_name: "Claude Code",
  enabled: true,
  executable_path: "C:\\claude.exe",
  version: "2.1.296",
  state: "Ready",
  sign_in: { SignedIn: { method: { Subscription: { plan: null } } } },
  sign_in_support: {
    in_app: false,
    command: "claude auth login",
    api_key: { Command: { command: "claude auth login --console" } },
  },
  protection: "Unconfined",
  model_source: "Program",
};

function setup(...providers: ProviderStatus[]): AgentSetup {
  return {
    available: true,
    diagnostic: null,
    models: [],
    configuration: null,
    providers,
  };
}

function show(...providers: ProviderStatus[]): void {
  models.state = {
    setup: setup(...providers),
    discover: vi.fn(),
    discovering: false,
    refusal: null,
  };
}

async function settle(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
  });
}

function row(container: HTMLElement, name: string): HTMLElement {
  const found = [...container.querySelectorAll<HTMLElement>("[role=option]")].find((entry) =>
    entry.textContent.startsWith(name),
  );
  if (found === undefined) throw new Error(`No row ${name}`);
  return found;
}

function button(container: HTMLElement, label: string): HTMLButtonElement {
  const found = [...container.querySelectorAll("button")].find((entry) => entry.textContent.trim() === label);
  if (found === undefined) throw new Error(`No button ${label}`);
  return found;
}

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(cancelOperation).mockResolvedValue(null);
  vi.mocked(providerProgram).mockResolvedValue({ enabled: true, executable_path: null });
  vi.mocked(saveProviderProgram).mockImplementation((_provider, program) => Promise.resolve(program));
  vi.mocked(checkProvider).mockResolvedValue(claude);
});

describe("Providers page rows", () => {
  it("lists the core's providers in its order with state, version and sign-in method", async () => {
    show(codex, claude);
    const view = mount(h(ProvidersPage));
    await settle();
    const rows = [...view.container.querySelectorAll("[role=option]")].map((entry) => entry.textContent);
    expect(rows).toEqual(["CodexReady0.143.0ChatGPT plan", "Claude CodeReady2.1.296Claude subscription"]);
    expect(view.container.querySelector(".settings-pane-body[data-wide]")).not.toBeNull();
    expect(view.container.querySelector(".provider-layout")).not.toBeNull();
    view.unmount();
  });

  it("selects the row a link from another page asks for", async () => {
    show(codex, claude);
    const view = mount(h(ProvidersPage, { request: { provider: "claude" } }));
    await settle();
    expect(row(view.container, "Claude Code").getAttribute("aria-selected")).toBe("true");
    expect(query(view.container, ".provider-details").textContent).toContain("Claude Code");
    // A later ask selects again, even after the person chose another row.
    click(row(view.container, "Codex"));
    expect(row(view.container, "Codex").getAttribute("aria-selected")).toBe("true");
    view.rerender(h(ProvidersPage, { request: { provider: "claude" } }));
    expect(row(view.container, "Claude Code").getAttribute("aria-selected")).toBe("true");
    view.unmount();
  });

  it("shows an API key on the row as the billing method", async () => {
    show(codex, { ...claude, sign_in: { SignedIn: { method: "ApiKey" } } });
    const view = mount(h(ProvidersPage));
    await settle();
    expect(query(row(view.container, "Claude Code"), ".provider-row-signin").getAttribute("data-tone")).toBe(
      "billing",
    );
    expect(row(view.container, "Claude Code").textContent).toContain("API key");
    view.unmount();
  });

  it("never shows an unread sign-in as signed in", async () => {
    show(codex, { ...claude, sign_in: { Unknown: { reason: "the program did not answer" } } });
    const view = mount(h(ProvidersPage));
    await settle();
    expect(row(view.container, "Claude Code").textContent).toContain("Sign-in unknown");
    click(row(view.container, "Claude Code"));
    expect(query(view.container, ".provider-details").textContent).not.toContain("Signed in");
    expect(query(view.container, ".provider-details").textContent).toContain("Unknown");
    view.unmount();
  });

  it("words each readiness state, with the version only where there is a program", async () => {
    show(
      { ...codex, state: "NotSignedIn", sign_in: "NotSignedIn" },
      { ...claude, state: { TooOld: { minimum: "2.1.296" } }, version: "2.1.150" },
    );
    const view = mount(h(ProvidersPage));
    await settle();
    expect(row(view.container, "Codex").textContent).toBe("CodexNot signed in0.143.0");
    expect(row(view.container, "Claude Code").textContent).toBe("Claude CodeToo old2.1.150");
    show(
      { ...codex, enabled: false, state: "Disabled", version: null },
      { ...claude, state: "NotInstalled", version: null },
    );
    view.rerender(h(ProvidersPage));
    expect(row(view.container, "Codex").textContent).toBe("CodexOff");
    expect(row(view.container, "Claude Code").textContent).toBe("Claude CodeNot installed");
    view.unmount();
  });
});

describe("Providers page details", () => {
  it("shows the command to sign in with Copy for a provider signed out", async () => {
    show(codex, { ...claude, state: "NotSignedIn", sign_in: "NotSignedIn" });
    const view = mount(h(ProvidersPage));
    await settle();
    click(row(view.container, "Claude Code"));
    expect(query(view.container, ".provider-command code").textContent).toBe("claude auth login");
    click(button(view.container, "Copy"));
    await settle();
    expect(writeClipboardText).toHaveBeenCalledExactlyOnceWith("claude auth login");
    // No in-app login and no terminal launcher.
    expect(button(view.container, "Check again")).toBeDefined();
    expect(view.container.textContent).not.toContain("Sign in");
    expect(view.container.textContent).not.toContain("Open terminal");
    view.unmount();
  });

  it("carries the terms info popover of the selected provider", async () => {
    show(codex, claude);
    const view = mount(h(ProvidersPage));
    await settle();
    expect(query(view.container, ".provider-details .ps-info-description").textContent).toBe(
      "Uses your own Codex sign-in. OpenAI's terms apply.",
    );
    click(row(view.container, "Claude Code"));
    expect(query(view.container, ".provider-details .ps-info-description").textContent).toBe(
      "Uses your own Claude Code sign-in. Anthropic's terms apply.",
    );
    view.unmount();
  });

  it("says what protects each provider's commands, from the core", async () => {
    show(codex, claude);
    const view = mount(h(ProvidersPage));
    await settle();
    expect(view.container.querySelector("[data-codex-protection]")).not.toBeNull();
    click(row(view.container, "Claude Code"));
    expect(query(view.container, ".provider-details").textContent).toContain("No command sandbox on");
    expect(query(view.container, ".provider-details").textContent).toContain("Commands run unconfined");
    show(codex, { ...claude, protection: { Sandboxed: { check: "AtTurnStart" } } });
    view.rerender(h(ProvidersPage));
    expect(query(view.container, ".provider-details").textContent).toContain(
      "Commands run in Claude Code's sandbox",
    );
    view.unmount();
  });

  it("says where the model list comes from, and why a built-in list is used", async () => {
    show(codex, {
      ...claude,
      model_source: { Curated: { reason: "the program did not answer" } },
    });
    const view = mount(h(ProvidersPage));
    await settle();
    expect(view.container.textContent).toContain("From the program");
    expect(view.container.querySelector('button[aria-label="About the Codex model list"]')).toBeNull();
    click(row(view.container, "Claude Code"));
    const details = query(view.container, ".provider-details");
    expect(details.textContent).toContain("Built-in list");
    expect(details.textContent).not.toContain("From the program");
    expect(query(details, "[title*='Reason: the program did not answer']").textContent).toBe("Built-in list");
    view.unmount();
  });

  it("shows no limits, version or sign-in for a provider that is off", async () => {
    show({ ...codex, enabled: false, state: "Disabled", version: null }, claude);
    const view = mount(h(ProvidersPage));
    await settle();
    const details = query(view.container, ".provider-details");
    expect(details.querySelector("[data-limits]")).toBeNull();
    expect(details.textContent).not.toContain("Sign-in");
    expect(details.textContent).not.toContain("Version");
    click(row(view.container, "Claude Code"));
    expect(query(view.container, ".provider-details [data-limits]").getAttribute("data-limits")).toBe(
      "claude",
    );
    view.unmount();
  });
});

describe("Providers page opening", () => {
  it("checks the providers once when nothing was checked yet", async () => {
    const discover = vi.fn();
    models.state = { setup: null, discover, discovering: false, refusal: null };
    const view = mount(h(ProvidersPage));
    await settle();
    expect(discover).toHaveBeenCalledOnce();
    view.rerender(h(ProvidersPage));
    expect(discover).toHaveBeenCalledOnce();
    expect(view.container.textContent).not.toContain("have not been checked");
    view.unmount();
  });
});

describe("Providers page checks", () => {
  it("shows setup guidance for a missing program and an alert only when Find fails", async () => {
    const missing: ProviderStatus = {
      ...claude,
      state: "NotInstalled",
      version: null,
      executable_path: null,
    };
    show(missing);
    vi.mocked(checkProvider).mockResolvedValueOnce(missing).mockRejectedValueOnce(new Error("Access denied"));
    const view = mount(h(ProvidersPage));
    await settle();
    click(button(view.container, "Find"));
    await settle();

    const details = query(view.container, ".provider-details");
    expect(details.querySelectorAll(".ps-notice")).toHaveLength(1);
    expect(query(details, '[data-severity="information"]').textContent).toContain("Install Claude Code");
    expect(details.querySelector('[role="alert"]')).toBeNull();

    click(button(view.container, "Find"));
    await settle();
    expect(details.querySelectorAll('[role="alert"]')).toHaveLength(1);
    expect(query(details, '[role="alert"]').textContent).toContain("Access denied");
    view.unmount();
  });

  it("checks only the selected provider with Check again", async () => {
    show(codex, claude);
    const view = mount(h(ProvidersPage));
    await settle();
    click(row(view.container, "Claude Code"));
    click(button(view.container, "Check again"));
    await settle();
    expect(checkProvider).toHaveBeenCalledExactlyOnceWith("claude", "operation");
    // A check that succeeded leaves no notice; only a failed one is reported.
    expect(query(view.container, ".provider-details").textContent).not.toContain("could not be checked");
    view.unmount();
  });

  it("reads the sign-in of the providers that sign in elsewhere when the window regains focus, once per focus", async () => {
    show(codex, claude);
    let finish: (status: ProviderStatus) => void = () => undefined;
    vi.mocked(refreshSignIn).mockReturnValue(new Promise((resolve) => (finish = resolve)));
    const view = mount(h(ProvidersPage));
    await settle();
    expect(refreshSignIn).not.toHaveBeenCalled();
    act(() => {
      window.dispatchEvent(new Event("focus"));
      window.dispatchEvent(new Event("focus"));
    });
    expect(refreshSignIn).toHaveBeenCalledExactlyOnceWith("claude", "operation");
    expect(checkProvider).not.toHaveBeenCalled();
    finish(claude);
    await settle();
    view.unmount();
    act(() => {
      window.dispatchEvent(new Event("focus"));
    });
    expect(refreshSignIn).toHaveBeenCalledOnce();
  });

  it("turns a provider on, saves its section and checks that provider only", async () => {
    show(codex, { ...claude, enabled: false, state: "Disabled", version: null });
    vi.mocked(providerProgram).mockImplementation((provider) =>
      Promise.resolve({ enabled: provider !== "claude", executable_path: null }),
    );
    const view = mount(h(ProvidersPage));
    await settle();
    const toggle = query(view.container, "button[role=switch][aria-label='Use Claude Code']");
    expect(toggle.getAttribute("aria-checked")).toBe("false");
    click(toggle);
    await settle();
    expect(saveProviderProgram).toHaveBeenCalledExactlyOnceWith("claude", {
      enabled: true,
      executable_path: null,
    });
    expect(checkProvider).toHaveBeenCalledExactlyOnceWith("claude", "operation");
    view.unmount();
  });

  it("shows why a check failed", async () => {
    show(codex, claude);
    vi.mocked(checkProvider).mockRejectedValue(new Error("the program failed"));
    const view = mount(h(ProvidersPage));
    await settle();
    click(button(view.container, "Check again"));
    await settle();
    expect(view.container.textContent).toContain("Codex could not be checked");
    expect(view.container.textContent).toContain("the program failed");
    view.unmount();
  });
});

describe("Providers page sign-in", () => {
  const signedOut: ProviderStatus = {
    ...codex,
    state: "NotSignedIn",
    sign_in: "NotSignedIn",
    sign_in_support: { in_app: true, command: null, api_key: "InApp" },
  };
  const signedIn: ProviderStatus = { ...signedOut, state: "Ready", sign_in: codex.sign_in };

  it.each([
    ["1.19.3", " --provider "],
    ["2.1.4", " "],
    [null, null],
  ] as const)("copies the OpenCode login command for each backend on %s", async (version, separator) => {
    show({
      ...claude,
      provider: "opencode",
      display_name: "OpenCode",
      version,
      sign_in: { Unknown: { reason: "Backend-managed credentials" } },
      sign_in_support: {
        in_app: false,
        command: "opencode auth login",
        api_key: { Command: { command: "opencode auth login" } },
      },
    });
    const view = mount(h(ProvidersPage));
    await settle();
    const details = query(view.container, ".provider-details");
    expect(details.textContent).toContain("Managed by OpenCode");
    const select = queryOf(details, 'select[aria-label="OpenCode model provider"]', HTMLSelectElement);
    const command = query(details, ".provider-command code");
    expect(command.textContent).toBe("opencode auth login");
    for (const backend of ["google", "deepseek"]) {
      select.value = backend;
      fire(select, "change");
      const expected =
        separator === null ? "opencode auth login" : `opencode auth login${separator}${backend}`;
      expect(command.textContent).toBe(expected);
      click(button(details, "Copy"));
      await settle();
      expect(writeClipboardText).toHaveBeenLastCalledWith(expected);
      expect(details.textContent).toContain(backend === "google" ? "Google AI Studio" : "DeepSeek API key");
      expect(details.textContent).toContain(`${backend}/`);
      expect(details.querySelector('input[type="password"]')).toBeNull();
    }
    select.value = "any";
    fire(select, "change");
    expect(command.textContent).toBe("opencode auth login");
    expect(details.textContent).not.toContain("Use API key");
    view.unmount();
  });

  it("waits for the browser with Cancel, then shows the setup the core announced", async () => {
    show(signedOut, claude);
    let finish: (status: ProviderStatus) => void = () => undefined;
    vi.mocked(signInProvider).mockReturnValue(new Promise((resolve) => (finish = resolve)));
    const view = mount(h(ProvidersPage));
    await settle();
    click(button(view.container, "Sign in"));
    await settle();
    expect(signInProvider).toHaveBeenCalledExactlyOnceWith("codex", "operation");
    expect(view.container.textContent).toContain("Waiting for the browser…");
    expect(button(view.container, "Cancel")).toBeDefined();
    // The window's models adopt the setup the core announced after the sign-in.
    show(signedIn, claude);
    finish(signedIn);
    await settle();
    expect(view.container.textContent).not.toContain("Waiting for the browser…");
    expect(button(view.container, "Sign out")).toBeDefined();
    view.unmount();
  });

  it("cancels the running sign-in's operation and returns to the previous state without a message", async () => {
    show(signedOut, claude);
    let fail: (error: Error) => void = () => undefined;
    vi.mocked(signInProvider).mockReturnValue(new Promise((_, reject) => (fail = reject)));
    const view = mount(h(ProvidersPage));
    await settle();
    click(button(view.container, "Sign in"));
    await settle();
    click(button(view.container, "Cancel"));
    expect(cancelOperation).toHaveBeenCalledExactlyOnceWith("operation");
    fail(new Error("cancelled"));
    await settle();
    expect(button(view.container, "Sign in")).toBeDefined();
    expect(view.container.textContent).not.toContain("could not be signed in");
    view.unmount();
  });

  it("signs out and shows the announced setup that is not signed in", async () => {
    show(signedIn, claude);
    vi.mocked(signOutProvider).mockImplementation(() => {
      // The window's models adopt the setup the core announced after the sign-out.
      show(signedOut, claude);
      return Promise.resolve(signedOut);
    });
    const view = mount(h(ProvidersPage));
    await settle();
    click(button(view.container, "Sign out"));
    await settle();
    expect(signOutProvider).toHaveBeenCalledExactlyOnceWith("codex", "operation");
    expect(button(view.container, "Sign in")).toBeDefined();
    expect(query(view.container, ".provider-details").textContent).toContain("Not signed in");
    view.unmount();
  });

  it("shows why a sign-in failed and offers Sign in again", async () => {
    show(signedOut, claude);
    vi.mocked(signInProvider).mockRejectedValue(new Error("the sign-in timed out"));
    const view = mount(h(ProvidersPage));
    await settle();
    click(button(view.container, "Sign in"));
    await settle();
    expect(view.container.textContent).toContain("Codex could not be signed in");
    expect(view.container.textContent).toContain("the sign-in timed out");
    expect(button(view.container, "Sign in")).toBeDefined();
    view.unmount();
  });

  it("offers no in-app buttons for a provider that signs in elsewhere", async () => {
    show(codex, { ...claude, state: "NotSignedIn", sign_in: "NotSignedIn" });
    const view = mount(h(ProvidersPage));
    await settle();
    click(row(view.container, "Claude Code"));
    expect(
      [...view.container.querySelectorAll("button")].map((entry) => entry.textContent.trim()),
    ).not.toContain("Sign in");
    view.unmount();
  });
});

it("offers Google Antigravity's own sign-in and Ask-only capabilities", async () => {
  show({
    ...claude,
    provider: "antigravity",
    display_name: "Google Antigravity",
    executable_path: "C:/Programs/agy.exe",
    version: "1.5.14",
    state: "NotSignedIn",
    sign_in: "NotSignedIn",
    sign_in_support: { in_app: false, command: "agy acp --login", api_key: "NotOffered" },
    protection: "NoCommands",
  });
  const view = mount(h(ProvidersPage));
  try {
    await settle();
    const details = query(view.container, ".provider-details");
    expect(details.querySelector('[data-options="antigravity"]')).not.toBeNull();
    expect(details.textContent).toContain("File changes, commands and web tools are disabled.");
    expect(query(details, ".provider-command code").textContent).toBe("agy acp --login");
    expect(details.textContent).toContain("GEMINI_API_KEY");
    expect(details.textContent).toContain("restart Peer Spec");
    expect(details.querySelector('button[role="switch"]')).toBeNull();
    expect(details.textContent).not.toContain("Full access");
    expect(signInProvider).not.toHaveBeenCalled();
  } finally {
    view.unmount();
  }
});
