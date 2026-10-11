import { describe, expect, it } from "vitest";

import type {
  CatalogPresentation,
  DocumentEntry,
  ProjectRow,
  SpecificationRow,
} from "../../generated/bindings";
import { catalogTree, documentToOpen, specificationShownInDocument, visibleRows } from "./treeModel";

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
  };
}

function presentation(projects: ProjectRow[], standalone: SpecificationRow[] = []): CatalogPresentation {
  return { catalog_generation: 1, projects, standalone_specs: standalone, archived: [] };
}

const compact = { searching: false, expandedLists: new Set<string>(), selection: null, documents: null };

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

describe("document rows", () => {
  const entry = (relative_path: string): DocumentEntry => ({
    relative_path,
    title: relative_path,
    kind: "Markdown",
    size: 1,
  });
  it("lists the selected specification's documents in the core's order, then its skipped entries, and no other's", () => {
    const listing = {
      specificationId: "a-s0",
      documents: {
        kind: "loaded" as const,
        entries: [entry("requirements.md"), entry("design.md")],
        warnings: ["notes/Locked.md: access is denied"],
      },
    };
    const [first, second] =
      catalogTree(presentation([project("a", 2)]), {
        ...compact,
        selection: { kind: "document", specificationId: "a-s0", path: "design.md" },
        documents: listing,
      })[0]?.children ?? [];
    expect(
      first?.children.map((child) =>
        child.row.kind === "document" ? child.row.document.relative_path : child.row,
      ),
    ).toEqual([
      "requirements.md",
      "design.md",
      { kind: "notice", message: "notes/Locked.md: access is denied" },
    ]);
    expect(second?.children).toEqual([]);
  });

  it("shows a notice while loading, when empty and on failure", () => {
    const loading = catalogTree(presentation([project("a", 1)]), {
      ...compact,
      selection: { kind: "specification", id: "a-s0" },
      documents: { specificationId: "a-s0", documents: { kind: "loading" } },
    })[0]?.children[0]?.children[0]?.row;
    expect(loading).toEqual({ kind: "notice", message: "Loading files…" });
    const empty = catalogTree(presentation([project("a", 1)]), {
      ...compact,
      selection: { kind: "specification", id: "a-s0" },
      documents: { specificationId: "a-s0", documents: { kind: "loaded", entries: [], warnings: [] } },
    })[0]?.children[0]?.children[0]?.row;
    expect(empty).toEqual({ kind: "notice", message: "No supported files" });
    const failed = catalogTree(presentation([project("a", 1)]), {
      ...compact,
      selection: { kind: "specification", id: "a-s0" },
      documents: { specificationId: "a-s0", documents: { kind: "failed", message: "Unavailable." } },
    })[0]?.children[0]?.children[0]?.row;
    expect(failed).toEqual({ kind: "notice", message: "Unavailable." });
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

describe("specificationShownInDocument", () => {
  const first = { kind: "specification", id: "s1" } as const;
  const second = { kind: "specification", id: "s2" } as const;

  it("shows Document for another specification and for any file, so Discussions gives way", () => {
    expect(specificationShownInDocument(first, second)).toBe("s2");
    expect(specificationShownInDocument(null, first)).toBe("s1");
    expect(
      specificationShownInDocument(first, { kind: "document", specificationId: "s1", path: "a.md" }),
    ).toBe("s1");
  });

  it("leaves the view alone for the selected specification, a project and Home", () => {
    expect(specificationShownInDocument(first, first)).toBeNull();
    expect(specificationShownInDocument(first, { kind: "project", id: "p1" })).toBeNull();
    expect(specificationShownInDocument(first, null)).toBeNull();
  });
});

describe("documentToOpen", () => {
  const entry = (relative_path: string): DocumentEntry => ({
    relative_path,
    title: relative_path,
    kind: "Markdown",
    size: 1,
  });
  const loaded = (specificationId: string, ...paths: string[]) => ({
    specificationId,
    documents: { kind: "loaded" as const, entries: paths.map(entry), warnings: [] },
  });

  it("opens the first document in the core's order for a specification not shown before", () => {
    expect(documentToOpen(loaded("s1", "requirements.md", "design.md"), "s1", undefined)).toBe(
      "requirements.md",
    );
  });

  it("reopens the document last shown for the specification while it is still listed", () => {
    const listing = loaded("s1", "requirements.md", "design.md");
    expect(documentToOpen(listing, "s1", "design.md")).toBe("design.md");
    expect(documentToOpen(listing, "s1", "removed.md")).toBe("requirements.md");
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
