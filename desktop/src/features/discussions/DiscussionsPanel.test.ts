// @vitest-environment happy-dom
import { type Ref, createContext, createElement as h, useContext, useLayoutEffect, useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, pressKey, query } from "../../components/mountForTest";
import { DiscussionsPanel } from "./DiscussionsPanel";
import type { ThreadPanelControls } from "./ThreadBar";

const threadSelection = createContext(true);
const state = vi.hoisted(() => ({
  threadOpen: true,
  showList: vi.fn(),
  openDiscussion: vi.fn(),
  close: vi.fn(),
}));
vi.mock("../../app/appCommands", async (original) => ({
  ...(await original<typeof import("../../app/appCommands")>()),
  useAppCommand: () => undefined,
}));
vi.mock("../editing/useEditing", () => ({
  useSpecificationEditing: () => ({ activity: null, busy: false }),
}));
vi.mock("./useDiscussionList", () => ({ useDiscussionList: () => ({ items: [], hasMore: false }) }));
vi.mock("./DiscussionsContext", () => ({
  useDiscussionActions: () => ({
    showList: state.showList,
    openDiscussion: state.openDiscussion,
    newDiscussion: vi.fn(),
  }),
  useDiscussionScope: () => ({ specificationId: "s", canComment: true }),
  useDiscussionSelection: () => ({
    selectedId: "thread",
    selectedDraftId: null,
    threadOpen: useContext(threadSelection),
  }),
  useDiscussionAnchors: () => ({ anchors: new Map() }),
  useUnpostedDrafts: () => [],
}));
vi.mock("./DiscussionList", () => ({
  DiscussionList: ({
    onOpen,
    listRef,
  }: {
    onOpen: (via: "pointer", id: string) => void;
    listRef: Ref<HTMLDivElement>;
  }) =>
    h(
      "div",
      { ref: listRef },
      h(
        "div",
        { role: "listbox", tabIndex: 0 },
        h(
          "button",
          {
            onClick: () => {
              onOpen("pointer", "thread");
            },
          },
          "Choose discussion",
        ),
      ),
    ),
}));
vi.mock("./DiscussionThread", async () => {
  const { ThreadBar } = await import("./ThreadBar");
  return {
    DiscussionThread: ({ panel }: { panel: ThreadPanelControls }) =>
      h(
        "div",
        { "data-thread-id": "thread" },
        h(ThreadBar, { panel, title: "Discussion" }),
        h("textarea", { defaultValue: "Unsent reply" }),
      ),
  };
});
vi.mock("./UnpostedDiscussion", () => ({ UnpostedDiscussion: () => null }));
vi.mock("./ResolveAllDialog", () => ({ ResolveAllDialog: () => null }));

const needsYou = { items: [], hasMore: false, loading: false, failure: null, loadMore: vi.fn() };
function Panel({ initiallyExpanded = true }: { initiallyExpanded?: boolean }) {
  const [expanded, setExpanded] = useState(initiallyExpanded);
  const [threadOpen, setThreadOpen] = useState(state.threadOpen);
  useLayoutEffect(() => {
    state.showList.mockImplementation(() => {
      setThreadOpen(false);
    });
    state.openDiscussion.mockImplementation(() => {
      setThreadOpen(true);
    });
  }, []);
  return h(
    threadSelection.Provider,
    { value: threadOpen },
    h(DiscussionsPanel, {
      needsYou,
      shownPath: "requirements.md",
      shown: true,
      onOpenDocument: vi.fn(),
      placement: {
        pinned: true,
        floating: false,
        temporarilyFloating: false,
        expanded,
        onPinnedChange: vi.fn(),
        onClose: state.close,
        onExpandedChange: setExpanded,
      },
    }),
  );
}

describe("expanded discussion navigation", () => {
  it.each(["button", "Escape", "Escape outside panel"])(
    "returns to the expanded list with %s and opens another chat there",
    (via) => {
      state.threadOpen = true;
      state.showList.mockReset();
      state.openDiscussion.mockReset();
      const view = mount(h(Panel));
      const back = [...view.container.querySelectorAll<HTMLElement>("button")].find(
        (button) => button.textContent === "Back to list",
      );
      if (back === undefined) throw new Error("Back to list is missing");
      if (via === "button") click(back);
      else pressKey(via === "Escape" ? query(view.container, "textarea") : document.body, "Escape");
      expect(state.showList).toHaveBeenCalledOnce();
      expect(query(view.container, ".discussions-panel").dataset.expanded).toBe("true");
      expect(view.container.querySelector('[data-thread-id="thread"]')).toBeNull();
      expect(document.activeElement).toBe(query(view.container, '[role="listbox"]'));
      pressKey(query(view.container, '[role="listbox"]'), "Escape");
      expect(query(view.container, ".discussions-panel").dataset.expanded).toBe("true");
      expect(state.showList).toHaveBeenCalledOnce();
      click(query(view.container, '[role="listbox"] button'));
      expect(state.openDiscussion).toHaveBeenCalledWith("thread");
      expect(query(view.container, ".discussions-panel").dataset.expanded).toBe("true");
      expect(query(view.container, '[data-thread-id="thread"]')).toBeDefined();
      view.unmount();
    },
  );

  it("leaves Escape consumed by an overlay or an open dialog to that control", () => {
    state.threadOpen = true;
    state.showList.mockReset();
    const view = mount(h(Panel));
    const dialog = document.createElement("dialog");
    const input = document.createElement("input");
    dialog.append(input);
    document.body.append(dialog);
    pressKey(input, "Escape");
    const consume = (event: globalThis.KeyboardEvent) => {
      event.preventDefault();
    };
    window.addEventListener("keydown", consume, true);
    pressKey(document.body, "Escape");
    window.removeEventListener("keydown", consume, true);
    expect(state.showList).not.toHaveBeenCalled();
    dialog.remove();
    pressKey(document.body, "Escape");
    expect(state.showList).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("exposes the browser and chat controls without using the menu", () => {
    state.threadOpen = false;
    const view = mount(h(Panel, { initiallyExpanded: false }));
    click(query(view.container, '[aria-label="Open discussion browser"]'));
    expect(query(view.container, ".discussions-panel").dataset.expanded).toBe("true");
    click(query(view.container, '[role="listbox"] button'));
    click(query(view.container, '[aria-label="Show chat beside specification"]'));
    expect(query(view.container, ".discussions-panel").dataset.expanded).toBeUndefined();
    expect(query(view.container, '[data-thread-id="thread"]')).toBeDefined();
    click(query(view.container, '[aria-label="Open chat"]'));
    expect(query(view.container, ".discussions-panel").dataset.expanded).toBe("true");
    view.unmount();
  });
});
