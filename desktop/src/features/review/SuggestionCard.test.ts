// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { EntityCache } from "../../app/entityCache";
import { click, mount, query } from "../../components/mountForTest";
import type { ProposalDiffRow } from "../../generated/bindings";
import { passageId } from "./inlineReviewModel";
import { ReviewNavigationProvider, useReviewNavigation } from "./ReviewNavigation";
import { noRevert, reviewPresentation, reviewRow } from "./reviewFixtures";
import { ReviewStore } from "./reviewStore";
import { SuggestionCard } from "./SuggestionCard";

function buttonNamed(container: HTMLElement, name: string): HTMLElement {
  const button = Array.from(container.querySelectorAll("button")).find((candidate) =>
    (candidate.getAttribute("aria-label") ?? candidate.textContent.trim()).startsWith(name),
  );
  if (button === undefined) throw new Error(`No button named ${name}`);
  return button;
}

/** A card whose core overview has `rows` and the core's `may_decide`. */
function card(options: {
  mayDecide: boolean;
  rows?: ProposalDiffRow[];
  section?: string[];
  /** The core's blocker of accepting, as for a preview that is not current. */
  staleBlocker?: "NoCurrentPreview";
}) {
  const rows = options.rows ?? [];
  const base = reviewPresentation();
  const presentation = {
    ...base,
    may_decide: options.mayDecide,
    decisions:
      options.staleBlocker === undefined
        ? base.decisions
        : {
            ...base.decisions,
            accept_all: { Blocked: { reason: options.staleBlocker } },
            accept_block: { Blocked: { reason: options.staleBlocker } },
          },
    overview: {
      relative_path: "requirements.md",
      kind: "Modified" as const,
      file_count: 1,
      section: options.section ?? [],
      added: rows.filter((row) => row.kind === "Added").length,
      removed: rows.filter((row) => row.kind === "Removed").length,
      excerpt: rows,
    },
  };
  const review = new ReviewStore(new EntityCache()).of("c1");
  const view = { ...review.getSnapshot(), presentations: new Map([["p1", presentation]]) };
  vi.spyOn(review, "want").mockImplementation(() => undefined);
  const decide = vi.spyOn(review, "decide").mockResolvedValue(true);
  const mounted = mount(
    h(SuggestionCard, {
      row: reviewRow(presentation),
      view,
      review,
      resolution: null,
      onFullReview: vi.fn(),
    }),
  );
  return { mounted, decide, presentation };
}

describe("the change card of an Edit answer", () => {
  const rows: ProposalDiffRow[] = [
    { kind: "Removed", source: "Old", before_line_number: 1, after_line_number: null, line_ending: "Lf" },
    { kind: "Added", source: "New", before_line_number: null, after_line_number: 1, line_ending: "Lf" },
  ];

  it("accepts and rejects through the review decisions (SCN-359)", () => {
    const { mounted, decide, presentation } = card({ mayDecide: true, rows });
    expect(mounted.container.textContent).toContain("+1 −1");
    expect(mounted.container.querySelectorAll(".proposal-diff-row")).toHaveLength(2);
    click(buttonNamed(mounted.container, "Accept"));
    expect(decide).toHaveBeenLastCalledWith(presentation, { kind: "acceptAll" });
    click(buttonNamed(mounted.container, "Reject"));
    expect(decide).toHaveBeenLastCalledWith(presentation, { kind: "reject" });
    mounted.unmount();
  });

  it("has one action row: Accept, Reject, then Show in document and Open in review, and no Refresh while the preview is current", () => {
    const { mounted } = card({ mayDecide: true, rows });
    const rowsOfActions = mounted.container.querySelectorAll(".change-card .proposal-decisions");
    expect(rowsOfActions).toHaveLength(1);
    const labels = Array.from(rowsOfActions[0]?.querySelectorAll("button") ?? []).map((button) =>
      button.textContent.trim(),
    );
    expect(labels).toEqual(["Accept", "Reject", "Open in review"]);
    mounted.unmount();
  });

  it("offers Refresh in that row only when the core blocks accepting for want of a current preview", () => {
    const { mounted } = card({ mayDecide: true, rows, staleBlocker: "NoCurrentPreview" });
    const labels = Array.from(mounted.container.querySelectorAll(".change-card button")).map((button) =>
      button.textContent.trim(),
    );
    expect(labels).toEqual(["Accept", "Reject", "Refresh", "Open in review"]);
    expect(buttonNamed(mounted.container, "Accept").hasAttribute("disabled")).toBe(true);
    mounted.unmount();
  });

  it("shows a Commenter the card without Accept or Reject (SCN-360)", () => {
    const { mounted } = card({ mayDecide: false, rows });
    expect(mounted.container.textContent).toContain("requirements.md");
    expect(mounted.container.querySelectorAll(".proposal-diff-row")).toHaveLength(2);
    expect(mounted.container.textContent).toContain("Open in review");
    expect(mounted.container.textContent).not.toContain("Accept");
    expect(mounted.container.textContent).not.toContain("Reject");
    mounted.unmount();
  });

  it("names the file and the section of the first change, with its path as the tooltip", () => {
    const { mounted } = card({ mayDecide: true, rows, section: ["Plan", "Scope"] });
    const section = query(mounted.container, ".change-card-section");
    expect(section.textContent).toBe("· Scope");
    expect(section.getAttribute("title")).toBe("Plan › Scope");
    mounted.unmount();
  });
});

