import { describe, expect, it } from "vitest";

import type { PluginViewer, ReviewViewers } from "../../generated/bindings";
import { previewSides, previewViewer } from "./extensionPreviewModel";
import { reviewEntries } from "./reviewEntries";
import { wholeFile, wholeFilePresentation } from "./reviewFixtures";

const viewer: PluginViewer = {
  plugin_id: "event-demo",
  plugin_name: "Event demo",
  entry: "viewer.html",
  requests: true,
  edits: false,
  request_snapshots: false,
  reveal_artifacts: false,
};
const viewers: ReviewViewers = {
  specification_id: "s1",
  files: [
    { relative_path: "models/order.demo.yaml", kind: "Modified", viewer },
    { relative_path: "models/new.demo.yaml", kind: "Added", viewer },
  ],
};

describe("extension previews on the review page", () => {
  it("offers a preview for exactly the files the core lists", () => {
    expect(previewViewer(viewers, "models/order.demo.yaml")).toBe(viewer);
    expect(previewViewer(viewers, "models/new.demo.yaml")).toBe(viewer);
    expect(previewViewer(viewers, "README.md")).toBeNull();
    // Before the core answered, or after it failed, only the text views exist.
    expect(previewViewer(null, "models/order.demo.yaml")).toBeNull();
  });

  it("gives an added file its after side only and a deleted file its before side only", () => {
    const added = wholeFile("Added", "models/new.demo.yaml", { text: "format: after\n" });
    expect(previewSides(added)).toEqual([
      {
        side: "after",
        label: "After",
        document: { path: "models/new.demo.yaml", source: "format: after\n", revision: "r2" },
      },
    ]);
    const deleted = wholeFile("Deleted", "models/old.demo.yaml", { text: "format: before\n" });
    expect(previewSides(deleted).map((side) => side.side)).toEqual(["before"]);
  });

  it("gives a modified file both sides, before first, with each side's own revision", () => {
    const modified = {
      ...wholeFile("Added", "models/order.demo.yaml"),
      kind: "Modified" as const,
      before_source: "format: before\n",
      before_revision: "rb",
      after_source: "format: after\n",
      after_revision: "ra",
    };
    expect(
      previewSides(modified).map((side) => [side.side, side.document.source, side.document.revision]),
    ).toEqual([
      ["before", "format: before\n", "rb"],
      ["after", "format: after\n", "ra"],
    ]);
  });

  it("shows a renamed file by its new name, after side only", () => {
    const renamed = wholeFile("Added", "models/b.demo.yaml", { renamedFrom: "models/a.demo.yaml" });
    const [entry] = reviewEntries(wholeFilePresentation([renamed]).detail);
    expect(entry?.kind).toBe("Renamed");
    expect(previewSides(renamed).map((side) => side.side)).toEqual(["after"]);
  });

  it("draws no side whose text or revision the core did not send", () => {
    const incomplete = { ...wholeFile("Added", "models/new.demo.yaml"), after_revision: null };
    expect(previewSides(incomplete)).toEqual([]);
  });
});
