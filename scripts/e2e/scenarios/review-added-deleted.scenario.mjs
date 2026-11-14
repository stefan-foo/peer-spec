// Direct edits: text and binary files share Git-backed review and guarded Undo.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { StepFailure } from "../window.mjs";
import { fixtureSpecification, openRequestThread, requestEdit, selectReviewFile } from "./agent-edit.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD, pinDiscussionsPanel, showDiscussionsPanel } from "./fixture-project.mjs";

export const name = "review-added-deleted";
export const description = "direct text and binary edits, full review in both appearances, and exact-byte Undo";

export async function run(app) {
  const { window } = app;
  const folder = join(app.projectDirectory, ".specs", "E2E-001-reading-fixture");
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const specification = await fixtureSpecification(window);
  const original = readFileSync(join(folder, "requirements.md"), "utf8");
  const logo = Buffer.from([0, 255, 13, 10, 42]);
  const font = Buffer.from([0, 1, 254, 2]);
  mkdirSync(join(folder, "assets"), { recursive: true });
  writeFileSync(join(folder, "assets/logo.png"), logo);
  writeFileSync(join(folder, "assets/font.woff2"), font);
  const revised = original + "\n## Scope\n\nWritten directly.\n";
  await installFakeProvider(app, "Updated the document and its assets.", {
    workspaceSteps: [
      { write: { path: "requirements.md", contents: revised } },
      { write: { path: "assets/logo.png", contents: "\u0000updated image" } },
      { delete: "assets/font.woff2" },
      { write: { path: "assets/new.woff2", contents: "\u0000new font" } },
      { write: { path: "contact.vcf", contents: "BEGIN:VCARD\r\nFN:Peer Spec\r\nEND:VCARD\r\n" } },
    ],
  });
  const { conversationId } = await requestEdit(window, specification.id, "Update text and binary assets.", "Git checkpoint review");
  if (readFileSync(join(folder, "requirements.md"), "utf8") !== revised ||
      existsSync(join(folder, "assets/font.woff2")) ||
      !existsSync(join(folder, "assets/new.woff2"))) {
    throw new StepFailure("The agent's edits were not written directly.");
  }
  await window.waitUntil("one accepted review record", async () => {
    const proposals = await invoke(window, "list_proposals", { conversation_id: conversationId, after_ordinal: 0 });
    return proposals.length === 1 && proposals[0].status === "Accepted";
  }, { timeout: 30_000 });
  await openRequestThread(window, "Git checkpoint review");
  await window.waitForText("5 files changed");
  const card = await window.evaluate(`document.querySelector(${JSON.stringify(PANEL_THREAD + " .change-card")}).innerText`);
  if (/Not included|Left out|Accept all/.test(card)) {
    throw new StepFailure("The direct turn still shows excluded assets or acceptance controls.");
  }
  await window.screenshot("01-direct-changes");
  await window.clickByName("Review", { role: "button" });
  await window.waitForSelector('dialog[open] [role="listbox"][aria-label="Changed files"]');
  await selectReviewFile(window, "assets/logo.png");
  await window.waitForText("No text diff available for this file.");
  await window.screenshot("02-binary-review");
  await selectReviewFile(window, "assets/font.woff2");
  await window.waitForText("No text diff available for this file.");
  await selectReviewFile(window, "contact.vcf");
  await window.waitForText("BEGIN:VCARD");
  await window.screenshot("03-vcard-review");
  await window.focusApplicationPage();
  await window.press("Escape");
  await window.waitUntil("review closed", () => window.evaluate('document.querySelector("dialog[open]") === null'));
  const first = await window.evaluate('document.documentElement.dataset.theme');
  await window.setAppearance(first === "dark" ? "Light" : "Dark");
  await window.emulateViewport(900);
  await window.clickByName("Review", { role: "button" });
  await window.waitForSelector('dialog[open] [role="listbox"][aria-label="Changed files"]');
  await selectReviewFile(window, "assets/new.woff2");
  await window.waitForText("No text diff available for this file.");
  await window.screenshot("04-binary-review-other-appearance");
  await window.emulateViewport(null);
  await window.focusApplicationPage();
  await window.press("Escape");
  await window.waitUntil("review closed", () => window.evaluate('document.querySelector("dialog[open]") === null'));
  await window.click(`${PANEL_THREAD} .proposal-card button[title="Undo the changes this made"]:enabled`);
  await window.waitUntil("all exact source bytes restored", () =>
    existsSync(join(folder, "assets/font.woff2")) &&
    readFileSync(join(folder, "assets/font.woff2")).equals(font) &&
    readFileSync(join(folder, "assets/logo.png")).equals(logo) &&
    readFileSync(join(folder, "requirements.md"), "utf8") === original &&
    !existsSync(join(folder, "assets/new.woff2")) &&
    !existsSync(join(folder, "contact.vcf")), { timeout: 30_000 });
  await window.waitForText("Undone");
  await window.screenshot("05-undone");
}
