import { describe, expect, it } from "vitest";

import type { DiscussionSummary } from "../../generated/bindings";
import { personColor } from "../collaboration/personColor";
import type { AnchoredSpan } from "./anchoredSpans";
import { discussionPins } from "./discussionPins";

const summary = (overrides: Partial<DiscussionSummary>): DiscussionSummary => ({
  id: "c1",
  specification_id: "s",
  project_id: null,
  scope: "Inline",
  visibility: "Everyone",
  may_delete: true,
  title: "Paging",
  ordinal: 1,
  message_version: 1,
  resolution_version: 0,
  read_message_version: 1,
  resolved: false,
  latest_message_ordinal: 1,
  is_unread: false,
  has_unread_agent_reply: false,
  last_activity_at: null,
  preview: null,
  starter: null,
  attention: null,
  group: "Recent",
  design_request: null,
  side_chat_parent: null,
  is_fork: false,
  ...overrides,
});

const passage = (id: string): AnchoredSpan => ({
  id,
  startSpan: 0,
  endSpan: 1,
  range: { startSpan: 0, startOffset: 2, endSpan: 1, endOffset: 3 },
});

describe("discussionPins", () => {
  it("pins each passage with its discussion's state and title, a draft as a draft", () => {
    const pins = discussionPins(
      [
        { anchored: passage("needs"), summary: summary({ group: "NeedsInput" }) },
        { anchored: passage("review"), summary: summary({ group: "ReadyForReview" }) },
        { anchored: passage("open"), summary: summary({}) },
        { anchored: passage("draft"), summary: null },
      ],
      null,
      null,
    );
    expect(pins.map(({ markerID, state, label }) => ({ markerID, state, label }))).toEqual([
      { markerID: "needs", state: "needsYou", label: "Paging" },
      { markerID: "review", state: "review", label: "Paging" },
      { markerID: "open", state: "open", label: "Paging" },
      { markerID: "draft", state: "draft", label: "Draft discussion" },
    ]);
    expect(pins[0]?.range).toEqual(passage("needs").range);
    expect(pins[0]?.initials).toBeNull();
  });

  it("leaves out resolved discussions", () => {
    expect(
      discussionPins(
        [{ anchored: passage("done"), summary: summary({ resolved: true, group: null }) }],
        null,
        null,
      ),
    ).toEqual([]);
  });

  it("shows who started a discussion: a peer always, the person only while collaborating", () => {
    const ana = summary({
      starter: { id: "ana", label: "Ana Petrović", is_self: false, pin: "a".repeat(64) },
    });
    const own = summary({ starter: { id: "self", label: "", is_self: true, pin: null } });
    const pinned = [
      { anchored: passage("peer"), summary: ana },
      { anchored: passage("own"), summary: own },
      { anchored: passage("draft"), summary: null },
    ];
    expect(discussionPins(pinned, null, null).map((pin) => pin.initials)).toEqual(["AP", null, null]);
    expect(discussionPins(pinned, "Alex Example", null).map((pin) => pin.initials)).toEqual(["AP", "AE", null]);
  });

  it("colours a pin as its starter is coloured elsewhere", () => {
    const ana = summary({
      starter: { id: "ana", label: "Ana Petrović", is_self: false, pin: "a".repeat(64) },
    });
    const own = summary({ starter: { id: "self", label: "", is_self: true, pin: null } });
    const pinned = [
      { anchored: passage("peer"), summary: ana },
      { anchored: passage("own"), summary: own },
      { anchored: passage("draft"), summary: null },
    ];
    const ownPin = "b".repeat(64);
    expect(discussionPins(pinned, "Alex Example", ownPin).map((pin) => pin.color)).toEqual([
      personColor("a".repeat(64)),
      personColor(ownPin),
      null,
    ]);
    expect(discussionPins(pinned, null, ownPin).map((pin) => pin.color)).toEqual([
      personColor("a".repeat(64)),
      null,
      null,
    ]);
  });
});
