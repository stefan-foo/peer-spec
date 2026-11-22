// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import { discussionTether } from "../discussions/tetherEnds";
import { ContentSurface } from "./ContentSurface";
import type { ContentFrameEvents } from "./contentFrame";
import { ReadingPositions } from "./readerState";

const mocks = vi.hoisted(() => ({
  call: vi.fn(),
  events: null as ContentFrameEvents | null,
}));

describe("live discussion work", () => {
  it.each(["end", "top"] as const)(
    "orders late restoration requests while reading at the %s",
    async (startAt) => {
      mocks.call.mockReset().mockResolvedValue({});
      const props = {
        title: "Discussion",
        readingKind: "discussion" as const,
        content: { document: { specificationId: "spec", path: "discussion" }, markup: "Transcript" },
        hidden: false,
        zoom: 1,
        positions: new ReadingPositions(),
        reveal: null,
        onRevealed: vi.fn(),
        onOpenDocument: vi.fn(),
        onFindTarget: vi.fn(),
        startAt,
      };
      const view = mount(h(ContentSurface, props));
      const scroller = query(view.container, ".content-surface-scroller");
      Object.defineProperties(scroller, { clientHeight: { value: 500 }, scrollHeight: { value: 3000 } });
      const scroll = vi.spyOn(scroller, "scrollTo").mockImplementation(() => undefined);
      await act(async () => {
        mocks.events?.ready();
        await Promise.resolve();
      });
      view.rerender(h(ContentSurface, { ...props, endRequest: 1 }));
      scroll.mockClear();
      act(() => {
        mocks.events?.rendererMessage("documentHeight", {
          generation: "1",
          sequence: 6,
          height: 3000,
          scrollTo: null,
          smooth: false,
        });
        mocks.events?.rendererMessage("documentHeight", {
          generation: "1",
          sequence: 5,
          height: 2800,
          scrollTo: 400,
          smooth: false,
        });
      });
      expect(scroll).toHaveBeenLastCalledWith({ top: startAt === "end" ? 3000 : 400, behavior: "instant" });
      expect(query(view.container, "iframe").style.height).toBe("3000px");
      scroll.mockRestore();
      view.unmount();
    },
  );

  it("waits for a new conversation's content and discards the previous update's late rejection", async () => {
    let rejectPrevious: ((updated: boolean) => void) | undefined;
    mocks.call.mockReset().mockImplementation((name: string) =>
      name === "setDiscussionWork"
        ? new Promise<boolean>((resolve) => {
            rejectPrevious = resolve;
          })
        : Promise.resolve({}),
    );
    const props = {
      title: "Discussion",
      readingKind: "discussion" as const,
      content: {
        document: { specificationId: "spec", path: "previous-discussion" },
        markup: "Previous transcript",
      },
      hidden: false,
      zoom: 1,
      positions: new ReadingPositions(),
      reveal: null,
      onRevealed: vi.fn(),
      onOpenDocument: vi.fn(),
      onFindTarget: vi.fn(),
      workUpdates: [{ runId: "previous", markup: "Previous work" }],
    };
    const view = mount(h(ContentSurface, props));
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    expect(mocks.call.mock.calls.filter(([name]) => name === "setDiscussionWork")).toHaveLength(1);
    const workUpdates = [{ runId: "new-run", markup: "Preparing" }];
    await act(async () => {
      view.rerender(h(ContentSurface, { ...props, content: null, workUpdates }));
      await Promise.resolve();
    });
    await act(async () => {
      rejectPrevious?.(false);
      await Promise.resolve();
    });
    expect(mocks.call.mock.calls.filter(([name]) => name === "setDiscussionWork")).toHaveLength(1);
    expect(view.container.textContent).not.toContain("rejected by the renderer");
    mocks.call.mockResolvedValue(true);
    await act(async () => {
      view.rerender(
        h(ContentSurface, {
          ...props,
          content: {
            document: { specificationId: "spec", path: "new-discussion" },
            markup: "New transcript",
          },
          workUpdates,
        }),
      );
      await Promise.resolve();
    });
    expect(mocks.call).toHaveBeenCalledWith("setDiscussionWork", {
      runID: "new-run",
      markup: "Preparing",
      generationID: "2",
    });
    expect(view.container.textContent).not.toContain("rejected by the renderer");
    view.unmount();
  });

  it("updates work within its rendered generation without replacing the transcript or its slots", async () => {
    mocks.call.mockReset().mockResolvedValue({});
    const props = {
      title: "Discussion",
      readingKind: "discussion" as const,
      content: {
        document: { specificationId: "spec", path: "discussion" },
        markup: "<section>Agent</section>",
      },
      workUpdates: [{ runId: "r1", markup: "<div>Preparing</div>" }],
      hidden: false,
      zoom: 1,
      positions: new ReadingPositions(),
      reveal: null,
      onRevealed: vi.fn(),
      onOpenDocument: vi.fn(),
      onFindTarget: vi.fn(),
      suggestions: { slots: [], reveal: null, onRevealed: vi.fn() },
    };
    const view = mount(h(ContentSurface, props));
    expect(mocks.call.mock.calls.filter(([name]) => name === "setDiscussionWork")).toHaveLength(0);
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    // A discussion frame gets the discussion width, not the document's line width.
    expect(mocks.call).toHaveBeenCalledWith(
      "setPresentation",
      expect.objectContaining({ measure: "fluid", widthPercent: null }),
    );
    expect(mocks.call).toHaveBeenCalledWith("setDiscussionWork", {
      runID: "r1",
      markup: "<div>Preparing</div>",
      generationID: "1",
    });
    const rendering = mocks.call.mock.calls.filter(([name]) => name === "render").length;
    const slots = mocks.call.mock.calls.filter(([name]) => name === "setInlineSlots").length;
    const scroller = query(view.container, ".content-surface-scroller");
    scroller.scrollTop = 40;
    await act(async () => {
      view.rerender(
        h(ContentSurface, { ...props, workUpdates: [{ runId: "r1", markup: "<div>Latest work</div>" }] }),
      );
      await Promise.resolve();
    });
    expect(mocks.call).toHaveBeenLastCalledWith("setDiscussionWork", {
      runID: "r1",
      markup: "<div>Latest work</div>",
      generationID: "1",
    });
    expect(mocks.call.mock.calls.filter(([name]) => name === "render")).toHaveLength(rendering);
    expect(mocks.call.mock.calls.filter(([name]) => name === "setInlineSlots")).toHaveLength(slots);
    expect(query(view.container, ".content-surface-scroller")).toBe(scroller);
    expect(scroller.scrollTop).toBe(40);
    // A structural message update starts a generation and replays the newest work after it renders.
    await act(async () => {
      view.rerender(
        h(ContentSurface, {
          ...props,
          content: { ...props.content, markup: "<section>A new message and Agent</section>" },
          workUpdates: [{ runId: "r1", markup: "<div>Current work</div>" }],
        }),
      );
      await Promise.resolve();
    });
    expect(mocks.call).toHaveBeenCalledWith("setDiscussionWork", {
      runID: "r1",
      markup: "<div>Current work</div>",
      generationID: "2",
    });
    mocks.call.mockImplementation((name: string) =>
      Promise.resolve(name === "setDiscussionWork" ? false : {}),
    );
    await act(async () => {
      view.rerender(
        h(ContentSurface, { ...props, workUpdates: [{ runId: "r1", markup: "Rejected update" }] }),
      );
      await Promise.resolve();
    });
    expect(view.container.textContent).toContain("The agent activity update was rejected by the renderer.");
    const diagnostic = { kind: "rejected" as const, message: "Invalid frame measurement." };
    act(() => {
      mocks.events?.diagnostic(diagnostic);
      mocks.events?.diagnostic(diagnostic);
    });
    expect(view.container.textContent?.split(diagnostic.message)).toHaveLength(2);
    view.unmount();
  });
});
vi.mock("../../ipc/content", () => ({
  checkFrameMessage: vi.fn(),
  rendererDocumentUrl: () => "about:blank",
}));
vi.mock("../../theme/useResolvedTheme", () => ({ useResolvedTheme: () => "light" }));
vi.mock("./useReadingPreferences", () => ({
  useReadingPreferences: () => ({
    reader_font: "charter",
    reader_size: 18,
    reader_measure: "wide",
    reader_width_percent: 85,
    discussion_measure: "fluid",
    discussion_width_percent: null,
    reader_line_spacing: "compact",
  }),
}));
vi.mock("./contentFrame", () => ({
  ContentFrameChannel: class {
    generation = "0";
    constructor(_frame: unknown, _check: unknown, events: typeof mocks.events) {
      mocks.events = events;
    }
    beginGeneration() {
      this.generation = String(Number(this.generation) + 1);
      return this.generation;
    }
    call = mocks.call;
    receive() {
      return Promise.resolve();
    }
    dispose() {
      /* No channel in this host-wiring test. */
    }
  },
}));

