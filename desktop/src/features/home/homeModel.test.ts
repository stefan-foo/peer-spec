// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import type { CatalogPresentation, DiscussionInboxRow, DiscussionSummary } from "../../generated/bindings";
import {
  continueLines,
  countLabel,
  discussionLine,
  joinRequestLines,
  needsYouRows,
  projectDiscussionRows,
  resolvingAction,
  stripRows,
  waitingRow,
  workingRows,
} from "./homeModel";
import { catalogListsSpecification, restorableSpecification } from "./startSelection";

const waiting = (id: string, overrides: Partial<DiscussionSummary> = {}): DiscussionInboxRow => ({
  discussion: {
    id,
    specification_id: "s",
    project_id: null,
    scope: "Global",
    visibility: "Everyone",
    may_delete: true,
    title: `Discussion ${id}`,
    ordinal: 1,
    message_version: 1,
    resolution_version: 0,
    read_message_version: 0,
    resolved: false,
    latest_message_ordinal: 1,
    is_unread: true,
    has_unread_agent_reply: false,
    last_activity_at: null,
    preview: null,
    starter: null,
    attention: null,
    group: "Unread",
    design_request: null,
    side_chat_parent: null,
    is_fork: false,
    ...overrides,
  },
  project_id: "p",
  project_title: "PeerSpec",
  specification_id: "s",
  specification_title: "Updater",
});

describe("Home's lists", () => {
  it("lists what needs input or review, then unread ones, in the core's order and leaves the rest out", () => {
    const groups = ["NeedsInput", "ReadyForReview", "Working", "Unread", "Recent"] as const;
    const page = groups.map((group) => waiting(group, { group }));
    expect(stripRows(page).map((row) => row.discussion.id)).toEqual([
      "NeedsInput",
      "ReadyForReview",
      "Unread",
    ]);
    expect(stripRows([waiting("resolved", { group: null, resolved: true })])).toEqual([]);
  });

  it("words a row by what it needs, and an unread one by its dot alone", () => {
    const now = new Date("2026-10-08T12:00:00Z");
    const question = waitingRow(
      waiting("q", { attention: "Question", last_activity_at: "2026-10-08T11:56:00.000Z" }),
      now,
    );
    expect(question).toMatchObject({ badge: { label: "Question" }, unread: true, icon: "discussions" });
    expect(question.time?.text).toBe("4m");
    expect(question.spoken).toContain("The agent is waiting for your answer");
    const unread = waitingRow(waiting("u", { scope: "Inline", title: " " }), now);
    expect(unread).toMatchObject({
      badge: null,
      unread: true,
      icon: "inlineDiscussion",
      title: "Untitled discussion",
    });
    expect(unread.spoken).toContain("Unread messages");
  });

  it("names a project discussion's project where a specification's title would be", () => {
    const row = waitingRow(
      {
        ...waiting("p1", { specification_id: null, project_id: "p" }),
        specification_id: null,
        specification_title: null,
      },
      new Date("2026-10-08T12:00:00Z"),
    );
    expect(row).toMatchObject({ specificationId: null, specificationTitle: "PeerSpec" });
    expect(row.spoken).toContain("PeerSpec");
  });

  it("caps the sidebar count", () => {
    expect([countLabel(3), countLabel(99), countLabel(100)]).toEqual(["3", "99", "99+"]);
  });
});

describe("the specification a window reopens on", () => {
  const specification = (id: string, available = true) => ({
    id,
    project_id: "p",
    title: id,
    path: `/repo/.specs/${id}`,
    relative_path: `.specs/${id}`,
    available,
    modified_at: null,
    last_activity_at: null,
  });
  const presentation: CatalogPresentation = {
    catalog_generation: 1,
    projects: [
      {
        id: "p",
        label: "PeerSpec",
        path: "/repo",
        roots: [".specs"],
        specifications: [specification("a"), specification("gone", false)],
        warnings: [],
        catalog_generation: 1,
        trust: "Trusted",
        design_system: null,
      },
    ],
    standalone_specs: [{ ...specification("c"), project_id: null }],
    archived: [specification("old")],
  };

  it("reopens a listed, available specification", () => {
    expect(restorableSpecification("a", presentation)).toBe("a");
    expect(restorableSpecification("c", presentation)).toBe("c");
  });

  it("shows Home when nothing is saved or the specification is gone, archived or unavailable", () => {
    expect(restorableSpecification(null, presentation)).toBeNull();
    expect(restorableSpecification("removed", presentation)).toBeNull();
    expect(restorableSpecification("old", presentation)).toBeNull();
    expect(restorableSpecification("gone", presentation)).toBeNull();
  });

  it("calls a specification gone only when the catalog does not list it at all", () => {
    expect(catalogListsSpecification("a", presentation)).toBe(true);
    expect(catalogListsSpecification("gone", presentation)).toBe(true);
    expect(catalogListsSpecification("old", presentation)).toBe(true);
    expect(catalogListsSpecification("removed", presentation)).toBe(false);
  });
});

