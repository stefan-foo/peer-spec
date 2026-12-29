// @vitest-environment happy-dom
// The extension viewer is an iframe; happy-dom 21 loads iframe pages only when asked.
// @vitest-environment-options {"settings":{"enableIframePageLoading":true}}
import { act, createElement as h } from "react";
import { expect, it, vi } from "vitest";

import { mount, query } from "../../components/mountForTest";
import { PluginViewerFrame, viewerStartTimeoutMilliseconds } from "./PluginViewerFrame";

vi.mock("../../theme/useResolvedTheme", () => ({ useResolvedTheme: () => "light" }));
const ipc = vi.hoisted(() => ({
  pluginRequest: vi.fn<(...request: unknown[]) => Promise<unknown>>(),
  pluginReviewRequest: vi.fn<(...request: unknown[]) => Promise<unknown>>(),
  undoEditFromViewer: vi.fn().mockResolvedValue(null),
  revealViewerArtifact: vi.fn<(...request: unknown[]) => Promise<void>>(),
  readPluginResource: vi.fn().mockResolvedValue(new Blob(["bytes"])),
  savePluginResource: vi.fn().mockResolvedValue(undefined),
  pluginPrivateState: vi.fn().mockResolvedValue({ version: null, value: null }),
  savePluginPrivateState: vi.fn().mockResolvedValue({ version: "next", value: '{"note":"one"}' }),
  pluginPreferences: vi.fn<(pluginId: string) => Promise<string | null>>(() => Promise.resolve(null)),
  savePluginPreferences: vi.fn<(pluginId: string, preferences: string) => Promise<null>>(() =>
    Promise.resolve(null),
  ),
}));
vi.mock("../../ipc/plugins", () => ({
  pluginViewerUrl: () => "about:blank",
  pluginRequest: ipc.pluginRequest,
  pluginReviewRequest: ipc.pluginReviewRequest,
  undoEditFromViewer: ipc.undoEditFromViewer,
  revealViewerArtifact: ipc.revealViewerArtifact,
  pluginPrivateState: ipc.pluginPrivateState,
  readPluginResource: ipc.readPluginResource,
  savePluginResource: ipc.savePluginResource,
  savePluginPrivateState: ipc.savePluginPrivateState,
  pluginPreferences: ipc.pluginPreferences,
  savePluginPreferences: ipc.savePluginPreferences,
}));
vi.mock("../../app/useSettingsChanged", () => ({ useSettingsRevision: () => 0 }));

const document = { path: "order.demo.yaml", source: "order: value\n", revision: "r1" };
const viewer = {
  plugin_id: "event-demo",
  plugin_name: "Event demo",
  entry: "viewer.html",
  requests: true,
  edits: false,
  request_snapshots: false,
  reveal_artifacts: false,
  private_state: false,
};

