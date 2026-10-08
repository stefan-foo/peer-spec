import { describe, expect, it } from "vitest";

import type { DocumentEntry, DocumentKind } from "../generated/bindings";
import {
  adjacentFile,
  fileStripModel,
  folderLabel,
  stemLabel,
  stripFiles,
  tabHolds,
  visibleTabCount,
} from "./fileStripModel";

function entry(relativePath: string, kind: DocumentKind = "Markdown"): DocumentEntry {
  return { relative_path: relativePath, title: relativePath, kind, size: 1 };
}

describe("labels", () => {
  it("names a file by its stem in sentence case, without .md", () => {
    expect(stemLabel("requirements.md")).toBe("Requirements");
    expect(stemLabel("open-questions.md")).toBe("Open questions");
    expect(stemLabel("mac_session.md")).toBe("Mac session");
  });

  it("keeps mixed case and short acronyms, and lowers a long shouted name", () => {
    expect(stemLabel("OpenAPI-notes.md")).toBe("OpenAPI notes");
    expect(stemLabel("ADR-001-opening.md")).toBe("ADR 001 opening");
    expect(stemLabel("README.md")).toBe("Readme");
  });

  it("spells the adrs folder as the project does and other folders in sentence case", () => {
    expect(folderLabel("adrs")).toBe("ADRs");
    expect(folderLabel("evidence")).toBe("Evidence");
    expect(folderLabel("design-notes")).toBe("Design notes");
  });
});

describe("grouping", () => {
  const inventory = [
    entry("adrs/ADR-001-opening.md"),
    entry("adrs/ADR-002-closing.md"),
    entry("analysis.md"),
    entry("design.md"),
    entry("evidence/log.txt", "SourceText"),
    entry("gwt.yaml", "SourceText"),
    entry("requirements.md"),
    entry("tasks.md"),
  ];

  it("keeps the core's order: files are tabs, a subfolder is one menu tab at its first file", () => {
    const model = fileStripModel(inventory);
    expect(model.tabs.map((tab) => (tab.kind === "file" ? tab.file.label : `${tab.label} ▾`))).toEqual([
      "ADRs ▾",
      "Analysis",
      "Design",
      "Requirements",
      "Tasks",
    ]);
    const adrs = model.tabs[0];
    expect(adrs?.kind === "folder" && adrs.files.map((file) => file.label)).toEqual([
      "ADR 001 opening",
      "ADR 002 closing",
    ]);
  });

  it("puts files that are not Markdown into More by name, even inside a folder", () => {
    const model = fileStripModel(inventory);
    expect(model.others.map((file) => file.label)).toEqual(["evidence/log.txt", "gwt.yaml"]);
  });

  it("gives every tab its full relative path as the tooltip", () => {
    const model = fileStripModel(inventory);
    const design = model.tabs.find((tab) => tab.kind === "file" && tab.file.path === "design.md");
    expect(design?.kind === "file" && design.file.detail).toBe("design.md");
    expect(model.tabs[0]?.kind === "folder" && model.tabs[0].detail).toBe("adrs/");
  });

  it("falls back to the path when two files would share a label", () => {
    const model = fileStripModel([entry("notes.md"), entry("notes.markdown")]);
    expect(stripFiles(model).map((file) => file.label)).toEqual(["notes.md", "notes.markdown"]);
  });

  it("holds the shown file in the tab or the folder that contains it", () => {
    const model = fileStripModel(inventory);
    expect(model.tabs.map((tab) => tabHolds(tab, "adrs/ADR-002-closing.md"))).toEqual([
      true,
      false,
      false,
      false,
      false,
    ]);
    expect(model.tabs.some((tab) => tabHolds(tab, null))).toBe(false);
  });
});

describe("moving between files", () => {
  const model = fileStripModel([
    entry("adrs/a.md"),
    entry("design.md"),
    entry("requirements.md"),
    entry("gwt.yaml", "SourceText"),
  ]);

  it("steps through the strip in the order it is drawn and wraps around", () => {
    expect(adjacentFile(model, "adrs/a.md", "next")).toBe("design.md");
    expect(adjacentFile(model, "requirements.md", "next")).toBe("gwt.yaml");
    expect(adjacentFile(model, "gwt.yaml", "next")).toBe("adrs/a.md");
    expect(adjacentFile(model, "adrs/a.md", "previous")).toBe("gwt.yaml");
    expect(adjacentFile(model, "design.md", "previous")).toBe("adrs/a.md");
  });

  it("starts at the first or last file when none is shown", () => {
    expect(adjacentFile(model, null, "next")).toBe("adrs/a.md");
    expect(adjacentFile(model, null, "previous")).toBe("gwt.yaml");
  });

  it("has nowhere to move with one file or none", () => {
    expect(adjacentFile(fileStripModel([entry("design.md")]), "design.md", "next")).toBeNull();
    expect(adjacentFile(fileStripModel([]), null, "next")).toBeNull();
  });
});

describe("overflow", () => {
  const measures = { tabWidths: [80, 50, 40, 60], moreWidth: 50, gap: 2, hasOthers: false };

  it("shows every tab when they fit", () => {
    expect(visibleTabCount({ ...measures, available: 240 })).toBe(4);
  });

  it("collapses trailing tabs into More, keeping room for More itself", () => {
    // 80 + 2 + 50 + 2 + 40 + 2 + 50 (More) = 226
    expect(visibleTabCount({ ...measures, available: 226 })).toBe(3);
    expect(visibleTabCount({ ...measures, available: 225 })).toBe(2);
    // 80 + 2 + 50 (More) = 132
    expect(visibleTabCount({ ...measures, available: 132 })).toBe(1);
    expect(visibleTabCount({ ...measures, available: 131 })).toBe(0);
  });

  it("reserves room for More when files that are not tabs need it, even if all tabs fit", () => {
    const withOthers = { ...measures, hasOthers: true };
    // all tabs 236 + 2 + More 50
    expect(visibleTabCount({ ...withOthers, available: 288 })).toBe(4);
    expect(visibleTabCount({ ...withOthers, available: 287 })).toBe(3);
  });

  it("never reports more tabs than exist, and none when nothing fits", () => {
    expect(visibleTabCount({ ...measures, available: 10_000 })).toBe(4);
    expect(visibleTabCount({ ...measures, available: 0 })).toBe(0);
    expect(visibleTabCount({ ...measures, tabWidths: [], hasOthers: true, available: 50 })).toBe(0);
  });
});
