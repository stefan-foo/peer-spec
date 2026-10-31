// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { click, mount, query, queryOf } from "../../components/mountForTest";
import type { CollaborationState } from "../../generated/bindings";
import {
  collaborationProfile,
  collaborationState,
  saveCollaborationProfile,
  setCollaborationEnabled,
  suggestedDisplayName,
} from "../../ipc/collaboration";
import { CollaborationSettings } from "./CollaborationSettings";

vi.mock("../../app/useEntityRevision", () => ({ useEntityRevision: () => 0 }));
vi.mock("../../app/useSettingsChanged", () => ({ useSettingsRevision: () => 0 }));
vi.mock("../../ipc/collaboration", () => ({
  collaborationProfile: vi.fn(),
  collaborationState: vi.fn(),
  saveCollaborationProfile: vi.fn(),
  setCollaborationEnabled: vi.fn(),
  suggestedDisplayName: vi.fn(),
}));
vi.mock("../../ipc/host", () => ({
  hasHost: () => true,
  describeFailure: (error: unknown) => String(error),
}));

const off: CollaborationState = { phase: "Disabled", generation: 0 };
const on: CollaborationState = { phase: "EnabledIdle", generation: 1 };

async function settle(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
  });
}

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(collaborationState).mockResolvedValue(off);
  vi.mocked(setCollaborationEnabled).mockResolvedValue(on);
  vi.mocked(collaborationProfile).mockResolvedValue({ display_name: null });
  vi.mocked(suggestedDisplayName).mockResolvedValue("Alex");
  vi.mocked(saveCollaborationProfile).mockResolvedValue(null);
});

describe("Collaboration settings without a provider", () => {
  it("loads off, exposes accessible help, and saves both choices through the core", async () => {
    const view = mount(h(CollaborationSettings));
    await settle();
    const toggle = queryOf(view.container, "[role=switch]", HTMLButtonElement);
    expect(toggle.getAttribute("aria-checked")).toBe("false");
    const info = query(view.container, "button[aria-label='About collaboration']");
    click(info);
    expect(document.body.textContent).toContain("It starts no session or network activity");
    vi.mocked(collaborationState).mockResolvedValue(on);
    click(toggle);
    await settle();
    expect(setCollaborationEnabled).toHaveBeenCalledExactlyOnceWith(true);
    expect(toggle.getAttribute("aria-checked")).toBe("true");
    expect(view.container.querySelector(".settings-tag")).toBeNull();
    vi.mocked(setCollaborationEnabled).mockResolvedValue(off);
    vi.mocked(collaborationState).mockResolvedValue(off);
    click(toggle);
    await settle();
    expect(setCollaborationEnabled).toHaveBeenLastCalledWith(false);
    expect(toggle.getAttribute("aria-checked")).toBe("false");
    view.unmount();
  });

  it("shows a typed persistence failure off without claiming Saved", async () => {
    const failed: CollaborationState = { phase: { Failed: "PreferenceWrite" }, generation: 0 };
    const view = mount(h(CollaborationSettings));
    await settle();
    vi.mocked(setCollaborationEnabled).mockResolvedValue(failed);
    vi.mocked(collaborationState).mockResolvedValue(failed);
    click(query(view.container, "[role=switch]"));
    await settle();
    expect(query(view.container, "[role=switch]").getAttribute("aria-checked")).toBe("false");
    expect(view.container.textContent).toContain("could not be saved");
    expect(view.container.textContent).not.toContain("Saved");
    view.unmount();
  });

  it("keeps a command failure visible after snapshot refresh and allows retry", async () => {
    const view = mount(h(CollaborationSettings));
    await settle();
    vi.mocked(setCollaborationEnabled).mockRejectedValue(new Error("IPC failed"));
    click(query(view.container, "[role=switch]"));
    await settle();
    expect(view.container.textContent).toContain("IPC failed");
    vi.mocked(setCollaborationEnabled).mockResolvedValue(on);
    vi.mocked(collaborationState).mockResolvedValue(on);
    click(query(view.container, "[role=switch]"));
    await settle();
    expect(view.container.textContent).not.toContain("IPC failed");
    view.unmount();
  });

  it("retries a failed turn-off as turn-off while the displayed switch is already off", async () => {
    vi.mocked(collaborationState).mockResolvedValue(on);
    const view = mount(h(CollaborationSettings));
    await settle();
    const failed: CollaborationState = { phase: { Failed: "PreferenceWrite" }, generation: 1 };
    vi.mocked(setCollaborationEnabled).mockResolvedValue(failed);
    vi.mocked(collaborationState).mockResolvedValue(failed);
    click(query(view.container, "[role=switch]"));
    await settle();
    expect(setCollaborationEnabled).toHaveBeenCalledExactlyOnceWith(false);
    expect(query(view.container, "[role=switch]").getAttribute("aria-checked")).toBe("false");
    const retry = [...view.container.querySelectorAll("button")].find(
      (button) => button.textContent === "Retry",
    );
    expect(retry).toBeDefined();
    vi.mocked(setCollaborationEnabled).mockResolvedValue(off);
    vi.mocked(collaborationState).mockResolvedValue(off);
    click(retry ?? query(view.container, "button[data-missing=retry]"));
    await settle();
    expect(setCollaborationEnabled).toHaveBeenLastCalledWith(false);
    expect(setCollaborationEnabled).toHaveBeenCalledTimes(2);
    expect(view.container.textContent).not.toContain("could not be saved");
    view.unmount();
  });

  it("keeps missing/invalid state explicit and prevents duplicate writes while busy", async () => {
    vi.mocked(collaborationState).mockResolvedValue({
      phase: { Failed: "MissingStoredState" },
      generation: null,
    });
    const view = mount(h(CollaborationSettings));
    await settle();
    expect(view.container.textContent).toContain("setting is missing");
    let finish: (state: CollaborationState) => void = () => undefined;
    vi.mocked(setCollaborationEnabled).mockImplementation(
      () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    );
    const toggle = queryOf(view.container, "[role=switch]", HTMLButtonElement);
    click(toggle);
    expect(toggle.disabled).toBe(true);
    click(toggle);
    expect(setCollaborationEnabled).toHaveBeenCalledTimes(1);
    vi.mocked(collaborationState).mockResolvedValue(on);
    finish(on);
    await settle();
    expect(toggle.disabled).toBe(false);
    expect(toggle.getAttribute("aria-checked")).toBe("true");
    view.unmount();
  });
});
