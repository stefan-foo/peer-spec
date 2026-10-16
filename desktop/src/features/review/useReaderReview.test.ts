// @vitest-environment happy-dom
import { act, createElement as h, useSyncExternalStore } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { EntityCache } from "../../app/entityCache";
import { click, mount, query } from "../../components/mountForTest";
import { CommandError } from "../../ipc/host";
import {
  noRevert,
  reviewDocuments,
  reviewPresentation,
  reviewRow,
  wholeFile,
  wholeFilePresentation,
} from "./reviewFixtures";
import { ReviewStore } from "./reviewStore";
import { SpecificationReview } from "./specificationReview";
import { useReaderReview } from "./useReaderReview";

const mocks = vi.hoisted(() => ({ state: vi.fn(), controls: vi.fn(), navigation: vi.fn() }));
vi.mock("./useSpecificationReview", () => ({ useSpecificationReview: () => mocks.state() as unknown }));
vi.mock("../reader/ReaderControls", () => ({ useReaderControls: () => mocks.controls() as unknown }));
// A review is open in this specification: only then does the reader mark pending changes (SPEC-020 D8).
vi.mock("./ReviewNavigation", () => ({ useReviewNavigation: () => mocks.navigation() as unknown }));

/** The review navigation of the window; `reviewing` names the specification whose review is open. */
function navigation(reviewing: string | null) {
  return {
    canOpenDocument: true,
    reveal: null,
    reviewing,
    show: vi.fn(),
    revealed: vi.fn(),
    endReview: vi.fn(),
    discussion: null,
    inDiscussion: vi.fn(),
  };
}

describe("reader decision failure", () => {
  it("retains slots, displays the refusal and never navigates or advances after stale evidence", async () => {
    const cache = new EntityCache();
    const presentation = reviewPresentation("p1", "c1", [{ path: "requirements.md", spans: [2, 4] }]);
    const decide = vi.fn(() =>
      Promise.reject(
        new CommandError({
          kind: "workbench",
          failure: { code: "conflict", message: "Stale evidence", store_refusal: null },
        }),
      ),
    );
    const reviews = new ReviewStore(cache, {
      list: () => Promise.resolve([reviewRow(presentation)]),
      latest: () => Promise.resolve(null),
      presentation: () => Promise.resolve(presentation),
      ...noRevert,
      decide,
    });
    const collector = new SpecificationReview("spec", cache, reviews, {
      outstanding: () =>
        Promise.resolve({ proposals: [presentation.detail.summary], affected_paths: ["requirements.md"] }),
      documents: () => Promise.resolve(reviewDocuments),
    });
    mocks.state.mockImplementation(() => ({
      ...useSyncExternalStore(collector.subscribe, collector.getSnapshot),
      review: collector,
    }));
    mocks.controls.mockReturnValue({ mode: "read", canSwitchMode: true, setMode: vi.fn() });
    mocks.navigation.mockReturnValue(navigation("spec"));
    const openDocument = vi.fn();
    function Reader() {
      const review = useReaderReview("spec", "requirements.md", "r1", "Requirements", openDocument);
      return h(
        "section",
        null,
        review.toolbar,
        ...review.suggestions.slots.map((slot) => h("div", { key: slot.id }, slot.controls)),
      );
    }
    let release: () => void = () => undefined;
    const mounted = mount(h(Reader));
    await act(async () => {
      release = collector.attach();
      await collector.refresh();
    });
    await act(async () => {
      click(query(mounted.container, '[aria-label="Accept change in Requirements, block 3"]'));
      await Promise.resolve();
    });
    expect(decide).toHaveBeenCalledTimes(1);
    expect(openDocument).not.toHaveBeenCalled();
    expect(mounted.container.querySelectorAll(".reader-suggestion-actions")).toHaveLength(2);
    expect(mounted.container.textContent).toContain("Stale evidence");
    expect(mounted.container.textContent).toContain("Decision not confirmed");
    expect(
      query(mounted.container, '[aria-label="Accept change in Requirements, block 5"]').hasAttribute(
        "disabled",
      ),
    ).toBe(false);
    release();
    mounted.unmount();
  });
});

