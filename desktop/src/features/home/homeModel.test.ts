// @vitest-environment happy-dom
import { createElement } from "react";
import { afterEach, describe, expect, it } from "vitest";

import { type Mounted, click, mount, pressKey, query } from "../../components/mountForTest";
import type { CatalogPresentation, DiscussionInboxRow, DiscussionSummary } from "../../generated/bindings";
import { countLabel, stripRows, waitingRow, waitingStrip } from "./homeModel";
import { catalogListsSpecification, restorableSpecification } from "./startSelection";
import { WaitingStrip } from "./WaitingStrip";

const waiting = (id: string, overrides: Partial<DiscussionSummary> = {}): DiscussionInboxRow => ({
  discussion: {
    id,
    specification_id: "s",
    project_id: null,
    scope: "Global",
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
    attention: null,
    group: "Unread",
    ...overrides,
  },
  project_id: "p",
  project_title: "Peer Spec",
  specification_id: "s",
  specification_title: "Updater",
});

const items = (count: number): DiscussionInboxRow[] =>
  Array.from({ length: count }, (_, index) => waiting(`c${String(index)}`));

describe("Home's waiting strip", () => {
  it("is absent when nothing waits, so Home stays calm", () => {
    expect(waitingStrip([], false)).toBeNull();
    expect(waitingStrip([], true)).toBeNull();
  });

  it("shows five rows and offers all of them while more were read", () => {
    const strip = waitingStrip(items(12), false);
    expect(strip?.rows).toHaveLength(5);
    expect(strip).toMatchObject({ total: 12, showAll: true, showFewer: false });
    // Exactly five were read: nothing more to show.
    expect(waitingStrip(items(5), false)).toMatchObject({ showAll: false, showFewer: false });
  });

  it("expands in place to every row read, and can collapse again", () => {
    const strip = waitingStrip(items(12), true);
    expect(strip?.rows).toHaveLength(12);
    expect(strip).toMatchObject({ showAll: false, showFewer: true });
  });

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
    expect(row).toMatchObject({ specificationId: null, specificationTitle: "Peer Spec" });
    expect(row.spoken).toContain("Peer Spec");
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
        label: "Peer Spec",
        path: "/repo",
        roots: [".specs"],
        specifications: [specification("a"), specification("gone", false)],
        warnings: [],
        catalog_generation: 1,
        trust: "Trusted",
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

describe("WaitingStrip", () => {
  let mounted: Mounted | null = null;
  afterEach(() => {
    mounted?.unmount();
    mounted = null;
  });

  const strip = (count: number) => {
    const opened: string[] = [];
    let toggles = 0;
    const model = waitingStrip(items(count), false);
    if (model === null) throw new Error("expected a strip");
    mounted = mount(
      createElement(WaitingStrip, {
        strip: model,
        expanded: false,
        onToggleExpanded: () => {
          toggles += 1;
        },
        onOpen: (item: DiscussionInboxRow) => opened.push(item.discussion.id),
      }),
    );
    return { opened, toggles: () => toggles };
  };

  it("is one tab stop whose arrow keys move between rows, and a click opens the discussion", () => {
    const { opened } = strip(3);
    const rows = [...document.querySelectorAll<HTMLButtonElement>(".home-waiting-row")];
    expect(rows.map((row) => row.tabIndex)).toEqual([0, -1, -1]);
    rows[0]?.focus();
    pressKey(rows[0] ?? document.body, "ArrowDown");
    expect(document.activeElement).toBe(rows[1]);
    expect(rows.map((row) => row.tabIndex)).toEqual([-1, 0, -1]);
    click(rows[1] ?? document.body);
    expect(opened).toEqual(["c1"]);
  });

  it("offers no Show all when everything that waits is drawn", () => {
    strip(5);
    expect(document.body.textContent).not.toContain("Show all");
  });

  it("names all that wait in Show all and asks to expand when it is pressed", () => {
    const { toggles } = strip(7);
    expect(document.querySelectorAll(".home-waiting-row")).toHaveLength(5);
    expect(query(document.body, ".home-waiting-heading .ps-button").textContent).toBe("Show all 7");
    click(query(document.body, ".home-waiting-heading .ps-button"));
    expect(toggles()).toBe(1);
  });
});
