// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { EntityCache } from "../../app/entityCache";
import { click, mount, query } from "../../components/mountForTest";
import type { ProposalDiffRow, ProposalPresentation } from "../../generated/bindings";
import { noRevert, reviewPresentation, reviewRow, wholeFile, wholeFilePresentation } from "./reviewFixtures";
import { ReviewStore } from "./reviewStore";
import { SuggestionCard } from "./SuggestionCard";

function buttonNamed(container: HTMLElement, name: string): HTMLElement {
  const button = Array.from(container.querySelectorAll("button")).find((candidate) =>
    (candidate.getAttribute("aria-label") ?? candidate.textContent.trim()).startsWith(name),
  );
  if (button === undefined) throw new Error(`No button named ${name}`);
  return button;
}

function actionLabels(container: HTMLElement): string[] {
  return Array.from(container.querySelectorAll(".change-card .proposal-decisions button")).map((button) =>
    button.textContent.trim(),
  );
}

const removed: ProposalDiffRow = {
  kind: "Removed",
  source: "Old",
  before_line_number: 1,
  after_line_number: null,
  line_ending: "Lf",
};
const added: ProposalDiffRow = {
  ...removed,
  kind: "Added",
  source: "New",
  before_line_number: null,
  after_line_number: 1,
};

/** A one-file card whose first block has `rows`, with the core's `may_decide`. */
function presentationWith(options: {
  mayDecide?: boolean;
  rows?: ProposalDiffRow[];
  /** The core's blocker of accepting, as for a preview that is not current. */
  staleBlocker?: "NoCurrentPreview";
  held?: ProposalPresentation["held"];
}): ProposalPresentation {
  const rows = options.rows ?? [];
  const base = reviewPresentation();
  const [file] = base.detail.files;
  const [block] = file?.blocks ?? [];
  if (file === undefined || block === undefined) throw new Error("The fixture has no block.");
  const counts = {
    added: rows.filter((row) => row.kind === "Added").length,
    removed: rows.filter((row) => row.kind === "Removed").length,
  };
  return {
    ...base,
    may_decide: options.mayDecide ?? true,
    held: options.held ?? null,
    detail: { ...base.detail, files: [{ ...file, blocks: [{ ...block, rows }] }] },
    decisions:
      options.staleBlocker === undefined
        ? base.decisions
        : {
            ...base.decisions,
            accept_all: { Blocked: { reason: options.staleBlocker } },
            accept_block: { Blocked: { reason: options.staleBlocker } },
          },
    overview: {
      files: [{ relative_path: "requirements.md", file_index: 0, kind: "Modified", ...counts }],
      ...counts,
    },
  };
}

/** The card for `presentation`, as the transcript places it. */
function card(presentation: ProposalPresentation) {
  const review = new ReviewStore(new EntityCache(), {
    ...noRevert,
    list: () => Promise.resolve([]),
    latest: () => Promise.resolve(null),
    presentation: () => Promise.resolve(presentation),
    decide: () => Promise.resolve(presentation.detail),
  }).of("c1");
  const view = { ...review.getSnapshot(), presentations: new Map([["p1", presentation]]) };
  vi.spyOn(review, "want").mockImplementation(() => undefined);
  const decide = vi.spyOn(review, "decide").mockResolvedValue(true);
  const onFullReview = vi.fn();
  const mounted = mount(
    h(SuggestionCard, { row: reviewRow(presentation), latest: true, view, review, resolution: null, onFullReview }),
  );
  return { mounted, decide, onFullReview };
}

/** The same suggestion once accepted; `chatMovedOn` says a person wrote after it. */
function applied(presentation: ProposalPresentation, chatMovedOn: boolean): ProposalPresentation {
  const blocked = { Blocked: { reason: "AlreadyDecided" as const } };
  return {
    ...presentation,
    detail: {
      ...presentation.detail,
      summary: { ...presentation.detail.summary, status: "Accepted" },
      acceptance_digest: null,
    },
    decisions: { accept_all: blocked, accept_block: blocked, reject: blocked, refresh: blocked },
    transcript: {
      ...presentation.transcript,
      has_following_person_message: chatMovedOn,
      starts_collapsed: chatMovedOn,
      offers_inline_decisions: false,
    },
  };
}

