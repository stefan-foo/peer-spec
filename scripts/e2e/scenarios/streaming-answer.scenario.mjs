// SPEC-026 D12, D13 on the real window: a held fake-Codex turn has streamed a reasoning summary and
// the start of its answer. The reasoning reads as rendered Markdown (no source markers), the answer
// preview is Markdown (a heading and a list), and after release the posted message has the same
// heading and list where the preview had them. Light and dark screenshots. SPEC-034 D5: the turn's earlier
// commentary message is not part of the answer; once posted, "Worked for" opens it as a plain row in the steps.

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

export const name = "streaming-answer";
export const description =
  "a held turn shows its reasoning summary and its streaming answer as rendered Markdown (bold; heading and list); the posted message has the same blocks in the same place; its earlier commentary is a plain row under Worked for; light and dark";

const QUESTION = "Question with a Markdown answer";
const TRANSCRIPT_FRAME = `${PANEL_THREAD} iframe.content-surface-frame`;
const ANSWER = "## Findings\n\n- one\n- two";
const REASONING = ["**Checking the retry rules**", "\n\nThe `timeout` rule applies to every attempt."];
const COMMENTARY = "Now check the retry rules.";

/** The provider's final text for `markdown`: the plain Markdown reply the core reads as the finished answer (SPEC-026 D1). */
const finalAnswer = (markdown) => markdown;

/**
 * Where the heading and the list of `scope` (the preview or the posted message body) are: their
 * boxes, with the top relative to the end of the work line above them.
 */
const layout = (scope) => `(() => {
  const work = document.querySelector(".discussion-work");
  const heading = document.querySelector(${JSON.stringify(`${scope} h2`)});
  const list = document.querySelector(${JSON.stringify(`${scope} ul`)});
  if (!work || !heading || !list) return null;
  const end = work.getBoundingClientRect().bottom;
  const box = (element) => { const rect = element.getBoundingClientRect(); return { top: rect.top - end, left: rect.left, width: rect.width, height: rect.height }; };
  return { heading: box(heading), list: box(list), items: list.querySelectorAll("li").length, text: heading.textContent };
})()`;

