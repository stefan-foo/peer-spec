// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import type { Message } from "../../generated/bindings";
import { transcriptMarkup } from "../discussions/transcriptMarkup";
import { reviewPresentation, reviewRow } from "./reviewFixtures";
import { transcriptSlots } from "./transcriptSlots";

const message = (id: string, ordinal: number, html: string, human = false): Message => ({
  id,
  ordinal,
  html,
  conversation_id: "c1",
  version: 1,
  body: "Message",
  actor: human ? "local-human" : "codex:gpt",
  author: human ? "LocalHuman" : { Provider: { provider: "codex", model: "gpt" } },
  person: { id: "self", label: "", is_self: true, pin: null },
  sync: "Committed",
  addressed: null,
  agent_request: null,
  replies_to: null,
  suggested_replies: [],
  recorded_at: "2026-10-13T10:00:00Z",
  attachments: [],
  design_pictures: [],
  second_agent: false,
  excerpt_replies: [],
  viewer_contexts: [],
  side_chats: [],
});

function row(id: string, messageId: string, status: "Pending" | "Accepted" | "Rejected" = "Pending") {
  const presentation = reviewPresentation(id);
  return { ...reviewRow(presentation), placement_message_id: messageId, status };
}

const placementOf = (proposal: ReturnType<typeof row>) => proposal.placement_message_id;

describe("proposal transcript placement", () => {
  it("keeps accepted and rejected versions at their original replies after conversation continues", () => {
    const messages = [
      message("answer-1", 1, '<p data-ps-source="0">First answer</p>'),
      message("follow-up", 2, '<p data-ps-source="0">Continue</p>', true),
      message("answer-2", 3, '<p data-ps-source="1">Second answer</p>'),
    ];
    const rows = [
      row("accepted", "answer-1", "Accepted"),
      row("rejected", "answer-1", "Rejected"),
      row("pending", "answer-2"),
    ];
    const placement = transcriptSlots(messages, rows, placementOf);
    expect(
      placement.placed.map(({ item: proposal, spanIndex }) => [
        proposal.proposal_id,
        proposal.status,
        spanIndex,
      ]),
    ).toEqual([
      ["accepted", "Accepted", 2],
      ["rejected", "Rejected", 2],
      ["pending", "Pending", 3],
    ]);
    const root = document.createElement("div");
    root.innerHTML = transcriptMarkup(messages, new Map(), placement.spans);
    expect(root.querySelector('article[data-ps-source="2"]')?.textContent).toContain("First answer");
    expect(root.querySelector('article[data-ps-source="2"]')?.nextElementSibling?.textContent).toContain(
      "Continue",
    );
    expect(root.querySelector('article[data-ps-source="3"]')?.textContent).toContain("Second answer");
    expect(root.querySelectorAll('[data-ps-source="2"]')).toHaveLength(1);
    expect(placement.unplaced).toEqual([]);
  });

  it("keeps a message's span from an earlier placement and continues after the spans taken", () => {
    const messages = [message("m1", 1, "<p>One</p>", true), message("m2", 2, "<p>Two</p>", true)];
    const byId = (id: string) => id;
    const placement = transcriptSlots(messages, ["m1", "m2"], byId, 5, new Map([["m2", 7]]));
    expect(placement.placed.map(({ item, spanIndex }) => [item, spanIndex])).toEqual([
      ["m1", 8],
      ["m2", 7],
    ]);
    expect(placement.spans).toEqual(
      new Map([
        ["m2", 7],
        ["m1", 8],
      ]),
    );
    const full = transcriptSlots(messages, ["m1", "m2"], byId, 0, new Map(), Number.MAX_SAFE_INTEGER / 4);
    expect(full.placed).toEqual([]);
    expect(full.unplaced).toEqual(["m1", "m2"]);
  });

  it("retains missing-message and renderer-bound overflow records in accessible history", () => {
    const messages = [message("answer", 1, '<p data-ps-source="65535">Answer</p>')];
    const missing = row("missing", "not-loaded");
    const overflow = row("overflow", "answer");
    expect(transcriptSlots(messages, [missing, overflow], placementOf).unplaced).toEqual([missing, overflow]);
    const bounded = transcriptSlots(
      [message("answer", 1, "<p>Answer</p>")],
      Array.from({ length: 65 }, (_, index) => row(`p${String(index)}`, "answer")),
      placementOf,
    );
    expect(bounded.placed).toHaveLength(64);
    expect(bounded.unplaced.map((proposal) => proposal.proposal_id)).toEqual(["p64"]);
  });
});