describe("Needs you, Working and project discussions", () => {
  const now = new Date("2026-10-08T12:00:00Z");

  it("splits an inbox page into what waits for the person and what runs, in the core's order", () => {
    const groups = ["NeedsInput", "Working", "ReadyForReview", "Unread", "Recent"] as const;
    const page = groups.map((group) => waiting(group, { group }));
    expect(needsYouRows(page).map((row) => row.discussion.id)).toEqual(["NeedsInput"]);
    expect(workingRows(page).map((row) => row.discussion.id)).toEqual(["Working"]);
  });

  it("names the one action that resolves each kind of item", () => {
    expect(resolvingAction("Question")).toBe("Answer");
    expect(resolvingAction("Review")).toBe("Review");
    expect(resolvingAction("AgentRequest")).toBe("Open");
    expect(resolvingAction("RunFailed")).toBe("Open");
    expect(resolvingAction("QueuePaused")).toBe("Open");
  });

  it("marks a project discussion's pending creation proposal and keeps a specification's review a review", () => {
    const project = {
      ...waiting("p", { attention: "Review", specification_id: null, project_id: "p" }),
      specification_id: null,
      specification_title: null,
    };
    expect(discussionLine(project, now).kind).toMatchObject({ label: "Proposal" });
    expect(discussionLine(waiting("s", { attention: "Review" }), now).kind).toMatchObject({
      label: "Review",
    });
  });

  it("omits the previous message age from a running discussion's Home caption", () => {
    const line = discussionLine(
      waiting("retry", { group: "Working", last_activity_at: "2026-10-08T03:00:00Z" }),
      new Date("2026-10-08T19:00:00Z"),
    );
    expect(line.caption).toBe("Updater · PeerSpec");
  });

  it("places an item by its specification, project and age", () => {
    const line = discussionLine(
      waiting("q", { attention: "Question", last_activity_at: "2026-10-08T11:56:00.000Z" }),
      now,
    );
    expect(line.caption).toBe("Updater · PeerSpec · 4m");
    expect(line.action).toBe("Answer");
  });

  it("leaves a specification's discussions out of its project's own list", () => {
    const own = { ...waiting("own", { specification_id: null }), specification_id: null };
    expect(projectDiscussionRows([own, waiting("inSpec")]).map((row) => row.discussion.id)).toEqual(["own"]);
  });
});

describe("Continue", () => {
  const specification = (id: string, project: string | null, available = true) => ({
    id,
    project_id: project,
    title: `Spec ${id}`,
    path: `/repo/.specs/${id}`,
    relative_path: `.specs/${id}`,
    available,
    modified_at: null,
    last_activity_at: null,
  });
  const presentation: CatalogPresentation = {
    catalog_generation: 1,
    projects: [
      {
        id: "p",
        label: "PeerSpec",
        path: "/repo",
        roots: [".specs"],
        specifications: [specification("a", "p"), specification("gone", "p", false)],
        warnings: [],
        catalog_generation: 1,
        trust: "Trusted",
        design_system: null,
      },
    ],
    standalone_specs: [specification("c", null)],
    archived: [specification("old", null)],
  };
  const reading = (specificationId: string, path: string) => ({
    specification_id: specificationId,
    relative_path: path,
    scroll_position: 4000,
  });

  it("lists the recent specifications with the document each was left at, newest first", () => {
    expect(
      continueLines([reading("c", "notes/design.md"), reading("a", "requirements.md")], presentation),
    ).toEqual([
      { specificationId: "c", title: "Spec c", path: "notes/design.md", caption: "design.md" },
      {
        specificationId: "a",
        title: "Spec a",
        path: "requirements.md",
        caption: "requirements.md · PeerSpec",
      },
    ]);
  });

  it("offers only specifications the catalog shows and can open, at most six", () => {
    const readings = [reading("gone", "x.md"), reading("old", "x.md"), reading("missing", "x.md")];
    expect(continueLines(readings, presentation)).toEqual([]);
    expect(continueLines([reading("a", "x.md")], null)).toEqual([]);
    const many: CatalogPresentation = {
      ...presentation,
      standalone_specs: Array.from({ length: 8 }, (_, index) => specification(`s${String(index)}`, null)),
    };
    const recent = Array.from({ length: 8 }, (_, index) => reading(`s${String(index)}`, "x.md"));
    expect(continueLines(recent, many)).toHaveLength(6);
  });
});

describe("join requests under Needs you (SPEC-018 REQ-111.5)", () => {
  it("names who asks to join which specification, in the core's order", () => {
    const presentation = {
      projects: [{ specifications: [{ id: "s1", title: "Retry policy" }] }],
      standalone_specs: [],
    } as unknown as CatalogPresentation;
    const lines = joinRequestLines(
      [
        { key: "a:1", specificationId: "s1", request: { label: "Mina" } },
        { key: "b:1", specificationId: "gone", request: { label: "Jana" } },
      ],
      presentation,
    );
    expect(lines.map((line) => [line.title, line.caption])).toEqual([
      ["Mina is asking to join", "Retry policy"],
      ["Jana is asking to join", null],
    ]);
    expect(lines[0]?.spoken).toBe("Mina is asking to join Retry policy");
  });
});
