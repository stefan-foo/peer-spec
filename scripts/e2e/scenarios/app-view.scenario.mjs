// Optional pictures of Peer Spec's own main webview: even Full access asks; Allow is one call,
// a chat grant covers later calls, and revocation restores the question. The activity keeps the
// exact image returned by MCP. No real model or desktop screenshot capability is used.
import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { ask, FULL_ACCESS_APPROVALS, installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, sendMessage, TRANSCRIPT, transcriptShows } from "./conversation-steps.mjs";

export const name = "app-view";
export const description = "optional Peer Spec pictures require a separate grant in Full access; once/chat/deny/revoke and exact tool-image activity";

const CARD = `${PANEL_THREAD} .app-view-approval`;
const THREAD = { threadId: "${/params/threadId}", turnId: "fixture-turn" };
const ANSWER = "The optional picture requests finished.";
const check = (condition, message) => { if (!condition) throw new StepFailure(message); };

function imageCall(id, resultPath) {
  const item = { id, type: "mcpToolCall", server: "peerspec", tool: "look_at_peer_spec", arguments: { reason: "Inspect the visible layout." } };
  return [
    { emit: { method: "item/started", params: { ...THREAD, item: { ...item, status: "inProgress" } } } },
    { mcp_call: { server: item.server, tool: item.tool, arguments: item.arguments } },
    { write: { path: resultPath, contents: "${/mcp_result}" } },
    { emit: { method: "item/completed", params: { ...THREAD, item: { ...item, status: "completed", result: "${/mcp_result}" } } } },
  ];
}

async function expectCard(window) {
  await window.waitForSelector(`${CARD} button:enabled`, { timeout: 60_000 });
  const text = await window.evaluate(`document.querySelector(${JSON.stringify(CARD)}).innerText`);
  check(text.includes("Peer Spec") && text.includes("Inspect the visible layout."), `The capture approval lacks its target or reason: ${text}.`);
}

async function choose(window, label) {
  if (label === "Allow for this chat") {
    await window.click(`${CARD} button[aria-haspopup="menu"]`);
    await window.clickByName(label, { role: "menuitem" });
  } else {
    await window.clickByName(label, { role: "button" });
  }
}

async function result(window, path) {
  await window.waitUntil("the tool result", () => existsSync(path), { timeout: 60_000 });
  return JSON.parse(readFileSync(path, "utf8"));
}

async function verifyImage(window, runId, itemId, returned) {
  const image = returned.content?.find((item) => item.type === "image");
  check(returned.isError !== true && image?.mimeType?.startsWith("image/"), `No image was returned: ${JSON.stringify(returned).slice(0, 500)}.`);
  const digest = createHash("sha256").update(Buffer.from(image.data, "base64")).digest("hex");
  const steps = await invoke(window, "run_work_steps", { run_id: runId });
  const step = steps?.find((step) => step.id === itemId);
  check(step?.picture?.digest === digest, `The activity does not reference the exact tool image: ${JSON.stringify(step)}.`);
  // The transcript additionally resolves the object through its normal authorized image path.
  await window.waitUntil("the tool image thumbnail", () => window.evaluateInFrame(TRANSCRIPT, `(() => {
    for (const group of document.querySelectorAll("details.work-group-details")) group.open = true;
    return [...document.querySelectorAll("li.work-look img")].some((image) => image.complete && image.naturalWidth > 0);
  })()`), { timeout: 20_000 });
}

