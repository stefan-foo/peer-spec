// @vitest-environment happy-dom
/**
 * The owner's activity groups, independent command disclosures and live updates. Commentary and
 * failures stay inline, disclosure choices survive refreshes, and the renderer ticks its own clock.
 */
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import purifySource from "../../../../vendor/renderer/vendor/dompurify.js?raw";
import viewportSource from "../../../../renderer/diagram-viewport.js?raw";
import bridgeSource from "../../../../renderer/host-bridge.js?raw";
import rendererSource from "../../../../renderer/renderer.js?raw";
import rendererProtocol from "../../../../renderer/protocol.json";
import type { Message, RunWorkStep } from "../../generated/bindings";
import { workLineModel } from "../agent/workLineModel";
import { transcriptMarkup, transcriptWorkUpdates } from "../discussions/transcriptMarkup";

type RendererWindow = Window & {
  peerSpecProtocol?: unknown;
  peerSpecHost?: unknown;
  peerSpecRender: (
    markup: string,
    generation: string,
    markers: object,
    preservePosition?: boolean,
  ) => Promise<unknown>;
  peerSpecSetDiscussionWork: (runID: string, markup: string, generationID: string) => boolean;
};

const rendererWindow = window as unknown as RendererWindow;

beforeAll(() => {
  document.body.innerHTML = '<main id="document"></main>';
  rendererWindow.peerSpecProtocol = rendererProtocol;
  rendererWindow.peerSpecHost = {
    post: () => undefined,
    assetURL: () => "asset:",
    documentURL: () => "document:",
    citationURL: () => "citation:",
  };
  (0, eval)(purifySource);
  (0, eval)(bridgeSource);
  (0, eval)(viewportSource);
  (0, eval)(rendererSource);
});

afterEach(async () => {
  await rendererWindow.peerSpecRender("", "empty", {});
  vi.useRealTimers();
});

const steps =
  '<ol class="discussion-work-steps"><li><span class="work-verb">Read</span><code>a.md</code></li></ol>';
const article = (inner: string) =>
  `<article class="discussion-message is-agent is-own"><div class="discussion-bubble">${inner}</div></article>`;
const workFragment = (detail = steps, interim: string | null = null, clock = "") =>
  `<div class="discussion-work is-running" id="work-r1"><p class="discussion-work-summary"><span class="discussion-work-status">Cooking… ${clock}</span></p>${detail}</div>` +
  (interim === null ? "" : `<div class="discussion-work-interim"><p>${interim}</p></div>`);
const running = (clock: string) =>
  article(
    `<header><strong>Agent</strong></header>` +
      `<div class="discussion-message-body">${workFragment(steps, null, clock)}</div>`,
  );
const settled = article(
  `<header><strong>Agent</strong><span class="discussion-message-meta">gpt · 1m 12s</span></header>` +
    `<div class="discussion-message-body"><div class="discussion-work" id="work-r1">${steps}</div></div>`,
);
const transcript = (message: string) => `\n<section class="discussion-transcript">${message}</section>`;
const status = () => document.querySelector<HTMLElement>(".discussion-work-status");
const work = () => document.querySelector(".discussion-work");

