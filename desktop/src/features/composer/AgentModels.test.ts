// @vitest-environment happy-dom
import { act, createElement } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { type Mounted, mount } from "../../components/mountForTest";
import type { AgentSetup } from "../../generated/bindings";
import { type AgentModelsState, AgentModelsProvider, useAgentModels } from "./AgentModels";

vi.mock("../../app/workbenchData", () => ({ useWorkbenchData: () => ({ ready: true }) }));
vi.mock("../../app/useSettingsChanged", () => ({ useSettingsRevision: () => 0 }));
vi.mock("../../ipc/agentSettings", () => ({
  agentSwitches: vi.fn().mockResolvedValue(undefined),
  modelVisibility: vi.fn().mockResolvedValue({ shown_models: null, shown_reasoning_efforts: null }),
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
        { provider: "Codex", enabled: false, executable_path: null, version: null, state: "Disabled" },
      ],
    });
    await render();
    expect(latest()?.setup?.providers[0]?.enabled).toBe(false);
    expect(latest()?.failure).toBeNull();
  });
});