const PREVIEW = ".discussion-work-interim";
const POSTED = "article.discussion-message.is-agent[id^='message-'] .discussion-message-body";

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specification = catalog.projects[0]?.specifications[0];
  if (specification === undefined) throw new StepFailure("No fixture specification");

  const releaseFile = join(app.runDirectory, "release-streaming-turn");
  const finalText = finalAnswer(ANSWER);
  // The streamed chunk ends with the list; the final text arrives again with the turn's completion.
  const split = finalText.indexOf("- two") + "- two".length;
  await installFakeProvider(app, finalText, {
    releaseFile,
    stream: { commentary: [COMMENTARY], reasoning: REASONING, answerChunks: [finalText.slice(0, split)] },
  });

  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await ask(window, specification.id, QUESTION);
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await window.waitUntil("the discussion row", async () => window.evaluate(`!![...document.querySelectorAll('${PANEL} [role=option]')].find((row) => row.textContent.includes(${JSON.stringify(QUESTION)}))`), { timeout: 60_000 });
  await window.evaluate(`[...document.querySelectorAll('${PANEL} [role=option]')].find((row) => row.textContent.includes(${JSON.stringify(QUESTION)})).click()`);

  // SCN-429: the held turn's answer preview is Markdown.
  await window.waitUntil(
    "the answer preview to show a heading and a list",
    async () => window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector("${PREVIEW} h2") !== null && document.querySelectorAll("${PREVIEW} ul > li").length === 2`).catch(() => false),
    { timeout: 60_000 },
  );
  const preview = await window.evaluateInFrame(TRANSCRIPT_FRAME, layout(PREVIEW));
  const source = await window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector("${PREVIEW}").textContent.includes("##")`);
  if (preview === null || preview.text !== "Findings" || preview.items !== 2 || source) {
    throw new StepFailure(`The answer preview reads ${JSON.stringify(preview)} (source markers: ${String(source)}).`);
  }

  // SCN-428: the reasoning summary reads without Markdown markers under the opened work line, rendered (SPEC-034).
  await window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector(".discussion-work.is-expanded") === null && document.querySelector(".discussion-work-toggle").click()`);
  await window.waitUntil("the reasoning step", async () => window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector(".discussion-work.is-expanded .work-thought") !== null`), { timeout: 30_000 });
  const reasoning = await window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector(".discussion-work .work-thought .work-text").innerText`);
  const bold = await window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector(".discussion-work .work-thought .work-text strong")?.textContent ?? null`);
  if (!reasoning.startsWith("Checking the retry rules") || !reasoning.includes("The timeout rule applies to every attempt.") || /[*`#]/.test(reasoning) || bold !== "Checking the retry rules") {
    throw new StepFailure(`The reasoning reads ${JSON.stringify(reasoning)} (bold: ${JSON.stringify(bold)}).`);
  }
  await window.setAppearance("Light");
  await window.screenshot("01-streaming-light");
  for (const appearance of ["Dark", "Light"]) {
    await window.setAppearance(appearance);
    await window.waitUntil(`the preview in the ${appearance} appearance`, async () => window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector("${PREVIEW} h2") !== null`).catch(() => false), { timeout: 30_000 });
    if (appearance === "Dark") await window.screenshot("02-streaming-dark");
  }

  // Released: the message is posted and the preview is gone; the blocks are where the preview had them
  // (measured from the end of the work line, which now also holds the commentary row, SPEC-034 D5).
  writeFileSync(releaseFile, "release");
  await window.waitUntil(
    "the posted message",
    async () => window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector("${PREVIEW}") === null && document.querySelector("${POSTED} h2") !== null`).catch(() => false),
    { timeout: 60_000 },
  );
  await new Promise((resolve) => setTimeout(resolve, 300));
  const posted = await window.evaluateInFrame(TRANSCRIPT_FRAME, layout(POSTED));
  if (posted === null || posted.text !== "Findings" || posted.items !== 2) {
    throw new StepFailure(`The posted message reads ${JSON.stringify(posted)}.`);
  }
  for (const block of ["heading", "list"]) {
    for (const key of ["top", "left", "width", "height"]) {
      const difference = Math.abs(posted[block][key] - preview[block][key]);
      if (difference > 3) throw new StepFailure(`The ${block} moved at posting: ${key} ${String(preview[block][key])} -> ${String(posted[block][key])}.`);
    }
  }
  await window.screenshot("03-posted-light");

  // SPEC-034 D5: only the last message is the answer; "Worked for" opens the earlier one as a plain row.
  const ANSWER_ARTICLE = "article.discussion-message.is-agent[id^='message-']";
  const meta = await window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector("${ANSWER_ARTICLE} .discussion-message-meta").textContent`);
  // The answer's own blocks, without the work steps the body starts with.
  const body = await window.evaluateInFrame(TRANSCRIPT_FRAME, `[...document.querySelector("${POSTED}").children].filter((block) => !block.matches(".discussion-work")).map((block) => block.textContent).join("")`);
  if (!/ · Worked for \d/.test(meta) || body.includes(COMMENTARY)) {
    throw new StepFailure(`The posted answer's name line reads ${JSON.stringify(meta)} and its body ${JSON.stringify(body)}.`);
  }
  // The steps opened while the turn ran stay open on the posted answer; open them otherwise.
  await window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector(".discussion-work.is-expanded") === null && document.querySelector("${ANSWER_ARTICLE} .discussion-work-toggle").click()`);
  await window.waitUntil("the commentary row", async () => window.evaluateInFrame(TRANSCRIPT_FRAME, `document.querySelector(".discussion-work.is-expanded .work-commentary") !== null`), { timeout: 30_000 });
  const row = await window.evaluateInFrame(TRANSCRIPT_FRAME, `(() => {
    const rows = [...document.querySelectorAll(".discussion-work.is-expanded .discussion-work-steps > li")];
    const text = document.querySelector(".discussion-work.is-expanded .work-commentary .work-text");
    return { order: rows.map((row) => ({ commentary: row.classList.contains("work-commentary"), thought: row.classList.contains("work-thought") })), text: text.innerText, style: getComputedStyle(text).fontStyle };
  })()`);
  if (row.text !== COMMENTARY || row.style !== "normal" || !row.order[0]?.commentary || !row.order[1]?.thought) {
    throw new StepFailure(`The commentary row reads ${JSON.stringify(row)}.`);
  }
  await window.screenshot("04-worked-light");
  await window.setAppearance("Dark");
  await window.screenshot("05-worked-dark");
  await window.setAppearance("Light");
}
