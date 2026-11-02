import { describe, expect, it } from "vitest";

import type {
  CatalogPresentation,
  DocumentEntry,
  ProjectRow,
  SpecificationRow,
} from "../../generated/bindings";
import { type CatalogSelection, catalogTree, documentToOpen, visibleRows } from "./treeModel";

function specification(id: string, projectId: string | null): SpecificationRow {
  return {
    id,
    project_id: projectId,
    title: id,
    path: `/p/${id}`,
    relative_path: `.specs/${id}`,
    available: true,
    modified_at: null,
    last_activity_at: null,
  };
}

function project(id: string, count: number, warnings: string[] = []): ProjectRow {
  return {
    id,
    label: id,
    path: `/p/${id}`,
    roots: [".specs"],
    specifications: Array.from({ length: count }, (_, index) => specification(`${id}-s${String(index)}`, id)),
    warnings,
    catalog_generation: 1,
    trust: "Trusted",
    design_system: null,
  };
}

function presentation(projects: ProjectRow[], standalone: SpecificationRow[] = []): CatalogPresentation {
  return { catalog_generation: 1, projects, standalone_specs: standalone, archived: [] };
}

const compact = { searching: false, expandedLists: new Set<string>(), selection: null };

describe("catalogTree", () => {
  it("keeps the core's order and shows five specifications with Show more", () => {
    const [node] = catalogTree(presentation([project("a", 7)]), compact);
    expect(node?.children.map((child) => child.id)).toEqual([
      "specification:a-s0",
      "specification:a-s1",
      "specification:a-s2",
      "specification:a-s3",
      "specification:a-s4",
      "show-more:a",
    ]);
  });

  it("keeps a selected specification beyond the first five visible", () => {
    const [node] = catalogTree(presentation([project("a", 7)]), {
      ...compact,
      selection: { kind: "specification", id: "a-s6" },
    });
    expect(node?.children.map((child) => child.id)).toContain("specification:a-s6");
  });

  it("shows every specification with Show less once expanded, and all without either while searching", () => {
    const expanded = catalogTree(presentation([project("a", 7)]), {
      ...compact,
      expandedLists: new Set(["a"]),
    });
    expect(expanded[0]?.children).toHaveLength(8);
    expect(expanded[0]?.children.at(-1)?.id).toBe("show-less:a");

    const searching = catalogTree(presentation([project("a", 7)]), { ...compact, searching: true });
    expect(searching[0]?.children).toHaveLength(7);
  });

  it("lists project warnings and opened specifications", () => {
    const nodes = catalogTree(
      presentation([project("a", 1, ["Folder missing"])], [specification("x", null)]),
      compact,
    );
    expect(nodes[0]?.children.map((child) => child.row.kind)).toEqual(["specification", "notice"]);
    expect(nodes[1]?.row).toEqual({ kind: "section", title: "Opened specifications" });
    expect(nodes[1]?.children.map((child) => child.id)).toEqual(["specification:x"]);
  });
});

describe("specification rows", () => {
  it("adds no rows when a specification or one of its documents is selected", () => {
    const rows = (selection: CatalogSelection): number =>
      visibleRows(catalogTree(presentation([project("a", 2)]), { ...compact, selection }), () => true).length;
    const unselected = rows({ kind: "project", id: "a" });
    expect(rows({ kind: "specification", id: "a-s0" })).toBe(unselected);
    expect(rows({ kind: "document", specificationId: "a-s0", path: "design.md" })).toBe(unselected);
  });

  it("hold their folders and files in the Files view, or a notice while they are not listed", () => {
    const entry = (relativePath: string): DocumentEntry => ({
      relative_path: relativePath,
      title: relativePath,
      kind: "Markdown",
      size: 1,
      viewer: null,
    });
    const [node] = catalogTree(presentation([project("a", 3)]), {
      ...compact,
      specificationFiles: (id) =>
        id === "a-s0"
          ? { kind: "loaded", entries: [entry("notes/one.md"), entry("requirements.md")], warnings: [] }
          : id === "a-s1"
            ? { kind: "failed", message: "denied" }
            : undefined,
    });
    const rows = (index: number) =>
      visibleRows(node?.children[index]?.children ?? [], () => true).map((row) => [row.node.id, row.level]);
    expect(rows(0)).toEqual([
      ["file:a-s0:requirements.md", 1],
      ["folder:a-s0:notes", 1],
      ["file:a-s0:notes/one.md", 2],
    ]);
    expect(node?.children[1]?.children.map((child) => child.row)).toEqual([
      { kind: "notice", message: "Files could not be listed: denied" },
    ]);
    expect(node?.children[2]?.children.map((child) => child.row)).toEqual([
      { kind: "notice", message: "Loading files…" },
    ]);
  });
});

describe("visibleRows", () => {
  it("skips the children of rows that are not expanded", () => {
    const nodes = catalogTree(presentation([project("a", 2), project("b", 1)]), compact);
    const rows = visibleRows(nodes, (node) => node.id !== "project:a");
    expect(rows.map((row) => [row.node.id, row.level])).toEqual([
      ["project:a", 1],
      ["project:b", 1],
      ["specification:b-s0", 2],
    ]);
  });
});

describe("documentToOpen", () => {
  const entry = (relative_path: string): DocumentEntry => ({
    relative_path,
    title: relative_path,
    kind: "Markdown",
    size: 1,
    viewer: null,
  });
  const loaded = (specificationId: string, ...paths: string[]) => ({
    specificationId,
    documents: { kind: "loaded" as const, entries: paths.map(entry), warnings: [] },
  });

  it("opens the design of a specification not shown before, else its requirements", () => {
    expect(
      documentToOpen(loaded("s1", ".config.yaml", "requirements.md", "design.md"), "s1", undefined),
    ).toBe("design.md");
    expect(documentToOpen(loaded("s1", ".config.yaml", "requirements.md"), "s1", undefined)).toBe(
      "requirements.md",
    );
  });

  it("opens the first Markdown document when there is no design or requirements", () => {
    const listing = {
      specificationId: "s1",
      documents: {
        kind: "loaded" as const,
        entries: [{ ...entry(".config.yaml"), kind: "SourceText" as const }, entry("notes.md")],
        warnings: [],
      },
    };
    expect(documentToOpen(listing, "s1", undefined)).toBe("notes.md");
  });

  it("reopens the document last shown for the specification while it is still listed", () => {
    const listing = loaded("s1", "requirements.md", "design.md", "tasks.md");
    expect(documentToOpen(listing, "s1", "tasks.md")).toBe("tasks.md");
    expect(documentToOpen(listing, "s1", "removed.md")).toBe("design.md");
  });

  it("opens nothing until the specification's listing is loaded, or when it has no documents", () => {
    expect(documentToOpen(null, "s1", undefined)).toBeNull();
    expect(documentToOpen(loaded("s2", "a.md"), "s1", "a.md")).toBeNull();
    expect(
      documentToOpen({ specificationId: "s1", documents: { kind: "loading" } }, "s1", "a.md"),
    ).toBeNull();
    expect(documentToOpen(loaded("s1"), "s1", undefined)).toBeNull();
  });
});
