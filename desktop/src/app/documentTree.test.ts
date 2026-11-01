import { describe, expect, it } from "vitest";

import type { DocumentEntry, DocumentKind } from "../generated/bindings";
import {
  type DocumentTreeNode,
  documentTree,
  documentVariants,
  recentDocuments,
  searchDocuments,
  treeFilePaths,
  visibleTreeRows,
} from "./documentTree";
import { treeKeyAction } from "./DocumentTreeRows";

function entry(relativePath: string, kind: DocumentKind = "Markdown"): DocumentEntry {
  return { relative_path: relativePath, title: relativePath, kind, size: 1, viewer: null };
}

/** A website specification with agent proposals, in the core's alphabetical order. */
const website = [
  entry("design.md"),
  entry("designs/contact.html", "Design"),
  entry("designs/home.html", "Design"),
  entry("gwt.yaml", "SourceText"),
  entry("proposals/index.html", "Design"),
  entry("proposals/p1-ispitni-list/index.html", "Design"),
  entry("proposals/p1-ispitni-list/usluga-remont.html", "Design"),
  entry("proposals/p2-jednopolna-sema/index.html", "Design"),
  entry("proposals/p2-jednopolna-sema/usluga-remont.html", "Design"),
  entry("proposals/p3-pogon/index.html", "Design"),
  entry("proposals/shared/quote-form.html", "Design"),
  entry("requirements.md"),
  entry("website.canvas", "Canvas"),
];

function names(nodes: readonly DocumentTreeNode[]): unknown[] {
  return nodes.map((node) =>
    node.kind === "file" ? node.name : [node.name, node.fileCount, names(node.children)],
  );
}

describe("document tree", () => {
  it("lists Markdown first (conventional documents leading), then folders, then other files at every level", () => {
    expect(names(documentTree(website))).toEqual([
      "requirements.md",
      "design.md",
      ["designs", 2, ["contact.html", "home.html"]],
      [
        "proposals",
        7,
        [
          ["p1-ispitni-list", 2, ["index.html", "usluga-remont.html"]],
          ["p2-jednopolna-sema", 2, ["index.html", "usluga-remont.html"]],
          ["p3-pogon", 1, ["index.html"]],
          ["shared", 1, ["quote-form.html"]],
          "index.html",
        ],
      ],
      "gwt.yaml",
      "website.canvas",
    ]);
  });

  it("shows the rows of open folders only, with their level and the folder holding them", () => {
    const rows = visibleTreeRows(documentTree(website), (folder) => folder === "proposals");
    expect(rows.map((row) => [row.key, row.level, row.parent, row.open])).toEqual([
      ["requirements.md", 1, null, false],
      ["design.md", 1, null, false],
      ["designs", 1, null, false],
      ["proposals", 1, null, true],
      ["proposals/p1-ispitni-list", 2, "proposals", false],
      ["proposals/p2-jednopolna-sema", 2, "proposals", false],
      ["proposals/p3-pogon", 2, "proposals", false],
      ["proposals/shared", 2, "proposals", false],
      ["proposals/index.html", 2, "proposals", false],
      ["gwt.yaml", 1, null, false],
      ["website.canvas", 1, null, false],
    ]);
    expect(treeFilePaths(documentTree(website))[0]).toBe("requirements.md");
  });

  it("ranks matches of the file name above matches of the folder, every word required", () => {
    expect(searchDocuments(website, "p2 rem").map((row) => row.key)).toEqual([
      "proposals/p2-jednopolna-sema/usluga-remont.html",
    ]);
    expect(searchDocuments(website, "index").map((row) => row.key)[0]).toBe("proposals/index.html");
    expect(searchDocuments(website, "designs/home").map((row) => row.key)).toEqual(["designs/home.html"]);
    expect(searchDocuments(website, "   ")).toEqual([]);
    expect(searchDocuments(website, "nothing like this")).toEqual([]);
  });
});

describe("document variants", () => {
  it("offers the same file in each sibling folder, labelled by the first word that tells them apart", () => {
    expect(documentVariants(website, "proposals/p2-jednopolna-sema/usluga-remont.html")).toEqual([
      { path: "proposals/p1-ispitni-list/usluga-remont.html", folder: "p1-ispitni-list", label: "p1" },
      { path: "proposals/p2-jednopolna-sema/usluga-remont.html", folder: "p2-jednopolna-sema", label: "p2" },
    ]);
    expect(
      documentVariants(website, "proposals/p1-ispitni-list/index.html")?.map((variant) => variant.label),
    ).toEqual(["p1", "p2", "p3"]);
  });

  it("uses whole folder names when their first words repeat, and offers none without siblings", () => {
    const repeated = [entry("drafts/a-one/x.md"), entry("drafts/a-two/x.md")];
    expect(documentVariants(repeated, "drafts/a-one/x.md")?.map((variant) => variant.label)).toEqual([
      "a-one",
      "a-two",
    ]);
    expect(documentVariants(website, "proposals/shared/quote-form.html")).toBeNull();
    expect(documentVariants(website, "design.md")).toBeNull();
    expect(documentVariants(website, null)).toBeNull();
  });
});

describe("recent documents", () => {
  it("lists recently read documents that still exist, without the shown one, at most three", () => {
    const read = [
      "design.md",
      "gone.md",
      "gwt.yaml",
      "website.canvas",
      "requirements.md",
      "designs/home.html",
    ];
    expect(recentDocuments(read, website, "design.md").map((row) => [row.key, row.node.name])).toEqual([
      ["recent:gwt.yaml", "gwt.yaml"],
      ["recent:website.canvas", "website.canvas"],
      ["recent:requirements.md", "requirements.md"],
    ]);
  });
});

describe("tree keys", () => {
  const rows = visibleTreeRows(documentTree(website), (folder) => folder === "proposals");

  it("moves, opens and closes folders and opens files", () => {
    expect(treeKeyAction("ArrowDown", rows, "design.md")).toEqual({ kind: "move", key: "designs" });
    expect(treeKeyAction("ArrowRight", rows, "designs")).toEqual({
      kind: "toggle",
      folder: "designs",
      open: true,
    });
    expect(treeKeyAction("ArrowRight", rows, "proposals")).toEqual({
      kind: "move",
      key: "proposals/p1-ispitni-list",
    });
    expect(treeKeyAction("ArrowLeft", rows, "proposals/index.html")).toEqual({
      kind: "move",
      key: "proposals",
    });
    expect(treeKeyAction("ArrowLeft", rows, "proposals")).toEqual({
      kind: "toggle",
      folder: "proposals",
      open: false,
    });
    expect(treeKeyAction("Enter", rows, "gwt.yaml")).toEqual({ kind: "open", path: "gwt.yaml" });
    expect(treeKeyAction("End", rows, "design.md")).toEqual({ kind: "move", key: "website.canvas" });
    // In a search field Home and End move the caret.
    expect(treeKeyAction("End", rows, "design.md", false)).toBeNull();
    expect(treeKeyAction("ArrowDown", rows, null)).toEqual({ kind: "move", key: "requirements.md" });
  });
});
