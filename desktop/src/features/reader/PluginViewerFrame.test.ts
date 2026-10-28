// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { expect, it, vi } from "vitest";

import { mount, query } from "../../components/mountForTest";
import { PluginViewerFrame } from "./PluginViewerFrame";

vi.mock("../../theme/useResolvedTheme", () => ({ useResolvedTheme: () => "light" }));
vi.mock("../../ipc/plugins", () => ({ pluginViewerUrl: () => "about:blank", pluginRequest: vi.fn() }));

const document = { path: "order.demo.yaml", source: "order: value\n", revision: "r1" };
const viewer = { plugin_id: "event-demo", plugin_name: "Event demo", entry: "viewer.html", requests: true };
const request = {
  type: "peer-spec/selection",
  id: "s1",
  action: "refine",
  path: document.path,
  revision: document.revision,
  selection: { start_utf16: 0, end_utf16: 5 },
};

it("hears only its own frame and returns action failures without allowing another document", async () => {
  const refine = vi.fn().mockRejectedValue(new Error("The source is no longer current."));
  const view = mount(
    h(PluginViewerFrame, { specificationId: "s1", viewer, title: "Order", document, onRefine: refine }),
  );
  const frame = query(view.container, "iframe") as HTMLIFrameElement;
  expect(frame.getAttribute("aria-label")).toBe("Order");
  expect(frame.hasAttribute("title")).toBe(false);
  const target = frame.contentWindow;
  if (target === null) throw new Error("The viewer has no window.");
  const reply = vi.spyOn(target, "postMessage");
  await act(async () => {
    await Promise.resolve();
    window.dispatchEvent(new MessageEvent("message", { source: window, data: request }));
  });
  expect(refine).not.toHaveBeenCalled();
  await act(async () => {
    await Promise.resolve();
    window.dispatchEvent(
      new MessageEvent("message", {
        source: frame.contentWindow,
        data: { ...request, path: "other.demo.yaml" },
      }),
    );
  });
  expect(refine).not.toHaveBeenCalled();
  await act(async () => {
    await Promise.resolve();
    window.dispatchEvent(new MessageEvent("message", { source: frame.contentWindow, data: request }));
  });
  expect(refine).toHaveBeenCalledWith({ start_utf16: 0, end_utf16: 5, kind: "Text" });
  expect(reply).toHaveBeenLastCalledWith(
    { type: "peer-spec/response", id: "s1", error: { message: "The source is no longer current." } },
    "*",
  );
  view.unmount();
});

it("advertises available actions and bounds pending source actions", async () => {
  let complete: (() => void) | undefined;
  const pending = new Promise<void>((resolve) => {
    complete = resolve;
  });
  const refine = vi.fn(() => pending);
  const view = mount(
    h(PluginViewerFrame, { specificationId: "s1", viewer, title: "Order", document, onRefine: refine }),
  );
  const frame = query(view.container, "iframe") as HTMLIFrameElement;
  const target = frame.contentWindow;
  if (target === null) throw new Error("The viewer has no window.");
  const reply = vi.spyOn(target, "postMessage");
  await act(async () => {
    await Promise.resolve();
    window.dispatchEvent(
      new MessageEvent("message", { source: frame.contentWindow, data: { type: "peer-spec/ready" } }),
    );
  });
  expect(reply).toHaveBeenCalledWith(
    expect.objectContaining({ capabilities: { reference: false, refine: true } }),
    "*",
  );
  await act(async () => {
    await Promise.resolve();
    for (let i = 0; i < 5; i++) {
      window.dispatchEvent(
        new MessageEvent("message", { source: frame.contentWindow, data: { ...request, id: String(i) } }),
      );
    }
    window.dispatchEvent(
      new MessageEvent("message", {
        source: frame.contentWindow,
        data: { ...request, id: "ref", action: "reference" },
      }),
    );
  });
  expect(refine).toHaveBeenCalledTimes(4);
  expect(reply).toHaveBeenCalledWith(
    {
      type: "peer-spec/response",
      id: "4",
      error: { message: "Too many requests at once. Wait for an answer and try again." },
    },
    "*",
  );
  expect(reply).toHaveBeenCalledWith(
    {
      type: "peer-spec/response",
      id: "ref",
      error: { message: "Open a discussion or draft before referencing this element in chat." },
    },
    "*",
  );
  await act(async () => {
    await Promise.resolve();
    complete?.();
  });
  expect(reply).toHaveBeenCalledWith({ type: "peer-spec/response", id: "0", result: null }, "*");
  view.unmount();
});

it("updates agent pointing without reloading the document and disables it when source actions are unavailable", () => {
  const props = { specificationId: "s1", viewer, title: "Order", document, onRefine: vi.fn() };
  const view = mount(h(PluginViewerFrame, props));
  const frame = query(view.container, "iframe") as HTMLIFrameElement;
  const target = frame.contentWindow;
  if (target === null) throw new Error("The viewer has no window.");
  const reply = vi.spyOn(target, "postMessage");
  act(() => {
    window.dispatchEvent(new MessageEvent("message", { source: target, data: { type: "peer-spec/ready" } }));
  });
  expect(reply).toHaveBeenLastCalledWith(expect.objectContaining({ document, pointerMode: null }), "*");
  view.rerender(h(PluginViewerFrame, { ...props, pointerMode: "own_agent" }));
  expect(reply).toHaveBeenLastCalledWith(
    expect.objectContaining({ document, pointerMode: "own_agent" }),
    "*",
  );
  view.rerender(h(PluginViewerFrame, { ...props, pointerMode: "own_agent", onRefine: undefined }));
  expect(reply).toHaveBeenLastCalledWith(
    expect.objectContaining({ pointerMode: null, capabilities: { reference: false, refine: false } }),
    "*",
  );
  view.unmount();
});

it("routes current-frame pointer shortcuts to the reader and refuses entering when actions are unavailable", () => {
  const changeMode = vi.fn();
  const props = {
    specificationId: "s1",
    viewer,
    title: "Order",
    document,
    onRefine: vi.fn(),
    onPointerModeRequest: changeMode,
  };
  const view = mount(h(PluginViewerFrame, props));
  const frame = query(view.container, "iframe") as HTMLIFrameElement;
  const data = {
    type: "peer-spec/pointer-mode",
    path: document.path,
    revision: document.revision,
    mode: null,
  };
  act(() => {
    window.dispatchEvent(new MessageEvent("message", { source: window, data }));
    window.dispatchEvent(
      new MessageEvent("message", { source: frame.contentWindow, data: { ...data, revision: "stale" } }),
    );
  });
  expect(changeMode).not.toHaveBeenCalled();
  act(() => {
    window.dispatchEvent(new MessageEvent("message", { source: frame.contentWindow, data }));
    window.dispatchEvent(
      new MessageEvent("message", { source: frame.contentWindow, data: { ...data, mode: "own_agent" } }),
    );
  });
  expect(changeMode.mock.calls).toEqual([[null], ["own_agent"]]);
  view.rerender(h(PluginViewerFrame, { ...props, onRefine: undefined }));
  changeMode.mockClear();
  act(() => {
    window.dispatchEvent(
      new MessageEvent("message", { source: frame.contentWindow, data: { ...data, mode: "own_agent" } }),
    );
    window.dispatchEvent(new MessageEvent("message", { source: frame.contentWindow, data }));
  });
  expect(changeMode.mock.calls).toEqual([[null]]);
  view.unmount();
});