describe("the change card of an agent change", () => {
  const rows = [removed, added];

  it("accepts and rejects through the review decisions (SCN-359)", () => {
    const presentation = presentationWith({ rows });
    const { mounted, decide } = card(presentation);
    expect(mounted.container.textContent).toContain("+1 −1");
    click(buttonNamed(mounted.container, "Accept"));
    expect(decide).toHaveBeenLastCalledWith(presentation, { kind: "acceptAll" });
    click(buttonNamed(mounted.container, "Reject"));
    expect(decide).toHaveBeenLastCalledWith(presentation, { kind: "reject" });
    mounted.unmount();
  });

  it("has its actions in the header: Accept, Reject, then Review, and no Refresh while the preview is current", () => {
    const { mounted } = card(presentationWith({ rows }));
    expect(mounted.container.querySelectorAll(".change-card .proposal-decisions")).toHaveLength(1);
    expect(actionLabels(mounted.container)).toEqual(["Accept", "Reject", "Review"]);
    expect(query(mounted.container, ".change-card-header .proposal-decisions")).toBeTruthy();
    expect(mounted.container.textContent).not.toContain("Show in document");
    mounted.unmount();
  });

  it("offers Refresh in that row only when the core blocks accepting for want of a current preview", () => {
    const { mounted } = card(presentationWith({ rows, staleBlocker: "NoCurrentPreview" }));
    expect(actionLabels(mounted.container)).toEqual(["Accept", "Reject", "Refresh", "Review"]);
    expect(buttonNamed(mounted.container, "Accept").hasAttribute("disabled")).toBe(true);
    mounted.unmount();
  });

  it("shows a Commenter the card without Accept or Reject (SCN-360)", () => {
    const { mounted } = card(presentationWith({ mayDecide: false, rows }));
    expect(mounted.container.textContent).toContain("requirements.md");
    expect(actionLabels(mounted.container)).toEqual(["Review"]);
    mounted.unmount();
  });

  it("opens the review from Review, and on a file from its row", () => {
    const { mounted, onFullReview } = card(presentationWith({ rows }));
    click(buttonNamed(mounted.container, "Review"));
    expect(onFullReview).toHaveBeenLastCalledWith("p1", null);
    click(query(mounted.container, ".change-card-file-row"));
    expect(onFullReview).toHaveBeenLastCalledWith("p1", "requirements.md");
    mounted.unmount();
  });

  it("counts the files and lists one row for each, with no lines under it", () => {
    const { mounted } = card(presentationWith({ rows }));
    expect(query(mounted.container, ".change-card-heading").textContent).toContain("1 file changed");
    expect(mounted.container.querySelectorAll(".change-card-file-row")).toHaveLength(1);
    expect(mounted.container.querySelector(".proposal-diff-row")).toBeNull();
    mounted.unmount();
  });

  it("lists the first four files and the rest behind a count", () => {
    const names = ["a.md", "b.md", "c.md", "d.md", "e.md", "f.md"];
    const base = reviewPresentation(
      "p1",
      "c1",
      names.map((path, index) => ({ path, spans: [index + 1] })),
    );
    const { mounted } = card({
      ...base,
      overview: {
        files: names.map((path, index) => ({
          relative_path: path,
          file_index: index,
          kind: "Modified" as const,
          added: 1,
          removed: 0,
        })),
        added: 6,
        removed: 0,
      },
    });
    expect(mounted.container.querySelectorAll(".change-card-file-row")).toHaveLength(4);
    click(buttonNamed(mounted.container, "2 more"));
    expect(mounted.container.querySelectorAll(".change-card-file-row")).toHaveLength(6);
    expect(mounted.container.querySelector(".change-card-more")).toBeNull();
    mounted.unmount();
  });

  it("marks an added file and shows a nested file's folder dimmed beside its name", () => {
    const { mounted } = card(wholeFilePresentation([wholeFile("Added", "adrs/001.md", { text: "one\n" })]));
    const row = query(mounted.container, ".change-card-file-row");
    expect(query(row, ".changed-file-base").textContent).toBe("001.md");
    expect(query(row, ".changed-file-folder").textContent).toBe("adrs/");
    expect(query(row, ".changed-file-mark").getAttribute("aria-label")).toBe("Added");
    mounted.unmount();
  });

  it("says why auto-accept held the change", () => {
    const { mounted } = card(presentationWith({ rows, held: "LargeChange" }));
    expect(query(mounted.container, ".change-card-header").textContent).toContain("Held: large change");
    mounted.unmount();
  });
});