it("never carries a private save into review or another course with identical content", async () => {
  const props = {
    specificationId: "s1",
    viewer: { ...viewer, private_state: true, checksum: "installed" },
    title: "Board",
    document,
  };
  const view = mount(h(PluginViewerFrame, props));
  const target = (query(view.container, "iframe") as HTMLIFrameElement).contentWindow;
  if (target === null) throw new Error("The viewer has no window.");
  const reply = vi.spyOn(target, "postMessage");
  const send = (data: unknown): void => {
    window.dispatchEvent(new MessageEvent("message", { source: target, data }));
  };
  await act(async () => {
    send({ type: "peer-spec/ready" });
    await Promise.resolve();
  });
  const { privateStateScope: scope } = reply.mock.calls.at(-1)?.[0] as { privateStateScope: string };
  expect(scope).toBeTruthy();
  const operation = {
    type: "peer-spec/private-state",
    scope,
    id: "write",
    action: "save",
    expected: null,
    value: { note: "one" },
  };
  await act(async () => {
    send({ ...operation, id: "path", path: "other" });
    send({ ...operation, id: "invalid", value: [] });
    send(operation);
    await Promise.resolve();
  });
  expect(ipc.savePluginPrivateState).toHaveBeenCalledExactlyOnceWith(
    {
      specification_id: "s1",
      path: document.path,
      revision: document.revision,
      plugin_id: viewer.plugin_id,
      checksum: "installed",
    },
    null,
    '{"note":"one"}',
  );
  expect(reply).toHaveBeenCalledWith(
    { type: "peer-spec/response", id: "write", result: { version: "next", value: { note: "one" } } },
    "*",
  );
  act(() => {
    view.rerender(h(PluginViewerFrame, { ...props, specificationId: "s2" }));
  });
  await act(async () => {
    send({ ...operation, id: "stale" });
    await Promise.resolve();
  });
  act(() => {
    view.rerender(h(PluginViewerFrame, { ...props, review: { proposalId: "p1", side: "before" } }));
  });
  await act(async () => {
    send({ type: "peer-spec/private-state", scope, action: "read", id: "preview" });
    await Promise.resolve();
  });
  act(() => {
    view.rerender(h(PluginViewerFrame, props));
  });
  const restored = reply.mock.calls.at(-1)?.[0] as { privateStateScope: string };
  expect(restored.privateStateScope).toBeTruthy();
  expect(restored.privateStateScope).not.toBe(scope);
  await act(async () => {
    send({ ...operation, id: "revoked" });
    await Promise.resolve();
  });
  for (const id of ["path", "invalid", "stale", "preview", "revoked"]) {
    expect(reply).toHaveBeenCalledWith(
      expect.objectContaining({ id, error: expect.anything() as unknown }),
      "*",
    );
  }
  expect(ipc.pluginPrivateState).not.toHaveBeenCalled();
  expect(ipc.savePluginPrivateState).toHaveBeenCalledTimes(1);
  view.unmount();
});

it("binds artifact reveal to the current document, bounds requests and refuses review frames", async () => {
  let complete!: () => void;
  const pending = new Promise<void>((resolve) => {
    complete = resolve;
  });
  ipc.revealViewerArtifact.mockReset().mockReturnValue(pending);
  const props = {
    specificationId: "s1",
    viewer: { ...viewer, reveal_artifacts: true },
    title: "Order",
    document,
  };
  const view = mount(h(PluginViewerFrame, props));
  const frame = query(view.container, "iframe") as HTMLIFrameElement;
  const target = frame.contentWindow;
  if (target === null) throw new Error("The viewer has no window.");
  const reply = vi.spyOn(target, "postMessage");
  const send = (data: unknown): void => {
    window.dispatchEvent(new MessageEvent("message", { source: target, data }));
  };
  await act(async () => {
    send({ type: "peer-spec/ready" });
    await Promise.resolve();
  });
  expect(reply).toHaveBeenCalledWith(
    expect.objectContaining({ capabilities: expect.objectContaining({ revealArtifact: true }) as unknown }),
    "*",
  );
  await act(async () => {
    send({ type: "peer-spec/reveal-artifact", id: "forged", artifactId: "job1", path: "C:\\render.png" });
    for (let index = 0; index < 5; index++)
      send({ type: "peer-spec/reveal-artifact", id: String(index), artifactId: "job1" });
    await Promise.resolve();
  });
  expect(ipc.revealViewerArtifact).toHaveBeenCalledTimes(4);
  expect(ipc.revealViewerArtifact).toHaveBeenCalledWith("s1", viewer.plugin_id, document.path, "r1", "job1");
  expect(reply).toHaveBeenCalledWith(
    expect.objectContaining({ id: "4", error: expect.anything() as unknown }),
    "*",
  );
  await act(async () => {
    complete();
    await pending;
  });
  expect(reply).toHaveBeenCalledWith({ type: "peer-spec/response", id: "0", result: null }, "*");
  act(() => {
    view.rerender(h(PluginViewerFrame, { ...props, review: { proposalId: "p1", side: "after" } }));
  });
  expect(reply).toHaveBeenLastCalledWith(
    expect.objectContaining({ capabilities: expect.objectContaining({ revealArtifact: false }) as unknown }),
    "*",
  );
  await act(async () => {
    send({ type: "peer-spec/reveal-artifact", id: "review", artifactId: "job1" });
    await Promise.resolve();
  });
  expect(reply).toHaveBeenCalledWith(
    expect.objectContaining({ id: "review", error: expect.anything() as unknown }),
    "*",
  );
  expect(ipc.revealViewerArtifact).toHaveBeenCalledTimes(4);
  act(() => {
    view.rerender(h(PluginViewerFrame, { ...props, viewer }));
  });
  await act(async () => {
    send({ type: "peer-spec/reveal-artifact", id: "not-opted-in", artifactId: "job1" });
    await Promise.resolve();
  });
  expect(ipc.revealViewerArtifact).toHaveBeenCalledTimes(4);
  view.unmount();
});

