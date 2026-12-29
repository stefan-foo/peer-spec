// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { EntityCache } from "../../app/entityCache";
import { click, mount, query } from "../../components/mountForTest";
import type { ProposalRow, Revertibility } from "../../generated/bindings";
import { CommandError } from "../../ipc/host";
import { reviewPresentation, reviewRow } from "./reviewFixtures";
import { canOfferRevert, proposalStateLabel, revertibilityReason, undoQuestionText } from "./reviewModel";
import { RevertButton } from "./RevertButton";
import { DiscussionReview, ReviewStore, type ReviewApi } from "./reviewStore";

const accepted = (reverted_by: string | null = null) => ({
  proposal_id: "p1",
  status: "Accepted" as const,
  operation_status: "Applied" as const,
  reverted_by,
  affected_paths: ["requirements.md"],
});

describe("Revert wording", () => {
  it("says why the core refuses, per revertibility state", () => {
    const states: [Revertibility, string | null][] = [
      ["Revertible", null],
      [
        { Changed: { files: ["design.md", "tasks.md"] } },
        "Can’t undo: design.md, tasks.md changed after this was applied",
      ],
      ["MissingEvidence", "Can’t undo: the saved copy of the earlier contents is missing"],
      ["NotApplied", "Nothing to undo: no file was changed"],
      ["NotAvailableHere", "Only the host can undo"],
      ["Unsettled", "Can’t undo yet: this change is still being applied or needs recovery"],
    ];
    for (const [state, reason] of states) expect(revertibilityReason(state)).toBe(reason);
  });

  it("marks a reverted suggestion and offers Undo only for an accepted one that is not reverted", () => {
    expect(proposalStateLabel({ status: "Accepted", reverted_by: null })).toBe("Accepted");
    expect(proposalStateLabel({ status: "Accepted", reverted_by: "p2" })).toBe("Undone");
    expect(proposalStateLabel({ status: "Pending" })).toBe("Pending");
    expect(canOfferRevert(accepted())).toBe(true);
    expect(canOfferRevert(accepted("p2"))).toBe(false);
    expect(canOfferRevert({ status: "Rejected", reverted_by: null, affected_paths: ["a.md"] })).toBe(false);
    // A turn change that changed only files outside the specification has nothing to undo.
    expect(canOfferRevert({ ...accepted(), affected_paths: [] })).toBe(false);
  });
});

function reviewWith(revertibility: Revertibility, revert = vi.fn<ReviewApi["revert"]>()) {
  const presentation = reviewPresentation();
  const asked = vi.fn<ReviewApi["revertibility"]>(() => Promise.resolve(revertibility));
  const api: ReviewApi = {
    list: () => Promise.resolve([reviewRow(presentation)] satisfies ProposalRow[]),
    latest: () => Promise.resolve(null),
    presentation: () => Promise.resolve(presentation),
    decide: () => Promise.resolve(presentation.detail),
    revertibility: asked,
    revert,
    undo: () => Promise.reject(new Error("Undo is not used by this test.")),
  };
  const cache = new EntityCache();
  return { review: new ReviewStore(cache, api).of("c1"), revert, asked, cache };
}

async function settle(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
  });
}