describe("reader inline slot wiring", () => {
  it("enables measured passage ends, opens both kinds of overview mark, and drops stale generations", async () => {
    mocks.call.mockImplementation((name: string) => Promise.resolve(name === "setInlineSlots" ? true : {}));
    const onDiscussion = vi.fn();
    const onSuggestion = vi.fn();
    const onCitation = vi.fn();
    const props = {
      title: "Requirements",
      readingKind: "document" as const,
      content: { document: { specificationId: "spec", path: "requirements.md" }, markup: "<p>Text</p>" },
      hidden: false,
      zoom: 1.5,
      positions: new ReadingPositions(),
      reveal: null,
      onRevealed: vi.fn(),
      onOpenDocument: vi.fn(),
      onOpenFileCitation: onCitation,
      onFindTarget: vi.fn(),
      discussions: {
        markers: { c1: 2 },
        endSpans: { c1: 5 },
        overviewMarkers: [{ id: "c1", label: "Question", needsYou: true }],
        onOverviewMarker: onDiscussion,
        focused: null,
        reveal: null,
        onRevealed: vi.fn(),
        onMarker: vi.fn(),
        pointerMode: null,
        onPointerModeRequest: vi.fn(),
        onTarget: null,
      },
      suggestions: {
        slots: [
          {
            id: "p1",
            spanIndex: 2,
            markup: "diff",
            controls: h("button", null, "Accept"),
            label: "Suggested change",
            onOpen: onSuggestion,
          },
        ],
        reveal: null,
        onRevealed: vi.fn(),
      },
    };
    const view = mount(h(ContentSurface, props));
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    expect(mocks.call).toHaveBeenCalledWith("setOverviewScrolling", { enabled: true, endSpans: { c1: 5 } });
    // The reading preferences reach the frame with the theme, for documents and messages alike.
    expect(mocks.call).toHaveBeenCalledWith(
      "setPresentation",
      expect.objectContaining({
        appearance: "light",
        fontSize: 18,
        measure: "wide",
        widthPercent: 85,
        lineSpacing: "compact",
      }),
    );
    act(() => {
      mocks.events?.rendererMessage("scrollOverview", {
        generation: "1",
        height: 1_226_327,
        markers: { c1: { start: 0.2, end: 0.5 } },
      });
      mocks.events?.rendererMessage("inlineSlots", {
        generation: "1",
        slots: [{ id: "p1", x: 0, y: 1_200_000, width: 300, height: 80 }],
      });
    });
    expect(query(view.container, "nav").getAttribute("aria-label")).toContain(
      "1 block discussions, 1 suggested changes",
    );
    click(query(view.container, ".reader-overview-discussion"));
    click(query(view.container, ".reader-overview-suggestion"));
    expect(onDiscussion).toHaveBeenCalledWith("c1");
    expect(onSuggestion).toHaveBeenCalledOnce();
    act(() => {
      mocks.events?.rendererMessage("openFileCitation", { generation: "1", path: "src/app.rs", line: 42 });
    });
    expect(onCitation).toHaveBeenCalledWith("src/app.rs", 42);
    await act(async () => {
      view.rerender(h(ContentSurface, { ...props, content: { ...props.content, markup: "new" } }));
      await Promise.resolve();
      mocks.events?.rendererMessage("scrollOverview", {
        generation: "1",
        height: 1_226_327,
        markers: { c1: { start: 0.2, end: 0.5 } },
      });
    });
    expect(view.container.querySelector(".reader-overview-mark")).toBeNull();
    view.rerender(h(ContentSurface, { ...props, hidden: true }));
    expect(view.container.querySelector(".reader-overview")).toBeNull();
    view.unmount();
  });
  it("passes core markup, overlays real controls, reapplies slots after a live render and removes them in Source", async () => {
    mocks.call.mockImplementation((name: string) => Promise.resolve(name === "setInlineSlots" ? true : {}));
    const content = { document: { specificationId: "spec", path: "requirements.md" }, markup: "<p>Old</p>" };
    const suggestions = {
      slots: [
        {
          id: "p1",
          spanIndex: 2,
          markup: '<div class="peer-spec-proposal-diff">Core diff</div>',
          controls: h("button", null, "Accept"),
        },
      ],
      reveal: null,
      onRevealed: vi.fn(),
    };
    const props = {
      title: "Requirements",
      readingKind: "document" as const,
      content,
      hidden: false,
      zoom: 2,
      positions: new ReadingPositions(),
      reveal: null,
      onRevealed: vi.fn(),
      onOpenDocument: vi.fn(),
      onFindTarget: vi.fn(),
      suggestions,
    };
    const view = mount(h(ContentSurface, props));
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    expect(mocks.call).toHaveBeenCalledWith("setInlineSlots", {
      generationID: "1",
      slots: [
        { id: "p1", spanIndex: 2, height: 0, markup: '<div class="peer-spec-proposal-diff">Core diff</div>' },
        { id: "p1-actions", spanIndex: 2, height: 15 },
      ],
    });
    await act(async () => {
      mocks.events?.rendererMessage("inlineSlots", {
        generation: "1",
        slots: [{ id: "p1-actions", x: 20, y: 300, width: 300, height: 30 }],
      });
      await Promise.resolve();
    });
    expect(view.container.querySelector<HTMLDivElement>(".reader-suggestion-control-slot")?.style.top).toBe(
      "300px",
    );
    expect(view.container.textContent).toContain("Accept");
    await act(async () => {
      view.rerender(h(ContentSurface, { ...props, content: { ...content, markup: "<p>New</p>" } }));
      await Promise.resolve();
    });
    expect(mocks.call).toHaveBeenCalledWith(
      "render",
      expect.objectContaining({ preservePosition: true, generationID: "2" }),
    );
    expect(mocks.call).toHaveBeenCalledWith("setInlineSlots", expect.objectContaining({ generationID: "2" }));
    expect(view.container.querySelector(".reader-suggestion-control-slot")).toBeNull();
    await act(async () => {
      view.rerender(
        h(ContentSurface, { ...props, hidden: true, suggestions: { ...suggestions, slots: [] } }),
      );
      await Promise.resolve();
    });
    expect(mocks.call).toHaveBeenCalledWith("setInlineSlots", expect.objectContaining({ slots: [] }));
    expect(view.container.querySelector(".reader-suggestion-control-slot")).toBeNull();
    view.unmount();
  });
});