describe("held review key decisions", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  async function mountReader(
    decide: ReturnType<typeof vi.fn>,
    presentation = reviewPresentation("p1", "c1", [{ path: "requirements.md", spans: [2, 4] }]),
  ) {
    const cache = new EntityCache();
    const reviews = new ReviewStore(cache, {
      list: () => Promise.resolve([reviewRow(presentation)]),
      latest: () => Promise.resolve(null),
      presentation: () => Promise.resolve(presentation),
      ...noRevert,
      decide: decide as never,
    });
    const collector = new SpecificationReview("spec", cache, reviews, {
      outstanding: () =>
        Promise.resolve({ proposals: [presentation.detail.summary], affected_paths: ["requirements.md"] }),
      documents: () => Promise.resolve(reviewDocuments),
    });
    mocks.state.mockImplementation(() => ({
      ...useSyncExternalStore(collector.subscribe, collector.getSnapshot),
      review: collector,
    }));
    mocks.controls.mockReturnValue({ mode: "read", canSwitchMode: true, setMode: vi.fn() });
    mocks.navigation.mockReturnValue(navigation("spec"));
    let current: ReturnType<typeof useReaderReview> | null = null;
    function Reader() {
      current = useReaderReview("spec", "requirements.md", "r1", "Requirements", vi.fn());
      return h("section", null, current.toolbar);
    }
    const mounted = mount(h(Reader));
    await act(async () => {
      collector.attach();
      await collector.refresh();
    });
    return { mounted, review: () => current as unknown as ReturnType<typeof useReaderReview> };
  }

  it("sends nothing until the undo window ends and never when undone", async () => {
    vi.useFakeTimers();
    const decide = vi.fn(() => Promise.reject(new Error("not reached")));
    const { mounted, review } = await mountReader(decide);
    // No change is focused yet: A does nothing.
    act(() => {
      review().decideFocused("accept");
    });
    expect(review().undoable).toBe(false);
    act(() => {
      review().step(1);
    });
    act(() => {
      review().decideFocused("accept");
    });
    expect(review().undoable).toBe(true);
    expect(mounted.container.textContent).toContain("Accepting change in requirements.md");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(4_900);
    });
    expect(decide).not.toHaveBeenCalled();
    act(() => {
      review().undo();
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10_000);
    });
    expect(decide).not.toHaveBeenCalled();
    expect(mounted.container.textContent).toContain("Decision undone");
    mounted.unmount();
  });

  it("steps over a whole-file block and holds its acceptance as that block", async () => {
    vi.useFakeTimers();
    const decide = vi.fn(() => Promise.reject(new Error("refused")));
    const { mounted, review } = await mountReader(
      decide,
      wholeFilePresentation([
        wholeFile("Deleted", "notes.md", { blockId: "rename" }),
        wholeFile("Added", "guide.md", { blockId: "rename", renamedFrom: "notes.md" }),
      ]),
    );
    // One rename is one block: it is the only step, and its kind and names are on the bar.
    act(() => {
      review().step(1);
    });
    expect(mounted.container.textContent).toContain("Change 1 of 1");
    expect(mounted.container.textContent).toContain("Renamed from notes.md");
    act(() => {
      review().decideFocused("accept");
    });
    expect(mounted.container.textContent).toContain("Accepting change in guide.md");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5_000);
    });
    expect(decide).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ kind: "acceptBlock", relativePath: "guide.md", blockId: "rename" }),
    );
    mounted.unmount();
  });

  it("sends the held decision once the window ends", async () => {
    vi.useFakeTimers();
    const decide = vi.fn(() => Promise.reject(new Error("refused")));
    const { mounted, review } = await mountReader(decide);
    act(() => {
      review().step(1);
    });
    act(() => {
      review().decideFocused("reject");
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5_000);
    });
    expect(decide).toHaveBeenCalledTimes(1);
    expect(review().undoable).toBe(false);
    mounted.unmount();
  });
});

describe("pending changes outside a review", () => {
  it("leave the document, its toolbar and its review keys untouched until a review is opened", async () => {
    const presentation = reviewPresentation("p1", "c1", [{ path: "requirements.md", spans: [2, 4] }]);
    const cache = new EntityCache();
    const reviews = new ReviewStore(cache, {
      list: () => Promise.resolve([reviewRow(presentation)]),
      latest: () => Promise.resolve(null),
      presentation: () => Promise.resolve(presentation),
      ...noRevert,
      decide: () => Promise.reject(new Error("not reached")),
    });
    const collector = new SpecificationReview("spec", cache, reviews, {
      outstanding: () =>
        Promise.resolve({ proposals: [presentation.detail.summary], affected_paths: ["requirements.md"] }),
      documents: () => Promise.resolve(reviewDocuments),
    });
    mocks.state.mockImplementation(() => ({
      ...useSyncExternalStore(collector.subscribe, collector.getSnapshot),
      review: collector,
    }));
    mocks.controls.mockReturnValue({ mode: "read", canSwitchMode: true, setMode: vi.fn() });
    const closed = navigation(null);
    mocks.navigation.mockReturnValue(closed);
    let current: ReturnType<typeof useReaderReview> | null = null;
    function Reader() {
      current = useReaderReview("spec", "requirements.md", "r1", "Requirements", vi.fn());
      return h("section", null, current.toolbar);
    }
    const mounted = mount(h(Reader));
    await act(async () => {
      collector.attach();
      await collector.refresh();
    });
    const shown = () => current as unknown as ReturnType<typeof useReaderReview>;
    expect(shown().suggestions.slots).toEqual([]);
    expect(mounted.container.querySelector(".reader-review-bar")).toBeNull();
    act(() => {
      shown().step(1);
    });
    expect(shown().decideFocused("accept")).toBe(false);
    expect(closed.show).not.toHaveBeenCalled();

    mocks.navigation.mockReturnValue(navigation("spec"));
    mounted.rerender(h(Reader));
    expect(shown().suggestions.slots).toHaveLength(2);
    expect(mounted.container.querySelector(".reader-review-bar")).not.toBeNull();
    mounted.unmount();
  });
});
