// Sending composer attachments to the (fake) Codex: a pasted image with text reaches the turn as a
// `localImage` input item whose file is the pasted bytes; a message of only an image can be sent;
// during a running turn Send's tooltip says attachments cannot steer while an image is in the draft, the
// message waits as a follow-up that shows its attachment and reaches the next turn with the image.
// Needs fake-codex.exe.

import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { FIELD, fixtureSpecification, startDiscussion, transcriptShows } from "./conversation-steps.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD, pinDiscussionsPanel, showDiscussionsPanel } from "./fixture-project.mjs";
import { COMPOSER, PAPERCLIP, SEND, pasteFiles, pngBytes, waitForTiles } from "./attachment-steps.mjs";

export const name = "composer-attachments-send";
export const description =
  "a pasted image reaches the fake Codex as a localImage input item holding its bytes, a message of only an image is sent, and during a running turn a draft with an image cannot steer (Send's tooltip says so) while the follow-up shows its attachment and reaches the next turn (needs the fake-codex binary)";

const ANSWER = "Noted.";
const MODELS = [{ id: "fixture", displayName: "Fixture", efforts: ["high"], defaultEffort: "high", inputModalities: ["text", "image"] }];
const FOLLOW_UPS = `${PANEL_THREAD} ul[aria-label="Follow-ups"]`;

const screenshot = (hue) => ({ name: "image.png", type: "image/png", bytes: pngBytes(240, 160, hue) });

/** The `turn/start` requests the fake received, with their input items. */
function turnStarts(requests) {
  if (!existsSync(requests)) return [];
  return readFileSync(requests, "utf8")
    .split("\n")
    .filter((line) => line.trim() !== "")
    .map((line) => JSON.parse(line))
    .filter((request) => request.method === "turn/start")
    .map((request) => request.params.input);
}

/** Waits until the fake has seen `count` turn starts and returns the newest one's input items. */
async function newestTurn(window, requests, count) {
  const inputs = await window.waitUntil(`${String(count)} turn start(s)`, () => {
    const found = turnStarts(requests);
    return found.length >= count ? found : null;
  }, { timeout: 60_000 });
  return inputs[count - 1];
}

/** The discussion's messages from the core. */
async function messages(window, specificationId) {
  const page = await invoke(window, "discussion_summaries", { specification_id: specificationId, scope: null, filter: "All", sort: "OldestCreated", cursor: null });
  if (page.items.length !== 1) throw new StepFailure(`The specification has ${String(page.items.length)} discussions; expected 1.`);
  return (await invoke(window, "message_page", { conversation_id: page.items[0].id, after: 0 })).messages;
}

/** Fails unless `input` holds a `localImage` whose file exists and has exactly `bytes`. */
function expectImage(input, bytes, what) {
  const images = input.filter((item) => item.type === "localImage");
  if (images.length !== 1) throw new StepFailure(`${what}: the turn input holds ${JSON.stringify(input)}; expected one localImage item.`);
  const { path } = images[0];
  if (!existsSync(path)) throw new StepFailure(`${what}: the localImage path ${path} does not exist.`);
  if (!readFileSync(path).equals(bytes)) throw new StepFailure(`${what}: the file at ${path} is not the pasted image.`);
}

const sendEnabled = (window) => window.evaluate(`document.querySelector(${JSON.stringify(SEND)})?.disabled === false`);