describe("diagram repair host wiring", () => {
  it("dispatches a repair independently of targeting and invalidates it when the reading changes", async () => {
    mocks.call.mockResolvedValue({});
    const repair = vi.fn();
    const target = vi.fn();
    const content = { document: { specificationId: "s", path: "design.md" }, markup: "<p>Diagram</p>" };
    const props = {
      title: "Design",
      readingKind: "document" as const,
      content,
      hidden: false,
      zoom: 1,
      positions: new ReadingPositions(),
      reveal: null,
      onRevealed: vi.fn(),
      onOpenDocument: vi.fn(),
      onFindTarget: vi.fn(),
      discussions: {
        markers: {},
        focused: null,
        reveal: null,
        onRevealed: vi.fn(),
        onMarker: vi.fn(),
        pointerMode: "chat" as const,
        onPointerModeRequest: vi.fn(),
        onTarget: target,
        onRepairDiagram: repair,
      },
    };
    const view = mount(h(ContentSurface, props));
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    act(() => {
      mocks.events?.rendererMessage("repairDiagram", {
        generation: "0",
        sourceSpan: 3,
        error: "Bad diagram",
      });
      mocks.events?.rendererMessage("repairDiagram", {
        generation: "1",
        sourceSpan: 3,
        error: "Bad diagram",
      });
    });
    expect(repair).toHaveBeenCalledOnce();
    expect(target).not.toHaveBeenCalled();
    const isCurrent = repair.mock.calls[0]?.[2] as () => boolean;
    expect(isCurrent()).toBe(true);
    view.rerender(h(ContentSurface, { ...props, content: { ...content, markup: "New diagram" } }));
    expect(isCurrent()).toBe(false);
    act(() => {
      mocks.events?.rendererMessage("repairDiagram", {
        generation: "1",
        sourceSpan: 3,
        error: "Old diagram",
      });
    });
    expect(repair).toHaveBeenCalledOnce();
    view.unmount();
    expect(isCurrent()).toBe(false);
  });
});

