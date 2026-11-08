// @vitest-environment happy-dom
/**
 * The owner's inline activity timeline, command disclosures and live updates. Work stays visible
 * through refreshes; only each command's details fold, and the renderer ticks the clock itself.
 */
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import purifySource from "../../../../vendor/renderer/vendor/dompurify.js?raw";
import viewportSource from "../../../../renderer/diagram-viewport.js?raw";
import bridgeSource from "../../../../renderer/host-bridge.js?raw";
import rendererSource from "../../../../renderer/renderer.js?raw";
import rendererProtocol from "../../../../renderer/protocol.json";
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

  it("retains command details and focus through live updates, structural refresh and settlement", async () => {
    const command =
      '<li class="work-step-cmd"><details class="work-response work-tool"><summary><span class="work-verb">Running a command</span><small>In progress</small></summary><pre>cargo test\n\nStatus: inProgress</pre></details></li>';
    const completedCommand = command
      .replace("Running a command", "Ran a command")
      .replace("<small>In progress</small>", "")
      .replace("Status: inProgress</pre>", "Exit status: 0</pre>");
    await rendererWindow.peerSpecRender(transcript(running("")), "expanded", {});
    rendererWindow.peerSpecSetDiscussionWork(
      "r1",
      workFragment(`<ol class="discussion-work-steps">${command}</ol>`),
      "expanded",
    );
    const item = work()?.querySelector("li");
    const details = work()?.querySelector("details");
    const summary = details?.querySelector("summary");
    if (details === null || details === undefined || summary === null || summary === undefined)
      throw new Error("Missing command details");
    expect(details.open).toBe(false);
    expect(summary.textContent).toBe("Running a commandIn progress");
    details.open = true;
    summary.focus();
    rendererWindow.peerSpecSetDiscussionWork(
      "r1",
      workFragment(`<ol class="discussion-work-steps">${completedCommand}</ol>`, "All checks passed"),
      "expanded",
    );
    expect(work()?.querySelector("li")).toBe(item);
    expect(work()?.querySelector("details")).toBe(details);
    expect(details.open).toBe(true);
    expect(details.querySelector("summary")).toBe(summary);
    expect(document.activeElement).toBe(summary);
    expect(summary.querySelector("small")).toBeNull();
    expect(details.querySelector("pre")?.textContent).toBe("cargo test\n\nExit status: 0");

    await rendererWindow.peerSpecRender(transcript(running("")), "structural-refresh", {}, true);
    const refreshedDetails = work()?.querySelector<HTMLDetailsElement>(".work-step-cmd > details");
    expect(refreshedDetails?.open).toBe(true);
    expect(document.activeElement).toBe(refreshedDetails?.querySelector("summary"));
    expect(refreshedDetails?.querySelector("pre")?.textContent).toBe("cargo test\n\nExit status: 0");

    const settledCommand = settled.replace(
      steps,
      `<ol class="discussion-work-steps">${completedCommand}</ol>`,
    );
    await rendererWindow.peerSpecRender(transcript(settledCommand), "settled-command", {}, true);
    const settledDetails = work()?.querySelector<HTMLDetailsElement>(".work-step-cmd > details");
    expect(settledDetails?.open).toBe(true);
    expect(document.activeElement).toBe(settledDetails?.querySelector("summary"));
    expect(settledDetails?.querySelector("summary")?.textContent).toBe("Ran a command");

    // The posted message can arrive before its separate local work-evidence read.
    await rendererWindow.peerSpecRender(
      transcript(article("<header>Agent</header>")),
      "loading-evidence",
      {},
      true,
    );
    await rendererWindow.peerSpecRender(transcript(settledCommand), "loaded-evidence", {}, true);
    expect(work()?.querySelector<HTMLDetailsElement>(".work-step-cmd > details")?.open).toBe(true);

    await rendererWindow.peerSpecRender(transcript(settledCommand), "another-discussion", {}, false);
    const freshDetails = work()?.querySelector<HTMLDetailsElement>(".work-step-cmd > details");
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
    const details = row?.querySelector("details");
    const summary = details?.querySelector("summary");
    if (details === null || details === undefined || summary === null || summary === undefined)
      throw new Error("Missing command details");
    details.open = true;
    summary.focus();

    update(true);
    expect(work()?.querySelectorAll(".discussion-work-steps > li")[0]?.textContent).toBe(
      "Checking the result.",
    );
    expect(work()?.querySelectorAll(".discussion-work-steps > li")[1]).toBe(row);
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
