import { describe, expect, it } from "vitest";

import type { Message } from "../../generated/bindings";
import { workLineModel } from "../agent/workLineModel";
import { messageTimes, syncText, transcriptMarkup, unsentMessages } from "./transcriptMarkup";

const message = (overrides: Partial<Message>): Message => ({
  id: "m1",
  conversation_id: "c1",
  ordinal: 1,
  version: 1,
  body: "Hello",
  html: "<p>Hello</p>",
  actor: "local-human",
  author: "LocalHuman",
  person: { id: "self", label: "", is_self: true, pin: null },
  sync: "Committed",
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
    expect(markup).toContain("<strong>Agent</strong>");
    expect(markup).toContain(">gpt · <");
  });

  it("names another person and another person's agent, and the own agent by itself", () => {
    const anna = { id: "p-anna", label: "Anna", is_self: false, pin: "a".repeat(64) };
    const markup = transcriptMarkup([
      message({ person: anna }),
      message({
        person: anna,
        actor: "codex:gpt",
        author: { Provider: { provider: "codex", model: "gpt" } },
      }),
      message({ actor: "claude:sonnet", author: { Provider: { provider: "claude", model: "sonnet" } } }),
    ]);
    expect(markup).toContain("<strong>Anna</strong>");
    expect(markup).toContain("<strong>Agent · Anna's agent</strong>");
    expect(markup).not.toContain("Claude Code");
    expect(markup).toContain("for Anna");
    expect(markup).toContain("for you");
    // No avatar circle: the who-line is the name and the time, with the model and owner on hover.
    expect(markup).not.toContain("discussion-avatar");
    expect(markup).toContain('title="Agent · sonnet · for you"');
  });

  it("says Sending… while the host has not confirmed a message and Not sent when it refused it", () => {
    const sending = transcriptMarkup([message({ sync: "Pending" })]);
    const refused = transcriptMarkup([message({ sync: "Rejected" })]);
    const confirmed = transcriptMarkup([message({ sync: "Committed" })]);
    expect(sending).toContain("Sending…");
    expect(refused).toContain("Not sent");
    expect(confirmed).not.toContain("Sending…");
    expect(confirmed).not.toContain("Not sent");
    expect(syncText("Committed")).toBeNull();
  });

  it("offers Retry only for the person's own messages that were not sent", () => {
    const anna = { id: "anna", label: "Anna", is_self: false, pin: "a".repeat(64) };
    const unsent = unsentMessages([
      message({ id: "sent" }),
      message({ id: "sending", sync: "Pending" }),
      message({ id: "refused", sync: "Rejected" }),
      message({ id: "agent", sync: "Rejected", author: { Provider: { provider: "codex", model: "gpt" } } }),
      message({ id: "theirs", sync: "Rejected", person: anna }),
    ]);
    expect(unsent.map((entry) => entry.id)).toEqual(["refused", "agent"]);
  });

  it("keeps reported thoughts in order with independently folded command responses", () => {
    const model = workLineModel(
      "Completed",
      [
        {
          kind: "ReasoningSummary",
          label: "Thought",
          detail: "Inspect <requirements>",
          started_at: null,
          ended_at: null,
        },
        {
          kind: "Command",
          label: "cat requirements.md",
          detail: "Exit status: 0",
          started_at: null,
          ended_at: null,
        },
        {
          kind: "ReasoningSummary",
          label: "Thought",
          detail: "Now decide",
          started_at: null,
          ended_at: null,
        },
      ],
      Date.now(),
    );
    const markup = transcriptMarkup(
      [message({ id: "run", author: { Provider: { provider: "codex", model: "gpt" } } })],
      new Date(),
      new Map([["run", model]]),
    );
    expect(markup.indexOf("Inspect &lt;requirements&gt;")).toBeLessThan(
      markup.indexOf("cat requirements.md"),
    );
    expect(markup.indexOf("cat requirements.md")).toBeLessThan(markup.indexOf("Now decide"));
    expect(markup).toContain(
      '<details class="work-response"><summary>Command details</summary><pre>Exit status: 0</pre></details>',
    );
    expect(markup).not.toContain('<span class="work-verb">Thought</span>');
  });

  it("escapes what it adds around the message", () => {
    const markup = transcriptMarkup([
      message({ author: { Provider: { provider: "<img src=x>", model: '"><script>' } } }),
    ]);
    // The provider is named only in Settings; the model is escaped where it is shown.
    expect(markup).not.toContain("<img src=x>");
    expect(markup).not.toContain("img src=x");
    expect(markup).not.toContain("<script>");
    expect(markup).toContain("&quot;&gt;&lt;script&gt;");
  });
});

describe("messageTimes", () => {
  // Local times, so the calendar days do not depend on the machine's time zone.
  const now = new Date(2026, 9, 6, 15, 30);
  const at = (year: number, month: number, day: number, hour: number, minute: number) =>
    new Date(year, month, day, hour, minute).toISOString();
  const time = (hour: number, minute: number) =>
    new Date(2026, 0, 1, hour, minute).toLocaleTimeString(undefined, { timeStyle: "short" });

  it("shows only the time for a message from today", () => {
    expect(messageTimes(at(2026, 9, 6, 9, 5), now).short).toBe(time(9, 5));
  });

  it("adds the day for yesterday and the date for older messages, the year only when it is not this year", () => {
    const yesterday = messageTimes(at(2026, 9, 5, 14, 5), now).short;
    expect(yesterday).toMatch(/^Yesterday /);
    expect(yesterday.endsWith(time(14, 5))).toBe(true);
    const older = messageTimes(at(2026, 8, 3, 14, 5), now).short;
    expect(older).not.toMatch(/2026/);
    expect(older.endsWith(time(14, 5))).toBe(true);
    expect(messageTimes(at(2025, 8, 3, 14, 5), now).short).toMatch(/2025/);
  });

  it("keeps the full timestamp for the tooltip and shows nothing for an unreadable instant", () => {
    expect(messageTimes(at(2026, 9, 6, 9, 5), now).full).toMatch(/2026/);
    expect(messageTimes("not a date", now)).toEqual({ short: "", full: "" });
  });
});