it("binds an opted-in snapshot to the parent frame and changes its identity with the revision", async () => {
  const ask = vi.fn().mockResolvedValue({ discussion: "c1", conversation: "started" });
  const props = {
    specificationId: "s1",
    viewer: { ...viewer, request_snapshots: true },
    title: "Order",
    document,
    onAsk: ask,
  };
  const view = mount(h(PluginViewerFrame, props));
  const frame = query(view.container, "iframe") as HTMLIFrameElement;
  const original = frame.dataset.viewerCapture;
  expect(original).toBeTruthy();
  expect(ask).not.toHaveBeenCalled();
  await act(async () => {
    window.dispatchEvent(
      new MessageEvent("message", {
        source: frame.contentWindow,
        data: {
          type: "peer-spec/selection",
          id: "snapshot-ask",
          action: "ask",
          path: document.path,
          revision: "r1",
          selection: { start_utf16: 0, end_utf16: 5 },
          text: "Make it calmer",
          conversation: "new",
          snapshot_target: "forged",
        },
      }),
    );
    await Promise.resolve();
  });
  expect(ask).toHaveBeenCalledWith(
    { start_utf16: 0, end_utf16: 5, kind: "Text" },
    "Make it calmer",
    "new",
    undefined,
    original,
  );
  act(() => {
    view.rerender(h(PluginViewerFrame, { ...props, document: { ...document, revision: "r2" } }));
  });
  expect(frame.dataset.viewerCapture).not.toBe(original);
  act(() => {
    view.rerender(h(PluginViewerFrame, { ...props, viewer }));
  });
  expect(frame.dataset.viewerCapture).toBeUndefined();
  view.unmount();
});
const request = {
  type: "peer-spec/selection",
  id: "s1",
  action: "refine",
  path: document.path,
  revision: document.revision,
  selection: { start_utf16: 0, end_utf16: 5 },
};

it("private readers cannot bypass review with raw actions or save notes in extension preferences", async () => {
  const ask = vi.fn(),
    refine = vi.fn(),
    reference = vi.fn(),
    decide = vi.fn();
  const view = mount(
    h(PluginViewerFrame, {
      specificationId: "s1",
      viewer: { ...viewer, requests: false, private_state: true },
      title: "Board",
      document,
      onAsk: ask,
      onRefine: refine,
      onCompose: refine,
      onDecide: decide,
      onReference: reference,
    }),
  );
  const frame = query(view.container, "iframe") as HTMLIFrameElement;
  const target = frame.contentWindow;
  if (target === null) throw new Error("The viewer has no window.");
  const reply = vi.spyOn(target, "postMessage");
  const send = (data: unknown) => window.dispatchEvent(new MessageEvent("message", { source: target, data }));
  await act(async () => {
    send({ type: "peer-spec/ready" });
    await Promise.resolve();
  });
  expect(reply).toHaveBeenCalledWith(
    expect.objectContaining({
      capabilities: expect.objectContaining({
        compose: true,
        ask: false,
        askContext: false,
        refine: false,
        reference: false,
        refineContext: true,
      }) as unknown,
    }),
    "*",
  );
  await act(async () => {
    send({ ...request, action: "ask", id: "ask", text: "secret", conversation: "continue" });
    send({
      ...request,
      action: "refine",
      id: "refine",
      context: { label: "Answer", instructions: "secret" },
    });
    send({ ...request, action: "reference", id: "ref" });
    send({ type: "peer-spec/decision", id: "change", discussion: "c1", decision: "keep" });
    send({ type: "peer-spec/preferences", preferences: { answer: "secret" } });
    send({ type: "peer-spec/undo-edit", change: 1, id: "undo", path: document.path });
    await Promise.resolve();
  });
  for (const method of [ask, refine, reference, decide, ipc.savePluginPreferences, ipc.undoEditFromViewer]) {
    expect(method).not.toHaveBeenCalled();
  }
  view.unmount();
});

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
    expect.objectContaining({
      capabilities: {
        reference: false,
        refine: true,
        refineContext: true,
        ask: false,
        askContext: false,
        fullScreen: false,
        edit: false,
        revealArtifact: false,
      },
    }),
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
    expect.objectContaining({
      pointerMode: null,
      capabilities: {
        reference: false,
        refine: false,
        refineContext: false,
        ask: false,
        askContext: false,
        fullScreen: false,
        edit: false,
        revealArtifact: false,
      },
    }),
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