async function settled(window, conversationId) {
  await window.waitUntil("the conversation's turns to settle", async () => {
    const runs = await invoke(window, "conversation_work_steps", { conversation_id: conversationId });
    return runs.length > 0 && runs.every((run) => ["Completed", "Failed", "Stopped"].includes(run.status));
  }, { timeout: 30_000 });
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await window.setAppearance("Light");
  const specification = await fixtureSpecification(window);
  const once = join(app.runDirectory, "once.json");
  const denied = join(app.runDirectory, "denied.json");
  await installFakeProvider(app, ANSWER, { approvals: FULL_ACCESS_APPROVALS, workspaceSteps: [
    ...imageCall("once", once), ...imageCall("denied", denied),
  ] });
  await invoke(window, "save_provider_mode", { provider: "codex", mode: "full_access" });
  const first = await ask(window, specification.id, "Inspect Peer Spec with a separate capture grant");
  const runId = first.action.TurnStarted?.run_id ?? first.action.StartedNewTurn?.run_id;
  check(typeof runId === "string", `No turn started: ${JSON.stringify(first)}.`);
  await openDiscussionRow(window, "Inspect Peer Spec with a separate capture grant");
  await expectCard(window);
  check(!existsSync(once), "Full access returned an app picture before capture approval.");
  await window.screenshot("01-approval-light");
  await window.setAppearance("Dark");
  await window.screenshot("02-approval-dark");
  await window.emulateViewport(900, 600);
  await window.screenshot("03-approval-narrow");
  await window.emulateViewport(null);
  await window.setAppearance("Light");
  await choose(window, "Allow");
  const captured = await result(window, once);
  await expectCard(window);
  check(!existsSync(denied), "Allow once unexpectedly granted the second call.");
  await window.click("button.sidebar-home-row");
  await window.waitForSelector("main.home");
  await window.waitForSelector('.agent-status-button[aria-label*="screenshot" i]');
  await window.click(".agent-status-button");
  const backgroundCard = ".agent-status-popover .app-view-approval";
  await window.waitForSelector(`${backgroundCard} button:enabled`);
  const chat = await window.evaluate(`document.querySelector(${JSON.stringify(backgroundCard)}).innerText`);
  check(chat.includes("Inspect Peer Spec with a separate capture grant"), `The background approval does not identify its chat: ${chat}.`);
  await window.screenshot("05-background-approval");
  await choose(window, "Deny");
  check((await result(window, denied)).isError === true, "Deny returned an app image.");
  await window.press("Escape");
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await openDiscussionRow(window, "Inspect Peer Spec with a separate capture grant");
  await transcriptShows(window, ANSWER);
  await settled(window, first.conversation_id);
  await verifyImage(window, runId, "once", captured);
  const steps = await invoke(window, "run_work_steps", { run_id: runId });
  check(steps.find((step) => step.id === "denied")?.picture == null, "The denied call acquired another call's image.");
  await window.screenshot("04-returned-image");
  await window.evaluateInFrame(TRANSCRIPT, `document.querySelector("li.work-look > button.work-look-image").click()`);
  await window.waitForSelector('dialog.attachment-preview img');
  await window.screenshot("06-app-image-preview");
  await window.press("Escape");
  await window.waitUntil("the preview to close", () => window.evaluate('document.querySelector("dialog.attachment-preview") === null'));

  const granted = join(app.runDirectory, "chat.json");
  const repeated = join(app.runDirectory, "chat-again.json");
  await installFakeProvider(app, ANSWER, { approvals: FULL_ACCESS_APPROVALS, workspaceSteps: [
    ...imageCall("chat", granted), ...imageCall("chat-again", repeated),
  ] });
  await sendMessage(window, "Inspect again and allow this chat");
  await expectCard(window);
  await choose(window, "Allow for this chat");
  await result(window, granted);
  check((await result(window, repeated)).isError !== true, "The chat grant did not cover the next capture.");
  await window.waitUntil("the capture calls to finish", async () => (await invoke(window, "pending_app_views", {})).length === 0);
  await settled(window, first.conversation_id);
  await window.click(`${PANEL_THREAD} .composer-access .composer-chip`);
  await window.clickByName("App screenshots allowed", { role: "menuitemcheckbox" });

  const revoked = join(app.runDirectory, "revoked.json");
  await installFakeProvider(app, ANSWER, { approvals: FULL_ACCESS_APPROVALS, workspaceSteps: imageCall("revoked", revoked) });
  await sendMessage(window, "Ask after revoking capture access");
  await expectCard(window);
  check(!existsSync(revoked), "The revoked chat grant still returned an image.");
  await choose(window, "Deny");
  check((await result(window, revoked)).isError === true, "The post-revocation denial returned an image.");
  await settled(window, first.conversation_id);
}
