import { describe, expect, it } from "vitest";

import {
  contentWithDiscussionsMinimum,
  sidebarFitsBesideDiscussions,
  sidebarMaximumBesideDiscussions,
} from "./discussionsRoom";

describe("room for the sidebar beside the Discussions pane", () => {
  it("fits the reader and the pane in the window minimum without a sidebar", () => {
    expect(contentWithDiscussionsMinimum).toBeLessThanOrEqual(900);
  });

  it("asks the sidebar to give way when its minimum leaves no room", () => {
    expect(sidebarFitsBesideDiscussions(900)).toBe(false);
    expect(sidebarFitsBesideDiscussions(1200)).toBe(true);
  });

  it("limits the sidebar so the pane keeps its minimum", () => {
    expect(sidebarMaximumBesideDiscussions(1200)).toBe(1200 - 1 - contentWithDiscussionsMinimum);
    expect(sidebarMaximumBesideDiscussions(2000)).toBe(440);
  });
});