describe("reader viewport reporting", () => {
  it("reports the top of the document while WebKit scrolls above it", async () => {
    mocks.call.mockClear();
    mocks.call.mockResolvedValue({});
    const view = mount(
      h(ContentSurface, {
        title: "Requirements",
        readingKind: "document" as const,
        content: { document: { specificationId: "s", path: "requirements.md" }, markup: "<p>Text</p>" },
        hidden: false,
        zoom: 1,
        positions: new ReadingPositions(),
        reveal: null,
        onRevealed: vi.fn(),
        onOpenDocument: vi.fn(),
        onFindTarget: vi.fn(),
      }),
    );
    Object.defineProperty(query(view.container, ".content-surface-scroller"), "scrollTop", {
      value: -42,
      configurable: true,
    });
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    expect(mocks.call).toHaveBeenCalledWith("setReaderViewport", { y: 0, height: 0, scrollSequence: 0 });
    view.unmount();
  });
});

describe("discussion frame Back navigation", () => {
  it("returns only the visible current transcript to its list", async () => {
    mocks.call.mockResolvedValue({});
    const onEscape = vi.fn();
    const props = {
      title: "Discussion",
      readingKind: "discussion" as const,
      content: { document: { specificationId: "s", path: "transcript" }, markup: "Chat" },
      hidden: false,
      zoom: 1,
      positions: new ReadingPositions(),
      reveal: null,
      onRevealed: vi.fn(),
      onOpenDocument: vi.fn(),
      onFindTarget: vi.fn(),
      onEscape,
    };
    const view = mount(h(ContentSurface, props));
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    act(() => {
      mocks.events?.rendererMessage("escape", { generation: "0" });
    });
    expect(onEscape).not.toHaveBeenCalled();
    act(() => {
      mocks.events?.rendererMessage("escape", { generation: "1" });
    });
    expect(onEscape).toHaveBeenCalledOnce();
    view.rerender(h(ContentSurface, { ...props, hidden: true }));
    act(() => {
      mocks.events?.rendererMessage("escape", { generation: "1" });
    });
    expect(onEscape).toHaveBeenCalledOnce();
    view.unmount();
  });
});

