import { describe, expect, it } from "vitest";

import type { DiscussionAnchor, DiscussionSummary, Draft } from "../../generated/bindings";
import {
  discussionEntries,
  entryId,
  groupHeadingAt,
  inDocumentOrder,
  inPlace,
  needsYouCountLabel,
  foldSideChats,
  nestSideChats,
  openDiscussionCount,
  sideChatPlace,
} from "./discussionsViewModel";

const summary = (id: string, overrides: Partial<DiscussionSummary> = {}): DiscussionSummary => ({
  id,
  specification_id: "s",
  project_id: null,
  scope: "Global",
  visibility: "Everyone",
  may_delete: true,
  title: id,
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

const draft = (id: string, conversationId: string | null = null): Draft =>
  ({ id, conversation_id: conversationId, scope: "Global" }) as unknown as Draft;

describe("the one list", () => {
  it("lists Needs you, then unposted and open discussions, then Archived, each discussion once", () => {
    const entries = discussionEntries(
      [summary("q", { attention: "Question", scope: "Inline" }), summary("q")],
      [summary("a"), summary("q"), summary("b", { scope: "Inline" })],
      [summary("r", { resolved: true }), summary("a")],
      [draft("d1"), draft("d2", "posted")],
    );
    expect(entries.map((entry) => `${entry.group}:${entryId(entry)}`)).toEqual([
      "needsYou:q",
      "open:draft:d1",
      "open:a",
      "open:b",
      "resolved:r",
    ]);
    expect(entries.map((_entry, index) => groupHeadingAt(entries, index))).toEqual([
      "Needs you",
      "Open",
      null,
      null,
      "Archived",
    ]);
  });

  it("leaves Archived out while it is not shown", () => {
    const entries = discussionEntries([], [summary("a"), summary("b")], null, []);
    expect(entries.map(entryId)).toEqual(["a", "b"]);
    expect(groupHeadingAt(entries, 0)).toBe("Open");
  });

  it("keeps the rows of the chosen place", () => {
    expect(inPlace("all", "Inline", "design.md", "requirements.md")).toBe(true);
    expect(inPlace("specification", "Global", null, "requirements.md")).toBe(true);
    expect(inPlace("specification", "Inline", "requirements.md", "requirements.md")).toBe(false);
    expect(inPlace("document", "Inline", "requirements.md", "requirements.md")).toBe(true);
    expect(inPlace("document", "Inline", "design.md", "requirements.md")).toBe(false);
    expect(inPlace("document", "Inline", null, null)).toBe(false);
    expect(inPlace("document", "Global", null, "requirements.md")).toBe(false);
  });

  it("counts what needs the person for the panel toggle", () => {
    expect(needsYouCountLabel(0, false)).toBeNull();
    expect(needsYouCountLabel(2, false)).toBe("2");
    expect(needsYouCountLabel(50, true)).toBe("50+");
  });

  it("counts the open discussions of the panel's title once each", () => {
    const needs = [summary("q"), summary("p")];
    expect(openDiscussionCount(needs, [summary("p"), summary("a")])).toBe(3);
    expect(openDiscussionCount([], [])).toBe(0);
  });
});

describe("document order", () => {
  const attached = (path: string, firstLine: number, start = firstLine * 10): DiscussionAnchor =>
    ({
      original: { relative_path: path },
      current: {
        Located: {
          Attached: {
            relative_path: path,
            revision: "r",
            range: { start, end: start + 5 },
            lines: { first: firstLine, last: firstLine },
          },
        },
      },
    }) as unknown as DiscussionAnchor;
  const unattached = (path: string): DiscussionAnchor =>
    ({
      original: { relative_path: path },
      current: { Located: { Unattached: "RemovedContent" } },
    }) as unknown as DiscussionAnchor;

  const order = (
    summaries: DiscussionSummary[],
    anchors: Record<string, DiscussionAnchor>,
    paths: string[] = ["requirements.md", "design.md"],
    resolved: DiscussionSummary[] | null = null,
  ) => {
    const entries = discussionEntries([], summaries, resolved, []);
    return inDocumentOrder(entries, (entry) => anchors[entryId(entry)], paths).map(entryId);
  };
  const inline = (id: string) => summary(id, { scope: "Inline" });

  it("puts specification-wide discussions first, then passages by document and line", () => {
    const anchors = {
      a: attached("design.md", 3),
      b: attached("requirements.md", 40),
      c: attached("requirements.md", 7),
    };
    expect(order([inline("a"), inline("b"), summary("g"), inline("c")], anchors)).toEqual([
      "g",
      "c",
      "b",
      "a",
    ]);
  });

  it("follows the switcher order of the documents, then the name of an unlisted one", () => {
    const anchors = {
      a: attached("z.md", 1),
      b: attached("adrs/x.md", 1),
      c: attached("design.md", 9),
    };
    expect(order([inline("a"), inline("b"), inline("c")], anchors, ["design.md", "adrs/x.md"])).toEqual([
      "c",
      "b",
      "a",
    ]);
    expect(order([inline("a"), inline("b")], anchors, [])).toEqual(["b", "a"]);
  });

  it("places an unlocated passage after the located ones of its document, and unread anchors last", () => {
    const anchors = {
      a: unattached("requirements.md"),
      b: attached("requirements.md", 50),
      c: attached("design.md", 1),
    };
    expect(order([inline("a"), inline("b"), inline("c"), inline("d")], anchors)).toEqual([
      "b",
      "a",
      "c",
      "d",
    ]);
  });

  it("keeps the groups and the given order at the same place", () => {
    const anchors = {
      a: attached("design.md", 1),
      b: attached("design.md", 1),
      r: attached("requirements.md", 1),
    };
    const entries = discussionEntries(
      [{ ...inline("a"), attention: "Question" }],
      [summary("g"), inline("b")],
      [{ ...inline("r"), resolved: true }],
      [],
    );
    expect(
      inDocumentOrder(entries, (entry) => anchors[entryId(entry) as keyof typeof anchors], [
        "requirements.md",
        "design.md",
      ]).map(entryId),
    ).toEqual(["a", "g", "b", "r"]);
    expect(order([inline("b"), inline("a")], anchors).join()).toBe("b,a");
  });
});

describe("side chats in the list (SPEC-033 REQ-257)", () => {
  const sideChat = (id: string, parent: string, title: string | null = parent, overrides = {}) =>
    summary(id, {
      side_chat_parent: {
        conversation_id: parent,
        message_id: "m1",
        excerpt: "x",
        parent_title: title,
        parent_author: null,
      },
      ...overrides,
    });
  const shown = (entries: ReturnType<typeof discussionEntries>) =>
    entries.map((entry) => `${entryId(entry)}${entry.depth === 1 ? ">" : ""}`);
  const list = (open: DiscussionSummary[], needsYou: DiscussionSummary[] = [], drafts: Draft[] = []) => {
    const listed = discussionEntries(needsYou, open, null, drafts);
    return { listed, nested: nestSideChats(listed, listed) };
  };

  it("sits indented right below its parent, the newest activity first, when both are in the same group", () => {
    const { nested } = list([
      sideChat("s-new", "p"),
      summary("a"),
      summary("p"),
      sideChat("s-old", "p"),
      summary("b"),
    ]);
    expect(shown(nested)).toEqual(["a", "p", "s-new>", "s-old>", "b"]);
  });

  it("stays a normal row in its own group when the parent is in another group", () => {
    const { nested } = list([summary("p")], [sideChat("s", "p", "Parent", { attention: "Question" })]);
    expect(shown(nested)).toEqual(["s", "p"]);
    expect(nested.map(sideChatPlace)).toEqual(["Side chat of Parent", null]);
  });

  it("stays a normal row when the parent is filtered out, on a later page or deleted", () => {
    const { nested } = list([sideChat("s1", "elsewhere", "Elsewhere"), sideChat("s2", "gone", null)]);
    expect(shown(nested)).toEqual(["s1", "s2"]);
    expect(nested.map(sideChatPlace)).toEqual(["Side chat of Elsewhere", "Side chat · parent deleted"]);
  });

  it("follows its parent in document order, ordered by activity under it", () => {
    const { listed } = list([
      sideChat("s-new", "p"),
      summary("g"),
      summary("p", { scope: "Inline" }),
      sideChat("s-old", "p"),
    ]);
    const byDocument = inDocumentOrder(listed, () => undefined, []);
    // The specification-wide rows come first, the inline parent after them; its side chats are nested by activity.
    expect(shown(nestSideChats(byDocument, listed))).toEqual(["g", "p", "s-new>", "s-old>"]);
  });

  it("nests an unposted side chat under its parent too, and names no place for a nested row", () => {
    const unposted = {
      ...draft("d1"),
      side_chat_parent: {
        conversation_id: "p",
        message_id: "m1",
        excerpt: "x",
        parent_title: "Parent",
        parent_author: null,
      },
    } as Draft;
    const { nested } = list([summary("p")], [], [unposted]);
    expect(shown(nested)).toEqual(["p", "draft:d1>"]);
  });

  it("hides the side chats of a collapsed parent unless one is selected, and marks each branch's last", () => {
    const { nested } = list([
      summary("p"),
      sideChat("s1", "p"),
      sideChat("s2", "p"),
      summary("q"),
      sideChat("t", "q"),
    ]);
    const open = foldSideChats(nested, new Set(), undefined);
    expect(shown(open.entries)).toEqual(["p", "s1>", "s2>", "q", "t>"]);
    expect([...open.sideChatCounts]).toEqual([
      ["p", 2],
      ["q", 1],
    ]);
    expect([...open.lastSideChats]).toEqual(["s2", "t"]);

    const folded = foldSideChats(nested, new Set(["p"]), undefined);
    expect(shown(folded.entries)).toEqual(["p", "q", "t>"]);
    expect(folded.sideChatCounts.get("p")).toBe(2);

    expect(shown(foldSideChats(nested, new Set(["p"]), "s2").entries)).toEqual([
      "p",
      "s1>",
      "s2>",
      "q",
      "t>",
    ]);
  });
});
