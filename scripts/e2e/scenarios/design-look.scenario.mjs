// SPEC-035 T6 (D7): the agent's look at a design through Peer Spec's own tool server. A fake Codex turn changes the
// selection fixture's pay button in its workspace, then calls `look_at_design` on the `peerspec` MCP server the
// session was given (its url and token from the spawn's `-c` overrides) and reports the call as an `mcpToolCall`
// item. The app renders the agent's copy of the screen off-screen and answers with the picture, which the tool
// result carries as an image with "‹screen› at W × H". The settled work line lists "Image returned" with a
// thumbnail of the stored picture, which opens the full picture in the preview. Needs the fake-codex binary.

import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { createHash } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { fixtureSpecification } from "./agent-edit.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject } from "./fixture-project.mjs";
import { TRANSCRIPT, openDiscussionRow, transcriptShows } from "./conversation-steps.mjs";
import { SELECT, installSelectFixture, openDesign } from "./design-steps.mjs";

export const name = "design-look";
export const description =
  "a turn calls look_at_design: the tool returns the picture of the agent's copy, the work line shows Image returned with a thumbnail that opens the preview";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "..", "fixtures", "design-select", "designs", "select.html");
const CHANGED = readFileSync(FIXTURE, "utf8").replace(
  '<button id="pay" type="button">Pay</button>',
  '<button id="pay" type="button" style="background:#2563eb;color:#fff;border:0;border-radius:8px">Pay</button>',
);
const QUESTION = "Make the pay button blue and check how it looks.";
const ANSWER = "The pay button is blue now.";
const THREAD = { threadId: "${/params/threadId}", turnId: "fixture-turn" };
const LOOK = { id: "fixture-look", type: "mcpToolCall", server: "peerspec", tool: "look_at_design", arguments: { screen: SELECT, width: 800, height: 600 } };
const PREVIEW = "dialog.attachment-preview";

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

export async function run(app) {
  const { window } = app;
  installSelectFixture(app.projectDirectory);
  await addFixtureProject(app);
  const result = join(app.runDirectory, "look-result.json");
  await installFakeProvider(app, ANSWER, { workspaceSteps: [
    { write: { path: SELECT, contents: CHANGED } },
    { emit: { method: "item/started", params: { ...THREAD, item: { ...LOOK, status: "inProgress" } } } },
    { mcp_call: { server: "peerspec", tool: "look_at_design", arguments: LOOK.arguments } },
    { write: { path: result, contents: "${/mcp_result}" } },
    { emit: { method: "item/completed", params: { ...THREAD, item: { ...LOOK, status: "completed", result: "${/mcp_result}" } } } },
  ] });
  const specification = await fixtureSpecification(window);
  await openDesign(window, SELECT);
  await window.setAppearance("Light");
  const receipt = await ask(window, specification.id, QUESTION, undefined, { answerOnly: false });
  await openDiscussionRow(window, QUESTION);
  await transcriptShows(window, ANSWER);

  // The tool answered with the picture of the agent's copy at the asked size.
  await window.waitUntil("the tool result to be written", async () => existsSync(result), { timeout: 60_000 });
  const answered = JSON.parse(readFileSync(result, "utf8"));
  const [image, text] = answered.content ?? [];
  check(answered.isError !== true && image?.type === "image" && image.mimeType === "image/png" && image.data.length > 1000,
    `The look returned ${JSON.stringify(answered).slice(0, 400)}; expected a PNG picture.`);
  check(text?.text === `${SELECT} at 800 × 600`, `The look's text reads ${JSON.stringify(text)}.`);
  check(Number.isSafeInteger(answered.structuredContent?.peerspec_observation), "The look returned no observation receipt.");
  const runId = receipt.action.TurnStarted?.run_id ?? receipt.action.StartedNewTurn?.run_id;
  check(typeof runId === "string", `The request did not start a turn: ${JSON.stringify(receipt)}.`);
  const steps = await invoke(window, "run_work_steps", { run_id: runId });
  const lookStep = steps.find((step) => step.id === LOOK.id);
  const digest = createHash("sha256").update(Buffer.from(image.data, "base64")).digest("hex");
  check(lookStep?.picture?.digest === digest,
    `The tool activity did not retain the exact returned image: ${JSON.stringify(lookStep)}.`);

  // The settled activity group lists the look with the stored picture's thumbnail.
  await window.waitUntil("the settled activity group", () => window.evaluateInFrame(TRANSCRIPT, `(() => {
    const work = document.querySelector(".discussion-work:not(.is-running)");
    return work !== null && work.querySelector('details.work-group-details') !== null;
  })()`).catch(() => false), { timeout: 20_000 });
  const row = await window.waitUntil("the look row with its thumbnail", async () => window.evaluateInFrame(TRANSCRIPT, `(() => {
    const item = document.querySelector(".discussion-work li.work-look");
    const group = item?.closest('details.work-group-details');
    if (group && !group.open) group.querySelector(':scope > summary').click();
    const button = item?.querySelector(":scope > button.work-look-image");
    const image = button?.querySelector("img");
    if (!image?.complete || image.naturalWidth === 0) return null;
    const box = image.getBoundingClientRect();
    return { verb: item.querySelector(".work-verb")?.textContent, label: button.getAttribute("aria-label"), title: button.title,
      natural: [image.naturalWidth, image.naturalHeight], shown: [Math.round(box.width), Math.round(box.height)] };
  })()`).catch(() => null), { timeout: 30_000 });
  check(row.verb === "Image returned", `The look row reads ${JSON.stringify(row)}.`);
  check(row.label === `Preview picture of ${SELECT}` && row.title === `${SELECT} at 800 × 600`, `The thumbnail is named ${JSON.stringify(row)}.`);
  check(row.natural[0] === 800 && row.natural[1] === 600, `The stored picture is ${row.natural.join(" × ")}; expected 800 × 600.`);
  check(row.shown[0] <= 120 && row.shown[1] <= 90 && row.shown[0] > 0, `The thumbnail shows at ${row.shown.join(" × ")}; expected it inside 120 × 90.`);
  await window.screenshot("01-look-row-light");
  await window.setAppearance("Dark");
  await window.screenshot("02-look-row-dark");
  await window.setAppearance("Light");

  // The thumbnail opens the full picture in the preview.
  await window.evaluateInFrame(TRANSCRIPT, `document.querySelector("li.work-look > button.work-look-image").click()`);
  await window.waitForSelector(PREVIEW, { timeout: 10_000 });
  const preview = await window.evaluate(`document.querySelector(${JSON.stringify(PREVIEW)}).getAttribute("aria-label")`);
  check(preview === `Preview of Picture of ${SELECT}`, `The preview is labelled ${JSON.stringify(preview)}.`);
  await window.screenshot("03-look-preview");
  await window.press("Escape");
  await window.waitUntil("the preview to close", () => window.evaluate(`document.querySelector(${JSON.stringify(PREVIEW)}) === null`));
}