it("allows pointing for reviewed private drafts without granting direct agent actions", () => {
  const changeMode = vi.fn();
  const props = {
    specificationId: "s1",
    viewer: { ...viewer, private_state: true, requests: false },
    title: "Reading",
    document,
    pointerMode: "own_agent" as const,
    onRefine: vi.fn(),
    onCompose: vi.fn(),
    onPointerModeRequest: changeMode,
  };
  const view = mount(h(PluginViewerFrame, props));
  const frame = query(view.container, "iframe") as HTMLIFrameElement;
  const target = frame.contentWindow;
  if (target === null) throw new Error("The viewer has no window.");
  const reply = vi.spyOn(target, "postMessage");
  const send = (data: unknown) => window.dispatchEvent(new MessageEvent("message", { source: target, data }));
  const point = {
    type: "peer-spec/pointer-mode",
    path: document.path,
    revision: document.revision,
    mode: "own_agent",
  };
  act(() => {
    send({ type: "peer-spec/ready" });
    send(point);
  });
  expect(changeMode).toHaveBeenCalledExactlyOnceWith("own_agent");
  expect(reply).toHaveBeenLastCalledWith(
    expect.objectContaining({
      pointerMode: "own_agent",
      capabilities: expect.objectContaining({ compose: true, refine: false, ask: false }) as unknown,
    }),
    "*",
  );
  view.rerender(h(PluginViewerFrame, { ...props, onCompose: undefined }));
  expect(reply).toHaveBeenLastCalledWith(expect.objectContaining({ pointerMode: null }), "*");
  act(() => {
    send(point);
  });
  expect(changeMode).toHaveBeenCalledTimes(1);
  expect(props.onCompose).not.toHaveBeenCalled();
  expect(props.onRefine).not.toHaveBeenCalled();
  view.unmount();
});

