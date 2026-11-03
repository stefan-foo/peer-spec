// @vitest-environment happy-dom
import {
  type ReactNode,
  type Ref,
  createContext,
  createElement as h,
  useContext,
  useLayoutEffect,
  useState,
} from "react";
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
vi.mock("../../app/useSpecificationDocuments", () => ({
  useSpecificationDocuments: () => ({ kind: "loading" }),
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
// The layout only hosts the thread here; side chats have their own tests.
vi.mock("./SideChatLayout", () => ({
  SideChatLayout: ({
    parentId,
    renderThread,
  }: {
    parentId: string;
    renderThread: (id: string, thread: { shown: boolean }) => ReactNode;
  }) => renderThread(parentId, { shown: true }),
}));
vi.mock("./DiscussionList", () => ({
  DiscussionList: ({
    onOpen,
    listRef,
  }: {
    onOpen: (via: "pointer", id: string, sideChat: null) => void;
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
              onOpen("pointer", "thread", null);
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
        floating: false,
        expanded,
        onClose: state.close,
        onExpandedChange: setExpanded,
      },
    }),
  );
}

describe("expanded discussion navigation", () => {
  it.each(["Escape", "Escape outside panel"])(
    "returns to the expanded list with %s and opens another chat there",
    (via) => {
      state.threadOpen = true;
      state.showList.mockReset();
      state.openDiscussion.mockReset();
      const view = mount(h(Panel));
      pressKey(via === "Escape" ? query(view.container, "textarea") : document.body, "Escape");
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

  it("leaves Escape pressed in another region, such as the document's find bar, to that region", () => {
    state.threadOpen = true;
    state.showList.mockReset();
    const view = mount(h(Panel));
    const elsewhere = document.createElement("input");
    document.body.append(elsewhere);
    pressKey(elsewhere, "Escape");
    expect(state.showList).not.toHaveBeenCalled();
    expect(view.container.querySelector('[data-thread-id="thread"]')).not.toBeNull();
    elsewhere.remove();
    view.unmount();
  });

  it("shows the list beside an expanded thread, with the panel controls on the thread's bar only", () => {
    state.threadOpen = true;
    state.openDiscussion.mockReset();
    const view = mount(h(Panel));
    const panel = query(view.container, ".discussions-panel");
    expect(panel.dataset.listBeside).toBe("true");
    expect(query(view.container, ".discussions-panel-header").hasAttribute("inert")).toBe(false);
    expect(query(view.container, ".discussions-panel-list").hasAttribute("inert")).toBe(false);
    expect(view.container.querySelector('[aria-label="Back to list"]')).toBeNull();
    expect(view.container.querySelectorAll(".panel-controls")).toHaveLength(1);
    expect(query(view.container, ".discussion-thread-bar .panel-controls")).toBeDefined();
    click(query(view.container, '[role="listbox"] button'));
    expect(state.openDiscussion).toHaveBeenCalledWith("thread");
    view.unmount();
  });

  it("hides and shows the list column from the thread bar, remembers it and keeps it when a discussion is chosen", () => {
    window.localStorage.clear();
    state.threadOpen = true;
    state.openDiscussion.mockReset();
    const view = mount(h(Panel));
    const panel = query(view.container, ".discussions-panel");
    expect(panel.dataset.listForm).toBe("column");
    expect(panel.dataset.listShown).toBe("true");
    click(query(view.container, '.discussion-thread-bar [aria-label="Hide discussions"]'));
    expect(panel.dataset.listShown).toBeUndefined();
    expect(query(view.container, ".discussions-panel-listing").hasAttribute("inert")).toBe(true);
    expect(view.container.querySelector('[aria-label="Hide discussions"]')).toBeNull();
    click(query(view.container, '[aria-label="Show discussions"]'));
    expect(panel.dataset.listShown).toBe("true");
    click(query(view.container, '[aria-label="Hide discussions"]'));
    click(query(view.container, '[role="listbox"] button'));
    expect(state.openDiscussion).toHaveBeenCalledWith("thread");
    expect(panel.dataset.listShown).toBeUndefined();
    view.unmount();
    const again = mount(h(Panel));
    expect(query(again.container, ".discussions-panel").dataset.listShown).toBeUndefined();
    window.localStorage.clear();
    again.unmount();
  });

  it("floats the list over the thread in a narrow panel, closes it after a choice and leaves the remembered choice alone", () => {
    window.localStorage.clear();
    state.threadOpen = true;
    state.openDiscussion.mockReset();
    const width = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
    Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, value: 700 });
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(private readonly callback: () => void) {}
        observe(): void {
          this.callback();
        }
        disconnect(): void {}
      },
    );
    const view = mount(h(Panel));
    const panel = query(view.container, ".discussions-panel");
    expect(panel.dataset.listForm).toBe("floating");
    expect(panel.dataset.listShown).toBeUndefined();
    click(query(view.container, '[aria-label="Show discussions"]'));
    expect(panel.dataset.listShown).toBe("true");
    click(query(view.container, '[role="listbox"] button'));
    expect(panel.dataset.listShown).toBeUndefined();
    expect(window.localStorage.getItem("peer-spec.discussionListHidden")).toBeNull();
    view.unmount();
    vi.unstubAllGlobals();
    if (width === undefined) Reflect.deleteProperty(HTMLElement.prototype, "clientWidth");
    else Object.defineProperty(HTMLElement.prototype, "clientWidth", width);
  });

  it("keeps Back beside the document and puts the panel controls in the header when no thread is open", () => {
    state.threadOpen = true;
    const beside = mount(h(Panel, { initiallyExpanded: false }));
    expect(query(beside.container, ".discussions-panel").dataset.listBeside).toBeUndefined();
    expect(query(beside.container, ".discussions-panel-header").hasAttribute("inert")).toBe(true);
    expect(query(beside.container, '[aria-label="Back to list"]')).toBeDefined();
    beside.unmount();
    state.threadOpen = false;
    const list = mount(h(Panel, { initiallyExpanded: false }));
    expect(query(list.container, ".discussions-panel-header .panel-controls")).toBeDefined();
    list.unmount();
  });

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

  it("exposes the expand control of the list and of the chat without using the menu", () => {
    state.threadOpen = false;
    const view = mount(h(Panel, { initiallyExpanded: false }));
    click(query(view.container, '[aria-label="Expand discussions"]'));
    expect(query(view.container, ".discussions-panel").dataset.expanded).toBe("true");
    expect(query(view.container, '[aria-label="Collapse discussions"]')).toBeDefined();
    click(query(view.container, '[role="listbox"] button'));
    click(query(view.container, '[aria-label="Collapse discussion"]'));
    expect(query(view.container, ".discussions-panel").dataset.expanded).toBeUndefined();
    expect(query(view.container, '[data-thread-id="thread"]')).toBeDefined();
    click(query(view.container, '[aria-label="Expand discussion"]'));
    expect(query(view.container, ".discussions-panel").dataset.expanded).toBe("true");
    view.unmount();
  });
});
