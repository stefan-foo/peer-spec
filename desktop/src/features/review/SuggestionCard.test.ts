// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { EntityCache } from "../../app/entityCache";
import { click, mount, query } from "../../components/mountForTest";
import { passageId } from "./inlineReviewModel";
import { ReviewNavigationProvider, useReviewNavigation } from "./ReviewNavigation";
import { reviewPresentation, reviewRow } from "./reviewFixtures";
import { ReviewStore } from "./reviewStore";
import { SuggestionCard } from "./SuggestionCard";

describe("suggestion publication record", () => {
  it("opens the document even without a mounted reader and retains exact-source review", () => {
    const presentation = reviewPresentation();
    const review = new ReviewStore(new EntityCache()).of("c1");
    const view = { ...review.getSnapshot(), presentations: new Map([["p1", presentation]]) };
    const want = vi.spyOn(review, "want").mockImplementation(() => undefined);
    const openDocument = vi.fn();
    const onFullReview = vi.fn();
    let revealId: string | null = null;
    function Record() {
      revealId = useReviewNavigation()?.reveal?.passageId ?? null;
      return h(SuggestionCard, {
        row: reviewRow(presentation),
        view,
        review,
        resolution: null,
        onFullReview,
      });
    }
    const mounted = mount(
      h(ReviewNavigationProvider, { openDocument, openDiscussion: vi.fn(), children: h(Record) }),
    );
    expect(mounted.container.textContent).toContain("Suggested 1 change in 1 file");
    click(query(mounted.container, ".proposal-record button:first-of-type"));
    expect(openDocument).toHaveBeenCalledWith("spec", "requirements.md");
    expect(revealId).toBe(passageId("p1", "requirements.md", "block-2"));
    click(query(mounted.container, ".proposal-record button:last-child"));
    expect(onFullReview).toHaveBeenCalledWith("p1");
    mounted.rerender(h(ReviewNavigationProvider, { openDiscussion: vi.fn(), children: h(Record) }));
    expect(mounted.container.textContent).not.toContain("Show in document");
    expect(query(mounted.container, "section").textContent).toContain("Review exact source");
    mounted.unmount();
    want.mockRestore();
  });
});