describe("discussion markers arriving during rendering", () => {
  it.each(["initial", "refresh"])(
    "replays anchors loaded during the %s render before revealing a passage",
    async (when) => {
      let finishRender: ((value: unknown) => void) | null = null;
      let delay = when === "initial";
      mocks.call.mockImplementation((name: string) => {
        if (name === "render" && delay)
          return new Promise((resolve) => {
            finishRender = resolve;
          });
        return Promise.resolve(true);
      });
      const content = { document: { specificationId: "s", path: "design.md" }, markup: "Old" };
      const discussions = {
        markers: {},
        focused: null,
        reveal: null,
        onRevealed: vi.fn(),
        onMarker: vi.fn(),
        pointerMode: null,
        onPointerModeRequest: vi.fn(),
        onTarget: null,
      };
      const props = {
        title: "Design",
        readingKind: "document" as const,
        content,
        discussions,
        hidden: false,
        zoom: 1,
        positions: new ReadingPositions(),
        reveal: null,
        onRevealed: vi.fn(),
        onOpenDocument: vi.fn(),
        onFindTarget: vi.fn(),
      };
      const view = mount(h(ContentSurface, props));
      await act(async () => {
        mocks.events?.ready();
        await Promise.resolve();
      });
      const shown = when === "refresh" ? { ...content, markup: "New" } : content;
      if (when === "refresh") {
        delay = true;
        await act(async () => {
          view.rerender(h(ContentSurface, { ...props, content: shown }));
          await Promise.resolve();
        });
      }
      const generation = when === "initial" ? "1" : "2";
      view.rerender(
        h(ContentSurface, {
          ...props,
          content: shown,
          discussions: {
            ...discussions,
            markers: { c1: 3 },
            focused: "c1",
            reveal: { id: "c1", path: "design.md", serial: 1 },
          },
        }),
      );
      expect(mocks.call).not.toHaveBeenCalledWith("setDiscussionMarkers", {
        markers: { c1: 3 },
        generationID: generation,
      });
      expect(mocks.call).not.toHaveBeenCalledWith("focusDiscussion", expect.anything());
      await act(async () => {
        if (finishRender === null) throw new Error("No pending render");
        finishRender(true);
        await Promise.resolve();
      });
      expect(mocks.call).toHaveBeenCalledWith("setDiscussionMarkers", {
        markers: { c1: 3 },
        generationID: generation,
      });
      expect(mocks.call).toHaveBeenCalledWith("focusDiscussion", {
        markerID: "c1",
        generationID: generation,
        reveal: true,
        reserveScrollSpace: true,
      });
      expect(discussions.onRevealed).toHaveBeenCalledWith(1);
      view.unmount();
      mocks.call.mockClear();
    },
  );
  it("keeps review focus during measured-height updates and hides controls for a new placement", async () => {
    let release: ((accepted: boolean) => void) | undefined;
    let pending = false;
    mocks.call.mockImplementation((name: string) =>
      name === "setInlineSlots" && pending
        ? new Promise<boolean>((resolve) => {
            release = resolve;
          })
        : Promise.resolve(name === "setInlineSlots" ? true : {}),
    );
    const slot = {
      id: "history",
      spanIndex: 2,
      markup: "",
      controlsHeight: 80,
      controls: h("button", null, "Review exact source"),
    };
    const props = {
      title: "Discussion",
      readingKind: "discussion" as const,
      content: {
        document: { specificationId: "spec", path: "discussion" },
        markup: '<article data-ps-source="2">Reply</article>',
      },
      hidden: false,
      zoom: 2,
      positions: new ReadingPositions(),
      reveal: null,
      onRevealed: vi.fn(),
      onOpenDocument: vi.fn(),
      onFindTarget: vi.fn(),
      suggestions: { slots: [slot], reveal: null, onRevealed: vi.fn() },
    };
    const view = mount(h(ContentSurface, props));
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    act(() => {
      mocks.events?.rendererMessage("inlineSlots", {
        generation: "1",
        slots: [{ id: "history-actions", x: 0, y: 50, width: 300, height: 80 }],
      });
    });
    const button = query(view.container, ".reader-suggestion-control-slot button");
    button.focus();
    pending = true;
    await act(async () => {
      view.rerender(
        h(ContentSurface, {
          ...props,
          suggestions: { ...props.suggestions, slots: [{ ...slot, controlsHeight: 120 }] },
        }),
      );
      await Promise.resolve();
    });
    expect(query(view.container, ".reader-suggestion-control-slot button")).toBe(button);
    expect(document.activeElement).toBe(button);
    expect(mocks.call).toHaveBeenLastCalledWith("setInlineSlots", {
      generationID: "1",
      slots: [
        { id: "history", spanIndex: 2, height: 0, markup: "" },
        { id: "history-actions", spanIndex: 2, height: 60 },
      ],
    });
    await act(async () => {
      release?.(true);
      await Promise.resolve();
    });
    expect(document.activeElement).toBe(button);
    await act(async () => {
      view.rerender(
        h(ContentSurface, {
          ...props,
          suggestions: { ...props.suggestions, slots: [{ ...slot, spanIndex: 3 }] },
        }),
      );
      await Promise.resolve();
    });
    expect(view.container.querySelector(".reader-suggestion-control-slot")).toBeNull();
    view.unmount();
  });
});