it("keeps view states per document for the session and saves preferences for the extension", async () => {
  let readPreferences: ((text: string | null) => void) | undefined;
  ipc.pluginPreferences.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        readPreferences = resolve;
      }),
  );
  const props = { specificationId: "spec-view-state", viewer, title: "Order", document };
  const view = mount(h(PluginViewerFrame, props));
  const frame = query(view.container, "iframe") as HTMLIFrameElement;
  const target = frame.contentWindow;
  if (target === null) throw new Error("The viewer has no window.");
  const reply = vi.spyOn(target, "postMessage");
  const post = (data: unknown, source: Window = target): void => {
    window.dispatchEvent(new MessageEvent("message", { source, data }));
  };
  act(() => {
    post({ type: "peer-spec/ready" });
  });
  expect(reply).toHaveBeenLastCalledWith(
    expect.objectContaining({ viewState: null, preferences: null }),
    "*",
  );
  expect(ipc.pluginPreferences).toHaveBeenCalledWith("event-demo");

  // The read arrives after the first load: a new load carries it.
  await act(async () => {
    readPreferences?.('{"grid":true}');
    await Promise.resolve();
  });
  expect(reply).toHaveBeenCalledTimes(2);
  expect(reply).toHaveBeenLastCalledWith(expect.objectContaining({ preferences: { grid: true } }), "*");

  // Saving sends no load; the next load carries what was saved, for the path the viewer named.
  act(() => {
    post({ type: "peer-spec/view-state", path: document.path, state: { zoom: 2 } }, window);
    post({ type: "peer-spec/view-state", path: document.path, state: { zoom: 3 } });
    post({ type: "peer-spec/view-state", path: "other.demo.yaml", state: { zoom: 4 } });
    post({ type: "peer-spec/preferences", preferences: { grid: false } });
    post({ type: "peer-spec/preferences", preferences: [1] });
  });
  expect(reply).toHaveBeenCalledTimes(2);
  expect(ipc.savePluginPreferences.mock.calls).toEqual([["event-demo", '{"grid":false}']]);
  const other = { path: "other.demo.yaml", source: "other: value\n", revision: "r2" };
  view.rerender(h(PluginViewerFrame, { ...props, document: other }));
  expect(reply).toHaveBeenLastCalledWith(
    expect.objectContaining({ document: other, viewState: { zoom: 4 }, preferences: { grid: false } }),
    "*",
  );
  view.rerender(h(PluginViewerFrame, props));
  expect(reply).toHaveBeenLastCalledWith(expect.objectContaining({ document, viewState: { zoom: 3 } }), "*");
  view.unmount();
});

it("answers a review-mode viewer from its side of the change and keeps no view state", async () => {
  ipc.pluginReviewRequest.mockResolvedValueOnce({ drawn: "after" });
  const props = { specificationId: "spec-review", viewer, title: "Order", document };
  const view = mount(h(PluginViewerFrame, { ...props, review: { proposalId: "p1", side: "after" } }));
  const frame = query(view.container, "iframe") as HTMLIFrameElement;
  const target = frame.contentWindow;
  if (target === null) throw new Error("The viewer has no window.");
  const reply = vi.spyOn(target, "postMessage");
  const post = (data: unknown): void => {
    window.dispatchEvent(new MessageEvent("message", { source: target, data }));
  };
  await act(async () => {
    post({ type: "peer-spec/request", id: "q1", method: "analyze", params: { depth: 1 } });
    await Promise.resolve();
  });
  expect(ipc.pluginReviewRequest).toHaveBeenCalledWith(
    "p1",
    "event-demo",
    document.path,
    "after",
    "analyze",
    { depth: 1 },
  );
  expect(ipc.pluginRequest).not.toHaveBeenCalled();
  expect(reply).toHaveBeenCalledWith(
    { type: "peer-spec/response", id: "q1", result: { drawn: "after" } },
    "*",
  );

  // What the viewer saves for a side is dropped, so no document later opens with it.
  act(() => {
    post({ type: "peer-spec/view-state", path: document.path, state: { zoom: 9 } });
  });
  view.unmount();
  const reader = mount(h(PluginViewerFrame, props));
  const readerFrame = query(reader.container, "iframe") as HTMLIFrameElement;
  const readerTarget = readerFrame.contentWindow;
  if (readerTarget === null) throw new Error("The viewer has no window.");
  const loaded = vi.spyOn(readerTarget, "postMessage");
  act(() => {
    window.dispatchEvent(
      new MessageEvent("message", { source: readerTarget, data: { type: "peer-spec/ready" } }),
    );
  });
  expect(loaded).toHaveBeenLastCalledWith(expect.objectContaining({ viewState: null }), "*");
  reader.unmount();
});

