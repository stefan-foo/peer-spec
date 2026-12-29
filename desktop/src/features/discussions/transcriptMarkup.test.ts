import { describe, expect, it } from "vitest";

import type { Attachment, ExcerptReply, Message, PersonRef, SideChatLink } from "../../generated/bindings";
import { workLineModel } from "../agent/workLineModel";
import { personColor } from "../collaboration/personColor";
import { suggestedPromptFor } from "./discussionModel";
import {
  addressedLabel,
  advertisedModelNames,
  attachmentsMarkup,
  messageInstant,
  authorModelKey,
  singleImageSize,
  syncText,
  transcriptMarkup,
  transcriptWorkUpdates,
  unsentMessages,
} from "./transcriptMarkup";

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
  replies_to: null,
  suggested_replies: [],
  attachments: [],
  design_pictures: [],
  second_agent: false,
  excerpt_replies: [],
  viewer_contexts: [],
  side_chats: [],
  recorded_at: "2026-10-05T10:42:00.000Z",
  ...overrides,
});

describe("transcriptMarkup", () => {
  it("shows a saved request observation caption beside its actual image", () => {
    const work = workLineModel(
      "Completed",
      [
        {
          kind: "ViewedImage",
          label: "Viewed request snapshot",
          detail: null,
          started_at: "2026-10-05T10:00:00.000Z",
          ended_at: "2026-10-05T10:00:01.000Z",
          picture: {
            screen_path: "list.inventory.json",
            digest: "a".repeat(64),
            media_type: "image/png",
            bytes: 1000,
            width: 800,
            height: 600,
          },
        },
      ],
      Date.now(),
    );
    const html = transcriptMarkup(
      [message({ id: "run", author: { Provider: { provider: "codex", model: "fixture" } } })],
      new Map([["run", work]]),
    );
    expect(html).toContain('class="work-verb">Viewed request snapshot</span>');
    expect(html).toContain(`data-ps-attachment="${"a".repeat(64)}"`);
    expect(html).not.toContain('class="work-verb">Viewed an image</span>');
  });
  it("shows only readable viewer context labels and preserves literal human context-like text", () => {
    const markup = transcriptMarkup(
      [
        message({
          body: "Keep [sel=L17 view=list] in my words",
          html: "<p>Keep [sel=L17 view=list] in my words</p>",
          viewer_contexts: [{ label: "Item <wide> · Stock shelf", relative_path: 'flat".inventory.json' }],
        }),
      ],
      new Map(),
      new Map(),
      false,
    );
    expect(markup).toContain(
      'class="discussion-viewer-context" title="flat&quot;.inventory.json">Item &lt;wide&gt; · Stock shelf</span>',
    );
    expect(markup).toContain("<p>Keep [sel=L17 view=list] in my words</p>");
    expect(markup).not.toContain("box=");
    expect(markup).not.toContain("start_utf16");
  });
  it("keeps early steering separate from the prompt and puts the running status after it", () => {
    const markup = transcriptMarkup(
      [
        message({ id: "prompt" }),
        message({ id: "steer", html: "<p>Check rollback too</p>" }),
        message({ id: "steer-2" }),
      ],
      new Map(),
      new Map(),
      true,
      {
        working: { runId: "live", work: workLineModel("Running", [], Date.now()) },
        steeredMessages: new Map([["live", ["steer-2", "steer"]]]),
      },
    );
    expect(markup).toContain('<article id="message-prompt" class="discussion-message is-own');
    expect(markup).toContain('<article id="message-steer" class="discussion-message is-own');
    expect(markup).toContain('<div class="discussion-message-body"><p>Check rollback too</p></div>');
    expect(markup).not.toContain("is-steering");
    expect(markup).not.toContain("Steered the agent");
    expect(markup.indexOf('id="message-prompt"')).toBeLessThan(markup.indexOf('id="message-steer"'));
    expect(markup.indexOf('id="message-steer"')).toBeLessThan(markup.indexOf('id="message-steer-2"'));
    expect(markup.indexOf('id="message-steer-2"')).toBeLessThan(markup.indexOf('id="work-live"'));
    expect(markup.match(/id="work-live"/g)).toHaveLength(1);
    expect(markup).toContain('<article id="message-steer" class="discussion-message is-own person-');
    expect(markup).not.toMatch(/<article id="message-steer"[^>]*is-continued/);
  });

  it("places commentary and commands around successive steers live and in saved history", () => {
    const at = (seconds: string) => `2026-10-05T10:00:${seconds}.000Z`;
    const step = (kind: "Commentary" | "Command", label: string, start: string | null, end: string) => ({
      id: label,
      kind,
      label,
      detail: null,
      started_at: start === null ? null : at(start),
      ended_at: at(end),
    });
    const steps = [
      step("Commentary", "Original progress", "01", "02"),
      step("Command", "first-command", "03", "07"), // Still running when the first steer arrives.
      step("Commentary", "Progress after first steer", "08", "09"),
      step("Command", "second-command", null, "10"), // Completion-only evidence.
      step("Commentary", "Progress after second steer", "13", "14"),
      step("Command", "third-command", "15", "16"),
    ];
    const messages = [
      message({ id: "prompt", recorded_at: at("00") }),
      message({ id: "steer", recorded_at: at("06") }),
      message({ id: "steer-2", recorded_at: at("12") }),
    ];
    const steeredMessages = new Map([["run", ["steer-2", "steer"]]]);
    const working = { runId: "run", work: workLineModel("Running", steps, Date.now(), "Earlier progress") };
    const active = transcriptMarkup(messages, new Map(), new Map(), false, { working, steeredMessages });
    expect(
      transcriptMarkup(messages, new Map(), new Map(), false, {
        working: { ...working, work: workLineModel("Running", steps, Date.now(), "Later progress") },
        steeredMessages,
      }),
    ).toBe(active);
    expect(active).not.toContain("third-command");
    // The work before a steer is updated in place too, so it does not render the transcript again.
    const updates = transcriptWorkUpdates(new Map(), working, messages, steeredMessages);
    expect(updates.map(({ runId }) => runId)).toEqual(["run:steer", "run:steer-2", "run"]);
    expect(active).toContain('id="work-run:steer"');
    expect(updates[0]?.markup).toContain("first-command");
    expect(updates[1]?.markup).toContain("second-command");
    const update = updates[2];
    expect(update?.markup).toContain("Progress after second steer");
    expect(update?.markup).toContain("third-command");
    expect(update?.markup).not.toContain("first-command");
    expect(update?.markup).not.toContain("second-command");
    const order = (markup: string, ...items: string[]) => {
      let previous = -1;
      for (const item of items) {
        const position = markup.indexOf(item);
        expect(position, item).toBeGreaterThan(previous);
        previous = position;
      }
    };
    const prior = [
      'id="message-prompt"',
      "Original progress",
      "first-command",
      'id="message-steer"',
      "Progress after first steer",
      "second-command",
      'id="message-steer-2"',
    ];
    order(active, ...prior.filter((item) => item.startsWith("id=")), 'id="work-run"', "The agent is cooking");
    const completedMessages = [
      ...messages,
      message({
        id: "run",
        author: { Provider: { provider: "codex", model: "fixture" } },
        html: "<p>Final answer</p>",
      }),
    ];
    const renderCompleted = () =>
      transcriptMarkup(
        completedMessages,
        new Map([["run", workLineModel("Completed", steps, Date.now())]]),
        new Map(),
        false,
        { working: null, steeredMessages },
      );
    const completed = renderCompleted();
    order(
      completed,
      ...prior,
      'id="message-run"',
      "Progress after second steer",
      "third-command",
      "Final answer",
    );
    expect(completed.match(/id="work-run"/g)).toHaveLength(1);
    const answer = completed.slice(completed.indexOf('<article id="message-run"'));
    expect(answer).toContain('<span class="discussion-message-meta">fixture · Worked for 15s</span>');
    expect(answer).not.toContain("discussion-work-status");
  });

  it("keeps the current message above a steer sent after it began", () => {
    const messages = [message({ id: "steer", recorded_at: "2026-10-05T10:00:06.000Z" })];
    const steered = new Map([["run", ["steer"]]]);
    const sections = (started_at: string) => {
      const place = { id: "text-1", position: 0, started_at, html: "<p>Reading the plan</p>" };
      const work = workLineModel(
        "Running",
        [],
        0,
        "Reading",
        null,
        "<p>Reading the plan</p>",
        null,
        null,
        null,
        place,
      );
      return transcriptWorkUpdates(new Map(), { runId: "run", work }, messages, steered)
        .filter(({ markup }) => markup.includes("Reading the plan"))
        .map(({ runId }) => runId);
    };
    expect(sections("2026-10-05T10:00:05.000Z")).toEqual(["run:steer"]);
    expect(sections("2026-10-05T10:00:07.000Z")).toEqual(["run"]);
  });

  it.each(["Failed", "Stopped"] as const)("shows the %s state after steering", (status) => {
    const markup = transcriptMarkup(
      [message({ id: "prompt" }), message({ id: "steer" })],
      new Map(),
      new Map(),
      false,
      {
        working: {
          runId: "run",
          work: workLineModel(status, null, 0, "Partial answer", "Provider failed"),
          actions: ["retry"],
        },
        steeredMessages: new Map([["run", ["steer"]]]),
      },
    );
    expect(markup.indexOf('id="message-steer"')).toBeLessThan(markup.indexOf('id="work-run"'));
    expect(markup.match(/id="work-run"/g)).toHaveLength(1);
    expect(markup).toContain(status === "Failed" ? "action-retry" : "is-stopped");
  });

  it("leaves work in its ordinary position when no confirmed steer is on the loaded page", () => {
    const markup = transcriptMarkup([message({ id: "unrelated" })], new Map(), new Map(), false, {
      working: { runId: "run", work: workLineModel("Running", null, 0) },
      steeredMessages: new Map([["run", ["off-page"]]]),
    });
    expect(markup.indexOf('id="message-unrelated"')).toBeLessThan(markup.indexOf('id="work-run"'));
    expect(markup.match(/id="work-run"/g)).toHaveLength(1);
  });
  it("presents submitted questions as compact disclosures with full escaped questions and answers", () => {
    const markup = transcriptMarkup(
      [message({ html: "<p>Ordinary prompt body</p>" })],
      new Map(),
      new Map(),
      false,
      {
        working: { runId: "resumed", work: workLineModel("Running", [], Date.now()) },
        questionAnswers: new Map([
          [
            "m1",
            [
              {
                header: "Rollback",
                question: "Keep <result> & certainty?",
                answers: ["Use <rollback>", "Keep the history"],
              },
              { header: "", question: "What happens next?", answers: ["Continue"] },
            ],
          ],
        ]),
      },
    );
    expect(markup).toContain("is-question-answers");
    expect(markup).toContain("2 questions answered");
    expect(markup).toContain('<details id="question-answer-m1-0" class="discussion-question-answer">');
    expect(markup).toContain("1 · Rollback");
    expect(markup).toContain("Keep &lt;result&gt; &amp; certainty?");
    expect(markup).toContain("Use &lt;rollback&gt;\nKeep the history");
    expect(markup).toContain("Your answer");
    expect(markup).not.toContain("Ordinary prompt body");
    expect(markup).not.toContain("<rollback>");
    expect(markup).not.toContain(" open");
    expect(markup.indexOf("Keep &lt;result&gt;")).toBeLessThan(markup.indexOf("What happens next?"));
    expect(markup.indexOf('id="work-resumed"')).toBeGreaterThan(markup.indexOf('id="question-answer-m1-1"'));
    expect(markup).toContain("Cooking");
  });

  it("keeps suggested replies out of the answer and offers only the latest own-agent answer's first prompt", () => {
    const answer = message({
      author: { Provider: { provider: "codex", model: "gpt" } },
      suggested_replies: ["Yes, make this change", "Explain the tradeoffs"],
    });
    expect(suggestedPromptFor([answer])).toBe("Yes, make this change");
    const markup = transcriptMarkup([answer]);
    expect(markup).not.toContain("discussion-suggested-repl");
    expect(markup).not.toContain("Yes, make this change");
    expect(markup).toContain("<p>Hello</p>");
    expect(suggestedPromptFor([answer, message({ id: "m2" })])).toBeNull();
    expect(suggestedPromptFor([])).toBeNull();
    expect(suggestedPromptFor([message({})])).toBeNull();
    expect(suggestedPromptFor([{ ...answer, suggested_replies: [] }])).toBeNull();
    expect(
      suggestedPromptFor([{ ...answer, person: { id: "anna", label: "Anna", is_self: false, pin: null } }]),
    ).toBeNull();
  });

  it("offers a fork from every agent's answer, in the threads that can be forked", () => {
    const agent = { Provider: { provider: "codex" as const, model: "gpt" } };
    const other = { id: "p2", label: "Ana", is_self: false, pin: null };
    const messages = [
      message({ id: "q" }),
      message({ id: "a", author: agent }),
      message({ id: "b", author: agent, person: other }),
      message({ id: "app", author: "PeerSpec" }),
    ];
    const offered = (markup: string) =>
      markup
        .split("<article ")
        .filter((article) => article.includes('class="discussion-fork"'))
        .map((article) => /id="message-(\w+)"/.exec(article)?.[1]);
    const markers = { working: null, canFork: true };
    expect(offered(transcriptMarkup(messages, undefined, undefined, false, markers))).toEqual(["a", "b"]);
    expect(offered(transcriptMarkup(messages))).toEqual([]);
  });

  it("says where a fork came from, right after the messages copied from there", () => {
    const messages = [message({ id: "m1" }), message({ id: "m2" }), message({ id: "m3" })];
    const markup = (title: string | null) =>
      transcriptMarkup(messages, undefined, undefined, false, {
        working: null,
        forkedFrom: { conversation_id: "source", title, last_message_id: "m2" },
      });
    const [copied, own] = markup("Ledger <plan>").split('<p class="discussion-fork-origin">');
    expect(copied).toContain('id="message-m2"');
    expect(copied).not.toContain('id="message-m3"');
    expect(own).toContain(
      '<span class="discussion-fork-source">Ledger &lt;plan&gt;</span></p><article id="message-m3"',
    );
    expect(markup(null)).toContain("<span>Forked from a deleted discussion</span>");
    expect(markup(null)).not.toContain("discussion-fork-source");
  });

  it("offers instructions only beside the own agent's message actions", () => {
    const agent = { Provider: { provider: "codex", model: "gpt" } } as const;
    const own = transcriptMarkup([message({ author: agent })]);
    expect(own).toContain('class="discussion-instructions">Instructions sent</span>');
    expect(transcriptMarkup([message({})])).not.toContain('class="discussion-instructions"');
    expect(
      transcriptMarkup([
        message({ author: agent, person: { id: "anna", label: "Anna", is_self: false, pin: null } }),
      ]),
    ).not.toContain('class="discussion-instructions"');
    // A fork's copies have no agent run of their own.
    const fork = transcriptMarkup(
      [message({ id: "copy", author: agent }), message({ id: "new", author: agent })],
      undefined,
      undefined,
      false,
      { working: null, forkedFrom: { conversation_id: "source", title: "Ledger", last_message_id: "copy" } },
    );
    const [copies, later] = fork.split('<p class="discussion-fork-origin">');
    expect(copies).not.toContain('class="discussion-instructions"');
    expect(later).toContain('class="discussion-instructions"');
  });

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
    expect(markup.match(/<article id="message-m\d" class="discussion-message /g)).toHaveLength(2);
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
      new Map([["run", model]]),
    );
    expect(markup.indexOf("Inspect &lt;requirements&gt;")).toBeLessThan(
      markup.indexOf("cat requirements.md"),
    );
    expect(markup.indexOf("cat requirements.md")).toBeLessThan(markup.indexOf("Now decide"));
    expect(markup).toContain(
      '<details class="work-response work-tool"><summary><span>Command</span><small>Completion not reported</small></summary><pre>cat requirements.md\n\nExit status: 0</pre></details>',
    );
    expect(markup).not.toContain('<span class="work-verb">Thought</span>');
  });

  it("groups adjacent internal activity while commentary and notices split the groups", () => {
    const step = (
      kind: "ReasoningSummary" | "Command" | "Commentary" | "Notice" | "Truncated",
      id: string,
    ) => ({
      id,
      kind,
      label: id,
      detail: `Detail ${id}`,
      started_at: null,
      ended_at: null,
    });
    const model = workLineModel(
      "Completed",
      [
        step("ReasoningSummary", "thought-1"),
        step("Command", "command-1"),
        step("Command", "command-2"),
        step("Commentary", "visible-commentary"),
        step("Command", "command-3"),
        step("Notice", "visible-notice"),
        step("ReasoningSummary", "thought-2"),
        step("Truncated", "visible-truncation"),
      ],
      Date.now(),
    );
    const markup = transcriptMarkup(
      [message({ id: "run", author: { Provider: { provider: "codex", model: "gpt" } } })],
      new Map([["run", model]]),
    );
    const groups = markup.match(/<li class="work-group [\s\S]*?<\/ol><\/details><\/li>/g) ?? [];
    expect(groups).toHaveLength(3);
    expect(groups[0]).toContain('class="work-group work-group-thought-1"');
    expect(groups[0]).toContain("3 activities");
    expect(groups[0]?.indexOf("Detail thought-1")).toBeLessThan(groups[0]?.indexOf("command-1") ?? 0);
    expect(groups[0]?.indexOf("command-1")).toBeLessThan(groups[0]?.indexOf("command-2") ?? 0);
    expect(groups[1]).toContain("1 command");
    expect(groups[2]).toContain("1 thought");
    for (const group of groups) {
      expect(group).not.toContain("visible-commentary");
      expect(group).not.toContain("visible-notice");
      expect(group).not.toContain("visible-truncation");
      expect(group).not.toContain(" open");
    }
    expect(markup).toContain("Detail visible-commentary");
    expect(markup).toContain("visible-notice");
    expect(markup).toContain("visible-truncation");
  });

  it("shows a subagent where it was started, outside the groups, while the turn runs and once it settled", () => {
    const step = (kind: "Command" | "Subagent", id: string) => ({
      id,
      kind,
      label: id,
      detail: null,
      started_at: "2026-10-05T10:00:00Z",
      ended_at: "2026-10-05T10:00:41Z",
      subagents:
        kind === "Subagent" ? [{ thread_id: id, status: "Completed" as const, omitted_steps: 2 }] : null,
    });
    const steps = [step("Command", "before"), step("Subagent", "review <1>"), step("Command", "after")];
    const settled = transcriptMarkup(
      [message({ id: "run", author: { Provider: { provider: "codex", model: "gpt" } } })],
      new Map([["run", workLineModel("Completed", steps, 0)]]),
    );
    const order = (markup: string) =>
      [...markup.matchAll(/work-(?:group-(before|after)|step-(review))/g)].map((m) => m[1] ?? m[2]);
    expect(order(settled)).toEqual(["before", "review", "after"]);
    expect(settled).toContain(
      '<span class="work-agent-name">review &lt;1&gt;</span><span class="work-agent-now">Done</span>',
    );
    expect(settled).toContain("2 earlier steps not kept");
    const live = transcriptWorkUpdates(new Map(), {
      runId: "run",
      work: workLineModel("Running", steps, 0),
    })[0];
    expect(order(live?.markup ?? "")).toEqual(["before", "review", "after"]);
  });

  it("never moves the agent's message above work that was already shown below or before it", () => {
    const at = "2026-10-05T10:00:00Z";
    const step = (kind: "Command" | "Subagent" | "Commentary", id: string) => ({
      id,
      kind,
      label: id,
      detail: kind === "Commentary" ? id : null,
      started_at: at,
      ended_at: at,
      subagents: kind === "Subagent" ? [{ thread_id: id, status: "Running" as const }] : null,
    });
    const place = (id: string, position: number) => ({ id, position, html: `<p>${id}</p>` });
    const shown = (steps: ReturnType<typeof step>[], message: ReturnType<typeof place>) => {
      const work = workLineModel(
        "Running",
        steps,
        0,
        message.id,
        null,
        message.html,
        null,
        null,
        null,
        message,
      );
      const markup = transcriptWorkUpdates(new Map(), { runId: "run", work })[0]?.markup ?? "";
      const visible = markup.replace(/<[^>]*>/g, " ");
      return ["reviewer", "first text", "tests", "second text"]
        .filter((text) => visible.includes(text))
        .map((text) => {
          expect(visible.split(text)).toHaveLength(2);
          return { text, index: visible.indexOf(text) };
        })
        .sort((one, other) => one.index - other.index)
        .map(({ text }) => text);
    };
    const reviewer = step("Subagent", "reviewer");
    const tests = step("Command", "tests");
    const first = step("Commentary", "first text");
    // It begins below the subagent, stays there while a command follows, and when it settles.
    expect(shown([reviewer], place("first text", 1))).toEqual(["reviewer", "first text"]);
    expect(shown([reviewer, tests], place("first text", 1))).toEqual(["reviewer", "first text", "tests"]);
    expect(shown([reviewer, first, tests], place("second text", 3))).toEqual([
      "reviewer",
      "first text",
      "tests",
      "second text",
    ]);
    // The steps can arrive before the run that follows them: the message is not shown twice.
    expect(shown([reviewer, first, tests], place("first text", 1))).toEqual([
      "reviewer",
      "first text",
      "tests",
    ]);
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
      new Map(),
      new Map(),
      false,
      {
        working: null,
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

  it("names an answer's model as the picker does, and keeps the stored id of one it no longer advertises", () => {
    const markup = transcriptMarkup(
      [
        message({ id: "known", author: { Provider: { provider: "claude", model: "haiku" } } }),
        message({ id: "gone", author: { Provider: { provider: "claude", model: "retired" } } }),
      ],
      new Map(),
      new Map(),
      false,
      {
        working: null,
        reasoning: new Map([["known", "low"]]),
        modelNames: new Map([[authorModelKey("claude", "haiku"), "Haiku 5.5"]]),
      },
    );
    expect(markup).toContain('<span class="discussion-message-meta">Haiku 5.5 · Low</span>');
    expect(markup).toContain('<span class="discussion-message-meta">retired</span>');
  });

  it("names an answer under the full identifier its alias resolves to", () => {
    const names = advertisedModelNames([
      {
        provider: "claude",
        id: "sonnet",
        display_name: "Sonnet 5.5",
        description: "",
        reasoning_efforts: ["high"],
        default_reasoning_effort: "high",
        image_input: "Supported",
        resolved_id: "claude-sonnet-5-5",
      },
    ]);
    const markup = transcriptMarkup(
      [message({ id: "full", author: { Provider: { provider: "claude", model: "claude-sonnet-5-5" } } })],
      new Map(),
      new Map(),
      false,
      { working: null, modelNames: names },
    );
    expect(markup).toContain('<span class="discussion-message-meta">Sonnet 5.5</span>');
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
    transcriptMarkup(messages, work, new Map(), true, {
      working: null,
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
      `<article id="message-mine" class="discussion-message is-own person-${String(personColor(ownPin))}"`,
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
    // An agent has no avatar; its name says whose it is.
    expect(myAgent).not.toContain("discussion-avatar");
    expect(herAgent).not.toContain("discussion-avatar");
    expect(herAgent).toContain("<header title=\"Jana's agent · gpt\"><strong>Jana's agent</strong>");
    expect(herAgent).toContain('<span class="discussion-message-meta">gpt</span>');
    // The hover row ends the message, after its bubble: the instant, which the renderer words, with its full
    // date as the tooltip. The renderer adds the Copy button, which names the message by its id.
    for (const article of [mine, hers, myAgent, herAgent]) {
      expect(article).toMatch(
        /<\/div><div class="discussion-message-actions"><time class="discussion-message-time" datetime="2026-10-05T1\d:\d\d:00\.000Z" title="[^"]+"><\/time>(?:<span class="discussion-instructions">Instructions sent<\/span>)?<\/div><\/article>$/,
      );
      expect(article).toMatch(/^<article id="message-[a-z-]+" /);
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

  it("folds a settled turn's duration into the name line, beside its inline steps, SCN-341", () => {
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
        ended_at: "2026-10-05T10:01:12.000Z",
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
    expect(own).toContain('<span class="discussion-message-meta">gpt · Worked for 1m 12s</span>');
    expect(own).toContain('<div class="discussion-work" id="work-own"><ol class="discussion-work-steps">');
    expect(own).toContain("Found the list in REQ-012");
    expect(own).not.toContain("Cooking");
    // Even an accidentally supplied peer work model must never expose another person's traces.
    expect(other).toContain('<span class="discussion-message-meta">gpt</span>');
    expect(other).not.toContain("discussion-work");
  });

  it("lists the agent's earlier messages as plain rows between the steps once the turn settled, SPEC-034 D5", () => {
    const at = (second: number) => `2026-10-05T10:00:0${String(second)}.000Z`;
    const steps = [
      {
        kind: "Commentary" as const,
        label: "Agent message",
        detail: "Now check <the> variant.",
        started_at: at(0),
        ended_at: at(0),
      },
      { kind: "FileRead" as const, label: "plan.md", detail: null, started_at: at(1), ended_at: at(2) },
      {
        kind: "Commentary" as const,
        label: "Agent message",
        detail: "Then the room.",
        started_at: at(3),
        ended_at: at(3),
      },
    ];
    const answer = message({ id: "own", author: provider });
    const settled = articles(
      render([answer], new Map([["own", workLineModel("Completed", steps, Date.now())]])),
    )[0];
    expect(settled).toContain(
      '<ol class="discussion-work-steps"><li class="work-commentary"><p class="work-text">Now check &lt;the&gt; variant.</p></li>' +
        '<li class="work-group work-group-index-1"><details class="work-group-details"><summary><span>1 activity</span></summary><ol class="work-group-steps"><li><span class="work-verb">Read</span><code>plan.md</code></li></ol></details></li>' +
        '<li class="work-commentary"><p class="work-text">Then the room.</p></li></ol>',
    );
    // Earlier messages remain between the commands while only the current message streams below.
    const running = workLineModel("Running", steps, Date.now(), "Now checking the last condition.");
    expect(running.steps.map((step) => step.kind)).toEqual(["Commentary", "FileRead", "Commentary"]);
    expect(transcriptWorkUpdates(new Map([["own", running]]), null)[0]?.markup).toContain("work-commentary");
  });

  it("shows a thought and a commentary row as the Markdown the core rendered", () => {
    const at = "2026-10-05T10:00:00.000Z";
    const steps = [
      {
        kind: "ReasoningSummary" as const,
        label: "Thought",
        detail: "**Plan**",
        html: "<p><strong>Plan</strong></p>\n",
        started_at: at,
        ended_at: at,
      },
      {
        kind: "Commentary" as const,
        label: "Agent message",
        detail: "- one",
        html: "<ul>\n<li>one</li>\n</ul>\n",
        started_at: at,
        ended_at: at,
      },
    ];
    const settled = articles(
      render(
        [message({ id: "own", author: provider })],
        new Map([["own", workLineModel("Completed", steps, Date.now())]]),
      ),
    )[0];
    expect(settled).toContain(
      '<li class="work-thought"><div class="work-text"><p><strong>Plan</strong></p>\n</div></li></ol></details></li>' +
        '<li class="work-commentary"><div class="work-text"><ul>\n<li>one</li>\n</ul>\n</div></li>',
    );
  });

  it("keeps a settled turn without a reported duration to the model", () => {
    const model = workLineModel(
      "Completed",
      [{ kind: "Command" as const, label: "ls", detail: null, started_at: null, ended_at: null }],
      Date.now(),
    );
    const [own] = articles(render([message({ id: "own", author: provider })], new Map([["own", model]])));
    expect(own).toContain('<span class="discussion-message-meta">gpt</span>');
  });

  it("keeps a message the host has not confirmed marked next to its author", () => {
    const [pending] = articles(render([message({ sync: "Pending" })]));
    expect(pending).toContain('<span class="discussion-message-sync"');
    expect(pending).toContain("Sending…");
  });
});

describe("transcriptMarkup in a specification that is not shared", () => {
  it("keeps another person's avatar and author grouping after sharing ends", () => {
    const person = { id: "Blair", label: "Blair", is_self: false, pin: "ab".repeat(32) };
    const markup = transcriptMarkup([
      message({ id: "mine" }),
      message({ id: "peer", person, recorded_at: "2026-10-05T10:43:00.000Z" }),
      message({ id: "peer-next", person, recorded_at: "2026-10-05T10:44:00.000Z" }),
    ]);
    expect(markup).toContain('<span class="discussion-avatar" aria-hidden="true">B</span>');
    expect(markup).toContain(`is-person person-${String(personColor(person.pin))}`);
    expect(markup).toContain("is-continued");
    expect(markup).toContain("<strong>Blair</strong>");
  });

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

describe("messageInstant", () => {
  it("keeps the instant for the renderer and the full date and time for the tooltip", () => {
    const instant = messageInstant("2026-10-05T12:42:00+02:00");
    expect(instant?.datetime).toBe("2026-10-05T10:42:00.000Z");
    expect(instant?.full).toMatch(/2026/);
  });

  it("gives no time for an instant that cannot be read, and the message keeps an empty hover row", () => {
    expect(messageInstant("not a date")).toBeNull();
    expect(transcriptMarkup([message({ recorded_at: "not a date" })])).toContain(
      '<div class="discussion-message-actions"></div></article>',
    );
  });
});

describe("markers of messages to an agent (SPEC-018 §4.4)", () => {
  const jana = { id: "p-jana", label: "Jana", is_self: false, pin: "b".repeat(64) };
  const self = { id: "self", label: "", is_self: true, pin: null };

  it("ends the name line of a message to an agent with its label, and a plain message with none (SCN-346)", () => {
    const markup = transcriptMarkup(
      [
        message({ addressed: { action: "ask", agent_owner: self } }),
        message({ id: "m2", ordinal: 2, addressed: { action: "edit", agent_owner: self } }),
        message({ id: "m3", ordinal: 3, person: jana, addressed: { action: "ask", agent_owner: jana } }),
        message({ id: "m4", ordinal: 4 }),
      ],
      new Map(),
      new Map(),
      false,
      { working: null },
    );
    // One wording for asking and editing: what the agent does is its own choice (SPEC-020 D5).
    expect(markup.match(/<span class="discussion-addressed">to your agent<\/span><\/header>/g)).toHaveLength(
      2,
    );
    expect(markup).toContain(`<span class="discussion-addressed">to Jana's agent</span></header>`);
    expect(markup.match(/discussion-addressed/g)).toHaveLength(3);
    expect(transcriptMarkup([message({})])).not.toContain("discussion-addressed");
  });

  it("words the label for the reader: your agent, or the owner's (REQ-129.4)", () => {
    expect(addressedLabel(jana)).toBe("to Jana's agent");
    expect(addressedLabel(self)).toBe("to your agent");
    // Your message to Jana's agent, and Jana's to yours, are named by the agent's owner as you see them.
    const markup = transcriptMarkup([
      message({ addressed: { action: "edit", agent_owner: jana } }),
      message({ id: "m2", ordinal: 2, person: jana, addressed: { action: "ask", agent_owner: self } }),
    ]);
    expect(markup).toContain(`<span class="discussion-addressed">to Jana's agent</span></header>`);
    expect(markup).toContain('<span class="discussion-addressed">to your agent</span></header>');
  });

  it("says whom an agent answer replies to in a shared discussion, you for the reader (SPEC-020 D11, SCN-394)", () => {
    const answer = (id: string, ordinal: number, repliesTo: string, owner: PersonRef = self) =>
      message({
        id,
        ordinal,
        person: owner,
        actor: "codex:gpt",
        author: { Provider: { provider: "codex", model: "gpt" } },
        replies_to: repliesTo,
      });
    const messages = [
      message({ id: "q1", person: jana, addressed: { action: "ask", agent_owner: self } }),
      answer("a1", 2, "q1"),
      message({ id: "q2", ordinal: 3, addressed: { action: "ask", agent_owner: jana } }),
      answer("a2", 4, "q2", jana),
    ];
    const shared = transcriptMarkup(messages, new Map(), new Map(), true, { working: null });
    expect(shared).toContain(
      '<strong>Agent</strong><span class="discussion-replying">Replying to Jana</span>',
    );
    expect(shared).toContain(
      `<strong>Jana's agent</strong><span class="discussion-replying">Replying to you</span>`,
    );
    // Sharing ending does not erase the participants or whom these answers replied to.
    const historical = transcriptMarkup(messages);
    expect(historical).toContain('class="discussion-avatar"');
    expect(historical).toContain('class="discussion-replying">Replying to Jana</span>');
    expect(historical).toContain('class="discussion-replying">Replying to you</span>');
    // A genuinely solo thread still omits the redundant reply label.
    expect(transcriptMarkup([message({ id: "solo" }), answer("solo-answer", 2, "solo")])).not.toContain(
      "discussion-replying",
    );
    expect(shared.match(/discussion-replying/g)).toHaveLength(2);
  });

  it("shows the running disclosure below the agent's name where the answer will appear (SCN-370)", () => {
    const steps = [
      {
        kind: "Command" as const,
        label: "cat a.md",
        detail: null,
        started_at: "2026-10-05T10:00:00.000Z",
        ended_at: null,
      },
    ];
    const working = {
      runId: "run-1",
      work: workLineModel(
        "Running",
        steps,
        Date.parse("2026-10-05T10:00:42Z"),
        "I’ll inspect <the file>.",
        null,
        "<p>I’ll inspect &lt;the file&gt;.</p>",
      ),
    };
    const markup = transcriptMarkup([message({})], new Map(), new Map(), false, { working });
    expect(markup).toContain(
      '<header><strong>Agent</strong></header><div class="discussion-message-body"><div class="discussion-work is-running" id="work-run-1"><p class="discussion-work-summary">',
    );
    const [update] = transcriptWorkUpdates(new Map(), working);
    expect(update?.markup).toContain(
      '<span class="discussion-work-status"><span class="discussion-work-label">Cooking…</span> ' +
        '<time class="discussion-work-clock" datetime="2026-10-05T10:00:00.000Z" aria-hidden="true"></time></span></p>',
    );
    expect(markup).toContain('<span class="visually-hidden" role="status">The agent is cooking</span>');
    expect(markup).toContain('<div class="discussion-work is-running" id="work-run-1">');
    expect(update?.markup).toContain("cat a.md");
    expect(update?.markup).toContain(
      '</ol></div><div class="discussion-work-interim"><p>I’ll inspect &lt;the file&gt;.</p></div>',
    );
    expect(markup).not.toContain("cat a.md");
    expect(markup).not.toContain("discussion-work-interim");
    expect(markup.match(/Cooking…/g)).toHaveLength(1);
    // The provider is still starting the turn: the line says so and has no clock to count from.
    const early = transcriptMarkup([message({})], new Map(), new Map(), false, {
      working: { runId: "run-1", work: workLineModel("Preparing", null, 0) },
    });
    expect(early).toContain("Preparing agent session…");
    expect(early).not.toContain("Cooking…");
    expect(early).not.toContain("discussion-work-clock");
    expect(markup).toBe(
      early
        .replace("Preparing agent session…", "Cooking…")
        .replace("Preparing agent session", "The agent is cooking"),
    );
    const named = transcriptMarkup([], new Map(), new Map(), false, {
      working: { runId: "run-1", work: workLineModel("Preparing", null, 0, "", null, null, null, "claude") },
    });
    expect(named).toContain('class="discussion-work-label">Preparing Claude Code session…</span>');
    expect(named).toContain('role="status">Preparing Claude Code session</span>');
    expect(named).not.toContain("discussion-work-clock");
    // An automatic fix of a validator's problems says so instead of cooking (SPEC-031 D44).
    const fixing = transcriptMarkup([message({})], new Map(), new Map(), false, {
      working: {
        runId: "run-1",
        work: workLineModel("Running", null, 0, "", null, null, { attempt: 2, limit: 3 }),
      },
    });
    expect(fixing).toContain('<span class="discussion-work-label">Fixing problems (attempt 2 of 3)</span>');
    expect(fixing).toContain(
      '<span class="visually-hidden" role="status">The agent is fixing problems (attempt 2 of 3)</span>',
    );
    expect(fixing).not.toContain("Cooking…");
    // An automatic retry says which attempt it is, without a clock, until it reports work of its own.
    const retry = (reported: typeof steps | null, countingDown: boolean) =>
      transcriptMarkup([message({})], new Map(), new Map(), false, {
        working: {
          runId: "run-1",
          work: workLineModel("Running", reported, 0, "", null, null, null, null, {
            attempt: 11,
            countingDown,
          }),
        },
      });
    for (const retrying of [retry(null, true), retry(null, false), retry(steps, true)]) {
      expect(retrying).toContain('<span class="discussion-work-label">Retrying (attempt 11)</span>');
      expect(retrying).toContain('role="status">Retrying the agent’s turn (attempt 11)</span>');
      expect(retrying).not.toContain("Cooking…");
      expect(retrying).not.toContain("discussion-work-clock");
    }
    expect(retry(steps, false)).toContain("Cooking…");
    // A turn that waits for the person's answer or approval says so and runs no clock.
    const waiting = transcriptMarkup([message({})], new Map(), new Map(), false, {
      working: {
        runId: "run-1",
        work: workLineModel("WaitingForAnswers", steps, Date.parse("2026-10-05T10:00:42Z")),
      },
    });
    expect(waiting).toContain('<span class="discussion-work-label">Waiting for you</span>');
    expect(waiting).toContain(
      '<span class="visually-hidden" role="status">The agent is waiting for you</span>',
    );
    expect(waiting).toContain('<div class="discussion-work is-running is-waiting" id="work-run-1">');
    expect(waiting).not.toContain("Cooking…");
    expect(waiting).not.toContain("discussion-work-clock");
    const nextWork = {
      ...working,
      work: workLineModel(
        "Running",
        [...steps, ...steps.map((step) => ({ ...step, label: "cat b.md" }))],
        Date.now(),
        "More progress.",
        null,
        "<h2>More progress</h2>",
      ),
    };
    expect(transcriptMarkup([message({})], new Map(), new Map(), false, { working: nextWork })).toBe(markup);
    expect(transcriptWorkUpdates(new Map(), nextWork)[0]?.markup).toContain("cat b.md");
    expect(transcriptWorkUpdates(new Map(), nextWork)[0]?.markup).toContain(
      '<div class="discussion-work-interim"><h2>More progress</h2></div>',
    );
  });

  it("turns your agent's turn that failed into the failed state of its work line, where Cooking was", () => {
    const failed = {
      runId: "run-1",
      work: workLineModel("Failed", null, 0, "Preparing response and suggested changes…", "Sign in <again>."),
      actions: ["retry", "openSettings", "dismiss"] as const,
    };
    const markup = transcriptMarkup([message({})], new Map(), new Map(), false, { working: failed });
    expect(markup).toContain(
      '<article class="discussion-message is-agent is-own"><div class="discussion-bubble"><header><strong>Agent</strong></header>' +
        '<div class="discussion-message-body"><div class="discussion-work is-failed" id="work-run-1">' +
        '<p class="discussion-work-summary"><span class="discussion-work-status"><span class="discussion-work-label">Failed</span></span></p>' +
        '<span class="visually-hidden" role="status">The agent’s turn failed</span><ol class="discussion-work-steps">' +
        '<li class="work-failure"><p class="work-text">Sign in &lt;again&gt;.</p><p class="discussion-work-actions">' +
        '<span class="discussion-work-action action-retry">Retry</span>' +
        '<span class="discussion-work-action action-openSettings">Open settings</span>' +
        '<span class="discussion-work-action action-dismiss">Dismiss</span></p></li></ol></div>',
    );
    expect(markup).not.toContain("Cooking");
    expect(markup).not.toContain("Preparing response");
    expect(markup).not.toContain("discussion-message-meta");
    // The failed state is rendered with the transcript, not sent as a live update.
    expect(transcriptWorkUpdates(new Map(), failed)).toEqual([]);
    const withoutRetry = transcriptMarkup([message({})], new Map(), new Map(), false, {
      working: { ...failed, actions: ["openSettings"] },
    });
    expect(withoutRetry).not.toContain("action-retry");
    expect(withoutRetry).not.toContain("action-dismiss");
  });

  it("shows your agent's stopped turn as a neutral line in its article, never as a failure or an empty one", () => {
    const render = (steps: Parameters<typeof workLineModel>[1], now: number) =>
      transcriptMarkup([message({})], new Map(), new Map(), false, {
        working: { runId: "run-1", work: workLineModel("Stopped", steps, now) },
      });
    const without = render(null, 0);
    expect(without).toContain(
      '<article class="discussion-message is-agent is-own"><div class="discussion-bubble"><header><strong>Agent</strong></header>' +
        '<div class="discussion-message-body"><div class="discussion-work is-stopped" id="work-run-1">' +
        '<p class="discussion-work-summary"><span class="discussion-work-status"><span class="discussion-work-label">Stopped</span></span></p>',
    );
    expect(without).not.toContain("is-failed");
    expect(without).not.toContain("work-failure");
    const step = {
      kind: "FileRead" as const,
      label: "a.md",
      detail: null,
      started_at: "2026-10-05T10:00:00.000Z",
      ended_at: "2026-10-05T10:00:41.000Z",
    };
    const stoppedAfterSteps = render([step], 0);
    expect(stoppedAfterSteps).toContain('<span class="discussion-work-label">Stopped after 41s</span>');
    expect(stoppedAfterSteps).toContain("a.md");
    expect(stoppedAfterSteps).not.toContain("is-failed");
  });

  it("keeps a stopped turn's partial answer as escaped paragraphs and line breaks", () => {
    const stopped = transcriptMarkup([message({})], new Map(), new Map(), false, {
      working: {
        runId: "run-1",
        work: workLineModel("Stopped", null, 0, "First <one>\nsecond line\n\nSecond paragraph"),
      },
    });
    expect(stopped).toContain(
      '<div class="discussion-work-interim"><p>First &lt;one&gt;<br>second line</p><p>Second paragraph</p></div>',
    );
  });

  it("keeps the active answer's model on the right and moves only the settled disclosure there", () => {
    const steps = [
      {
        kind: "ReasoningSummary" as const,
        label: "Thinking",
        detail: "Checking the workspace.",
        started_at: "2026-10-05T10:00:00.000Z",
        ended_at: "2026-10-05T10:00:03.000Z",
      },
    ];
    const answer = message({ id: "run", author: { Provider: { provider: "codex", model: "gpt" } } });
    const render = (status: "Running" | "Completed") =>
      transcriptMarkup([answer], new Map([["run", workLineModel(status, steps, Date.now())]]));
    const active = render("Running");
    expect(active).toContain(
      '<strong>Agent</strong><span class="discussion-message-meta">gpt</span></header>',
    );
    expect(active).toContain(
      '<div class="discussion-work is-running" id="work-run"><p class="discussion-work-summary">',
    );
    expect(active.match(/discussion-work-status/g)).toHaveLength(1);
    const completed = render("Completed");
    expect(completed).toContain(
      '<strong>Agent</strong><span class="discussion-message-meta">gpt · Worked for 3s</span></header>',
    );
    expect(completed).not.toContain("discussion-work-summary");
    expect(completed).not.toContain("Cooking…");
  });
});

describe("excerpt replies and side chat links (SPEC-033)", () => {
  const reply = (overrides: Partial<ExcerptReply> = {}): ExcerptReply => ({
    source_message_id: "m0",
    excerpt: "which needs <coffee_machine_drip>",
    note: "Is this in the fixtures?",
    source_withdrawn: false,
    ...overrides,
  });
  const link = (n: number, needsYou = false): SideChatLink => ({
    conversation_id: `side-${String(n)}`,
    title: `Chat ${String(n)} <b>`,
    needs_you: needsYou,
  });

  it("leads a message's text with a quote card and note per excerpt, naming the source message", () => {
    const html = transcriptMarkup([
      message({
        html: "<p>And on CI?</p>",
        excerpt_replies: [reply(), reply({ source_message_id: "m9", excerpt: "second", note: "" })],
      }),
    ]);
    expect(html).toContain(
      '<div class="discussion-message-body"><div class="discussion-excerpt-replies">' +
        '<div class="discussion-excerpt-reply"><div class="discussion-quote-card" data-ps-source-message="m0">' +
        '<span class="quote-excerpt">which needs &lt;coffee_machine_drip&gt;</span></div>' +
        '<p class="discussion-quote-note">Is this in the fixtures?</p></div>',
    );
    // An empty note leaves no note; the cards come before the text.
    expect(html).toContain(
      'data-ps-source-message="m9"><span class="quote-excerpt">second</span></div></div>',
    );
    expect(html.indexOf("discussion-excerpt-replies")).toBeLessThan(html.indexOf("<p>And on CI?</p>"));
    expect(html.match(/discussion-quote-note/g)).toHaveLength(1);
  });

  it("keeps an agent answer's work first, then its quote cards, then its text", () => {
    const html = transcriptMarkup(
      [
        message({
          id: "answer",
          author: { Provider: { provider: "codex", model: "gpt-x" } },
          html: "<p>Answer</p>",
          excerpt_replies: [reply()],
        }),
      ],
      new Map([
        [
          "answer",
          workLineModel(
            "Completed",
            [
              {
                kind: "ReasoningSummary" as const,
                label: "Thought",
                detail: "Found the list",
                started_at: "2026-10-05T10:00:00.000Z",
                ended_at: "2026-10-05T10:00:03.000Z",
              },
            ],
            Date.now(),
          ),
        ],
      ]),
    );
    expect(html).toMatch(
      /discussion-message-body"><div class="discussion-work" id="work-answer">.*<\/div><div class="discussion-excerpt-replies">/,
    );
    expect(html.indexOf("discussion-excerpt-replies")).toBeLessThan(html.indexOf("<p>Answer</p>"));
  });

  it("keeps a withdrawn source's excerpt and note, says so, and does not make it a link (D20)", () => {
    const html = transcriptMarkup([message({ excerpt_replies: [reply({ source_withdrawn: true })] })]);
    expect(html).toContain(
      '<div class="discussion-quote-card is-withdrawn"><span class="quote-excerpt">which needs &lt;coffee_machine_drip&gt;</span>' +
        '<span class="quote-withdrawn">Message withdrawn</span></div><p class="discussion-quote-note">Is this in the fixtures?</p>',
    );
    expect(html).not.toContain("data-ps-source-message");
  });

  it("ends the parent message with one link per side chat, marking the ones that need you", () => {
    const html = transcriptMarkup([message({ side_chats: [link(1), link(2, true)] })]);
    expect(html).toContain(
      '<div class="discussion-side-chats">' +
        '<span class="discussion-side-chat" data-ps-side-chat="side-1" aria-label="Side chat · Chat 1 &lt;b&gt;">' +
        '<span class="side-chat-title">Side chat · Chat 1 &lt;b&gt;</span></span>' +
        '<span class="discussion-side-chat needs-you" data-ps-side-chat="side-2" aria-label="Side chat · Chat 2 &lt;b&gt;, needs you">',
    );
    expect(html).not.toContain("<details");
    expect(html.indexOf("<p>Hello</p>")).toBeLessThan(html.indexOf("discussion-side-chats"));
    expect(transcriptMarkup([message({})])).not.toContain("discussion-side-chats");
  });

  it("shows three links and lists the rest behind 'N more side chats'", () => {
    const four = transcriptMarkup([message({ side_chats: [1, 2, 3, 4].map((n) => link(n)) })]);
    expect(four).toContain(
      '<details class="discussion-side-chats-more" id="side-chats-more-m1"><summary>1 more side chat</summary>',
    );
    const five = transcriptMarkup([message({ side_chats: [1, 2, 3, 4, 5].map((n) => link(n, n === 5)) })]);
    expect(five).toContain('<summary class="needs-you">2 more side chats</summary>');
    const more = five.slice(five.indexOf("<details"));
    expect(more.match(/data-ps-side-chat="side-[45]"/g)).toHaveLength(2);
    expect(five.slice(0, five.indexOf("<details")).match(/<span class="discussion-side-chat/g)).toHaveLength(
      3,
    );
  });
});

describe("attachment markup", () => {
  const picture = (n: number, width: number | null = 800, height: number | null = 600): Attachment => ({
    id: `a${String(n)}`,
    name: `shot-${String(n)}.png`,
    media_type: "image/png",
    bytes: 1000,
    width,
    height,
    digest: n.toString(16).padStart(64, "0"),
  });
  const document = (n: number): Attachment => ({
    id: `f${String(n)}`,
    name: `notes-${String(n)}.txt`,
    media_type: "text/plain",
    bytes: 2_000,
    width: null,
    height: null,
    digest: (n + 100).toString(16).padStart(64, "0"),
  });

  it("fits a single image inside 240 x 180 without enlarging it", () => {
    expect(singleImageSize(640, 400)).toEqual({ width: 240, height: 150 });
    expect(singleImageSize(400, 900)).toEqual({ width: 80, height: 180 });
    expect(singleImageSize(100, 50)).toEqual({ width: 100, height: 50 });
  });

  it("shows four tiles with the rest on the fourth, and positions among all attachments", () => {
    const html = attachmentsMarkup([
      picture(1),
      document(1),
      picture(2),
      picture(3),
      picture(4),
      picture(5),
      picture(6),
    ]);
    expect(html.match(/class="attachment-image"/g)).toHaveLength(4);
    expect(html.match(/attachment-overflow/g)).toHaveLength(1);
    expect(html).toContain(">+3</span>");
    expect(html).toContain('aria-label="Preview 3 images, starting with shot-4.png"');
    // Each tile names its picture by digest; only a lone image carries a size.
    expect(html).toContain(`data-ps-attachment="${picture(4).digest}"`);
    expect(html).not.toContain("data-ps-attachment-size");
    expect(html).not.toContain("is-single");
  });

  it("keeps a lone image's aspect and collapses files past the fourth", () => {
    const single = attachmentsMarkup([picture(1, 640, 400)]);
    expect(single).toContain("attachment-images is-single");
    expect(single).toContain('data-ps-attachment-size="240x150"');
    const files = attachmentsMarkup([1, 2, 3, 4, 5, 6].map(document));
    expect(files.match(/class="attachment-file"/g)).toHaveLength(4);
    // A file chip names its file by digest.
    expect(files).toContain(`data-ps-attachment="${document(1).digest}"`);
    expect(files.match(/attachment-file is-extra/g)).toHaveLength(2);
    expect(files).toContain("<summary>+2 files</summary>");
    expect(attachmentsMarkup([1, 2, 3, 4].map(document))).not.toContain("<details");
  });

  it("shows a file without a recorded pixel size as a chip, and nothing for no attachments", () => {
    const html = attachmentsMarkup([picture(1, null, null)]);
    expect(html).toContain('class="attachment-file"');
    expect(html).not.toContain("attachment-images");
    expect(attachmentsMarkup([])).toBe("");
  });

  it("names a design picture by its screen and says which picture is missing and why (SPEC-024 REQ-183.3, .4)", () => {
    const html = transcriptMarkup([
      message({
        attachments: [picture(1, 393, 852)],
        design_pictures: [
          {
            screen_path: "designs/checkout.html",
            variant: null,
            place: null,
            role: "Request",
            content: { Attached: { attachment_id: "a1" } },
          },
          {
            screen_path: "designs/ride <2>.html",
            variant: null,
            place: null,
            role: "Request",
            content: { Missing: { reason: "the capture failed (simulated)" } },
          },
        ],
      }),
    ]);
    expect(html).toContain(
      'aria-label="Preview picture of designs/checkout.html" title="Picture of designs/checkout.html"',
    );
    expect(html).toContain("No picture of designs/ride &lt;2&gt;.html: the capture failed (simulated)");
  });

  it("shows the screen picture and names the missing close-up of a place on that screen", () => {
    const screen = "designs/ride <2>.html";
    const html = transcriptMarkup([
      message({
        attachments: [picture(1)],
        design_pictures: [
          {
            screen_path: screen,
            variant: null,
            place: null,
            role: "Request",
            content: { Attached: { attachment_id: "a1" } },
          },
          {
            screen_path: screen,
            variant: null,
            place: 1,
            role: "Request",
            content: { Missing: { reason: "the screen was not visible in the window" } },
          },
        ],
      }),
    ]);
    expect(html).toContain('title="Picture of designs/ride &lt;2&gt;.html"');
    expect(html).toContain(
      "No close-up of place 1 on designs/ride &lt;2&gt;.html: there was no visible area to capture",
    );
    expect(html).not.toContain("No picture of designs/ride &lt;2&gt;.html");
  });
});

describe("a discussion with two agents", () => {
  const codex = { Provider: { provider: "codex", model: "astra" } };
  const claude = { Provider: { provider: "claude", model: "opus" } };
  const second = { provider: "claude", model_id: "opus" } as const;
  const modelNames = new Map([
    [authorModelKey("codex", "astra"), "Astra"],
    [authorModelKey("claude", "opus"), "Opus"],
  ]);
  const exchange = [
    message({ id: "p1" }),
    message({ id: "a1", author: codex }),
    message({ id: "g1", author: claude, second_agent: true, replies_to: "a1" }),
    message({ id: "p2", second_agent: true }),
  ];
  const render = (messages: Message[], markers: Partial<Parameters<typeof transcriptMarkup>[4]> = {}) =>
    transcriptMarkup(messages, new Map(), new Map(), true, { working: null, modelNames, ...markers });
  const names = (markup: string) => [...markup.matchAll(/<strong[^>]*>([^<]*)</g)].map((match) => match[1]);

  const article = (markup: string, id: string) =>
    markup.match(new RegExp(`<article id="message-${id}".*?</article>`))?.[0] ?? "";

  it("shows the second agent like another person and leaves the main agent as it is alone", () => {
    const answered = [
      ...exchange,
      message({ id: "g2", author: claude, second_agent: true, replies_to: "p2" }),
      message({ id: "a2", author: codex, replies_to: "g2" }),
    ];
    const work = new Map([["g2", workLineModel("Completed", [], Date.now())]]);
    const markup = transcriptMarkup(answered, work, new Map(), false, {
      working: null,
      second,
      modelNames,
      canFork: true,
    });
    expect(names(markup)).toEqual(["You", "Agent", "Opus", "You", "Opus", "Agent"]);
    const guest = article(markup, "g2");
    expect(guest).toContain('class="discussion-message is-person is-second person-3"');
    expect(guest).toContain('<span class="discussion-avatar" aria-hidden="true">O</span>');
    expect(guest).toContain('<span class="visually-hidden">, second agent</span>');
    expect(guest).toContain("discussion-fork");
    expect(guest).toContain("discussion-instructions");
    expect(guest).not.toContain("discussion-work");
    expect(guest).not.toContain("discussion-addressed");
    expect(guest).not.toContain("discussion-message-meta");
    expect(article(markup, "p2")).toContain('<span class="discussion-addressed">to Opus</span>');
    expect(article(markup, "a2")).toContain("Replying to Opus");
    expect(article(markup, "a1")).toBe(
      article(
        transcriptMarkup(exchange.slice(0, 2), new Map(), new Map(), false, {
          working: null,
          modelNames,
          canFork: true,
        }),
        "a1",
      ),
    );
  });

  it("names who was asked by the answer, then by the run for it, also after another model took the part", () => {
    const now = { provider: "codex", model_id: "astra" } as const;
    const asked = (messages: Message[], markers: Parameters<typeof render>[1]) =>
      article(render(messages, { second: now, ...markers }), "p2").match(
        /discussion-addressed">([^<]*)</,
      )?.[1];
    const failed = {
      runId: "g2",
      model: second,
      work: workLineModel("Failed", [], Date.now(), "", "Out of credit"),
    };
    const other = { Provider: { provider: "codex", model: "astra" } };
    const answer = message({ id: "g2", author: other, second_agent: true, replies_to: "p2" });
    expect(asked([...exchange, answer], { second })).toBe("to Astra");
    expect(asked(exchange, { secondDoing: { doing: "answering", model: second } })).toBe("to Opus");
    expect(asked(exchange, { secondFailed: failed })).toBe("to Opus");
    expect(names(render(exchange, { second: now, secondFailed: failed })).at(-1)).toBe("Opus");
    expect(asked(exchange, { secondDoing: { doing: "reading", model: second } })).toBe("to the second agent");
    expect(asked(exchange, {})).toBe("to the second agent");
  });

  it("says what the second agent does in one line, announced unless it only reads", () => {
    const line = (doing: "reading" | "answering" | "waiting for you") =>
      render(exchange, { second, secondDoing: { doing } }).match(
        /<p class="discussion-second-doing"[^>]*>[^<]*/,
      )?.[0];
    expect(line("reading")).toBe('<p class="discussion-second-doing" aria-live="off">Opus is reading…');
    expect(line("answering")).toBe('<p class="discussion-second-doing" role="status">Opus is answering…');
    expect(render(exchange, { second, secondDoing: { doing: "answering" } })).not.toContain("cooking");
  });

  it("shows its failed answer under the message it was for, and a failed reading at the end", () => {
    const failed = {
      runId: "g2",
      work: workLineModel("Failed", [], Date.now(), "", "Out of credit"),
      actions: ["retry", "dismiss"] as const,
    };
    const later = [...exchange, message({ id: "a2", author: codex })];
    const after = render(later, { second, secondFailed: failed });
    expect(names(after)).toEqual(["You", "Agent", "Opus", "You", "Opus", "Agent"]);
    expect(after).toContain("Out of credit");
    expect(after).toContain("The second agent’s turn failed");
    expect(after).toContain("action-retry");
    expect(after).toContain("action-dismiss");
    const reading = render(later, {
      second,
      secondFailed: { ...failed, actions: ["dismiss"] },
      secondFailedReading: true,
    });
    expect(names(reading)).toEqual(["You", "Agent", "Opus", "You", "Agent", "Opus"]);
  });

  it("keeps the main agent's suggested reply when the second agent writes after it", () => {
    const suggesting = message({ id: "a1", author: codex, suggested_replies: ["Go on"] });
    const heard = message({ id: "g1", author: claude, second_agent: true });
    expect(suggestedPromptFor([suggesting, heard])).toBe(suggestedPromptFor([suggesting]));
  });
});