describe("the Revert button", () => {
  it.each<[Revertibility, string]>([
    [{ Changed: { files: ["design.md"] } }, "Can’t undo: design.md changed after this was applied"],
    ["MissingEvidence", "Can’t undo: the saved copy of the earlier contents is missing"],
    ["NotApplied", "Nothing to undo: no file was changed"],
    ["NotAvailableHere", "Only the host can undo"],
  ])("is disabled with the core's reason for %j", async (state, reason) => {
    const { review, revert } = reviewWith(state);
    const view = mount(h(RevertButton, { summary: accepted(), review, busy: false }));
    await settle();
    const button = query(view.container, "button");
    expect(button).toHaveProperty("disabled", true);
    expect(button.title).toBe(reason);
    click(button);
    expect(revert).not.toHaveBeenCalled();
    view.unmount();
  });

  it("reverts when the core says every file is as the suggestion left it", async () => {
    const revert = vi.fn<ReviewApi["revert"]>(() => Promise.resolve(reviewPresentation().detail));
    const { review } = reviewWith("Revertible", revert);
    const view = mount(h(RevertButton, { summary: accepted(), review, busy: false }));
    await settle();
    const button = query(view.container, "button");
    expect(button).toHaveProperty("disabled", false);
    expect(button.textContent.trim()).toBe("Undo");
    click(button);
    await settle();
    expect(revert).toHaveBeenCalledExactlyOnceWith("p1");
    view.unmount();
  });

  it("shares one answer per suggestion and asks again when a file of its specification changes", async () => {
    const { review, asked, cache } = reviewWith("Revertible");
    const release = review.attach();
    await settle();
    const view = mount(
      h("div", null, [
        h(RevertButton, { key: "card", summary: accepted(), review, busy: false }),
        h(RevertButton, { key: "history", summary: accepted(), review, busy: false }),
      ]),
    );
    await settle();
    expect(asked).toHaveBeenCalledTimes(1);

    await act(async () => {
      cache.apply([
        {
          sequence: 1,
          kind: { DocumentChanged: { specification_id: "spec", relative_path: "design.md", revision: "2" } },
        },
      ]);
      await Promise.resolve();
    });
    expect(asked).toHaveBeenCalledTimes(2);
    view.unmount();
    release();
  });
});

describe("a discussion's Revert", () => {
  it("shows the core's refusal as the suggestion's failure and reads nothing as reverted", async () => {
    const refusal = new CommandError({
      kind: "workbench",
      failure: {
        code: "conflict",
        message: "Can’t undo: design.md changed after this was applied",
        store_refusal: null,
      },
    });
    const { review } = reviewWith(
      { Changed: { files: ["design.md"] } },
      vi.fn(() => Promise.reject(refusal)),
    );
    expect(await review.revert("p1")).toBe(false);
    expect(review.getSnapshot().failure).toEqual({
      proposalId: "p1",
      message: expect.stringContaining("design.md changed after this was applied") as string,
    });
    expect(review.getSnapshot().deciding).toBeNull();
  });

  it("reads the suggestion again after a revert, so it reads Undone", async () => {
    const presentation = reviewPresentation();
    const accepted = {
      ...presentation,
      detail: {
        ...presentation.detail,
        summary: { ...presentation.detail.summary, status: "Accepted" as const },
      },
    };
    const reverted = {
      ...accepted,
      detail: { ...accepted.detail, summary: { ...accepted.detail.summary, reverted_by: "p2" } },
    };
    let current = accepted;
    const api: ReviewApi = {
      list: () => Promise.resolve([reviewRow(current)]),
      latest: () => Promise.resolve(null),
      presentation: () => Promise.resolve(current),
      decide: () => Promise.resolve(current.detail),
      revertibility: () => Promise.resolve("Revertible"),
      revert: () => {
        current = reverted;
        return Promise.resolve(reverted.detail);
      },
      undo: () => Promise.reject(new Error("Undo is not used by this test.")),
    };
    const review = new DiscussionReview("c1", new EntityCache(), api);
    review.want("p1");
    await settle();
    expect(review.getSnapshot().presentations.get("p1")?.detail.summary.reverted_by).toBeUndefined();

    expect(await review.revert("p1")).toBe(true);

    expect(
      proposalStateLabel(
        review.getSnapshot().presentations.get("p1")?.detail.summary ?? accepted.detail.summary,
      ),
    ).toBe("Undone");
  });
});

