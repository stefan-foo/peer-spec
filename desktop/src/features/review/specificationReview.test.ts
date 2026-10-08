import { assert, describe, expect, it, vi } from "vitest";

import { EntityCache } from "../../app/entityCache";
import { CommandError } from "../../ipc/host";
import {
  adjacentPassage,
  changeCounts,
  decideSuggestions,
  documentPassages,
  orderedPassages,
  unplacedSuggestions,
} from "./inlineReviewModel";
import { reviewDiscussionPage, reviewDocuments, reviewPresentation, reviewRow } from "./reviewFixtures";
import { ReviewStore, type ReviewApi } from "./reviewStore";
import { SpecificationReview, type SpecificationReviewApi } from "./specificationReview";

function fixture() {
  const cache = new EntityCache();
  let evidence = reviewPresentation();
  const api: ReviewApi = {
    list: vi.fn(() => Promise.resolve([reviewRow(evidence)])),
    latest: vi.fn(() => Promise.resolve(null)),
    presentation: vi.fn(() => Promise.resolve(evidence)),
    decide: vi.fn(() => Promise.resolve(evidence.detail)),
  };
  const reviews = new ReviewStore(cache, api);
  const discovery: SpecificationReviewApi = {
    discussions: vi.fn(() => Promise.resolve(reviewDiscussionPage())),
    documents: vi.fn(() => Promise.resolve(reviewDocuments)),
  };
  const collector = new SpecificationReview("spec", cache, reviews, discovery);
  return {
    cache,
    api,
    reviews,
    discovery,
    collector,
    replace: (next: typeof evidence) => {
      evidence = next;
    },
  };
}

describe("specification review collector", () => {
  it("reads all attention pages, loads only Review discussions, and follows proposal/discussion/document notices", async () => {
    const f = fixture();
    const page = reviewDiscussionPage(["question"]);
    const question = page.items[0];
    assert(question !== undefined);
    question.attention = "Question";
    page.has_more = true;
    page.next_cursor = "next";
    f.discovery.discussions = vi.fn((_id, cursor) =>
      Promise.resolve(cursor === null ? page : reviewDiscussionPage()),
    );
    const collector = new SpecificationReview("spec", f.cache, f.reviews, f.discovery);
    const release = collector.attach();
    await vi.waitFor(() => {
      expect(collector.getSnapshot().suggestions).toHaveLength(1);
    });
    expect(f.api.list).toHaveBeenCalledWith("c1", 0);
    expect(f.api.list).not.toHaveBeenCalledWith("question", 0);
    expect(f.discovery.discussions).toHaveBeenCalledWith("spec", "next");
    for (const kind of [
      { DiscussionGroupChanged: { project_id: "p", specification_id: "spec" } },
      { ConversationChanged: { conversation_id: "c1", version: 2 } },
      { DocumentChanged: { specification_id: "spec", relative_path: "requirements.md", revision: "r2" } },
      { RunChanged: { run_id: "run-p1", version: 2 } },
    ]) {
      const fresh = reviewPresentation();
      fresh.detail.acceptance_digest = JSON.stringify(kind);
      f.replace(fresh);
      f.cache.apply([{ sequence: 1, kind }]);
      await vi.waitFor(() => {
        expect(collector.getSnapshot().suggestions[0]?.presentation.detail.acceptance_digest).toBe(
          fresh.detail.acceptance_digest,
        );
      });
    }
    release();
  });

  it("drops revision-mismatched slots while retaining the unplaced exact-source entry", async () => {
    const f = fixture();
    const release = f.collector.attach();
    await vi.waitFor(() => {
      expect(f.collector.getSnapshot().loading).toBe(false);
    });
    const view = f.collector.getSnapshot();
    const passages = orderedPassages(view.suggestions, view.documents);
    expect(documentPassages(passages, "requirements.md", "r1").placed).toHaveLength(1);
    const stale = documentPassages(passages, "requirements.md", "r2");
    expect(stale.placed).toEqual([]);
    expect(unplacedSuggestions(view.suggestions, "requirements.md", "r2", stale.overflow)).toHaveLength(1);
    release();
  });

  it("follows decisions made by the thread through the shared session", async () => {
    const f = fixture();
    const release = f.collector.attach();
    await vi.waitFor(() => {
      expect(f.collector.getSnapshot().loading).toBe(false);
    });
    const shown = f.collector.getSnapshot().suggestions[0];
    assert(shown !== undefined);
    const accepted = reviewPresentation();
    accepted.detail.summary.status = "Accepted";
    accepted.decisions.reject = { Blocked: { reason: "AlreadyDecided" } };
    f.replace(accepted);
    await shown.review.decide(shown.presentation, { kind: "acceptAll" });
    expect(f.collector.getSnapshot().suggestions).toEqual([]);
    release();
  });
});

