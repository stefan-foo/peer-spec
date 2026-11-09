// The real response timeline: chronological prose and commands, native command disclosure,
// and explicit child observations that cannot be mistaken for the parent tool's completion.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL,
  PANEL_THREAD,
  pinDiscussionsPanel,
  showDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "agent-timeline";
export const description =
  "commentary separates collapsed activity groups; native group and command disclosures are independent and retained through live updates and posting; explicit child status; narrow/wide light/dark layouts";

const QUESTION = "Inspect the response timeline";
const FRAME = `${PANEL_THREAD} iframe.content-surface-frame`;
const FIRST = "I’ll inspect the requirement before delegating a focused review.";
const SECOND = "The command is running; a separate reviewer will check the result.";
const COMMAND = 'rg --line-number --fixed-strings "A requirement with a deliberately long search phrase that must wrap inside the discussion panel" requirements.md design.md tasks.md';
const ANSWER = "## Review complete\n\nThe focused review is complete.";
const CHILD = "timeline-reviewer-0123456789";

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

const itemEvent = (method, item) => ({ emit: { method, params: {
  threadId: "${/params/threadId}", turnId: "fixture-turn", item,
} } });

const collaboration = (id, tool, status) => ({
  id, type: "collabAgentToolCall", tool, status: "completed",
  senderThreadId: "${/params/threadId}", receiverThreadIds: [CHILD],
  agentsStates: { [CHILD]: { status, message: "PRIVATE CHILD RESULT" } },
  prompt: "PRIVATE CHILD PROMPT",
});

const commandSummary = `document.querySelector(".work-tool > summary")`;
const groupSummary = `document.querySelector(".work-group-details > summary")`;