export async function run(app) {
  let { window } = app;
  await addFixtureProject(app);
  const requests = join(app.runDirectory, "codex-requests.jsonl");
  const release = join(app.runDirectory, "release");
  writeFileSync(release, "");
  await installFakeProvider(app, ANSWER, { models: MODELS, localImages: true, requests, releaseFile: release });
  // The launch discovers the models, so the composer knows which of them read images.
  await app.restart();
  ({ window } = app);
  await window.waitForSelector("main.home", { timeout: 20_000 });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const specification = await fixtureSpecification(window);
  await startDiscussion(window);
  await window.waitForSelector(`${PAPERCLIP}:not([disabled])`, { timeout: 30_000 });

  // An image with text.
  const first = screenshot(0);
  await pasteFiles(window, [first]);
  await waitForTiles(window, 1);
  await window.click(FIELD);
  await window.type("What does this banner say?");
  await window.waitUntil("Send to be enabled", () => sendEnabled(window));
  await window.screenshot("01-image-and-text");
  await window.press("Enter");
  await transcriptShows(window, ANSWER);
  expectImage(await newestTurn(window, requests, 1), first.bytes, "Image with text");
  const sent = await messages(window, specification.id);
  const human = sent.filter((message) => message.author === "LocalHuman");
  if (human.length !== 1 || human[0].body !== "What does this banner say?" || human[0].attachments.length !== 1 || human[0].attachments[0].name !== "image.png") {
    throw new StepFailure(`The core holds ${JSON.stringify(human)}; expected one message with its text and image.png.`);
  }
  await waitForTiles(window, 0);
  await window.screenshot("02-sent");

  // A message of only an image: Send is available and the turn gets the image.
  const second = screenshot(1);
  await pasteFiles(window, [second]);
  await waitForTiles(window, 1);
  await window.click(FIELD);
  await window.waitUntil("Send to be enabled for an image alone", () => sendEnabled(window));
  await window.press("Enter");
  expectImage(await newestTurn(window, requests, 2), second.bytes, "Image alone");
  await window.waitUntil("the second answer", async () => (await messages(window, specification.id)).filter((message) => message.author !== "LocalHuman").length === 2, { timeout: 60_000 });
  const alone = (await messages(window, specification.id)).filter((message) => message.author === "LocalHuman")[1];
  if (alone.body.trim() !== "" || alone.attachments.length !== 1) {
    throw new StepFailure(`The second message is ${JSON.stringify(alone)}; expected no text and one attachment.`);
  }

  // During a running turn: a draft with an image cannot steer (Send's tooltip says so); Enter keeps it as a follow-up.
  rmSync(release);
  await window.click(FIELD);
  await window.type("Hold this turn");
  await window.waitUntil("Send to be enabled", () => sendEnabled(window));
  await window.press("Enter");
  await window.waitForSelector(`${COMPOSER} button[aria-label="Stop"]`, { timeout: 30_000 });
  const third = screenshot(2);
  await pasteFiles(window, [third]);
  await waitForTiles(window, 1);
  await window.click(FIELD);
  await window.type("And this one afterwards");
  const send = await window.waitUntil("Send's tooltip", () => window.evaluate(`(() => {
    const button = document.querySelector(${JSON.stringify(`${COMPOSER} button[aria-label="Send"]`)});
    const steer = [...document.querySelectorAll(${JSON.stringify(`${COMPOSER} button`)})].some((candidate) => /steer/i.test(candidate.textContent));
    return button === null || !button.title.includes("Attachments") ? null : { title: button.title, steer };
  })()`));
  if (send.steer || !send.title.includes("Attachments can’t steer a running turn") || send.title.includes("Steer now")) {
    throw new StepFailure(`Send reads ${JSON.stringify(send)}; expected the attachment reason and no steering.`);
  }
  await window.screenshot("03-steer-disabled");
  // Stop, the paperclip and Send together stay inside the composer box (the row wraps instead of overflowing).
  const outside = await window.evaluate(`(() => {
    const box = document.querySelector(${JSON.stringify(`${COMPOSER} .composer-box`)}).getBoundingClientRect();
    return [...document.querySelectorAll(${JSON.stringify(`${COMPOSER} .composer-controls button`)})]
      .filter((button) => { const rect = button.getBoundingClientRect(); return rect.right > box.right || rect.left < box.left; })
      .map((button) => button.getAttribute("aria-label") ?? button.textContent.trim());
  })()`);
  if (outside.length > 0) throw new StepFailure(`The controls ${JSON.stringify(outside)} leave the composer box while a turn runs.`);
  await window.waitUntil("Send to be enabled", () => sendEnabled(window));
  await window.press("Enter");
  const followUp = await window.waitUntil("the follow-up", () => window.evaluate(`document.querySelector(${JSON.stringify(`${FOLLOW_UPS} li`)})?.textContent ?? null`));
  if (!followUp.includes("And this one afterwards") || !followUp.includes("1 file")) {
    throw new StepFailure(`The follow-up row reads ${JSON.stringify(followUp)}; expected its text and "1 file".`);
  }
  const rowSteer = await window.evaluate(`(() => {
    const button = document.querySelector(${JSON.stringify(`${FOLLOW_UPS} li button[aria-label^="Steer with"]`)});
    return { disabled: button.disabled, title: button.title };
  })()`);
  if (!rowSteer.disabled) throw new StepFailure(`The follow-up's Steer is ${JSON.stringify(rowSteer)}; expected it disabled.`);
  await window.screenshot("04-follow-up");

  // The turn ends; the follow-up becomes the next turn and carries the image.
  writeFileSync(release, "");
  expectImage(await newestTurn(window, requests, 4), third.bytes, "Follow-up");
  // The follow-up's turn finishes; quitting while it still ran would ask to stop it first.
  await window.waitUntil("the follow-up's turn to finish", () => window.evaluate(
    `document.querySelector(${JSON.stringify(`${COMPOSER} button[aria-label="Stop"]`)}) === null`,
  ), { timeout: 30_000 });
}