describe("discussion tether wiring", () => {
  const tetherCalls = () => mocks.call.mock.calls.filter(([name]) => name === "setDiscussionTether");

  it("asks the frame for nothing while the tether is off, and hands the open pin to it while it is drawn", async () => {
    mocks.call.mockReset();
    mocks.call.mockResolvedValue({});
    const props = {
      title: "Requirements",
      readingKind: "document" as const,
      content: { document: { specificationId: "spec", path: "requirements.md" }, markup: "<p>Text</p>" },
      hidden: false,
      zoom: 1,
      positions: new ReadingPositions(),
      reveal: null,
      onRevealed: vi.fn(),
      onOpenDocument: vi.fn(),
      onFindTarget: vi.fn(),
      discussions: {
        markers: { c1: 2, c2: 4 },
        focused: "c1",
        reveal: null,
        onRevealed: vi.fn(),
        onMarker: vi.fn(),
        pointerMode: null,
        onPointerModeRequest: vi.fn(),
        onTarget: null,
        overlay: h("div", { className: "comment-composer" }, "Message"),
      },
    };
    const pinned = {
      generation: "1",
      sequence: 1,
      markerID: "c1",
      markerIDs: ["c1"],
      geometry: null,
      inlineGeometry: null,
      pin: { x: 400, y: 1200, width: 20, height: 20, columnRight: 620 },
    };
    const view = mount(h(ContentSurface, props));
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    act(() => {
      mocks.events?.rendererMessage("focusedDiscussionPlacement", pinned);
    });
    // Off: the frame is never told about the tether, and a pin it reports is not taken.
    expect(tetherCalls()).toEqual([]);
    expect(discussionTether.ends.get().pin).toBeNull();
    expect(discussionTether.overlay.get()).toBeNull();

    act(() => {
      discussionTether.activate();
    });
    expect(tetherCalls()).toEqual([["setDiscussionTether", { enabled: true }]]);
    expect(discussionTether.overlay.get()).toEqual({
      element: query(view.container, ".comment-target-layer"),
      viewport: query(view.container, ".content-surface-scroller"),
    });
    act(() => {
      mocks.events?.rendererMessage("focusedDiscussionPlacement", { ...pinned, sequence: 2 });
    });
    expect(discussionTether.ends.get().pin).toMatchObject({
      discussionId: "c1",
      rect: { x: 400, y: 1200, width: 20, height: 20 },
      columnRight: 620,
    });
    // An older report, and one for a discussion no longer open, do not draw a stale ribbon.
    act(() => {
      mocks.events?.rendererMessage("focusedDiscussionPlacement", { ...pinned, sequence: 1, markerID: "c2" });
    });
    expect(discussionTether.ends.get().pin?.discussionId).toBe("c1");
    act(() => {
      view.rerender(h(ContentSurface, { ...props, discussions: { ...props.discussions, focused: "c2" } }));
    });
    act(() => {
      mocks.events?.rendererMessage("focusedDiscussionPlacement", { ...pinned, sequence: 3 });
    });
    expect(discussionTether.ends.get().pin).toBeNull();

    // Source view: the frame stops measuring and the pin is forgotten.
    act(() => {
      view.rerender(h(ContentSurface, { ...props, hidden: true }));
    });
    expect(tetherCalls().at(-1)).toEqual(["setDiscussionTether", { enabled: false }]);
    expect(discussionTether.ends.get().pin).toBeNull();
    expect(discussionTether.overlay.get()).toBeNull();
    act(() => {
      discussionTether.deactivate();
    });
    view.unmount();
  });
});