describe("suggestion publication record", () => {
  it("opens the document even without a mounted reader and retains exact-source review", () => {
    const presentation = reviewPresentation();
    const review = new ReviewStore(new EntityCache()).of("c1");
    const view = { ...review.getSnapshot(), presentations: new Map([["p1", presentation]]) };
    const want = vi.spyOn(review, "want").mockImplementation(() => undefined);
    const openDocument = vi.fn();
    const onFullReview = vi.fn();
    let revealId: string | null = null;
    function Record() {
      revealId = useReviewNavigation()?.reveal?.passageId ?? null;
      return h(SuggestionCard, {
        row: reviewRow(presentation),
        view,
        review,
        resolution: null,
        onFullReview,
      });
    }
    const mounted = mount(
      h(ReviewNavigationProvider, { openDocument, openDiscussion: vi.fn(), children: h(Record) }),
    );
    expect(mounted.container.textContent).toContain("requirements.md");
    click(buttonNamed(mounted.container, "Show in document"));
    expect(openDocument).toHaveBeenCalledWith("spec", "requirements.md");
    expect(revealId).toBe(passageId("p1", "requirements.md", "block-2"));
    click(buttonNamed(mounted.container, "Open in review"));
    expect(onFullReview).toHaveBeenCalledWith("p1");
    mounted.rerender(h(ReviewNavigationProvider, { openDiscussion: vi.fn(), children: h(Record) }));
    expect(mounted.container.textContent).not.toContain("Show in document");
    expect(query(mounted.container, "section").textContent).toContain("Open in review");
    mounted.unmount();
    want.mockRestore();
  });
});

describe("Refresh on the change card", () => {
  it("reads the suggestion again, and once the core has a current preview Accept is offered without Refresh", async () => {
    const current = reviewPresentation();
    const stale = {
      ...current,
      decisions: {
        ...current.decisions,
        accept_all: { Blocked: { reason: "NoCurrentPreview" as const } },
        accept_block: { Blocked: { reason: "NoCurrentPreview" as const } },
      },
    };
    const presentation = vi.fn(() => Promise.resolve(current));
    const review = new ReviewStore(new EntityCache(), {
      ...noRevert,
      list: () => Promise.resolve([]),
      latest: () => Promise.resolve(null),
      presentation,
      decide: () => Promise.resolve(current.detail),
    }).of("c1");
    vi.spyOn(review, "want").mockImplementation(() => undefined);
    const render = (shown: typeof current) =>
      mount(
        h(SuggestionCard, {
          row: reviewRow(shown),
          view: { ...review.getSnapshot(), presentations: new Map([["p1", shown]]) },
          review,
          resolution: null,
          onFullReview: vi.fn(),
        }),
      );

    const before = render(stale);
    expect(buttonNamed(before.container, "Accept").hasAttribute("disabled")).toBe(true);
    click(buttonNamed(before.container, "Refresh"));
    await vi.waitFor(() => {
      expect(review.getSnapshot().presentations.get("p1")).toBe(current);
    });
    expect(presentation).toHaveBeenCalledWith("p1");
    before.unmount();

    const shown = review.getSnapshot().presentations.get("p1");
    if (shown === undefined) throw new Error("The refreshed suggestion is not shown.");
    const after = render(shown);
    expect(buttonNamed(after.container, "Accept").hasAttribute("disabled")).toBe(false);
    expect(
      Array.from(after.container.querySelectorAll(".change-card button")).map((button) =>
        button.textContent.trim(),
      ),
    ).not.toContain("Refresh");
    after.unmount();
  });
});
