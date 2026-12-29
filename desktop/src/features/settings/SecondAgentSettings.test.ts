// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { mount, queryOf } from "../../components/mountForTest";
import { secondAgentAllowed, setSecondAgentAllowed } from "../../ipc/agentSettings";
import { SecondAgentSettings } from "./SecondAgentSettings";

vi.mock("../../app/useSettingsChanged", () => ({ useSettingsRevision: () => 0 }));
vi.mock("../../ipc/host", () => ({
  hasHost: () => true,
  describeFailure: (error: unknown) => String(error),
}));
vi.mock("../../ipc/agentSettings", () => ({
  secondAgentAllowed: vi.fn(),
  setSecondAgentAllowed: vi.fn(),
}));

async function settle(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
  });
}

const theSwitch = (container: HTMLElement) =>
  queryOf(container, '[role="switch"][aria-label="Allow a second agent"]', HTMLElement);

beforeEach(() => {
  vi.resetAllMocks();
});

describe("Second agent setting", () => {
  it("shows what is saved and saves a change, or keeps the saved one when that fails", async () => {
    vi.mocked(secondAgentAllowed).mockResolvedValue(true);
    vi.mocked(setSecondAgentAllowed).mockResolvedValueOnce().mockRejectedValueOnce("The store is busy.");
    const { container } = mount(h(SecondAgentSettings));
    await settle();
    expect(theSwitch(container).ariaChecked ?? theSwitch(container).getAttribute("aria-checked")).toBe(
      "true",
    );
    act(() => {
      theSwitch(container).click();
    });
    await settle();
    expect(setSecondAgentAllowed).toHaveBeenLastCalledWith(false);
    expect(theSwitch(container).getAttribute("aria-checked")).toBe("false");
    act(() => {
      theSwitch(container).click();
    });
    await settle();
    expect(setSecondAgentAllowed).toHaveBeenLastCalledWith(true);
    expect(theSwitch(container).getAttribute("aria-checked")).toBe("false");
    expect(container.textContent).toContain("The store is busy.");
  });
});
