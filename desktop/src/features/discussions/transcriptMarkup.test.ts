import { describe, expect, it } from "vitest";

import type { Message } from "../../generated/bindings";
import { workLineModel } from "../agent/workLineModel";
import { personColor } from "../collaboration/personColor";
import { addressedLabel, messageTimes, syncText, transcriptMarkup, unsentMessages } from "./transcriptMarkup";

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
  addressed: null,
  agent_request: null,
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
    expect(markup.match(/<article class="discussion-message /g)).toHaveLength(2);
    expect(markup.indexOf("<p>Hello</p>")).toBeLessThan(markup.indexOf("<p>An answer</p>"));
    expect(markup).toContain("<strong>You</strong>");
    expect(markup).toContain("<strong>Agent</strong>");
    expect(markup).toContain('<span class="discussion-message-meta">gpt</span>');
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
    expect(markup).toContain("<strong>Anna's agent</strong>");
    expect(markup).not.toContain("Claude Code");
    expect(markup).not.toContain("codex");
    // The model is in the grey metadata and the header's tooltip.
    expect(markup).toContain('title="Agent · sonnet"');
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

  it("adds the reasoning level after the model of your own agent's answers only (REQ-113.3)", () => {
    const provider = { Provider: { provider: "claude", model: "Opus 5.5" } };
    const markup = transcriptMarkup(
      [
        message({ id: "mine", author: provider }),
        message({
          id: "theirs",
          author: provider,
          person: { id: "p-jana", label: "Jana", is_self: false, pin: "ab".repeat(32) },
        }),
      ],
      new Date(),
      new Map(),
      new Map(),
      false,
      {
        waiting: null,
        reasoning: new Map([
          ["mine", "high"],
          ["theirs", "low"],
        ]),
      },
    );
    expect(markup).toContain('<span class="discussion-message-meta">Opus 5.5 · High</span>');
    expect(markup).toContain('<span class="discussion-message-meta">Opus 5.5</span>');
    expect(markup).not.toContain("Low");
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

describe("transcriptMarkup in a shared specification", () => {
  const pin = "ab".repeat(32);
  const ownPin = "cd".repeat(32);
  const jana = { id: "p-jana", label: "Jana", is_self: false, pin };
  const provider = { Provider: { provider: "codex", model: "gpt" } };
  const articles = (markup: string): string[] => markup.match(/<article [\s\S]*?<\/article>/g) ?? [];
  const render = (messages: Message[], work = new Map<string, ReturnType<typeof workLineModel>>()) =>
    transcriptMarkup(messages, new Date("2026-10-05T12:00:00.000Z"), work, new Map(), true, {
      waiting: null,
      ownPin,
    });

  it("lays people out as bubbles and agent answers as unboxed text with square avatars, SCN-340", () => {
    const [mine, hers, myAgent, herAgent] = articles(
      render([
        message({ id: "mine", recorded_at: "2026-10-05T10:00:00.000Z" }),
        message({ id: "hers", person: jana, recorded_at: "2026-10-05T10:20:00.000Z" }),
        message({ id: "my-agent", author: provider, recorded_at: "2026-10-05T10:40:00.000Z" }),
        message({ id: "her-agent", person: jana, author: provider, recorded_at: "2026-10-05T11:00:00.000Z" }),
      ]),
    ) as [string, string, string, string];
    const colour = `person-${String(personColor(pin))}`;
    expect(mine).toContain(
      `<article class="discussion-message is-own person-${String(personColor(ownPin))}"`,
    );
    expect(mine).not.toContain("discussion-avatar");
    expect(hers).toContain(`class="discussion-message is-person ${colour}"`);
    expect(hers).toContain(
      '<span class="discussion-avatar" aria-hidden="true">J</span><div class="discussion-bubble">',
    );
    expect(hers).toContain("<strong>Jana</strong>");
    expect(myAgent).toContain('class="discussion-message is-agent is-own ');
    expect(myAgent).toContain("<strong>Agent</strong>");
    expect(herAgent).toContain(`class="discussion-message is-agent ${colour}"`);
    expect(herAgent).toContain(
      '<span class="discussion-avatar" aria-hidden="true">›_</span><strong>Jana\'s agent</strong>',
    );
    expect(herAgent).toContain('<span class="discussion-message-meta">gpt</span>');
    // The time is its own element after the message, which the renderer shows only on hover or focus.
    for (const article of [mine, hers, myAgent, herAgent]) {
      expect(article).toMatch(
        /<\/div><span class="discussion-message-time" title="[^"]+">[^<]+<\/span><\/article>$/,
      );
      expect(article).toContain('tabindex="0"');
    }
  });

  it("colours a person from their key pin: always the same, within the palette of eight", () => {
    expect(personColor(pin)).toBe(personColor(pin));
    const indexes = new Set(
      Array.from({ length: 64 }, (_, n) => personColor(n.toString(16).padStart(64, "0"))),
    );
    expect([...indexes].every((index) => Number.isInteger(index) && index >= 0 && index < 8)).toBe(true);
    expect(indexes.size).toBeGreaterThan(4);
  });

  it("groups consecutive messages of one author within a few minutes", () => {
    const at = (minutes: number) => new Date(Date.UTC(2026, 9, 5, 10, minutes)).toISOString();
    const grouped = articles(
      render([
        message({ id: "a", person: jana, recorded_at: at(0) }),
        message({ id: "b", person: jana, recorded_at: at(2) }),
        message({ id: "c", person: jana, recorded_at: at(30) }),
        message({ id: "d", person: jana, author: provider, recorded_at: at(31) }),
        message({ id: "e", recorded_at: at(32) }),
      ]),
    ).map((article) => article.includes("is-continued"));
    expect(grouped).toEqual([false, true, false, false, false]);
  });

  it("opens your own agent's work to its reasoning and gives another agent's as a duration, SCN-341", () => {
    const steps = [
      {
        kind: "ReasoningSummary" as const,
        label: "Thought",
        detail: "Found the list in REQ-012",
        started_at: "2026-10-05T10:00:00.000Z",
        ended_at: "2026-10-05T10:00:03.000Z",
      },
      {
        kind: "Command" as const,
        label: "cat a.md",
        detail: null,
        started_at: "2026-10-05T10:00:03.000Z",
        ended_at: "2026-10-05T10:00:06.000Z",
      },
      {
        kind: "Command" as const,
        label: "cat b.md",
        detail: null,
        started_at: "2026-10-05T10:00:06.000Z",
        ended_at: "2026-10-05T10:00:09.000Z",
      },
    ];
    const model = workLineModel("Completed", steps, Date.now());
    const [own, other] = articles(
      render(
        [message({ id: "own", author: provider }), message({ id: "other", person: jana, author: provider })],
        new Map([
          ["own", model],
          ["other", model],
        ]),
      ),
    ) as [string, string];
    expect(own).toContain("Worked for 9 s · 2 commands");
    expect(own).toContain('<details class="discussion-work-line"');
    expect(own).toContain("Found the list in REQ-012");
    expect(other).toContain('<p class="discussion-worked">Worked for 9 s</p>');
    expect(other).not.toContain("commands");
    expect(other).not.toContain("<details");
    expect(other).not.toContain("Found the list in REQ-012");
    expect(other).not.toContain("cat a.md");
  });

  it("keeps a message the host has not confirmed marked next to its author", () => {
    const [pending] = articles(render([message({ sync: "Pending" })]));
    expect(pending).toContain('<span class="discussion-message-sync"');
    expect(pending).toContain("Sending…");
  });
});

describe("transcriptMarkup in a specification that is not shared", () => {
  it("shows your messages and the agent's without avatars, colours or grouping, SCN-342", () => {
    const provider = { Provider: { provider: "codex", model: "gpt" } };
    const markup = transcriptMarkup([
      message({ id: "a", recorded_at: "2026-10-05T10:00:00.000Z" }),
      message({ id: "b", recorded_at: "2026-10-05T10:01:00.000Z" }),
      message({ id: "c", author: provider, recorded_at: "2026-10-05T10:02:00.000Z" }),
    ]);
    expect(markup).toContain("<strong>Agent</strong>");
    expect(markup).toContain('class="discussion-message is-own"');
    expect(markup).toContain('class="discussion-message is-agent is-own"');
    expect(markup).not.toContain("discussion-avatar");
    expect(markup).not.toMatch(/person-\d/);
    expect(markup).not.toContain("is-continued");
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

describe("markers of messages to an agent (SPEC-018 §4.4)", () => {
  const jana = { id: "p-jana", label: "Jana", is_self: false, pin: "b".repeat(64) };
  const self = { id: "self", label: "", is_self: true, pin: null };
  const now = new Date("2026-10-05T12:00:00.000Z");

  it("starts your own message to your agent with its label, and a plain message with none (SCN-346)", () => {
    const markup = transcriptMarkup(
      [
        message({ addressed: { action: "ask", agent_owner: self } }),
        message({ id: "m2", ordinal: 2, addressed: { action: "edit", agent_owner: self } }),
        message({ id: "m3", ordinal: 3, person: jana, addressed: { action: "ask", agent_owner: jana } }),
        message({ id: "m4", ordinal: 4 }),
      ],
      now,
      new Map(),
      new Map(),
      false,
      { waiting: null },
    );
    expect(markup).toContain(
      '<div class="discussion-bubble"><p class="discussion-addressed">Asked agent</p><header',
    );
    expect(markup).toContain('<p class="discussion-addressed">Edit by agent</p>');
    expect(markup).toContain(`<p class="discussion-addressed">Asked Jana's agent</p>`);
    expect(markup.match(/discussion-addressed/g)).toHaveLength(3);
    expect(transcriptMarkup([message({})], now)).not.toContain("discussion-addressed");
  });

  it("names another person's agent for every reader (SCN-346 peers)", () => {
    expect(addressedLabel("ask", jana)).toBe("Asked Jana's agent");
    expect(addressedLabel("edit", jana)).toBe("Edit by Jana's agent");
    expect(addressedLabel("ask", self)).toBe("Asked agent");
    // Your message to Jana's agent, and Jana's to yours (T9), are named by the agent's owner.
    const markup = transcriptMarkup(
      [
        message({ addressed: { action: "edit", agent_owner: jana } }),
        message({ id: "m2", ordinal: 2, person: jana, addressed: { action: "ask", agent_owner: self } }),
      ],
      now,
    );
    expect(markup).toContain("Edit by Jana's agent");
    expect(markup).toContain('<p class="discussion-addressed">Asked agent</p>');
  });

  it("shows the waiting line where the answer will appear while your agent works (SCN-370)", () => {
    const markup = transcriptMarkup([message({})], now, new Map(), new Map(), false, {
      waiting: { elapsed: "0:12" },
    });
    expect(
      markup.endsWith('<p class="discussion-waiting" role="status">The agent is working… 0:12</p></section>'),
    ).toBe(true);
    const unreported = transcriptMarkup([message({})], now, new Map(), new Map(), false, {
      waiting: { elapsed: null },
    });
    expect(unreported).toContain(">The agent is working…</p>");
  });
});