async function screenshotLayouts(window, phase) {
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    for (const width of [1400, 900]) {
      await window.emulateViewport(width, 820);
      await new Promise((resolve) => setTimeout(resolve, 400));
      await window.waitUntil(`the timeline at ${String(width)} px`, async () => window.evaluateInFrame(FRAME, `(() => {
        const work = document.querySelector(".discussion-work");
        return work !== null && work.getBoundingClientRect().width > 0;
      })()`).catch(() => false), { timeout: 30_000 });
      const overflow = await window.evaluateInFrame(FRAME, `(() => {
        const root = document.documentElement;
        const elements = [...document.querySelectorAll(".work-tool, .work-subagents, .work-subagent, .work-commentary")];
        return { page: root.scrollWidth - root.clientWidth, outside: elements.filter((element) => {
          const box = element.getBoundingClientRect();
          return box.left < -1 || box.right > innerWidth + 1;
        }).map((element) => element.className) };
      })()`);
      check(overflow.page <= 1 && overflow.outside.length === 0,
        `The ${appearance} timeline overflows at ${String(width)} px: ${JSON.stringify(overflow)}.`);
      await window.screenshot(`${phase}-${appearance.toLowerCase()}-${String(width)}`);
    }
  }
  await window.emulateViewport(null);
  await window.setAppearance("Light");
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const catalog = await invoke(window, "catalog_view", {
    sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] },
    query: "", visibility: "Complete",
  });
  const specification = catalog.projects[0]?.specifications[0];
  check(specification !== undefined, "No fixture specification.");
  const updateFile = join(app.runDirectory, "update-timeline");
  const finishFile = join(app.runDirectory, "finish-timeline");
  await installFakeProvider(app, ANSWER, { workspaceSteps: [
    itemEvent("item/completed", { id: "first-commentary", type: "agentMessage", phase: "commentary", text: FIRST }),
    itemEvent("item/started", { id: "timeline-command", type: "commandExecution", command: COMMAND, status: "inProgress" }),
    itemEvent("item/completed", { id: "timeline-command-2", type: "commandExecution", command: "pwd", status: "completed", exitCode: 0 }),
    itemEvent("item/completed", { id: "second-commentary", type: "agentMessage", phase: "commentary", text: SECOND }),
    itemEvent("item/completed", collaboration("spawn-reviewer", "spawnAgent", "running")),
    { wait_file: updateFile },
    itemEvent("item/completed", { id: "timeline-command", type: "commandExecution", command: COMMAND,
      status: "completed", exitCode: 0, aggregatedOutput: "PRIVATE COMMAND OUTPUT" }),
    itemEvent("item/completed", collaboration("wait-reviewer", "wait", "completed")),
    { wait_file: finishFile },
  ] });

  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await ask(window, specification.id, QUESTION);
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await window.waitUntil("the timeline discussion row", async () => window.evaluate(
    `!![...document.querySelectorAll('${PANEL} [role=option]')].find((row) => row.textContent.includes(${JSON.stringify(QUESTION)}))`,
  ), { timeout: 60_000 });
  await window.evaluate(`[...document.querySelectorAll('${PANEL} [role=option]')].find((row) => row.textContent.includes(${JSON.stringify(QUESTION)})).click()`);
  await window.waitUntil("the inline timeline and running child", async () => window.evaluateInFrame(FRAME,
    `document.querySelector(".discussion-work .work-subagent small")?.textContent.includes("running") ?? false`,
  ).catch(() => false), { timeout: 60_000 });

  const initial = await window.evaluateInFrame(FRAME, `(() => {
    const work = document.querySelector(".discussion-work");
    const rows = [...work.querySelectorAll(":scope > .discussion-work-steps > li")];
    const text = work.parentElement.textContent;
    const summary = ${commandSummary};
    return { rows: rows.map((row) => row.textContent), firstCount: text.split(${JSON.stringify(FIRST)}).length - 1,
      secondCount: text.split(${JSON.stringify(SECOND)}).length - 1, command: summary.parentElement.querySelector("pre").textContent,
      caption: summary.textContent, globalToggle: work.querySelector('[role="button"], [aria-expanded]') !== null,
      groups: [...work.querySelectorAll('details.work-group-details')].map((group) => ({ open: group.open, label: group.querySelector(':scope > summary').textContent })),
      tag: summary.tagName, folded: !summary.parentElement.open, child: work.querySelector(".work-subagent").textContent,
      privateText: text.includes("PRIVATE") };
  })()`);
  check(initial.rows.length === 4 && initial.rows[0].includes(FIRST) && initial.rows[1].includes(COMMAND)
    && initial.rows[2].includes(SECOND) && initial.rows[3].includes(CHILD),
  `The timeline is not chronological: ${JSON.stringify(initial)}.`);
  check(initial.firstCount === 1 && initial.secondCount === 1 && initial.command.startsWith(COMMAND)
    && initial.caption.includes("Running a command") && !initial.caption.includes(COMMAND) && !initial.globalToggle
    && initial.groups.length === 2 && initial.groups.every((group) => !group.open) && initial.groups[0].label === "2 commands"
    && initial.tag === "SUMMARY" && initial.folded && initial.child.includes("running")
    && !initial.child.includes("completed") && !initial.privateText,
  `The live timeline duplicated prose, lost its invocation or inferred child completion: ${JSON.stringify(initial)}.`);

  await screenshotLayouts(window, "00-groups-closed");
  await window.evaluateInFrame(FRAME, `${groupSummary}.focus()`);
  await window.press("Enter");
  check(await window.evaluateInFrame(FRAME, `${groupSummary}.parentElement.open && !${commandSummary}.parentElement.open`), "Opening the group also opened the command.");
  await screenshotLayouts(window, "01-group-open");
  // The compact command label is a keyboard-reachable native disclosure.
  await window.evaluateInFrame(FRAME, `${commandSummary}.focus()`);
  await window.press("Enter");
  await window.waitUntil("the command's keyboard-opened metadata", async () => window.evaluateInFrame(FRAME,
    `${commandSummary}.parentElement.open`,
  ), { timeout: 10_000 });
  await window.screenshot("01-command-expanded");
  await window.evaluateInFrame(FRAME, `${groupSummary}.focus()`);
  await window.press("Enter");
  check(await window.evaluateInFrame(FRAME, `!${groupSummary}.parentElement.open && ${commandSummary}.parentElement.open`), "Closing the group lost its command's choice.");
  await window.press("Enter");
  check(await window.evaluateInFrame(FRAME, `${groupSummary}.parentElement.open && ${commandSummary}.parentElement.open`), "Reopening the group lost its command details.");
  await window.evaluateInFrame(FRAME, `window.timelineSummary = ${commandSummary}; window.timelineSummary.focus()`);
  writeFileSync(updateFile, "update");
  await window.waitUntil("the explicit child completion report", async () => window.evaluateInFrame(FRAME,
    `[...document.querySelectorAll(".work-subagent small")].some((state) => state.textContent.includes("completed"))`,
  ).catch(() => false), { timeout: 30_000 });
  const updated = await window.evaluateInFrame(FRAME, `(() => {
    const summary = ${commandSummary};
    const pre = summary.parentElement.querySelector("pre");
    const range = document.createRange(); range.selectNodeContents(pre);
    const selection = getSelection(); selection.removeAllRanges(); selection.addRange(range);
    return { same: summary === window.timelineSummary, focused: document.activeElement === summary,
      open: summary.parentElement.open, caption: summary.textContent, metadata: pre.textContent, selection: selection.toString(),
      privateText: document.querySelector(".discussion-work").parentElement.textContent.includes("PRIVATE") };
  })()`);
  check(updated.same && updated.focused && updated.open && updated.caption === "Ran a command" && updated.metadata.includes(COMMAND) && updated.metadata.includes("Exit status: 0")
    && updated.selection === updated.metadata && !updated.privateText,
  `The live update lost disclosure/focus, selectable metadata or privacy: ${JSON.stringify(updated)}.`);
  await window.screenshot("02-explicit-completion");

  // The timeline stays visible on settlement and the command keeps its own disclosure choice.
  await window.evaluateInFrame(FRAME, `getSelection().removeAllRanges()`);
  writeFileSync(finishFile, "finish");
  await window.waitUntil("the posted final answer", async () => window.evaluateInFrame(FRAME,
    `document.querySelector("article.discussion-message.is-agent[id^='message-'] .discussion-message-body h2")?.textContent === "Review complete"`,
  ).catch(() => false), { timeout: 60_000 });
  const posted = await window.evaluateInFrame(FRAME, `(() => {
    const work = document.querySelector(".discussion-work");
    return { visible: getComputedStyle(work.querySelector('.discussion-work-steps')).display !== 'none', commandOpen: work.querySelector('details.work-tool').open,
      groups: [...work.querySelectorAll('details.work-group-details')].map((group) => group.open),
      states: [...work.querySelectorAll(".work-subagent small")].map((state) => state.textContent),
      privateText: work.parentElement.textContent.includes("PRIVATE") };
  })()`);
  check(posted.visible && posted.commandOpen && posted.groups[0] === true && posted.groups[1] === false && posted.states.some((state) => state.includes("completed")) && !posted.privateText,
    `The posted answer lost visible work, command disclosure or child privacy: ${JSON.stringify(posted)}.`);
  await window.screenshot("03-posted-inline");
}