describe("copy requests from the frame", () => {
  it("writes a code block's text or a message's text to the clipboard and tells the frame how it went", async () => {
    mocks.call.mockReset();
    mocks.call.mockResolvedValue({});
    const writeText = vi.fn<(text: string) => Promise<void>>().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    const onCopyMessage = vi.fn((id: string) => Promise.resolve(`Text of ${id}`));
    const props = {
      title: "Discussion",
      readingKind: "discussion" as const,
      content: { document: { specificationId: "spec", path: "discussion" }, markup: "<p>Reply</p>" },
      hidden: false,
      zoom: 1,
      positions: new ReadingPositions(),
      reveal: null,
      onRevealed: vi.fn(),
      onOpenDocument: vi.fn(),
      onFindTarget: vi.fn(),
      onCopyMessage,
    };
    const view = mount(h(ContentSurface, props));
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    const settle = async () => {
      await act(async () => {
        await new Promise((resolve) => setTimeout(resolve, 0));
      });
    };

    act(() => {
      mocks.events?.rendererMessage("copyCode", { generation: "1", copyID: 1, text: "let x = 1;" });
    });
    await settle();
    expect(writeText).toHaveBeenLastCalledWith("let x = 1;");
    expect(mocks.call).toHaveBeenCalledWith("copyFinished", { copyID: 1, copied: true });

    act(() => {
      mocks.events?.rendererMessage("copyMessage", { generation: "1", copyID: 2, messageID: "m7" });
    });
    await settle();
    expect(onCopyMessage).toHaveBeenCalledWith("m7");
    expect(writeText).toHaveBeenLastCalledWith("Text of m7");
    expect(mocks.call).toHaveBeenCalledWith("copyFinished", { copyID: 2, copied: true });

    // A refused clipboard is reported on the surface, and the frame's button says it could not copy.
    writeText.mockRejectedValueOnce(Object.assign(new Error("denied"), { name: "NotAllowedError" }));
    act(() => {
      mocks.events?.rendererMessage("copyCode", { generation: "1", copyID: 3, text: "y" });
    });
    await settle();
    expect(mocks.call).toHaveBeenCalledWith("copyFinished", { copyID: 3, copied: false });
    expect(view.container.textContent).toContain("The clipboard could not accept this code.");
    view.unmount();
  });
});

describe("failed agent turn actions from the frame", () => {
  it("opens instructions only for the visible transcript's current generation", async () => {
    const onShowInstructions = vi.fn();
    const props = {
      title: "Discussion",
      readingKind: "discussion" as const,
      content: { document: { specificationId: "spec", path: "discussion" }, markup: "<p>Reply</p>" },
      hidden: false,
      zoom: 1,
      positions: new ReadingPositions(),
      reveal: null,
      onRevealed: vi.fn(),
      onOpenDocument: vi.fn(),
      onFindTarget: vi.fn(),
      onShowInstructions,
    };
    const view = mount(h(ContentSurface, props));
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    act(() => {
      mocks.events?.rendererMessage("showInstructions", { generation: "1", messageID: "m1" });
      mocks.events?.rendererMessage("showInstructions", { generation: "0", messageID: "m1" });
    });
    view.rerender(h(ContentSurface, { ...props, hidden: true }));
    act(() => {
      mocks.events?.rendererMessage("showInstructions", { generation: "1", messageID: "m1" });
    });
    expect(onShowInstructions).toHaveBeenCalledExactlyOnceWith("m1");
    view.unmount();
  });

  it("forwards an attachment the person opened only for the visible transcript's current generation", async () => {
    const onOpenAttachment = vi.fn();
    const digest = "a1".repeat(32);
    const props = {
      title: "Discussion",
      readingKind: "discussion" as const,
      content: { document: { specificationId: "spec", path: "discussion" }, markup: "<p>Reply</p>" },
      hidden: false,
      zoom: 1,
      positions: new ReadingPositions(),
      reveal: null,
      onRevealed: vi.fn(),
      onOpenDocument: vi.fn(),
      onFindTarget: vi.fn(),
      onOpenAttachment,
    };
    const view = mount(h(ContentSurface, props));
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    act(() => {
      mocks.events?.rendererMessage("openAttachment", { generation: "1", messageID: "m1", digest });
      mocks.events?.rendererMessage("openAttachment", { generation: "0", messageID: "m1", digest });
      mocks.events?.rendererMessage("openAttachment", { generation: "1", messageID: "m1", digest: 3 });
    });
    view.rerender(h(ContentSurface, { ...props, hidden: true }));
    act(() => {
      mocks.events?.rendererMessage("openAttachment", { generation: "1", messageID: "m1", digest });
    });
    expect(onOpenAttachment).toHaveBeenCalledExactlyOnceWith({ messageId: "m1", digest });
    view.unmount();
  });

  it("hands Retry, Open settings and Dismiss of the current generation to the owner", async () => {
    const onRunFailureAction = vi.fn();
    const view = mount(
      h(ContentSurface, {
        title: "Discussion",
        readingKind: "discussion" as const,
        content: { document: { specificationId: "spec", path: "discussion" }, markup: "<p>Reply</p>" },
        hidden: false,
        zoom: 1,
        positions: new ReadingPositions(),
        reveal: null,
        onRevealed: vi.fn(),
        onOpenDocument: vi.fn(),
        onFindTarget: vi.fn(),
        onRunFailureAction,
      }),
    );
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    act(() => {
      mocks.events?.rendererMessage("runFailureAction", { generation: "1", runID: "r1", action: "dismiss" });
      mocks.events?.rendererMessage("runFailureAction", { generation: "0", runID: "r1", action: "retry" });
      mocks.events?.rendererMessage("runFailureAction", { generation: "1", runID: "r1", action: "delete" });
    });
    expect(onRunFailureAction).toHaveBeenCalledExactlyOnceWith("r1", "dismiss");
    view.unmount();
  });
});

