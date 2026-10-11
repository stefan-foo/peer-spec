// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import { ContentSurface } from "./ContentSurface";
import { ReadingPositions } from "./readerState";

const mocks = vi.hoisted(() => ({
  call: vi.fn(),
  events: null as { ready: () => void; rendererMessage: (name: string, payload: unknown) => void } | null,
}));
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
    const props = {
      title: "Requirements",
      content: { document: { specificationId: "spec", path: "requirements.md" }, markup: "<p>Text</p>" },
      hidden: false,
      zoom: 1.5,
      positions: new ReadingPositions(),
      reveal: null,
      onRevealed: vi.fn(),
      onOpenDocument: vi.fn(),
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
        card: null,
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
      expect.objectContaining({ appearance: "light", fontSize: 18, measure: "wide", lineSpacing: "compact" }),
    );
    act(() => {
      mocks.events?.rendererMessage("scrollOverview", {
        generation: "1",
        height: 1000,
        markers: { c1: { start: 0.2, end: 0.5 } },
      });
      mocks.events?.rendererMessage("inlineSlots", {
        generation: "1",
        slots: [{ id: "p1", x: 0, y: 600, width: 300, height: 80 }],
      });
    });
    expect(query(view.container, "nav").getAttribute("aria-label")).toContain(
      "1 block discussions, 1 suggested changes",
    );
    click(query(view.container, ".reader-overview-discussion"));
    click(query(view.container, ".reader-overview-suggestion"));
    expect(onDiscussion).toHaveBeenCalledWith("c1");
    expect(onSuggestion).toHaveBeenCalledOnce();
    await act(async () => {
      view.rerender(h(ContentSurface, { ...props, content: { ...props.content, markup: "new" } }));
      await Promise.resolve();
      mocks.events?.rendererMessage("scrollOverview", {
        generation: "1",
        height: 1000,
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