it("covers a viewer that never says ready with a failure line and Retry, and drops the cover once it does", async () => {
  vi.useFakeTimers();
  try {
    const view = mount(h(PluginViewerFrame, { specificationId: "s1", viewer, title: "Order", document }));
    const frame = query(view.container, "iframe") as HTMLIFrameElement;
    expect(view.container.querySelector(".plugin-viewer-status")).not.toBeNull();
    expect(view.container.textContent).not.toContain("didn’t start");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(viewerStartTimeoutMilliseconds);
    });
    expect(view.container.textContent).toContain("Event demo didn’t start");
    const retry = Array.from(view.container.querySelectorAll("button")).find(
      (button) => button.textContent === "Retry",
    );
    if (retry === undefined) throw new Error("The failure line has no Retry.");
    act(() => {
      retry.click();
    });
    // Retry loads the viewer again: a new frame, covered by the loading line.
    const reloaded = query(view.container, "iframe") as HTMLIFrameElement;
    expect(reloaded).not.toBe(frame);
    expect(view.container.textContent).not.toContain("didn’t start");
    act(() => {
      window.dispatchEvent(
        new MessageEvent("message", { source: reloaded.contentWindow, data: { type: "peer-spec/ready" } }),
      );
    });
    expect(view.container.querySelector(".plugin-viewer-status")).toBeNull();
    view.unmount();
  } finally {
    vi.useRealTimers();
  }
});

it("asks the agent in the background, tells the frame its discussions and full screen, and opens only those", async () => {
  const ask = vi.fn(() => Promise.resolve({ discussion: "c1", conversation: "started" as const }));
  const open = vi.fn();
  // The reader refuses a discussion the viewer did not ask in.
  const decide = vi.fn((discussion: string) =>
    discussion === "c1"
      ? Promise.resolve()
      : Promise.reject(new Error("This viewer didn’t ask in that discussion.")),
  );
  const fullScreenRequest = vi.fn();
  const cooking = { discussion: "c1", state: "cooking" as const, result: null, undo: false };
  const props = {
    specificationId: "s1",
    viewer,
    title: "Order",
    document,
    onAsk: ask,
    onOpenDiscussion: open,
    onDecide: decide,
    onFullScreenRequest: fullScreenRequest,
  };
  const view = mount(h(PluginViewerFrame, { ...props, asks: [cooking] }));
  const frame = query(view.container, "iframe") as HTMLIFrameElement;
  const target = frame.contentWindow;
  if (target === null) throw new Error("The viewer has no window.");
  const reply = vi.spyOn(target, "postMessage");
  const post = async (data: unknown) => {
    await act(async () => {
      await Promise.resolve();
      window.dispatchEvent(new MessageEvent("message", { source: frame.contentWindow, data }));
      await Promise.resolve();
    });
  };
  await post({ type: "peer-spec/ready" });
  expect(reply).toHaveBeenCalledWith(
    expect.objectContaining({
      capabilities: {
        reference: false,
        refine: false,
        refineContext: false,
        ask: true,
        askContext: true,
        fullScreen: true,
        edit: false,
        revealArtifact: false,
      },
      fullScreen: false,
      asks: [cooking],
    }),
    "*",
  );
  // The load carried the discussions and full screen; neither is told again after it.
  expect(reply).not.toHaveBeenCalledWith(expect.objectContaining({ type: "peer-spec/agent" }), "*");
  expect(reply).not.toHaveBeenCalledWith(expect.objectContaining({ type: "peer-spec/full-screen" }), "*");

  const context = { label: "Selected step", instructions: "Exact machine context" };
  await post({ ...request, id: "a1", action: "ask", text: "Make it two", conversation: "new", context });
  expect(ask).toHaveBeenCalledWith(
    { start_utf16: 0, end_utf16: 5, kind: "Text" },
    "Make it two",
    "new",
    context,
  );
  expect(reply).toHaveBeenCalledWith(
    { type: "peer-spec/response", id: "a1", result: { discussion: "c1", conversation: "started" } },
    "*",
  );

  await post({ type: "peer-spec/open-discussion", discussion: "other" });
  await post({ type: "peer-spec/open-discussion", discussion: "c1" });
  expect(open).toHaveBeenCalledTimes(1);
  expect(open).toHaveBeenCalledWith("c1");
  await post({ type: "peer-spec/decision", id: "d0", discussion: "other", decision: "undo" });
  expect(reply).toHaveBeenCalledWith(
    {
      type: "peer-spec/response",
      id: "d0",
      error: { message: "This viewer didn’t ask in that discussion." },
    },
    "*",
  );
  await post({ type: "peer-spec/decision", id: "d1", discussion: "c1", decision: "undo" });
  expect(decide).toHaveBeenCalledWith("c1", "undo");
  expect(reply).toHaveBeenCalledWith({ type: "peer-spec/response", id: "d1", result: null }, "*");

  await post({ type: "peer-spec/full-screen", on: true, path: "other.demo.yaml" });
  expect(fullScreenRequest).not.toHaveBeenCalled();
  await post({ type: "peer-spec/full-screen", on: true, path: document.path });
  expect(fullScreenRequest).toHaveBeenCalledWith(true);
  reply.mockClear();
  const applied = {
    discussion: "c1",
    state: "done" as const,
    result: { state: "applied" as const, otherFiles: false },
    undo: true,
  };
  act(() => {
    view.rerender(h(PluginViewerFrame, { ...props, asks: [applied], fullScreen: true }));
  });
  expect(reply).toHaveBeenCalledWith({ type: "peer-spec/full-screen", on: true }, "*");
  expect(reply).toHaveBeenCalledWith({ type: "peer-spec/agent", ...applied }, "*");
  // Neither change reloads the document.
  expect(reply).not.toHaveBeenCalledWith(expect.objectContaining({ type: "peer-spec/load" }), "*");

  // A discussion that leaves the list (resolved, deleted, pushed off) is told closed once.
  reply.mockClear();
  act(() => {
    view.rerender(h(PluginViewerFrame, { ...props, asks: [], fullScreen: true }));
  });
  expect(reply).toHaveBeenCalledWith(
    { type: "peer-spec/agent", discussion: "c1", state: "closed", result: null, undo: false },
    "*",
  );
  expect(reply).toHaveBeenCalledTimes(1);
  view.unmount();
});