describe("review order and decisions", () => {
  it("steps in inventory and span order across documents and retains the exact block evidence", async () => {
    const f = fixture();
    const presentation = reviewPresentation("p1", "c1", [
      { path: "design.md", spans: [6] },
      { path: "requirements.md", spans: [5, 2] },
    ]);
    const entries = [{ review: f.reviews.of("c1"), presentation }];
    const passages = orderedPassages(entries, reviewDocuments);
    expect(passages.map((entry) => [entry.path, entry.passage.span_index])).toEqual([
      ["requirements.md", 2],
      ["requirements.md", 5],
      ["design.md", 6],
    ]);
    const [first, second, third] = passages;
    assert(first !== undefined && second !== undefined && third !== undefined);
    expect(adjacentPassage(passages, second.id, "requirements.md", 1)?.path).toBe("design.md");
    expect(adjacentPassage(passages, third.id, "design.md", -1)?.id).toBe(second.id);
    expect(adjacentPassage(passages, third.id, "design.md", 1)).toBeNull();
    await first.review.decide(first.presentation, {
      kind: "acceptBlock",
      relativePath: first.path,
      blockId: first.passage.block_id,
    });
    expect(f.api.decide).toHaveBeenCalledWith({
      kind: "acceptBlock",
      acceptanceDigest: "acceptance-p1",
      shown: { proposal_id: "p1", group_digest: "group-p1", expected_base_revision: "base-p1" },
      relativePath: "requirements.md",
      blockId: "block-2",
    });
    expect(changeCounts(entries, reviewDocuments)).toEqual([
      { path: "requirements.md", count: 2 },
      { path: "design.md", count: 1 },
    ]);
  });

  it("does not advance the bulk operation after a stale-evidence refusal", async () => {
    const f = fixture();
    f.api.decide = vi.fn(() =>
      Promise.reject(
        new CommandError({
          kind: "workbench",
          failure: { code: "conflict", message: "The evidence changed", store_refusal: null },
        }),
      ),
    );
    const entries = [
      { review: f.reviews.of("c1"), presentation: reviewPresentation() },
      { review: f.reviews.of("c2"), presentation: reviewPresentation("p2", "c2") },
    ];
    expect(await decideSuggestions(entries, "acceptAll")).toBe(false);
    expect(f.api.decide).toHaveBeenCalledTimes(1);
    expect(entries[0]?.review.getSnapshot().failure?.message).toBe(
      "Decision not confirmed: The evidence changed",
    );
  });

  it("keeps complete proposals within the renderer slot limit and routes overflow to exact source", () => {
    const f = fixture();
    const entries = ["p1", "p2"].map((id) => ({
      review: f.reviews.of("c1"),
      presentation: reviewPresentation(id, "c1", [
        { path: "requirements.md", spans: Array.from({ length: 40 }, (_, i) => i) },
      ]),
    }));
    const shown = documentPassages(orderedPassages(entries, reviewDocuments), "requirements.md", "r1");
    expect(shown.placed).toHaveLength(40);
    expect([...shown.overflow]).toEqual(["p2"]);
  });
});
