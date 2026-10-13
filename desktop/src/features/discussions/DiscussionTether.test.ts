// @vitest-environment happy-dom
import { act, createElement as h, createRef } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { mount } from "../../components/mountForTest";
import type { PresentationPreferences } from "../../generated/bindings";
import { presentationPreferences } from "../../ipc/catalog";
import { DiscussionTetherLayer } from "./DiscussionTether";
import { discussionTether } from "./tetherEnds";

vi.mock("../../app/useSettingsChanged", () => ({ useSettingsRevision: () => 0 }));
vi.mock("../../ipc/host", () => ({
  hasHost: () => true,
  describeFailure: (error: unknown) => String(error),
}));
vi.mock("../../ipc/catalog", async (original) => ({
  ...(await original<typeof import("../../ipc/catalog")>()),
  presentationPreferences: vi.fn(),
}));

const saved: PresentationPreferences = {
  appearance: "light",
  external_application_path: "",
  discussion_tether: false,
};

async function settle(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
  });
}

beforeEach(() => {
  vi.resetAllMocks();
});

describe("discussion tether layer", () => {
  it("mounts nothing and activates nothing while the setting is off", async () => {
    vi.mocked(presentationPreferences).mockResolvedValue(saved);
    const addListener = vi.spyOn(document, "addEventListener");
    const view = mount(h(DiscussionTetherLayer, { beside: true, panel: createRef<HTMLElement>() }));
    await settle();
    expect(view.container.querySelector("svg")).toBeNull();
    expect(discussionTether.ends.get().active).toBe(false);
    expect(addListener.mock.calls.filter(([type]) => type === "scroll")).toEqual([]);
    view.unmount();
    addListener.mockRestore();
  });

  it("is drawn only beside the reader, and forgets both ends when it goes", async () => {
    vi.mocked(presentationPreferences).mockResolvedValue({ ...saved, discussion_tether: true });
    const panel = createRef<HTMLElement>();
    const view = mount(h(DiscussionTetherLayer, { beside: false, panel }));
    await settle();
    expect(view.container.querySelector("svg")).toBeNull();
    expect(discussionTether.ends.get().active).toBe(false);

    act(() => {
      view.rerender(h(DiscussionTetherLayer, { beside: true, panel }));
    });
    const svg = view.container.querySelector("svg.discussion-tether");
    expect(svg?.getAttribute("aria-hidden")).toBe("true");
    expect(discussionTether.ends.get().active).toBe(true);
    const element = document.createElement("div");
    act(() => {
      discussionTether.setQuote({ discussionId: "c1", element });
    });
    expect(discussionTether.ends.get().quote?.discussionId).toBe("c1");

    // The panel floats over the reader again (or the setting was turned off elsewhere).
    act(() => {
      view.rerender(h(DiscussionTetherLayer, { beside: false, panel }));
    });
    expect(view.container.querySelector("svg")).toBeNull();
    expect(discussionTether.ends.get()).toEqual({ active: false, pin: null, quote: null });
    // Inactive, the ends are not taken.
    discussionTether.setQuote({ discussionId: "c1", element });
    expect(discussionTether.ends.get().quote).toBeNull();
    view.unmount();
  });
});