it("tells the discussions of each document the frame shows, also back on the first one", async () => {
  const a = { path: "a.demo.yaml", source: "a: 1\n", revision: "ra" };
  const b = { path: "b.demo.yaml", source: "b: 1\n", revision: "rb" };
  const onA = { discussion: "ca", state: "done" as const, result: null, undo: false };
  const props = { specificationId: "s1", viewer, title: "Flow", onAsk: vi.fn() };
  const view = mount(h(PluginViewerFrame, { ...props, document: a, asks: [onA] }));
  const frame = query(view.container, "iframe") as HTMLIFrameElement;
  const target = frame.contentWindow;
  if (target === null) throw new Error("The viewer has no window.");
  const reply = vi.spyOn(target, "postMessage");
  await act(async () => {
    window.dispatchEvent(
      new MessageEvent("message", { source: frame.contentWindow, data: { type: "peer-spec/ready" } }),
    );
    await Promise.resolve();
  });
  const show = (document: typeof a, asks: (typeof onA)[] | undefined) => {
    act(() => {
      view.rerender(h(PluginViewerFrame, { ...props, document, asks }));
    });
  };
  // Another document's discussions are not known yet: its load carries none.
  show(b, undefined);
  expect(reply).toHaveBeenLastCalledWith(
    expect.objectContaining({ type: "peer-spec/load", document: b, asks: [] }),
    "*",
  );
  show(b, []);
  reply.mockClear();
  // Back on the first document, its load carries none until they are read, then each is told.
  show(a, undefined);
  expect(reply).toHaveBeenCalledWith(
    expect.objectContaining({ type: "peer-spec/load", document: a, asks: [] }),
    "*",
  );
  show(a, [onA]);
  expect(reply).toHaveBeenLastCalledWith({ type: "peer-spec/agent", ...onA }, "*");
  view.unmount();
});