describe("an applied change's card", () => {
  it("is read again when the discussion changes until someone wrote after it, so it folds as the chat moves on", async () => {
    const presentation = reviewPresentation();
    const applied = {
      ...presentation,
      detail: {
        ...presentation.detail,
        summary: { ...presentation.detail.summary, status: "Accepted" as const },
      },
    };
    let current = applied;
    const read = vi.fn<ReviewApi["presentation"]>(() => Promise.resolve(current));
    const api: ReviewApi = {
      list: () => Promise.resolve([reviewRow(current)]),
      latest: () => Promise.resolve(null),
      presentation: read,
      decide: () => Promise.resolve(current.detail),
      revertibility: () => Promise.resolve("Revertible"),
      revert: () => Promise.resolve(current.detail),
      undo: () => Promise.reject(new Error("Undo is not used by this test.")),
    };
    const cache = new EntityCache();
    const review = new DiscussionReview("c1", cache, api);
    const release = review.attach();
    review.want("p1");
    await settle();
    const folded = () => review.getSnapshot().presentations.get("p1")?.transcript.starts_collapsed;
    expect(folded()).toBe(false);

    current = {
      ...applied,
      transcript: { ...applied.transcript, has_following_person_message: true, starts_collapsed: true },
    };
    // A change elsewhere (its run) does not read it again.
    const before = read.mock.calls.length;
    await act(async () => {
      cache.apply([{ sequence: 1, kind: { RunChanged: { run_id: "run-p1", version: 2 } } }]);
      await settle();
    });
    expect(read.mock.calls.length).toBe(before);
    await act(async () => {
      cache.apply([{ sequence: 2, kind: { ConversationChanged: { conversation_id: "c1", version: 2 } } }]);
      await settle();
    });
    expect(folded()).toBe(true);

    // Once folded it is not read again for a later message.
    const reads = read.mock.calls.length;
    await act(async () => {
      cache.apply([{ sequence: 3, kind: { ConversationChanged: { conversation_id: "c1", version: 3 } } }]);
      await settle();
    });
    expect(read.mock.calls.length).toBe(reads);
    release();
  });
});

describe("Undo of a change the agent made in place", () => {
  it("says what restoring does to one file, to several and to new ones", () => {
    expect(undoQuestionText(["a.md"], new Set())).toEqual({
      title: "Restore this file too?",
      explanation: "You or another agent may have edited it since. Restoring removes those edits.",
      keep: "Keep it",
      restore: "Restore it",
    });
    expect(undoQuestionText(["a.md", "b.md"], new Set(["b.md", "c.md"]))).toEqual({
      title: "Restore these files too?",
      explanation:
        "You or another agent may have edited them since. Restoring removes those edits and deletes files the agent added: b.md.",
      keep: "Keep them",
      restore: "Restore them",
    });
    expect(undoQuestionText(["b.md"], new Set(["b.md"])).explanation).toBe(
      "You or another agent may have edited it since. Restoring removes those edits and deletes the file, because the agent added it.",
    );
  });

  it("asks what to keep of files edited since the turn, then sends the choice", async () => {
    const presentation = reviewPresentation();
    const undo = vi.fn<ReviewApi["undo"]>((_id, _paths, choices) =>
      Promise.resolve(
        choices.keep_mine.length === 0 && choices.restore.length === 0
          ? { kind: "Changed" as const, files: ["design.md"] }
          : { kind: "Undone" as const, undo: presentation.detail },
      ),
    );
    const api: ReviewApi = {
      list: () => Promise.resolve([reviewRow(presentation)]),
      latest: () => Promise.resolve(null),
      presentation: () => Promise.resolve(presentation),
      decide: () => Promise.resolve(presentation.detail),
      revertibility: () => Promise.resolve("Revertible"),
      revert: () => Promise.reject(new Error("Revert is not used by this test.")),
      undo,
    };
    const review = new DiscussionReview("c1", new EntityCache(), api);
    const asker = Symbol("card");

    expect(await review.undo("p1", [], asker)).toBe(false);
    expect(review.getSnapshot().undoQuestion).toMatchObject({
      proposalId: "p1",
      files: ["design.md"],
      asker,
    });

    expect(await review.answerUndo("keep")).toBe(true);
    expect(undo).toHaveBeenLastCalledWith("p1", [], { keep_mine: ["design.md"], restore: [] });
    expect(review.getSnapshot().undoQuestion).toBeNull();
  });
});
