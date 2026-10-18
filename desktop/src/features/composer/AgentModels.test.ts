// @vitest-environment happy-dom
import { act, createElement } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { type Mounted, mount } from "../../components/mountForTest";
import type { AgentSetup } from "../../generated/bindings";
import { type AgentModelsState, AgentModelsProvider, useAgentModels } from "./AgentModels";

vi.mock("../../app/workbenchData", () => ({ useWorkbenchData: () => ({ ready: true }) }));
vi.mock("../../app/useSettingsChanged", () => ({ useSettingsRevision: () => 0 }));
// A setup-changed notice: `announce()` makes the window's setup revision grow.
const notices = vi.hoisted(() => ({ announce: (): void => undefined }));
vi.mock("../../app/useEntityRevision", async () => {
  const { useEffect, useState } = await import("react");
  return {
    useEntityRevision: () => {
      const [revision, setRevision] = useState(0);
      useEffect(() => {
        notices.announce = () => {
          setRevision((count) => count + 1);
        };
      });
      return revision;
    },
  };
});
vi.mock("../../ipc/agentSettings", () => ({
  agentSwitches: vi.fn().mockResolvedValue({ debug_diagnostics: false }),
  codexSettings: vi.fn().mockResolvedValue({
    enabled: true,
    executable_path: null,
    mcp_servers_enabled: true,
    plugins_enabled: true,
    skills_enabled: true,
  }),
  modelPickerState: vi.fn().mockResolvedValue({ models: [], rows: [], unavailable: false }),
}));
vi.mock("../../ipc/projects", () => ({
  cancelOperation: vi.fn().mockResolvedValue(undefined),
  newOperationId: () => "operation",
}));
vi.mock("../../ipc/composer", () => ({
  agentConfiguration: vi.fn().mockResolvedValue(null),
  discoverAgent: vi.fn(),
  latestAgentSetup: vi.fn(),
}));

import { discoverAgent, latestAgentSetup } from "../../ipc/composer";
import { modelPickerState } from "../../ipc/agentSettings";
import { CommandError } from "../../ipc/host";

const setup: AgentSetup = {
  executable_path: "C:\\Codex\\codex.exe",
  available: true,
  diagnostic: null,
  models: [],
  configuration: null,
  providers: [],
};

let mounted: Mounted | undefined;
const report = vi.fn<(state: AgentModelsState) => void>();
afterEach(() => {
  mounted?.unmount();
  mounted = undefined;
  vi.clearAllMocks();
});

/** The provider's state as the last render reported it. */
const latest = (): AgentModelsState | undefined => report.mock.lastCall?.[0];

function Probe({ onState }: { onState: (state: AgentModelsState) => void }) {
  onState(useAgentModels());
  return null;
}

async function render() {
  mounted = mount(createElement(AgentModelsProvider, null, createElement(Probe, { onState: report })));
  await act(async () => {
    await Promise.resolve();
  });
}

describe("AgentModelsProvider (SPEC-014 D12)", () => {
  it("clears old picker choices when the core rejects refreshed preferences", async () => {
    vi.mocked(latestAgentSetup).mockResolvedValue(null);
    await render();
    expect(latest()?.pickable).not.toBeNull();
    const state = latest();
    if (state === undefined) throw new Error("Expected provider state");
    const error = new CommandError({
      kind: "workbench",
      failure: { code: "invalid_input", message: "Invalid model-visibility.json", store_refusal: null },
    });
    vi.mocked(modelPickerState).mockRejectedValueOnce(error);
    await act(async () => {
      await expect(state.refreshPickable()).rejects.toEqual(error);
    });
    expect(latest()?.pickable).toBeNull();
  });

  it("clears old picker choices and reports a core failure after model discovery", async () => {
    vi.mocked(latestAgentSetup).mockResolvedValue(null);
    await render();
    expect(latest()?.pickable).not.toBeNull();
    const state = latest();
    if (state === undefined) throw new Error("Expected provider state");
    vi.mocked(modelPickerState).mockRejectedValueOnce(
      new CommandError({
        kind: "workbench",
        failure: { code: "unavailable", message: "No reasoning levels", store_refusal: null },
      }),
    );
    vi.mocked(discoverAgent).mockResolvedValue(setup);
    await act(async () => {
      state.discover();
      await Promise.resolve();
    });
    expect(latest()?.pickable).toBeNull();
    expect(latest()?.failure).toContain("No reasoning levels");
  });

  it("adopts the launch's discovery without starting one", async () => {
    let settle: (value: AgentSetup | null) => void = () => undefined;
    vi.mocked(latestAgentSetup).mockReturnValue(new Promise((resolve) => (settle = resolve)));
    await render();
    expect(latest()?.discovering).toBe(true);
    expect(latest()?.setup).toBeNull();

    await act(async () => {
      settle(setup);
      await Promise.resolve();
    });
    expect(latest()?.discovering).toBe(false);
    expect(latest()?.setup).toEqual(setup);
    expect(latest()?.failure).toBeNull();
    expect(discoverAgent).not.toHaveBeenCalled();
  });

  it("shows an unavailable launch result and leaves the manual discovery when none ran", async () => {
    vi.mocked(latestAgentSetup).mockResolvedValue({
      ...setup,
      available: false,
      diagnostic: "Codex is unavailable: install Codex.",
    });
    await render();
    expect(latest()?.failure).toBe("Codex is unavailable: install Codex.");
    mounted?.unmount();
    mounted = undefined;

    vi.mocked(latestAgentSetup).mockResolvedValue(null);
    await render();
    expect(latest()?.discovering).toBe(false);
    expect(latest()?.setup).toBeNull();
    expect(discoverAgent).not.toHaveBeenCalled();
  });

  it("does not report a turned-off Codex as a failure", async () => {
    vi.mocked(latestAgentSetup).mockResolvedValue({
      ...setup,
      available: false,
      diagnostic: null,
      providers: [
        {
          provider: "codex",
          display_name: "Codex",
          enabled: false,
          executable_path: null,
          version: null,
          state: "Disabled",
          sign_in: { Unknown: { reason: "Codex is turned off, so its sign-in was not read." } },
          sign_in_support: { in_app: false, command: null },
          protection: { Sandboxed: { check: "OnRequest" } },
          model_source: "Program",
        },
      ],
    });
    await render();
    expect(latest()?.setup?.providers[0]?.enabled).toBe(false);
    expect(latest()?.failure).toBeNull();
  });

  it("adopts a setup the core announced, and leaves an unchanged one alone", async () => {
    vi.mocked(latestAgentSetup).mockResolvedValue(setup);
    await render();
    const revision = latest()?.revision ?? -1;
    const announce = async (): Promise<void> => {
      await act(async () => {
        notices.announce();
        await Promise.resolve();
        await Promise.resolve();
      });
    };

    await announce();
    expect(latest()?.revision).toBe(revision);

    const checked: AgentSetup = { ...setup, available: false, diagnostic: "Codex did not start." };
    vi.mocked(latestAgentSetup).mockResolvedValue(checked);
    await announce();
    expect(latest()?.setup).toEqual(checked);
    expect(latest()?.failure).toBe("Codex did not start.");
    expect(latest()?.revision).toBe(revision + 1);
    expect(discoverAgent).not.toHaveBeenCalled();
  });
});
