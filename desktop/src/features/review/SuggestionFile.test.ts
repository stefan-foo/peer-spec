// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it } from "vitest";

import { mount } from "../../components/mountForTest";
import { reviewEntries } from "./reviewEntries";
import { wholeFile, wholeFilePresentation } from "./reviewFixtures";
import type { DiscussionReview } from "./reviewStore";
import { SuggestionFile } from "./SuggestionFile";

function shown(files: Parameters<typeof wholeFilePresentation>[0]) {
  const presentation = wholeFilePresentation(files);
  const [entry] = reviewEntries(presentation.detail);
  if (entry === undefined) throw new Error("Missing entry");
  return mount(
    h(SuggestionFile, {
      entry,
      presentation,
      review: {} as DiscussionReview,
      showsDecisions: false,
      acceptUnavailable: null,
      busy: false,
    }),
  );
}

describe("a suggested file in the review", () => {
  it("shows a rename's unchanged content instead of an empty pane", () => {
    const view = shown([
      wholeFile("Deleted", "notes.md", { blockId: "rename", text: "# Notes\n" }),
      wholeFile("Added", "guide.md", { blockId: "rename", renamedFrom: "notes.md", text: "# Notes\n" }),
    ]);
    expect(view.container.textContent).toContain("Renamed from notes.md");
    expect(view.container.textContent).toContain("Content unchanged");
    const text = view.container.querySelector("pre");
    expect(text?.textContent).toBe("# Notes\n");
    expect(text?.getAttribute("aria-label")).toBe("Unchanged text of guide.md");
    view.unmount();
  });

  it("shows the whole text of an added file and no unchanged note", () => {
    const view = shown([wholeFile("Added", "guide.md", { text: "# Guide\n" })]);
    expect(view.container.querySelector("pre")?.textContent).toBe("# Guide\n");
    expect(view.container.textContent).not.toContain("Content unchanged");
    view.unmount();
  });
});
