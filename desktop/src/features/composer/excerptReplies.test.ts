import { describe, expect, it } from "vitest";

import { excerptRepliesMarkdown, replyLimitReason } from "./excerptReplies";

const reply = (excerpt: string, note: string) => ({
  source_message_id: "m1",
  excerpt,
  note,
  source_withdrawn: false,
});

describe("excerpt replies as Markdown for Copy", () => {
  it("writes each excerpt as a quote followed by its note, before the message text", () => {
    expect(excerptRepliesMarkdown([reply("which needs the cache", "Is this in the fixtures?\n")])).toBe(
      "> which needs the cache\n\nIs this in the fixtures?\n\n",
    );
  });

  it("leaves the note out when it is empty and keeps the order of several", () => {
    expect(excerptRepliesMarkdown([reply("a", ""), reply("b", "why")])).toBe("> a\n\n> b\n\nwhy\n\n");
    expect(excerptRepliesMarkdown([])).toBe("");
  });
});

describe("the limit of excerpt replies", () => {
  it("explains itself only at twenty", () => {
    expect(replyLimitReason(19)).toBeNull();
    expect(replyLimitReason(20)).toMatch(/at most 20/);
  });
});
