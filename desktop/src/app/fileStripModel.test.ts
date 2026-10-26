import { describe, expect, it } from "vitest";

import type { DocumentEntry, DocumentKind } from "../generated/bindings";
import { adjacentDocument, quickDocuments, switcherSections } from "./fileStripModel";

function entry(relativePath: string, kind: DocumentKind = "Markdown"): DocumentEntry {
  return { relative_path: relativePath, title: relativePath, kind, size: 1, viewer: null };
}

/** A specification that follows the conventional layout, in the core's alphabetical order. */
const conventional = [
  entry("adrs/ADR-001-opening.md"),
  entry("adrs/ADR-002-closing.md"),
  entry("analysis.md"),
  entry("design.md"),
  entry("evidence/log.txt", "SourceText"),
  entry("gwt.yaml", "SourceText"),
  entry("requirements.md"),
  entry("tasks.md"),
];

/** A specification written to another format: none of the conventional documents. */
const other = [
  entry("api.md"),
  entry("data-model.md"),
  entry("diagrams/flow.puml", "SourceText"),
  entry("docs/overview.md"),
];

describe("quick documents", () => {
  it("offers the conventional documents that exist, in their fixed order", () => {
    expect(quickDocuments(conventional)).toEqual([
      { path: "requirements.md", label: "Requirements" },
      { path: "design.md", label: "Design" },
      { path: "tasks.md", label: "Tasks" },
    ]);
    expect(quickDocuments([entry("tasks.md"), entry("api.md"), entry("requirements.md")])).toEqual([
      { path: "requirements.md", label: "Requirements" },
      { path: "tasks.md", label: "Tasks" },
    ]);
  });

  it("leads with README when the specification has one", () => {
    expect(quickDocuments([entry("README.md"), ...conventional]).map((tab) => tab.label)).toEqual([
      "README",
      "Requirements",
      "Design",
      "Tasks",
    ]);
  });

  it("assumes nothing when they are absent, and ignores look-alikes", () => {
    expect(quickDocuments(other)).toEqual([]);
    expect(
      quickDocuments([entry("docs/design.md"), entry("Design.md"), entry("tasks.md", "SourceText")]),
    ).toEqual([]);
  });
});

describe("switcher sections", () => {
  it("lists the top level first with the conventional documents leading, then folders, then other files", () => {
    const sections = switcherSections(conventional);
    expect(sections.map((section) => [section.heading, section.documents.map((doc) => doc.label)])).toEqual([
      [null, ["requirements.md", "design.md", "tasks.md", "analysis.md"]],
      ["adrs/", ["ADR-001-opening.md", "ADR-002-closing.md"]],
      ["Other files", ["evidence/log.txt", "gwt.yaml"]],
    ]);
  });

  it("shows real file names and keeps the inventory order when nothing is conventional", () => {
    const sections = switcherSections(other);
    expect(sections.map((section) => [section.heading, section.documents.map((doc) => doc.label)])).toEqual([
      [null, ["api.md", "data-model.md"]],
      ["docs/", ["overview.md"]],
      ["Other files", ["diagrams/flow.puml"]],
    ]);
    expect(sections[1]?.documents[0]?.path).toBe("docs/overview.md");
  });

  it("filters by relative path ignoring case and drops empty sections", () => {
    expect(
      switcherSections(conventional, "ADR-002").map((section) => section.documents.map((doc) => doc.path)),
    ).toEqual([["adrs/ADR-002-closing.md"]]);
    expect(switcherSections(conventional, "  LOG ").map((section) => section.heading)).toEqual([
      "Other files",
    ]);
    expect(switcherSections(conventional, "nothing like this")).toEqual([]);
  });

  it("lists designs and canvases in their own group before other files, and has none for a specification without designs", () => {
    const withDesigns = [
      ...conventional,
      entry("designs/settings.html", "Design"),
      entry("app.canvas", "Canvas"),
    ];
    expect(switcherSections(withDesigns).map((section) => section.heading)).toEqual([
      null,
      "adrs/",
      "Designs",
      "Other files",
    ]);
    expect(switcherSections(withDesigns)[2]?.documents.map((doc) => doc.path)).toEqual([
      "designs/settings.html",
      "app.canvas",
    ]);
    expect(switcherSections(conventional).some((section) => section.heading === "Designs")).toBe(false);
  });

  it("has no sections for a specification without documents", () => {
    expect(switcherSections([])).toEqual([]);
  });
});

describe("moving between documents", () => {
  const entries = [entry("api.md"), entry("design.md"), entry("adrs/a.md"), entry("gwt.yaml", "SourceText")];

  it("steps through the switcher's order and wraps around", () => {
    // design.md leads: design, api, adrs/a, gwt.yaml.
    expect(adjacentDocument(entries, "design.md", "next")).toBe("api.md");
    expect(adjacentDocument(entries, "gwt.yaml", "next")).toBe("design.md");
    expect(adjacentDocument(entries, "design.md", "previous")).toBe("gwt.yaml");
  });

  it("starts at the first or last document when none is shown", () => {
    expect(adjacentDocument(entries, null, "next")).toBe("design.md");
    expect(adjacentDocument(entries, null, "previous")).toBe("gwt.yaml");
  });

  it("has nowhere to move with one document or none", () => {
    expect(adjacentDocument([entry("design.md")], "design.md", "next")).toBeNull();
    expect(adjacentDocument([], null, "next")).toBeNull();
  });
});
