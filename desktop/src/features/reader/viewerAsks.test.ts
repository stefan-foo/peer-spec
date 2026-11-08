// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { afterEach, expect, it, vi } from "vitest";

import { EntityCache } from "../../app/entityCache";
import { mount } from "../../components/mountForTest";
import type { ViewerAsk } from "../../generated/bindings";
import { useViewerAsks } from "./viewerAsks";

const mocks = vi.hoisted(() => ({ data: vi.fn(), asks: vi.fn() }));
vi.mock("../../app/workbenchData", () => ({ useWorkbenchData: mocks.data }));
vi.mock("../../ipc/plugins", () => ({ viewerAsks: mocks.asks }));

afterEach(() => vi.clearAllMocks());

function ask(conversationId: string, turn: ViewerAsk["turn"]): ViewerAsk {
  return {
    conversation_id: conversationId,
    turn,
    result: null,
    decisions: { keep: false, discard: false, undo: null },
  };
}

function Viewer({ path = "list.inventory.json" }: { path?: string }) {
  return h("output", null, JSON.stringify(useViewerAsks("s1", path, "inventory")));
}

it("refreshes a viewer when its follow-up is removed or held, without waiting for a run or document change", async () => {
  const cache = new EntityCache();
  mocks.data.mockReturnValue({ cache });
  mocks.asks.mockResolvedValue([ask("c1", "cooking")]);
  const view = mount(h(Viewer));
  expect(view.container.textContent).toBe("null");
  await act(async () => {});
  expect(view.container.textContent).toContain('"turn":"cooking"');
  mocks.asks.mockResolvedValue([ask("c1", "done")]);

  await act(async () => {
    cache.apply([{ sequence: 1, kind: { FollowUpsChanged: { conversation_id: "c1", version: 1 } } }]);
    await Promise.resolve();
  });
  expect(mocks.asks).toHaveBeenCalledTimes(2);
  expect(view.container.textContent).toContain('"turn":"done"');

  await act(async () => {
    cache.apply([{ sequence: 2, kind: { FollowUpsChanged: { conversation_id: "other", version: 1 } } }]);
    await Promise.resolve();
  });
  expect(mocks.asks).toHaveBeenCalledTimes(2);
  view.unmount();
});

it("follows only the discussions of the shown document after navigation", async () => {
  const cache = new EntityCache();
  mocks.data.mockReturnValue({ cache });
  mocks.asks.mockResolvedValue([ask("c1", "cooking")]);
  const view = mount(h(Viewer));
  await act(async () => {});
  mocks.asks.mockResolvedValue([ask("c2", "cooking")]);
  view.rerender(h(Viewer, { path: "other.inventory.json" }));
  expect(view.container.textContent).toBe("null");
  await act(async () => {});
  expect(mocks.asks).toHaveBeenCalledTimes(2);

  await act(async () => {
    cache.apply([{ sequence: 1, kind: { FollowUpsChanged: { conversation_id: "c1", version: 1 } } }]);
    await Promise.resolve();
  });
  expect(mocks.asks).toHaveBeenCalledTimes(2);
  mocks.asks.mockResolvedValue([ask("c2", "done")]);
  await act(async () => {
    cache.apply([{ sequence: 2, kind: { FollowUpsChanged: { conversation_id: "c2", version: 1 } } }]);
    await Promise.resolve();
  });
  expect(mocks.asks).toHaveBeenCalledTimes(3);
  expect(view.container.textContent).toContain('"turn":"done"');
  view.unmount();
});
