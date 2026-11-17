// @vitest-environment happy-dom
// @vitest-environment-options {"settings":{"enableIframePageLoading":true}}
import { act, createElement as h, useRef } from "react";
import { expect, it, vi } from "vitest";

import { mount, queryOf } from "../../components/mountForTest";
import type { DesignMessage, DesignView } from "../../generated/bindings";
import { checkDesignMessage } from "../../ipc/design";
import { type FrameMessageState, useDesignFrameMessages } from "./useDesignFrameMessages";

vi.mock("../../ipc/design", async (original) => ({
  ...(await original<typeof import("../../ipc/design")>()),
  checkDesignMessage: vi.fn(),
}));

const designView: DesignView = {
  view_id: "view",
  url: "https://design.invalid/view/screen.html",
  revision: "revision",
  scripts: true,
  declared_viewport_width: null,
};
const shown = { current: { view: designView } };

const bounds = { x: 10, y: 20, width: 100, height: 50 };
const hover: DesignMessage = { Hover: { offset: 5, bounds, component: null } };
const drawing: DesignMessage = { Drag: { area: bounds, done: false, cancelled: false, shift: false } };

const state: Omit<FrameMessageState, "tool" | "pointing"> = {
  designMode: true,
  canComment: true,
  selection: {
    selection: null,
    failure: null,
    dismissFailure: vi.fn(),
    pick: vi.fn(),
    selectArea: vi.fn(),
    selectScreen: vi.fn(),
    clear: vi.fn(),
    clearArea: vi.fn(),
    cancel: vi.fn(),
    anotherPlace: vi.fn(),
    keepCompanions: vi.fn(),
    posted: vi.fn(),
    reattachWaiting: false,
  },
  syncFrame: vi.fn(),
  frameReady: vi.fn(),
  restoredPick: () => false,
  onEscape: vi.fn(),
  toggleTool: vi.fn(),
  cancelReattach: vi.fn(),
  refreshAccounting: vi.fn(),
  openLink: vi.fn(),
  linkedFragment: null,
  shell: () => null,
  scrollKey: "screen.html",
};

function Surface({ pointing }: { pointing: boolean }) {
  const frame = useRef<HTMLIFrameElement>(null);
  const marks = useDesignFrameMessages(frame, shown, { ...state, tool: pointing ? "select" : "none", pointing });
  return h("iframe", { ref: frame, "data-hover": marks.hover !== null, "data-drawing": marks.drawing !== null });
}

it("clears the hover and drag when Point is turned off and ignores delayed reports from that use of Point", async () => {
  const view = mount(h(Surface, { pointing: true }));
  try {
    const frame = queryOf(view.container, "iframe", HTMLIFrameElement);
    const send = () => window.dispatchEvent(new MessageEvent("message", { source: frame.contentWindow, data: {} }));
    vi.mocked(checkDesignMessage).mockResolvedValueOnce(hover).mockResolvedValueOnce(drawing);
    await act(async () => {
      send();
      send();
    });
    expect(frame.dataset).toMatchObject({ hover: "true", drawing: "true" });

    let finish!: (message: DesignMessage) => void;
    const pending = new Promise<DesignMessage>((resolve) => {
      finish = resolve;
    });
    vi.mocked(checkDesignMessage).mockReturnValueOnce(pending);
    await act(async () => {
      send();
    });
    view.rerender(h(Surface, { pointing: false }));
    expect(frame.dataset).toMatchObject({ hover: "false", drawing: "false" });

    view.rerender(h(Surface, { pointing: true }));
    await act(async () => {
      finish(drawing);
      await pending;
    });
    expect(frame.dataset).toMatchObject({ hover: "false", drawing: "false" });

    vi.mocked(checkDesignMessage).mockResolvedValueOnce(hover);
    await act(async () => {
      send();
    });
    expect(frame.dataset).toMatchObject({ hover: "true", drawing: "false" });
  } finally {
    view.unmount();
  }
});