describe("links in the frame", () => {
  const surfaceProps = () => ({
    title: "Design",
    readingKind: "document" as const,
    content: { document: { specificationId: "spec", path: "design.md" }, markup: "<p>Text</p>" },
    hidden: false,
    zoom: 1,
    positions: new ReadingPositions(),
    reveal: null,
    onRevealed: vi.fn(),
    onOpenDocument: vi.fn(),
    onFindTarget: vi.fn(),
  });
  const menuButtons = (container: HTMLElement) =>
    Array.from(container.querySelectorAll<HTMLElement>('[role="menu"] button'));
  const menuEntries = (container: HTMLElement) => menuButtons(container).map((entry) => entry.textContent);
  const entry = (container: HTMLElement, label: string): HTMLElement => {
    const found = menuButtons(container).find((candidate) => candidate.textContent === label);
    if (found === undefined) throw new Error(`The menu has no ${label} entry`);
    return found;
  };

  it("opens a followed web link through the owner and keeps a surface without an owner inert", async () => {
    mocks.call.mockReset();
    mocks.call.mockResolvedValue({});
    const onOpenExternalLink = vi.fn();
    const view = mount(h(ContentSurface, { ...surfaceProps(), onOpenExternalLink }));
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    act(() => {
      mocks.events?.rendererMessage("openExternalLink", { generation: "1", url: "https://example.com/a" });
    });
    expect(onOpenExternalLink).toHaveBeenCalledWith("https://example.com/a");
    view.unmount();
    // Transcripts give no owner: the message reaches nothing and fails nothing.
    const bare = mount(h(ContentSurface, surfaceProps()));
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    act(() => {
      mocks.events?.rendererMessage("openExternalLink", { generation: "1", url: "https://example.com/a" });
    });
    expect(bare.container.textContent).not.toContain("example.com");
    bare.unmount();
  });

  it("shows the menu of a link only to an owner that opens links externally, and runs the chosen entry", async () => {
    mocks.call.mockReset();
    mocks.call.mockResolvedValue({});
    const onOpenLinkExternally = vi.fn();
    const onOpenDocument = vi.fn();
    const view = mount(h(ContentSurface, { ...surfaceProps(), onOpenDocument, onOpenLinkExternally }));
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    act(() => {
      mocks.events?.rendererMessage("linkMenu", {
        generation: "1",
        kind: "document",
        target: "requirements.md",
        fragment: "md-goals",
        line: null,
        x: 0.25,
        y: 0.5,
      });
    });
    expect(menuEntries(view.container)).toEqual(["Open", "Open in external app"]);
    click(entry(view.container, "Open in external app"));
    expect(onOpenLinkExternally).toHaveBeenCalledWith({
      kind: "document",
      path: "requirements.md",
      fragment: "md-goals",
    });
    expect(view.container.querySelector('[role="menu"]')).toBeNull();

    act(() => {
      mocks.events?.rendererMessage("linkMenu", {
        generation: "1",
        kind: "document",
        target: "requirements.md",
        fragment: null,
        line: null,
        x: 0.1,
        y: 0.1,
      });
    });
    click(entry(view.container, "Open"));
    expect(onOpenDocument).toHaveBeenCalledWith("requirements.md", null);
    view.unmount();

    const bare = mount(h(ContentSurface, surfaceProps()));
    await act(async () => {
      mocks.events?.ready();
      await Promise.resolve();
    });
    act(() => {
      mocks.events?.rendererMessage("linkMenu", {
        generation: "1",
        kind: "external",
        target: "https://example.com",
        fragment: null,
        line: null,
        x: 0.1,
        y: 0.1,
      });
    });
    expect(bare.container.querySelector('[role="menu"]')).toBeNull();
    bare.unmount();
  });
});
