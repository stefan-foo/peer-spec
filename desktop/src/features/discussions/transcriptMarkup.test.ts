import { describe, expect, it } from "vitest";

import type { Message } from "../../generated/bindings";
import { transcriptMarkup } from "./transcriptMarkup";

const message = (overrides: Partial<Message>): Message => ({
  id: "m1",
  conversation_id: "c1",
  ordinal: 1,
  version: 1,
  body: "Hello",
  html: "<p>Hello</p>",
  actor: "local-human",
  author: "LocalHuman",
  recorded_at: "2026-10-05T10:42:00.000Z",
  ...overrides,
});

describe("transcriptMarkup", () => {
  it("puts every message into one transcript in the given order, with the core's markup as its body", () => {
    const markup = transcriptMarkup([
      message({}),
      message({
        id: "m2",
        ordinal: 2,
        html: "<p>An answer</p>",
        actor: "codex:gpt",
        author: { Provider: { provider: "codex", model: "gpt" } },
      }),
    ]);
    expect(markup.startsWith('<section class="discussion-transcript">')).toBe(true);
    expect(markup.match(/<article class="discussion-message">/g)).toHaveLength(2);
    expect(markup.indexOf("<p>Hello</p>")).toBeLessThan(markup.indexOf("<p>An answer</p>"));
    expect(markup).toContain("<strong>You</strong>");
    expect(markup).toContain("<strong>Codex</strong>");
  });

  it("escapes what it adds around the message", () => {
    const markup = transcriptMarkup([
      message({ author: { Provider: { provider: "<img src=x>", model: '"><script>' } } }),
    ]);
    expect(markup).not.toContain("<img src=x>");
    expect(markup).not.toContain("<script>");
    expect(markup).toContain("&lt;img src=x&gt;");
  });
});