describe("an agent's inline work", () => {
  it("keeps a failure reason inline through transcript refreshes", async () => {
    await rendererWindow.peerSpecRender(transcript(running("")), "working-before-failure", {});
    const failed = article(
      '<header><strong>Agent</strong></header><div class="discussion-message-body">' +
        '<div class="discussion-work is-failed" id="work-r1"><p class="discussion-work-summary"><span class="discussion-work-status">Failed</span></p>' +
        '<ol class="discussion-work-steps"><li class="work-failure"><p class="work-text">Connection lost</p></li></ol></div></div>',
    );
    await rendererWindow.peerSpecRender(transcript(failed), "failed-after-work", {}, true);
    expect(status()?.textContent).toBe("Failed");
    expect(status()?.matches("[role=button], [tabindex], [aria-expanded]")).toBe(false);
    expect(work()?.textContent).toContain("Connection lost");
    expect(work()?.querySelector(".work-failure")?.closest("details")).toBeNull();
    status()?.click();
    await rendererWindow.peerSpecRender(transcript(failed), "failure-refresh", {}, true);
    expect(work()?.querySelector(".work-failure")?.textContent).toBe("Connection lost");
  });

  it("retains expanded question-answer cards across transcript refreshes and resets them for another document", async () => {
    const card =
      '<details id="question-answer-m1-0" class="discussion-question-answer"><summary>1 · Scope</summary><p>Full question and answer</p></details>';
    await rendererWindow.peerSpecRender(transcript(card), "conversation", {});
    const detail = document.querySelector<HTMLDetailsElement>(".discussion-question-answer");
    expect(detail?.open).toBe(false);
    if (detail === null) throw new Error("The question card was removed by the renderer");
    detail.open = true;
    detail.dispatchEvent(new Event("toggle"));
    detail.querySelector("summary")?.focus();

    await rendererWindow.peerSpecRender(
      transcript(`${card}<p>A new agent reply</p>`),
      "conversation",
      {},
      true,
    );
    expect(document.querySelector<HTMLDetailsElement>(".discussion-question-answer")?.open).toBe(true);
    expect(document.activeElement).toBe(document.querySelector(".discussion-question-answer > summary"));
    await rendererWindow.peerSpecRender(transcript(card), "another-conversation", {}, false);
    expect(document.querySelector<HTMLDetailsElement>(".discussion-question-answer")?.open).toBe(false);
  });

  it("accepts the transcript producer's live work for an unposted agent answer", async () => {
    const model = workLineModel(
      "Running",
      [
        {
          kind: "FileRead",
          label: "requirements.md",
          detail: null,
          started_at: "2026-10-05T10:00:00Z",
          ended_at: null,
        },
      ],
      Date.parse("2026-10-05T10:00:42Z"),
      "Inspecting the passage.",
      null,
      "<p>Inspecting the passage.</p>",
    );
    const working = { runId: "r1", work: model };
    await rendererWindow.peerSpecRender(
      `\n${transcriptMarkup([], new Map(), new Map(), false, { working })}`,
      "produced",
      {},
    );
    for (const update of transcriptWorkUpdates(new Map(), working)) {
      expect(rendererWindow.peerSpecSetDiscussionWork(update.runId, update.markup, "produced")).toBe(true);
    }
    expect(work()?.querySelector<HTMLDetailsElement>(".work-group-details")?.open).toBe(false);
    expect(work()?.querySelector(".work-group-details > summary")?.textContent).toBe("1 activity");
    expect(work()?.nextElementSibling?.textContent).toBe("Inspecting the passage.");
  });

  it("keeps running and settled steps inline with static status and metadata", async () => {
    await rendererWindow.peerSpecRender(transcript(running("")), "discussion-1", {});
    expect(status()?.closest(".discussion-work-summary")).not.toBeNull();
    expect(status()?.matches("[role=button], [tabindex], [aria-expanded]")).toBe(false);
    expect(work()?.querySelector(".discussion-work-steps")?.closest("details")).toBeNull();
    expect(work()?.querySelector("li")?.textContent).toBe("Reada.md");
    status()?.click();
    status()?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    await rendererWindow.peerSpecRender(transcript(running("")), "discussion-1b", {}, true);
    expect(work()?.querySelector("li")?.textContent).toBe("Reada.md");
    await rendererWindow.peerSpecRender(transcript(settled), "discussion-1c", {}, true);
    expect(status()).toBeNull();
    expect(document.querySelector(".discussion-message-meta")?.textContent).toBe("gpt · 1m 12s");
    expect(
      document
        .querySelector(".discussion-message-meta")
        ?.matches("[role=button], [tabindex], [aria-expanded]"),
    ).toBe(false);
    expect(work()?.querySelector("li")?.textContent).toBe("Reada.md");
  });

  it("keeps interim progress in the chat before steps arrive", async () => {
    const markup = article(
      `<header><strong>Agent</strong></header><div class="discussion-message-body">${workFragment('<ol class="discussion-work-steps"></ol>', "Inspecting the workspace.")}</div>`,
    );
    await rendererWindow.peerSpecRender(transcript(markup), "interim-1", {});
    expect(status()?.closest(".discussion-work-summary")).not.toBeNull();
    expect(status()?.hasAttribute("role")).toBe(false);
    expect(work()?.nextElementSibling?.textContent).toBe("Inspecting the workspace.");
    expect(work()?.querySelector(".discussion-work-interim")).toBeNull();
  });

  it("applies live steps immediately while preserving progress, the clock and text selection", async () => {
    vi.useFakeTimers({ now: Date.parse("2026-10-05T10:00:42Z") });
    await rendererWindow.peerSpecRender(
      transcript(running("").replace(steps, '<ol class="discussion-work-steps"></ol>')),
      "live",
      {},
    );
    const originalWork = work();
    const originalStatus = status();
    const originalHeader = document.querySelector("header");
    const name = originalHeader?.querySelector("strong")?.firstChild;
    if (name === undefined || name === null) throw new Error("Missing agent label");
    const range = document.createRange();
    range.selectNodeContents(name);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(range);
    const clock =
      '<time class="discussion-work-clock" datetime="2026-10-05T10:00:00Z" aria-hidden="true"></time>';
    expect(
      rendererWindow.peerSpecSetDiscussionWork("r1", workFragment(steps, "Reading a.md", clock), "live"),
    ).toBe(true);
    expect(work()?.querySelectorAll("li")).toHaveLength(1);
    const originalClock = document.querySelector("time.discussion-work-clock");
    const originalProgress = work()?.nextElementSibling;
    const latest = steps.replace(
      "</ol>",
      '<li><span class="work-verb">Read</span><code>b.md</code></li></ol>',
    );
    expect(
      rendererWindow.peerSpecSetDiscussionWork("r1", workFragment(latest, "Reading b.md", clock), "live"),
    ).toBe(true);
    expect(work()).toBe(originalWork);
    expect(status()).toBe(originalStatus);
    expect(document.querySelector("header")).toBe(originalHeader);
    expect(document.querySelector("time.discussion-work-clock")).toBe(originalClock);
    expect(originalClock?.textContent).toBe("0:42");
    expect(work()?.nextElementSibling).toBe(originalProgress);
    expect(originalProgress?.textContent).toBe("Reading b.md");
    expect(window.getSelection()?.anchorNode).toBe(name);
    expect(work()?.querySelectorAll("li")).toHaveLength(2);
    expect(work()?.querySelector("li")?.textContent).toBe("Reada.md");
    expect(work()?.textContent).toContain("b.md");
    expect(originalProgress?.textContent).toBe("Reading b.md");
    const progressText = originalProgress?.firstChild?.firstChild;
    if (progressText === undefined || progressText === null) throw new Error("Missing progress text");
    const progressSelection = document.createRange();
    progressSelection.setStart(progressText, 0);
    progressSelection.setEnd(progressText, 7);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(progressSelection);
    rendererWindow.peerSpecSetDiscussionWork(
      "r1",
      workFragment(latest, "Reading b.md. Done.", clock),
      "live",
    );
    expect(window.getSelection()?.toString()).toBe("Reading");
    expect(window.getSelection()?.anchorNode).toBe(progressText);
    // An unrelated structural update carries live evidence until the host replays it.
    await rendererWindow.peerSpecRender(
      transcript(running("").replace(steps, '<ol class="discussion-work-steps"></ol>')),
      "next-live",
      {},
      true,
    );
    expect(work()?.querySelectorAll("li")).toHaveLength(2);
    expect(document.querySelector("time.discussion-work-clock")?.textContent).toBe("0:42");
    // Completion keeps the steps inline and stops its clock.
    await rendererWindow.peerSpecRender(transcript(settled), "done", {}, true);
    expect(work()?.querySelector("li")?.textContent).toBe("Reada.md");
    expect(document.querySelector("time.discussion-work-clock")).toBeNull();
    // The frame that reports the test's selections (messageSelection) is not the clock.
    vi.advanceTimersByTime(20);
    expect(vi.getTimerCount()).toBe(0);
    expect(rendererWindow.peerSpecSetDiscussionWork("r1", workFragment(), "done")).toBe(false);
  });

  it("retains independent group and command choices through live updates, refresh, settlement and a loading gap", async () => {
    const command =
      '<li class="work-step-cmd"><details class="work-response work-tool"><summary><span class="work-verb">Running a command</span><small>In progress</small></summary><pre>cargo test\n\nStatus: inProgress</pre></details></li>';
    const groupedSteps = (step: string) =>
      `<ol class="discussion-work-steps"><li class="work-group work-group-cmd"><details class="work-group-details"><summary>1 command</summary><ol class="work-group-steps">${step}</ol></details></li></ol>`;
    const completedCommand = command
      .replace("Running a command", "Ran a command")
      .replace("<small>In progress</small>", "")
      .replace("Status: inProgress</pre>", "Exit status: 0</pre>");
    await rendererWindow.peerSpecRender(transcript(running("")), "expanded", {});
    rendererWindow.peerSpecSetDiscussionWork("r1", workFragment(groupedSteps(command)), "expanded");
    const item = work()?.querySelector(".work-step-cmd");
    const group = work()?.querySelector<HTMLDetailsElement>(".work-group-details");
    const details = item?.querySelector<HTMLDetailsElement>("details");
    const summary = details?.querySelector("summary");
    if (
      group === null ||
      group === undefined ||
      details === null ||
      details === undefined ||
      summary === null ||
      summary === undefined
    )
      throw new Error("Missing command details");
    expect(group.open).toBe(false);
    expect(details.open).toBe(false);
    group.open = true;
    expect(details.open).toBe(false);
    expect(summary.textContent).toBe("Running a commandIn progress");
    details.open = true;
    group.open = false;
    expect(details.open).toBe(true);
    group.open = true;
    expect(details.open).toBe(true);
    summary.focus();
    rendererWindow.peerSpecSetDiscussionWork(
      "r1",
      workFragment(groupedSteps(completedCommand), "All checks passed"),
      "expanded",
    );
    expect(work()?.querySelector(".work-step-cmd")).toBe(item);
    expect(work()?.querySelector(".work-group-details")).toBe(group);
    expect(group.open).toBe(true);
    expect(item?.querySelector("details")).toBe(details);
    expect(details.open).toBe(true);
    expect(details.querySelector("summary")).toBe(summary);
    expect(document.activeElement).toBe(summary);
    expect(summary.querySelector("small")).toBeNull();
    expect(details.querySelector("pre")?.textContent).toBe("cargo test\n\nExit status: 0");

    await rendererWindow.peerSpecRender(transcript(running("")), "structural-refresh", {}, true);
    const refreshedDetails = work()?.querySelector<HTMLDetailsElement>(".work-step-cmd > details");
    expect(work()?.querySelector<HTMLDetailsElement>(".work-group-details")?.open).toBe(true);
    expect(refreshedDetails?.open).toBe(true);
    expect(document.activeElement).toBe(refreshedDetails?.querySelector("summary"));
    expect(refreshedDetails?.querySelector("pre")?.textContent).toBe("cargo test\n\nExit status: 0");

    const settledCommand = settled.replace(steps, groupedSteps(completedCommand));
    await rendererWindow.peerSpecRender(transcript(settledCommand), "settled-command", {}, true);
    const settledDetails = work()?.querySelector<HTMLDetailsElement>(".work-step-cmd > details");
    expect(settledDetails?.open).toBe(true);
    const settledGroup = work()?.querySelector<HTMLDetailsElement>(".work-group-details");
    expect(settledGroup?.open).toBe(true);
    expect(document.activeElement).toBe(settledDetails?.querySelector("summary"));
    expect(settledDetails?.querySelector("summary")?.textContent).toBe("Ran a command");
    if (settledGroup === null || settledGroup === undefined) throw new Error("Missing settled group");
    settledGroup.open = false;

    // The posted message can arrive before its separate local work-evidence read.
    await rendererWindow.peerSpecRender(
      transcript(article("<header>Agent</header>")),
      "loading-evidence",
      {},
      true,
    );
    await rendererWindow.peerSpecRender(transcript(settledCommand), "loaded-evidence", {}, true);
    expect(work()?.querySelector<HTMLDetailsElement>(".work-group-details")?.open).toBe(false);
    expect(work()?.querySelector<HTMLDetailsElement>(".work-step-cmd > details")?.open).toBe(true);

    await rendererWindow.peerSpecRender(transcript(settledCommand), "another-discussion", {}, false);
    const freshDetails = work()?.querySelector<HTMLDetailsElement>(".work-step-cmd > details");
    expect(work()?.querySelector<HTMLDetailsElement>(".work-group-details")?.open).toBe(false);
    expect(freshDetails?.open).toBe(false);
    expect(document.activeElement).not.toBe(freshDetails?.querySelector("summary"));
  });

  it("patches reported subagent status in place without turning spawn completion into child completion", async () => {
    const update = (status: "Running" | "Completed") => {
      const model = workLineModel(
        "Running",
        [
          {
            kind: "ToolCall",
            label: "Spawn subagent",
            detail: null,
            started_at: "2026-10-05T10:00:00Z",
            ended_at: "2026-10-05T10:00:01Z",
            subagents: [{ thread_id: "child-1", status }],
          },
        ],
        Date.parse("2026-10-05T10:00:42Z"),
      );
      const update = transcriptWorkUpdates(new Map(), { runId: "r1", work: model })[0];
      if (update === undefined) throw new Error("Missing live subagent work update");
      return update;
    };
    await rendererWindow.peerSpecRender(transcript(running("")), "subagents", {});
    const started = update("Running");
    expect(rendererWindow.peerSpecSetDiscussionWork("r1", started.markup, "subagents")).toBe(true);
    const child = work()?.querySelector(".work-subagent");
    const identity = child?.querySelector("code");
    const status = child?.querySelector("small");
    expect(identity?.textContent).toBe("child-1");
    expect(status?.textContent).toBe("Last reported: running");
    const completed = update("Completed");
    expect(rendererWindow.peerSpecSetDiscussionWork("r1", completed.markup, "subagents")).toBe(true);
    expect(work()?.querySelector(".work-subagent")).toBe(child);
    expect(child?.querySelector("code")).toBe(identity);
    expect(child?.querySelector("small")).toBe(status);
    expect(status?.textContent).toBe("Last reported: completed");
  });

  it("keeps a subagent where it was started with a running clock and an open row in place", async () => {
    const at = "2026-10-05T10:00:00Z";
    const own = (id: string, kind: "Command" | "Commentary", ended_at: string | null = at) => ({
      id,
      kind,
      label: id,
      detail: kind === "Commentary" ? id : null,
      started_at: at,
      ended_at,
    });
    const steps = (childSteps: ReturnType<typeof own>[], ended_at: string | null) => [
      {
        ...own("child", "Command", ended_at),
        kind: "Subagent" as const,
        label: "schema review",
        subagents: [
          {
            thread_id: "child",
            status: ended_at === null ? ("Running" as const) : ("Completed" as const),
            steps: childSteps,
          },
        ],
      },
      own("later", "Commentary"),
    ];
    const show = (childSteps: ReturnType<typeof own>[], ended_at: string | null) => {
      const model = workLineModel("Running", steps(childSteps, ended_at), Date.now());
      const update = transcriptWorkUpdates(new Map(), { runId: "r1", work: model })[0];
      expect(rendererWindow.peerSpecSetDiscussionWork("r1", update?.markup ?? "", "agents")).toBe(true);
    };
    await rendererWindow.peerSpecRender(transcript(running("")), "agents", {});
    show([own("ls", "Command", null)], null);
    const row = work()?.querySelector(":scope > .discussion-work-steps > li:first-child");
    expect(row?.className).toContain("work-agent is-running");
    expect(row?.querySelector(".work-agent-now")?.textContent).toBe("Running ls");
    expect(row?.querySelector("time")?.textContent).toMatch(/^\d+:\d\d$/);
    const details = row?.querySelector("details");
    if (!details) throw new Error("Missing subagent details");
    details.open = true;
    const command = row?.querySelector(".work-step-child\\%2Fls");
    expect(command).not.toBeNull();

    show([own("ls", "Command"), own("found it", "Commentary")], "2026-10-05T10:00:41Z");
    expect(work()?.querySelector(":scope > .discussion-work-steps > li:first-child")).toBe(row);
    expect(details.open).toBe(true);
    expect(row?.querySelector(".work-step-child\\%2Fls")).toBe(command);
    expect(row?.querySelector("summary")?.textContent).toBe("schema reviewDone41s");
    expect(row?.textContent).toContain("found it");
    expect(row?.querySelector("time")).toBeNull();
  });

  it("updates a subagent above a steering message in place", async () => {
    const steer: Message = {
      id: "steer",
      conversation_id: "c1",
      ordinal: 1,
      version: 1,
      body: "Check rollback",
      html: "<p>Check rollback</p>",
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
      recorded_at: "2026-10-05T10:00:05Z",
    };
    const messages = [steer];
    const steeredMessages = new Map([["r1", ["steer"]]]);
    const working = (status: "Running" | "Completed") => ({
      runId: "r1",
      work: workLineModel(
        "Running",
        [
          {
            id: "child",
            kind: "Subagent",
            label: "review",
            detail: null,
            started_at: "2026-10-05T10:00:00Z",
            ended_at: status === "Running" ? null : "2026-10-05T10:00:41Z",
            subagents: [{ thread_id: "child", status }],
          },
        ],
        0,
      ),
    });
    const markup = transcriptMarkup(messages, new Map(), new Map(), false, {
      working: working("Running"),
      steeredMessages,
    });
    // The transcript itself does not change with the subagent, so it is not rendered again.
    expect(
      transcriptMarkup(messages, new Map(), new Map(), false, {
        working: working("Completed"),
        steeredMessages,
      }),
    ).toBe(markup);
    await rendererWindow.peerSpecRender(`\n${markup}`, "steered", {});
    for (const status of ["Running", "Completed"] as const)
      for (const update of transcriptWorkUpdates(new Map(), working(status), messages, steeredMessages))
        expect(rendererWindow.peerSpecSetDiscussionWork(update.runId, update.markup, "steered")).toBe(true);
    const row = document.querySelector('[id="work-r1:steer"] .work-agent-now');
    expect(row?.textContent).toBe("Done");
  });

  it("retains an open command and focus when late commentary precedes it and child activity follows it", async () => {
    const command = {
      id: "cmd",
      kind: "Command" as const,
      label: "cargo test",
      detail: "Exit status: 0",
      started_at: "2026-10-05T10:00:00Z",
      ended_at: "2026-10-05T10:00:01Z",
    };
    const update = (withCommentary: boolean, childStatus: "Running" | "Completed" = "Running") => {
      const steps = withCommentary
        ? [
            {
              ...command,
              id: "c",
              kind: "Commentary" as const,
              label: "Agent message",
              detail: "Checking the result.",
            },
            command,
            {
              ...command,
              id: "spawn",
              kind: "ToolCall" as const,
              label: "Spawn subagent",
              detail: null,
              subagents: [{ thread_id: "child-1", status: childStatus }],
            },
          ]
        : [command];
      const model = workLineModel("Running", steps, Date.parse("2026-10-05T10:00:42Z"));
      const update = transcriptWorkUpdates(new Map(), { runId: "r1", work: model })[0];
      if (update === undefined) throw new Error("Missing live work update");
      expect(rendererWindow.peerSpecSetDiscussionWork("r1", update.markup, "late-commentary")).toBe(true);
    };
    await rendererWindow.peerSpecRender(transcript(running("")), "late-commentary", {});
    update(false);
    const row = work()?.querySelector(".work-step-cmd");
    const group = row?.closest<HTMLDetailsElement>("details.work-group-details");
    const details = row?.querySelector("details");
    const summary = details?.querySelector("summary");
    if (
      group === null ||
      group === undefined ||
      details === null ||
      details === undefined ||
      summary === null ||
      summary === undefined
    )
      throw new Error("Missing command details");
    group.open = true;
    details.open = true;
    summary.focus();

    update(true);
    expect(work()?.querySelectorAll(".discussion-work-steps > li")[0]?.textContent).toBe(
      "Checking the result.",
    );
    expect(work()?.querySelectorAll(".discussion-work-steps > li")[1]?.querySelector(".work-step-cmd")).toBe(
      row,
    );
    expect(row?.closest("details.work-group-details")).toBe(group);
    expect(group.open).toBe(true);
    expect(row?.querySelector("details")).toBe(details);
    expect(details.querySelector("summary")).toBe(summary);
    expect(details.open).toBe(true);
    expect(document.activeElement).toBe(summary);
    const child = work()?.querySelector(".work-subagent");
    expect(child?.querySelector("small")?.textContent).toBe("Last reported: running");

    update(true, "Completed");
    expect(work()?.querySelector(".work-step-cmd")).toBe(row);
    expect(details.open).toBe(true);
    expect(document.activeElement).toBe(summary);
    expect(work()?.querySelector(".work-subagent")).toBe(child);
    expect(child?.querySelector("small")?.textContent).toBe("Last reported: completed");
  });

  it("keeps selected command metadata and focus when late commentary splits an open group", async () => {
    const command: RunWorkStep = {
      id: "cmd",
      kind: "Command",
      label: "cargo test",
      detail: "Exit status: 0",
      started_at: "2026-10-05T10:00:00Z",
      ended_at: "2026-10-05T10:00:01Z",
    };
    const thought: RunWorkStep = {
      ...command,
      id: "thought",
      kind: "ReasoningSummary",
      label: "Thinking",
      detail: "Inspecting the requirements.",
    };
    const commentary: RunWorkStep = {
      ...command,
      id: "commentary",
      kind: "Commentary",
      label: "Agent message",
      detail: "The first check is complete.",
    };
    const notice: RunWorkStep = {
      ...command,
      id: "notice",
      kind: "Notice",
      label: "Earlier activity is unavailable",
      detail: null,
    };
    const update = (reported: RunWorkStep[]) => {
      const model = workLineModel("Running", reported, Date.parse("2026-10-05T10:00:42Z"));
      const next = transcriptWorkUpdates(new Map(), { runId: "r1", work: model })[0];
      if (next === undefined) throw new Error("Missing grouped work update");
      expect(rendererWindow.peerSpecSetDiscussionWork("r1", next.markup, "split-group")).toBe(true);
    };
    await rendererWindow.peerSpecRender(transcript(running("")), "split-group", {});
    update([thought, command]);
    const group = work()?.querySelector<HTMLDetailsElement>(".work-group-details");
    const row = work()?.querySelector(".work-step-cmd");
    const details = row?.querySelector<HTMLDetailsElement>("details.work-tool");
    const summary = details?.querySelector("summary");
    const metadata = details?.querySelector("pre")?.firstChild;
    if (
      group === null ||
      group === undefined ||
      details === null ||
      details === undefined ||
      summary === null ||
      summary === undefined ||
      metadata === null ||
      metadata === undefined
    )
      throw new Error("Missing grouped command");
    expect(group.open).toBe(false);
    expect(group.querySelector("summary")?.textContent).toBe("2 activities");
    expect(details.open).toBe(false);
    group.open = true;
    details.open = true;
    summary.focus();
    const range = document.createRange();
    range.setStart(metadata, 0);
    range.setEnd(metadata, command.label.length);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(range);

    update([thought, commentary, command, notice, { ...command, id: "next-command", label: "git status" }]);

    const rows = [...(work()?.querySelectorAll(":scope > .discussion-work-steps > li") ?? [])];
    expect(rows).toHaveLength(5);
    expect(rows[0]?.classList.contains("work-group")).toBe(true);
    expect(rows[1]?.classList.contains("work-commentary")).toBe(true);
    expect(rows[1]?.closest("details")).toBeNull();
    expect(rows[1]?.textContent).toBe(commentary.detail);
    expect(rows[2]?.querySelector(".work-step-cmd")).toBe(row);
    expect(rows[3]?.classList.contains("work-step-notice")).toBe(true);
    expect(rows[3]?.closest("details")).toBeNull();
    expect(rows[4]?.classList.contains("work-group")).toBe(true);
    expect(
      [...document.querySelectorAll<HTMLDetailsElement>(".work-group-details")].map((entry) => entry.open),
    ).toEqual([true, true, false]);
    expect(row?.querySelector("details")).toBe(details);
    expect(details.querySelector("summary")).toBe(summary);
    expect(details.open).toBe(true);
    expect(document.activeElement).toBe(summary);
    expect(window.getSelection()?.anchorNode).toBe(metadata);
    expect(window.getSelection()?.toString()).toBe(command.label);
    expect(work()?.querySelectorAll(".work-step-cmd")).toHaveLength(1);
  });

  it("does not inherit group expansion from matching Markdown list items in unrelated thoughts", async () => {
    const firstThought: RunWorkStep = {
      id: "first-thought",
      kind: "ReasoningSummary",
      label: "Thinking",
      detail: "same words",
      html: "<ul><li>same words</li></ul>",
      started_at: "2026-10-05T10:00:00Z",
      ended_at: "2026-10-05T10:00:01Z",
    };
    const commentary: RunWorkStep = {
      ...firstThought,
      id: "boundary",
      kind: "Commentary",
      detail: "A separate check follows.",
      html: null,
    };
    const secondThought: RunWorkStep = { ...firstThought, id: "second-thought" };
    const update = (reported: RunWorkStep[]) => {
      const model = workLineModel("Running", reported, Date.parse("2026-10-05T10:00:42Z"));
      const next = transcriptWorkUpdates(new Map(), { runId: "r1", work: model })[0];
      if (next === undefined) throw new Error("Missing grouped reasoning update");
      expect(rendererWindow.peerSpecSetDiscussionWork("r1", next.markup, "markdown-groups")).toBe(true);
    };
    await rendererWindow.peerSpecRender(transcript(running("")), "markdown-groups", {});
    update([firstThought]);
    const firstGroup = work()?.querySelector<HTMLDetailsElement>(".work-group-details");
    if (firstGroup === null || firstGroup === undefined) throw new Error("Missing first thought group");
    expect(firstGroup.querySelector(".work-text li")?.textContent).toBe("same words");
    firstGroup.open = true;

    update([firstThought, commentary, secondThought]);

    const groups = [...document.querySelectorAll<HTMLDetailsElement>(".work-group-details")];
    expect(groups).toHaveLength(2);
    expect(groups[0]).toBe(firstGroup);
    expect(groups[0]?.open).toBe(true);
    expect(groups[1]?.open).toBe(false);
    expect(groups[1]?.querySelector(".work-step-second-thought .work-text li")?.textContent).toBe(
      "same words",
    );
    expect(work()?.querySelector(".work-step-boundary")?.closest("details")).toBeNull();
  });

  it("rejects stale, missing, foreign and oversized targets, and sanitizes live step content", async () => {
    await rendererWindow.peerSpecRender(transcript(running("")), "secure", {});
    const original = document.getElementById("document")?.innerHTML;
    expect(rendererWindow.peerSpecSetDiscussionWork("r1", workFragment(), "old")).toBe(false);
    expect(rendererWindow.peerSpecSetDiscussionWork("missing", workFragment(), "secure")).toBe(false);
    expect(
      rendererWindow.peerSpecSetDiscussionWork(
        "r1",
        workFragment().replace("work-r1", "work-other"),
        "secure",
      ),
    ).toBe(false);
    expect(rendererWindow.peerSpecSetDiscussionWork("r1", transcript(running("")), "secure")).toBe(false);
    expect(
      rendererWindow.peerSpecSetDiscussionWork(
        "r1",
        workFragment(steps, null, '<time class="discussion-work-clock" datetime="invalid"></time>'),
        "secure",
      ),
    ).toBe(false);
    expect(
      rendererWindow.peerSpecSetDiscussionWork(
        "x".repeat(rendererProtocol.limits.maximumIdentifierBytes + 1),
        workFragment(),
        "secure",
      ),
    ).toBe(false);
    expect(
      rendererWindow.peerSpecSetDiscussionWork(
        "r1",
        "x".repeat(rendererProtocol.limits.maximumDiscussionWorkMarkupCharacters + 1),
        "secure",
      ),
    ).toBe(false);
    expect(document.getElementById("document")?.innerHTML).toBe(original);
    const hostile =
      '<ol class="discussion-work-steps"><li id="intruder" data-ps-source="1"><script>alert(1)</script><iframe></iframe><img alt="Not work text"><span onclick="alert(1)" style="color:red">Safe text</span></li></ol>';
    expect(
      rendererWindow.peerSpecSetDiscussionWork(
        "r1",
        workFragment(hostile, "&lt;script&gt;progress&lt;/script&gt;"),
        "secure",
      ),
    ).toBe(false);
    const safe = hostile.replace('<script>alert(1)</script><iframe></iframe><img alt="Not work text">', "");
    const clock =
      '<time class="discussion-work-clock" datetime="2026-10-05T10:00:00Z" onclick="alert(1)"><img alt="Unexpected clock content"></time>';
    expect(
      rendererWindow.peerSpecSetDiscussionWork(
        "r1",
        workFragment(safe, "&lt;script&gt;progress&lt;/script&gt;", clock),
        "secure",
      ),
    ).toBe(true);
    expect(
      work()?.querySelector("script, iframe, [onclick], [style], [data-ps-source], #intruder"),
    ).toBeNull();
    expect(work()?.textContent).toContain("Safe text");
    expect(work()?.nextElementSibling?.textContent).toBe("<script>progress</script>");
    await rendererWindow.peerSpecRender(
      transcript(running("").replace("is-agent is-own", "is-agent")),
      "foreign",
      {},
    );
    expect(rendererWindow.peerSpecSetDiscussionWork("r1", workFragment(), "foreign")).toBe(false);
    const foreignDOM = document.getElementById("document")?.innerHTML;
    const privateGroup =
      '<ol class="discussion-work-steps"><li class="work-group work-group-secret"><details class="work-group-details"><summary>1 command</summary><ol class="work-group-steps"><li class="work-step-secret"><details class="work-tool"><summary>Ran a command</summary><pre>PRIVATE GROUPED TRACE</pre></details></li></ol></details></li></ol>';
    expect(rendererWindow.peerSpecSetDiscussionWork("r1", workFragment(privateGroup), "foreign")).toBe(false);
    expect(document.getElementById("document")?.innerHTML).toBe(foreignDOM);
    expect(document.body.textContent).not.toContain("PRIVATE GROUPED TRACE");
  });

  it("does not treat hovering or focusing an unposted own or peer turn as a posted message", async () => {
    const root = document.getElementById("document");
    if (root === null) throw new Error("Missing document root");
    // WebKit refuses a trailing #; happy-dom can accept it, so check that none is constructed.
    const selectors = vi.spyOn(root, "querySelector");
    try {
      for (const name of ["Agent", "Ana's agent"]) {
        const markup = transcript(running("").replace("<strong>Agent</strong>", `<strong>${name}</strong>`));
        await rendererWindow.peerSpecRender(markup, "hover-1", {});
        const message = root.querySelector("article");
        message?.dispatchEvent(new Event("pointerenter"));
        message
          ?.querySelector(".discussion-work-status")
          ?.dispatchEvent(new Event("focusin", { bubbles: true }));
        await expect(rendererWindow.peerSpecRender(markup, "hover-2", {}, true)).resolves.toBeDefined();
      }
      expect(selectors.mock.calls.some(([selector]) => selector.endsWith("#"))).toBe(false);
    } finally {
      selectors.mockRestore();
    }
  });

  it("ticks the running clock from its start without another render", async () => {
    vi.useFakeTimers({ now: Date.parse("2026-10-05T10:00:42Z") });
    const clock = '<time class="discussion-work-clock" datetime="2026-10-05T10:00:00.000Z"></time>';
    await rendererWindow.peerSpecRender(transcript(running(clock)), "discussion-3", {});
    const text = () => document.querySelector(".discussion-work-clock")?.textContent;
    expect(text()).toBe("0:42");
    vi.advanceTimersByTime(3000);
    expect(text()).toBe("0:45");
  });
});