it("restricts group drafts to the shared reader and refuses private context and joined photos", async () => {
  const compose = vi.fn().mockResolvedValue(undefined);
  const ask = vi.fn();
  const props = { specificationId: "s1", viewer, title: "Order", document, onCompose: compose, onAsk: ask };
  const view = mount(h(PluginViewerFrame, props));
  const frame = query(view.container, "iframe") as HTMLIFrameElement;
  const peers = { recipient: "peers", message: "What do you think?", images: [] };
  const send = async (draft: unknown, extra: object = {}) => {
    await act(async () => {
      window.dispatchEvent(
        new MessageEvent("message", {
          source: frame.contentWindow,
          data: { ...request, action: "compose", draft, ...extra },
        }),
      );
      await Promise.resolve();
    });
  };
  await send(peers);
  expect(compose).not.toHaveBeenCalled();
  act(() => {
    view.rerender(h(PluginViewerFrame, { ...props, peerDraft: "text" }));
  });
  await send({ ...peers, images: [new Blob(["photo"], { type: "image/jpeg" })] });
  await send(peers, { context: { label: "Private", instructions: "Only me" } });
  await send(peers, { action: "ask", text: "Should not send" });
  expect(compose).not.toHaveBeenCalled();
  expect(ask).not.toHaveBeenCalled();
  await send(peers);
  expect(compose).toHaveBeenCalledExactlyOnceWith({ ...request.selection, kind: "Text" }, undefined, peers);
  act(() => {
    view.rerender(h(PluginViewerFrame, { ...props, peerDraft: "images" }));
  });
  await send({ ...peers, images: [new Blob(["photo"], { type: "image/svg+xml" })] });
  expect(compose).toHaveBeenCalledTimes(1);
  await send({ ...peers, images: [new Blob(["photo"], { type: "image/jpeg" })] });
  expect(compose).toHaveBeenCalledTimes(2);
  view.unmount();
});

it("admits only scoped, digest-addressed file requests from a checksummed private viewer", async () => {
  const props = {
    specificationId: "s1",
    document,
    title: "Board",
    viewer: { ...viewer, private_state: true, requests: false },
  };
  const view = mount(h(PluginViewerFrame, props));
  const target = (query(view.container, "iframe") as HTMLIFrameElement).contentWindow;
  if (target === null) throw new Error("The viewer has no window.");
  const reply = vi.spyOn(target, "postMessage");
  const send = (data: unknown) => window.dispatchEvent(new MessageEvent("message", { source: target, data }));
  await act(async () => {
    send({ type: "peer-spec/ready" });
    await Promise.resolve();
  });
  expect(reply.mock.calls.at(-1)?.[0]).not.toHaveProperty("privateStateScope");
  act(() => {
    view.rerender(h(PluginViewerFrame, { ...props, viewer: { ...props.viewer, checksum: "package" } }));
  });
  const { privateStateScope: scope } = reply.mock.calls.at(-1)?.[0] as { privateStateScope: string };
  const base = { scope, type: "peer-spec/private-state", action: "readFile", digest: "a".repeat(64) };
  const bytes = new Blob(["bytes"]);
  await act(async () => {
    send({ ...base, id: "bad", digest: "../../file" });
    send({ ...base, id: "wrong", scope: "replaced" });
    send({ ...base, id: "extra", path: "other" });
    send({ ...base, id: "empty", action: "saveFile", bytes: new Blob() });
    send({ ...base, id: "read" });
    send({ ...base, id: "retain", action: "saveFile", bytes });
    await Promise.resolve();
  });
  const identity = {
    specification_id: "s1",
    plugin_id: viewer.plugin_id,
    path: document.path,
    revision: document.revision,
    checksum: "package",
  };
  expect(ipc.readPluginResource).toHaveBeenCalledExactlyOnceWith(identity, base.digest);
  expect(ipc.savePluginResource).toHaveBeenCalledExactlyOnceWith(identity, base.digest, bytes);
  view.unmount();
});
