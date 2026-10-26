import { describe, expect, it } from "vitest";

import { EntityCache } from "../../app/entityCache";
import type {
  ModelChange,
  ProposalDetail,
  ProposalPresentation,
  ProposalStatus,
} from "../../generated/bindings";
import { CommandError } from "../../ipc/host";
import {
  acceptAllLabel,
  decisionRefusal,
  decisionRequest,
  modelChangesView,
  sourceNotes,
} from "./reviewModel";
import { noRevert } from "./reviewFixtures";
import { DiscussionReview, type ReviewApi } from "./reviewStore";

function detail(status: ProposalStatus = "Pending", acceptedBlocks = 0): ProposalDetail {
  return {
    summary: {
      ordinal: 1,
      proposal_id: "proposal-1",
      predecessor_id: null,
      conversation_id: "conversation-1",
      specification_id: "specification-1",
      run_id: "run-1",
      rationale: "Clarify the scope.",
      group_digest: "group-digest",
      base_revision: "base-revision",
      affected_paths: ["requirements.md"],
      status,
      operation_status: null,
      diagnostic: null,
      after_message_id: "message-1",
    },
    files: [],
    current_files: [],
    acceptance_digest: status === "Pending" ? "acceptance-digest" : null,
    changed_paths: [],
    acceptance_diagnostic: null,
    accepted_block_count: acceptedBlocks,
    exhausted_fix_attempts: null,
    model_changes: [],
  };
}

function presentation(evidence: ProposalDetail = detail()): ProposalPresentation {
  const decided = evidence.summary.status === "Accepted" || evidence.summary.status === "Rejected";
  const available = decided ? { Blocked: { reason: "AlreadyDecided" as const } } : ("Available" as const);
  return {
    detail: evidence,
    decisions: {
      accept_all:
        evidence.acceptance_digest === null && !decided
          ? { Blocked: { reason: "NoCurrentPreview" } }
          : available,
      accept_block: available,
      reject: available,
      refresh: available,
    },
    transcript: {
      after_message_id: "message-1",
      has_following_person_message: false,
      shows_card: false,
      starts_collapsed: false,
      offers_inline_decisions: !decided,
    },
    files: [],
    may_contain_rejected: null,
    overview: null,
    held: null,
    may_decide: true,
  };
}

function failure(code: string, message: string): CommandError {
  return new CommandError({ kind: "workbench", failure: { code, message, store_refusal: null } });
}

describe("decision requests", () => {
  it("bind the exact displayed evidence", () => {
    const shown = {
      proposal_id: "proposal-1",
      group_digest: "group-digest",
      expected_base_revision: "base-revision",
    };
    expect(decisionRequest(presentation(), { kind: "acceptAll" })).toEqual({
      kind: "acceptAll",
      shown,
      acceptanceDigest: "acceptance-digest",
    });
    expect(
      decisionRequest(presentation(), {
        kind: "acceptBlock",
        relativePath: "requirements.md",
        blockId: "b1",
      }),
    ).toEqual({
      kind: "acceptBlock",
      shown,
      acceptanceDigest: "acceptance-digest",
      relativePath: "requirements.md",
      blockId: "b1",
    });
    expect(decisionRequest(presentation(), { kind: "reject" })).toEqual({ kind: "reject", shown });
  });

  it("are not built for a decision the core blocked", () => {
    const decided = presentation(detail("Accepted"));
    expect(decisionRequest(decided, { kind: "reject" })).toBeNull();
    expect(decisionRequest(decided, { kind: "acceptAll" })).toBeNull();
    // No current preview: accepting is blocked, rejecting is not.
    const stale = presentation({ ...detail("Conflicted"), acceptance_digest: null });
    expect(decisionRequest(stale, { kind: "acceptAll" })).toBeNull();
    expect(decisionRequest(stale, { kind: "reject" })).not.toBeNull();
  });
});

describe("decision refusals", () => {
  it("show accepting as unavailable with the core's reason when the platform cannot write (SCN-217)", () => {
    const reason = "Unavailable: The volume does not provide a persistent file identity.";
    expect(decisionRefusal({ kind: "acceptAll" }, "unavailable", reason, detail(), detail())).toEqual({
      failure: null,
      acceptUnavailable: reason,
    });
  });

  it("show nothing when the retained evidence confirms the decision", () => {
    expect(decisionRefusal({ kind: "reject" }, "storage", "lost", detail(), detail("Rejected"))).toEqual({
      failure: null,
      acceptUnavailable: null,
    });
    const block = { kind: "acceptBlock", relativePath: "requirements.md", blockId: "b1" } as const;
    expect(decisionRefusal(block, "storage", "lost", detail(), detail("Pending", 1)).failure).toBeNull();
  });

  it("report any other refusal as not confirmed", () => {
    expect(
      decisionRefusal({ kind: "acceptAll" }, "conflict", "Source changed: refresh", detail(), detail()),
    ).toEqual({
      failure: "Decision not confirmed: Source changed: refresh",
      acceptUnavailable: null,
    });
    expect(
      decisionRefusal({ kind: "reject" }, "unavailable", "Unavailable: closed", detail(), detail()).failure,
    ).toBe("Decision not confirmed: Unavailable: closed");
  });
});