describe("an applied change", () => {
  const rows = [removed, added];

  it("reads an older applied change only after its details are requested", () => {
    const presentation = applied(presentationWith({ rows }), true);
    const review = new ReviewStore(new EntityCache(), {
      ...noRevert,
      list: () => Promise.resolve([]),
      latest: () => Promise.resolve(null),
      presentation: () => Promise.resolve(presentation),
      decide: () => Promise.resolve(presentation.detail),
    }).of("c1");
    const want = vi.spyOn(review, "want").mockImplementation(() => undefined);
    const revertibility = vi.spyOn(review, "revertibility");
    const onFullReview = vi.fn();
    const render = (presentations: ReadonlyMap<string, ProposalPresentation>) => h(SuggestionCard, {
      row: reviewRow(presentation),
      latest: false,
      view: { ...review.getSnapshot(), presentations },
      review,
      resolution: null,
      onFullReview,
    });
    const mounted = mount(render(new Map()));
    expect(mounted.container.textContent).toContain("Applied changes");
    expect(mounted.container.textContent).not.toContain("Loading suggestion");
    expect(want).not.toHaveBeenCalled();
    expect(revertibility).not.toHaveBeenCalled();
    click(buttonNamed(mounted.container, "Review exact source"));
    expect(onFullReview).toHaveBeenCalledWith("p1", null);
    const show = buttonNamed(mounted.container, "Show changes");
    show.focus();
    click(show);
    expect(document.activeElement).toBe(query(mounted.container, ".proposal-card"));
    expect(want).toHaveBeenCalledExactlyOnceWith("p1");
    mounted.rerender(render(new Map([["p1", presentation]])));
    expect(mounted.container.textContent).toContain("requirements.md");
    expect(revertibility).toHaveBeenCalledOnce();
    mounted.unmount();
  });

  it("shows the card with Undo while the chat has not moved on", () => {
    const { mounted } = card(applied(presentationWith({ rows }), false));
    expect(mounted.container.querySelector(".change-card-folded")).toBeNull();
    expect(actionLabels(mounted.container)).toEqual(["Undo", "Review"]);
    mounted.unmount();
  });

  it("folds to one line once a person has written after it, and a click shows the card again", () => {
    const { mounted } = card(applied(presentationWith({ rows }), true));
    const line = query(mounted.container, ".change-card-folded");
    expect(line.textContent).toContain("1 file changed");
    expect(line.getAttribute("aria-expanded")).toBe("false");
    expect(mounted.container.querySelector(".change-card-file-row")).toBeNull();
    click(line);
    expect(mounted.container.querySelectorAll(".change-card-file-row")).toHaveLength(1);
    click(query(mounted.container, ".change-card-toggle"));
    expect(mounted.container.querySelector(".change-card-folded")).not.toBeNull();
    mounted.unmount();
  });

  it("never folds a change that still needs a decision, however far the chat has moved", () => {
    const base = presentationWith({ rows });
    const { mounted } = card({
      ...base,
      transcript: { ...base.transcript, has_following_person_message: true, starts_collapsed: true },
    });
    expect(mounted.container.querySelector(".change-card-folded")).toBeNull();
    expect(actionLabels(mounted.container)).toEqual(["Accept", "Reject", "Review"]);
    mounted.unmount();
  });

  it("keeps a rejected suggestion as a one-line record", () => {
    const base = presentationWith({ rows });
    const blocked = { Blocked: { reason: "AlreadyDecided" as const } };
    const { mounted } = card({
      ...base,
      detail: { ...base.detail, summary: { ...base.detail.summary, status: "Rejected" } },
      decisions: { accept_all: blocked, accept_block: blocked, reject: blocked, refresh: blocked },
      // The core shows a card only for an outstanding or accepted change.
      transcript: { ...base.transcript, shows_card: false },
    });
    expect(mounted.container.querySelector(".change-card")).toBeNull();
    expect(query(mounted.container, ".proposal-record").textContent).toContain("Rejected");
    mounted.unmount();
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
          latest: true,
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
    expect(actionLabels(after.container)).not.toContain("Refresh");
    after.unmount();
  });
});
