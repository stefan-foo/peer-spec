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
    h(SuggestionCard, { row: reviewRow(presentation), view, review, resolution: null, onFullReview }),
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

  it("has one action row: Accept, Reject, then Open in review, and no Refresh while the preview is current", () => {
    const { mounted } = card(presentationWith({ rows }));
    expect(mounted.container.querySelectorAll(".change-card .proposal-decisions")).toHaveLength(1);
    expect(actionLabels(mounted.container)).toEqual(["Accept", "Reject", "Open in review"]);
    expect(mounted.container.textContent).not.toContain("Show in document");
    mounted.unmount();
  });

  it("offers Refresh in that row only when the core blocks accepting for want of a current preview", () => {
    const { mounted } = card(presentationWith({ rows, staleBlocker: "NoCurrentPreview" }));
    expect(actionLabels(mounted.container)).toEqual(["Accept", "Reject", "Refresh", "Open in review"]);
    expect(buttonNamed(mounted.container, "Accept").hasAttribute("disabled")).toBe(true);
    mounted.unmount();
  });

  it("shows a Commenter the card without Accept or Reject (SCN-360)", () => {
    const { mounted } = card(presentationWith({ mayDecide: false, rows }));
    expect(mounted.container.textContent).toContain("requirements.md");
    expect(actionLabels(mounted.container)).toEqual(["Open in review"]);
    mounted.unmount();
  });

  it("opens the review from Open in review", () => {
    const { mounted, onFullReview } = card(presentationWith({ rows }));
    click(buttonNamed(mounted.container, "Open in review"));
    expect(onFullReview).toHaveBeenCalledWith("p1");
    mounted.unmount();
  });

  it("shows a single file's lines under the title without a row, and each of several files below its own row", () => {
    const single = card(presentationWith({ rows }));
    expect(single.mounted.container.querySelectorAll(".proposal-diff-row")).toHaveLength(2);
    expect(single.mounted.container.querySelector(".change-card-files")).toBeNull();
    single.mounted.unmount();

    const base = reviewPresentation("p1", "c1", [
      { path: "requirements.md", spans: [2] },
      { path: "design.md", spans: [3] },
    ]);
    const files = base.detail.files.map((file) => ({
      ...file,
      blocks: file.blocks.map((block) => ({ ...block, rows: [removed, added] })),
    }));
    const { mounted } = card({
      ...base,
      detail: { ...base.detail, files },
      overview: {
        files: files.map((file, index) => ({
          relative_path: file.relative_path,
          file_index: index,
          kind: "Modified" as const,
          added: 1,
          removed: 1,
        })),
        added: 2,
        removed: 2,
      },
    });
    expect(mounted.container.textContent).toContain("Changed 2 files");
    expect(mounted.container.querySelectorAll(".proposal-diff-row")).toHaveLength(0);
    const fileRows = mounted.container.querySelectorAll<HTMLElement>(".change-card-file-row");
    expect(fileRows).toHaveLength(2);
    click(fileRows[1] ?? mounted.container);
    const second = mounted.container.querySelectorAll(".change-card-file")[1];
    expect(second?.querySelectorAll(".proposal-diff-row")).toHaveLength(2);
    expect(fileRows[1]?.getAttribute("aria-expanded")).toBe("true");
    click(fileRows[1] ?? mounted.container);
    expect(mounted.container.querySelectorAll(".proposal-diff-row")).toHaveLength(0);
    mounted.unmount();
  });

  it("shows the only file's whole text under the title, which names the file and its kind once", () => {
    const { mounted } = card(wholeFilePresentation([wholeFile("Added", "notes.md", { text: "one\ntwo\n" })]));
    expect(query(mounted.container, ".change-card-lines").textContent).toBe("one\ntwo\n");
    expect(query(mounted.container, ".change-card-header").textContent).toContain("Changed notes.mdNew file");
    expect(mounted.container.querySelector(".change-card-file-row")).toBeNull();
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

  it("shows the card with Revert while the chat has not moved on", () => {
    const { mounted } = card(applied(presentationWith({ rows }), false));
    expect(mounted.container.querySelector(".change-card-folded")).toBeNull();
    expect(actionLabels(mounted.container)).toEqual(["Revert", "Open in review"]);
    mounted.unmount();
  });

  it("folds to one line once a person has written after it, and a click shows the card again", () => {
    const { mounted } = card(applied(presentationWith({ rows }), true));
    const line = query(mounted.container, ".change-card-folded");
    expect(line.textContent).toContain("Changed requirements.md");
    expect(line.getAttribute("aria-expanded")).toBe("false");
    expect(mounted.container.querySelector(".proposal-diff-row")).toBeNull();
    click(line);
    expect(mounted.container.querySelectorAll(".proposal-diff-row")).toHaveLength(2);
    click(query(mounted.container, ".change-card-header"));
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
    expect(actionLabels(mounted.container)).toEqual(["Accept", "Reject", "Open in review"]);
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
