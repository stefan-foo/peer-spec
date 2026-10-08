// @vitest-environment happy-dom
import { act, createElement as h, useSyncExternalStore } from "react";
import { describe, expect, it, vi } from "vitest";

import { EntityCache } from "../../app/entityCache";
import { click, mount, query } from "../../components/mountForTest";
import { CommandError } from "../../ipc/host";
import { reviewDocuments, reviewPresentation, reviewRow } from "./reviewFixtures";
import { ReviewStore } from "./reviewStore";
import { SpecificationReview } from "./specificationReview";
import { useReaderReview } from "./useReaderReview";

const mocks = vi.hoisted(() => ({ state: vi.fn(), controls: vi.fn() }));
vi.mock("./useSpecificationReview", () => ({ useSpecificationReview: () => mocks.state() as unknown }));
vi.mock("../reader/ReaderControls", () => ({ useReaderControls: () => mocks.controls() as unknown }));
vi.mock("./ReviewNavigation", () => ({ useReviewNavigation: () => null }));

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