describe("a discussion's review", () => {
  it("keeps accepting unavailable after the core refused it, until the suggestion is refreshed", async () => {
    const sent: string[] = [];
    const api: ReviewApi = {
      list: () => Promise.resolve([]),
      latest: () => Promise.resolve(null),
      presentation: () => Promise.resolve(presentation()),
      ...noRevert,
      decide: (request) => {
        sent.push(request.kind);
        return Promise.reject(failure("unavailable", "Unavailable: exFAT has no persistent file identity."));
      },
    };
    const review = new DiscussionReview("conversation-1", new EntityCache(), api);
    const shown = presentation();

    await review.decide(shown, { kind: "acceptAll" });
    expect(review.getSnapshot().acceptUnavailable.get("proposal-1")).toBe(
      "Unavailable: exFAT has no persistent file identity.",
    );
    expect(review.getSnapshot().failure).toBeNull();

    // Accepting is not sent again; rejecting still is.
    await review.decide(shown, { kind: "acceptBlock", relativePath: "requirements.md", blockId: "b1" });
    await review.decide(shown, { kind: "reject" });
    expect(sent).toEqual(["acceptAll", "reject"]);

    await review.refreshPresentation("proposal-1");
    expect(review.getSnapshot().acceptUnavailable.has("proposal-1")).toBe(false);
  });

  it("keeps a failed re-read after a decision as a read failure and retries it, ignoring older reads", async () => {
    const reads: ((value: ProposalPresentation | PromiseLike<ProposalPresentation>) => void)[] = [];
    let failNext = true;
    const api: ReviewApi = {
      list: () => Promise.resolve([]),
      latest: () => Promise.resolve(null),
      presentation: () =>
        failNext
          ? Promise.reject(failure("storage", "lost"))
          : new Promise<ProposalPresentation>((resolve) => reads.push(resolve)),
      ...noRevert,
      decide: () => Promise.resolve(detail("Rejected")),
    };
    const review = new DiscussionReview("conversation-1", new EntityCache(), api);

    await review.decide(presentation(), { kind: "reject" });
    expect(review.getSnapshot().readFailures.get("proposal-1")).toContain("The decision was recorded");

    failNext = false;
    const first = review.refreshPresentation("proposal-1");
    const second = review.refreshPresentation("proposal-1");
    reads[1]?.(presentation(detail("Rejected")));
    reads[0]?.(presentation(detail("Pending")));
    await Promise.all([first, second]);
    expect(review.getSnapshot().presentations.get("proposal-1")?.detail.summary.status).toBe("Rejected");
    expect(review.getSnapshot().readFailures.has("proposal-1")).toBe(false);
  });
});

describe("acceptAllLabel", () => {
  const withBlocks = (...blocksPerFile: number[]): ProposalDetail => ({
    ...detail(),
    files: blocksPerFile.map((count, index) => ({
      relative_path: `file-${String(index)}.md`,
      kind: "Modified" as const,
      renamed_from: null,
      before_source: "",
      after_source: "",
      after_html: null,
      before_revision: "",
      after_revision: "",
      blocks: Array.from({ length: count }, (_, block) => ({
        id: `b${String(block)}`,
        before_start: 0,
        before_end: 0,
        after_source: "",
        rows: [],
      })),
    })),
  });

  it("names what Accept all takes when it is more than one change", () => {
    expect(acceptAllLabel(withBlocks())).toBe("Accept all");
    expect(acceptAllLabel(withBlocks(1))).toBe("Accept all");
    expect(acceptAllLabel(withBlocks(5))).toBe("Accept all 5 changes");
    expect(acceptAllLabel(withBlocks(4, 0, 8))).toBe("Accept all 12 changes in 2 files");
  });
});

describe("sourceNotes", () => {
  it("says when the agent used every automatic fix of the validators' problems", () => {
    expect(sourceNotes(detail()).fixes).toBeNull();
    const refused = {
      ...detail(),
      acceptance_digest: null,
      acceptance_diagnostic: "Cannot apply this suggestion: Rules check found 1 problem in rules.yaml.",
      exhausted_fix_attempts: 3,
    };
    expect(sourceNotes(refused)).toEqual({
      accepted: null,
      warning: "Cannot apply this suggestion: Rules check found 1 problem in rules.yaml.",
      fixes: "The agent tried 3 times to fix these problems.",
    });
  });
});

describe("modelChangesView", () => {
  const change = (overrides: Partial<ModelChange>): ModelChange => ({
    path: "ordering.demo.yaml",
    group: "Invariants",
    change: "Added",
    element: "Order/EntryHandler",
    id: "total-not-negative",
    text: "total is never negative",
    before: null,
    ...overrides,
  });

  it("shows nothing when no invariant or rule changes", () => {
    expect(modelChangesView([])).toBeNull();
  });

  it("counts each group's changes on one line and lists them under their group", () => {
    const view = modelChangesView([
      change({}),
      change({ group: "Rules", change: "Removed", id: "PriceOrder.unknown-sku", text: "a sku has no price" }),
      change({
        change: "Changed",
        id: "priced-once",
        text: "total is set once",
        before: "total never changes",
      }),
    ]);
    expect(view?.summary).toBe("Invariants: 1 added, 1 changed · Rules: 1 removed");
    expect(
      view?.groups.map(({ group, entries }) => [
        group,
        entries.map(({ label, before, text }) => [label, before, text]),
      ]),
    ).toEqual([
      [
        "Invariants",
        [
          ["Added · Order/EntryHandler · total-not-negative", null, "total is never negative"],
          ["Changed · Order/EntryHandler · priced-once", "total never changes", "total is set once"],
        ],
      ],
      ["Rules", [["Removed · Order/EntryHandler · PriceOrder.unknown-sku", null, "a sku has no price"]]],
    ]);
  });

  it("names the file when the changes are in several files", () => {
    const view = modelChangesView([change({}), change({ path: "billing.demo.yaml", element: "Invoice" })]);
    expect(view?.summary).toBe("Invariants: 2 added");
    expect(view?.groups[0]?.entries.map((entry) => entry.label)).toEqual([
      "Added · ordering.demo.yaml · Order/EntryHandler · total-not-negative",
      "Added · billing.demo.yaml · Invoice · total-not-negative",
    ]);
  });
});
