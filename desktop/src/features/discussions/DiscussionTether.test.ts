// @vitest-environment happy-dom
import { act, createElement as h, createRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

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

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("discussion tether layer", () => {
  it("mounts nothing and activates nothing while the setting is off", async () => {
    vi.mocked(presentationPreferences).mockResolvedValue(saved);
    const addListener = vi.spyOn(document, "addEventListener");
    const view = mount(h(DiscussionTetherLayer, { beside: true, panel: createRef<HTMLElement>(), side: "right" }));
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
    const view = mount(h(DiscussionTetherLayer, { beside: false, panel, side: "right" }));
    await settle();
    expect(view.container.querySelector("svg")).toBeNull();
    expect(discussionTether.ends.get().active).toBe(false);

    act(() => {
      view.rerender(h(DiscussionTetherLayer, { beside: true, panel, side: "right" }));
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
      view.rerender(h(DiscussionTetherLayer, { beside: false, panel, side: "right" }));
    });
    expect(view.container.querySelector("svg")).toBeNull();
    expect(discussionTether.ends.get()).toEqual({ active: false, pin: null, quote: null });
    // Inactive, the ends are not taken.
    discussionTether.setQuote({ discussionId: "c1", element });
    expect(discussionTether.ends.get().quote).toBeNull();
    view.unmount();
  });

  it("clears only visible floating controls and follows scrolling, resizing, animation and removal", async () => {
    vi.mocked(presentationPreferences).mockResolvedValue({ ...saved, discussion_tether: true });
    const frames = new Map<number, FrameRequestCallback>();
    let serial = 0;
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((callback) => {
      frames.set(++serial, callback);
      return serial;
    });
    const cancelFrame = vi.spyOn(window, "cancelAnimationFrame").mockImplementation((id) => {
      frames.delete(id);
    });
    let resized: () => void = () => undefined;
    const observe = vi.fn();
    const disconnect = vi.fn();
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(callback: () => void) {
          resized = callback;
        }
        observe = observe;
        disconnect = disconnect;
      },
    );
    const draw = () => {
      act(() => {
        const pending = [...frames.values()];
        frames.clear();
        pending.forEach((callback) => {
          callback(0);
        });
      });
    };
    const fixture = document.createElement("div");
    const viewport = document.createElement("div");
    const frame = document.createElement("iframe");
    const overlay = document.createElement("div");
    const composer = document.createElement("div");
    const offscreen = document.createElement("div");
    const panelElement = document.createElement("div");
    const quote = document.createElement("div");
    overlay.append(composer, offscreen);
    viewport.append(frame, overlay);
    panelElement.append(quote);
    fixture.append(viewport, panelElement);
    document.body.append(fixture);
    const bounds = (element: Element, x: number, y: number, width: number, height: number) =>
      vi.spyOn(element, "getBoundingClientRect").mockReturnValue(new DOMRect(x, y, width, height));
    bounds(viewport, 100, 100, 700, 600);
    bounds(frame, 100, 100, 700, 800);
    bounds(panelElement, 820, 100, 380, 600);
    bounds(quote, 840, 160, 320, 60);
    const composerBounds = bounds(composer, 50, 60, 800, 200);
    bounds(offscreen, 200, 900, 100, 30);
    const panel = { current: panelElement };
    const view = mount(h(DiscussionTetherLayer, { beside: true, panel, side: "right" }));
    await settle();
    const svg = view.container.querySelector("svg.discussion-tether");
    if (svg === null) throw new Error("Tether is missing");
    bounds(svg, 100, 40, 1100, 760);
    act(() => {
      discussionTether.setPin({
        discussionId: "c1",
        frame,
        viewport,
        rect: { x: 400, y: 300, width: 20, height: 20 },
        columnRight: 600,
      });
      discussionTether.setQuote({ discussionId: "c1", element: quote });
      discussionTether.setOverlay({ element: overlay, viewport });
    });
    draw();
    const clearances = () => [...svg.querySelectorAll("mask > g > rect")];
    const coordinates = () =>
      clearances().map((rect) =>
        ["x", "y", "width", "height"].map((name) => Number(rect.getAttribute(name))),
      );
    expect(svg.hasAttribute("data-shown")).toBe(true);
    // Only the control's visible rectangle is removed, with padding, in SVG coordinates.
    expect(coordinates()).toEqual([[0, 60, 700, 166]]);
    expect(observe).toHaveBeenCalledWith(viewport);
    expect(observe).toHaveBeenCalledWith(composer);
    expect(observe).toHaveBeenCalledWith(offscreen);
    const ribbon = svg.querySelector(".discussion-tether-band")?.getAttribute("d");
    expect(ribbon).not.toBeNull();
    expect(svg.querySelector("mask > circle")?.getAttribute("r")).not.toBe("0");

    composerBounds.mockReturnValue(new DOMRect(300, 200, 200, 150));
    viewport.dispatchEvent(new Event("scroll"));
    resized();
    window.dispatchEvent(new Event("resize"));
    expect(frames.size).toBe(1);
    draw();
    expect(coordinates()).toEqual([[194, 154, 212, 162]]);
    expect(svg.querySelector(".discussion-tether-band")?.getAttribute("d")).toBe(ribbon);

    composerBounds.mockReturnValue(new DOMRect(300, 204, 200, 150));
    composer.dispatchEvent(new Event("animationend", { bubbles: true }));
    draw();
    expect(coordinates()).toEqual([[194, 158, 212, 162]]);

    act(() => {
      discussionTether.clearOverlay(overlay);
    });
    draw();
    expect(clearances()).toEqual([]);
    composer.dispatchEvent(new Event("animationend", { bubbles: true }));
    expect(frames.size).toBe(0);

    act(() => {
      discussionTether.setOverlay({ element: overlay, viewport });
    });
    expect(frames.size).toBe(1);
    view.unmount();
    expect(cancelFrame).toHaveBeenCalled();
    expect(frames.size).toBe(0);
    expect(disconnect).toHaveBeenCalled();
    expect(discussionTether.overlay.get()).toBeNull();
    viewport.dispatchEvent(new Event("scroll"));
    composer.dispatchEvent(new Event("animationend", { bubbles: true }));
    expect(frames.size).toBe(0);
    fixture.remove();
  });
});
