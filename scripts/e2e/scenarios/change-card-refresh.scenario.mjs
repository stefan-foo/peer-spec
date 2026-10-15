// The agent's change card in a discussion offers Refresh in its action row while the core blocks
// accepting for want of a current preview, and Accept is available again once it can be prepared. The preview is
// not current when it cannot be prepared against the files on disk: here the file the suggestion adds
// exists by the time the preview is read (`review/preview.rs`, `target_inventory`). See reviewModel.ts
// `needsRefresh`.

import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

import { fixtureSpecification, requestEdit } from "./agent-edit.mjs";
import { installFakeProvider } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, openFixtureDocument } from "./fixture-project.mjs";
import { changeCard, must, openDiscussion, THREAD_FRAME } from "./people-steps.mjs";

export const name = "change-card-refresh";
export const description = "the change card offers Accept (disabled), Reject, Refresh and Open in review when the preview is no longer current, keeps Refresh after a Refresh that is still blocked, and offers Accept again once the file is gone";

const EDIT_TITLE = "Reword the bullet list";
const ADDED = "notes.md";
const CARD = ".change-card";

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const file = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "requirements.md");
  const original = readFileSync(file, "utf8");
  const revised = original.replace("- A bullet list item.", "- A reworded bullet list item.\n- A new bullet list item.");
  must(revised !== original, "The fixture's bullet list item is missing from requirements.md.");
  await installFakeProvider(app, JSON.stringify({ answer: "Reworded the bullet list.", proposal: { rationale: "Reword one bullet and add a file." } }), {
    workspaceSteps: [
      { write: { path: "requirements.md", contents: revised } },
      { write: { path: ADDED, contents: "# Notes\n" } },
    ],
  });
  const specification = await fixtureSpecification(window);
  await requestEdit(window, specification.id, "Reword the first bullet item and add notes.", EDIT_TITLE);
  await openDiscussion(window, EDIT_TITLE);

  const fresh = await window.waitUntil("the change card", () => changeCard(window), { timeout: 60_000 });
  must(fresh.actionRows === 1 && fresh.buttons[0] === "Accept" && !fresh.buttons.includes("Refresh"),
    `The fresh card offers ${JSON.stringify(fresh.buttons)} in ${String(fresh.actionRows)} rows; expected Accept first, no Refresh.`);

  // A file now exists where the suggestion adds one: the core cannot prepare a current preview.
  const added = join(dirname(file), ADDED);
  writeFileSync(added, "# Written elsewhere\n");
  const stale = await window.waitUntil("Refresh on the change card", async () => {
    const card = await changeCard(window);
    return card !== null && card.buttons.includes("Refresh") ? card : null;
  }, { timeout: 30_000 });
  must(stale.actionRows === 1 && stale.clipped === 0, `The stale card has ${String(stale.actionRows)} action rows, ${String(stale.clipped)} clipped.`);
  // At the panel's default width the five controls may wrap; Show in document and Open in review then move
  // to the next line together, at its end, rather than one at a time.
  console.log(`stale card: its buttons sit on ${String(stale.buttonTops)} line(s)`);
  // The card is drawn again while the preview is re-read, so the facts are taken once it is there.
  const end = await window.waitUntil("the change card's action row", async () => (await onCardDocument(window, endGroupFacts))?.value ?? null);
  must(end !== null && end.tops === 1 && end.atEnd && end.decisionsAtStart, `The card's decisions do not start the row, or Show in document and Open in review are split or not at its end: ${JSON.stringify(end)}.`);
  await window.screenshot("01-stale-card");
  const order = stale.buttons.filter((text) => ["Accept", "Reject", "Refresh", "Open in review"].includes(text));
  must(JSON.stringify(order) === JSON.stringify(["Accept", "Reject", "Refresh", "Open in review"]), `The stale card's actions read ${JSON.stringify(stale.buttons)}.`);
  must(await acceptDisabled(window), "Accept is enabled although the preview is not current.");

  // Refresh while the path is still taken recalculates and the core still has no current preview.
  await clickRefresh(window);
  await new Promise((resolve) => setTimeout(resolve, 2_000));
  const again = await changeCard(window);
  console.log("card after Refresh while blocked", JSON.stringify(again?.buttons));
  must(again !== null && again.buttons.includes("Refresh") && (await acceptDisabled(window)) === true, `After Refresh with the path still taken the card offers ${JSON.stringify(again?.buttons)}.`);
  await window.screenshot("02-refreshed-still-blocked");

  // The path is free again. The app re-reads the preview of a suggestion whose file changed by itself
  // (the change feed's DocumentChanged), so Accept returns without a Refresh click: the click cannot be
  // held back long enough for a scenario to make it the step that restores Accept.
  rmSync(added);
  const current = await window.waitUntil("Accept to be available again", async () => {
    const card = await changeCard(window);
    return card !== null && !card.buttons.includes("Refresh") && (await acceptDisabled(window)) === false ? card : null;
  }, { timeout: 30_000 });
  must(current.buttons[0] === "Accept" && current.actionRows === 1, `After Refresh the card offers ${JSON.stringify(current.buttons)}.`);
  await window.screenshot("03-accept-available-again");
}

/** Runs `expression` on the change card's own document: the page, else the transcript frame that holds the card. */
async function onCardDocument(window, expression) {
  const inPage = await window.evaluate(`document.querySelector(${JSON.stringify(CARD)}) === null ? null : (${expression})`);
  if (inPage !== null) return { value: inPage, frame: false };
  const inFrame = await window.evaluateInFrame(THREAD_FRAME, `document.querySelector(${JSON.stringify(CARD)}) === null ? null : (${expression})`);
  return inFrame === null ? null : { value: inFrame, frame: true };
}

/** The card's end group (Show in document, Open in review): on how many lines its controls sit and whether it ends the row. */
const endGroupFacts = `(() => {
  const group = document.querySelector(${JSON.stringify(`${CARD} .proposal-decisions-end`)});
  if (group === null) return { tops: 0, atEnd: false, decisionsAtStart: false };
  const row = group.parentElement.getBoundingClientRect();
  const first = group.parentElement.querySelector("button");
  const tops = new Set([...group.children].map((child) => Math.round(child.getBoundingClientRect().top)));
  return {
    tops: tops.size,
    atEnd: Math.abs(group.getBoundingClientRect().right - row.right) <= 1,
    decisionsAtStart: first !== null && Math.abs(first.getBoundingClientRect().left - row.left) <= 1,
  };
})()`;

/** Whether the change card's Accept button is disabled, or null while the card has none. */
const acceptDisabled = async (window) => (await onCardDocument(window, `(() => {
  const accept = [...document.querySelectorAll(${JSON.stringify(`${CARD} button`)})].find((button) => button.textContent.trim() === "Accept");
  return accept === undefined ? null : accept.disabled;
})()`))?.value ?? null;

/** Clicks the change card's Refresh with the real mouse, in the page or the transcript frame (scrolled into view). */
async function clickRefresh(window) {
  const point = await window.waitUntil("the Refresh button", async () => {
    const found = await onCardDocument(window, `(() => {
      const button = [...document.querySelectorAll(${JSON.stringify(`${CARD} button`)})].find((entry) => entry.textContent.trim() === "Refresh" && !entry.disabled);
      if (button === undefined) return null;
      button.scrollIntoView({ block: "nearest" });
      const rect = button.getBoundingClientRect();
      return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
    })()`);
    if (found?.value == null) return null;
    if (!found.frame) return found.value;
    const origin = await window.evaluate(`(() => { const rect = document.querySelector(${JSON.stringify(THREAD_FRAME)}).getBoundingClientRect(); return { x: rect.left, y: rect.top }; })()`);
    return { x: origin.x + found.value.x, y: origin.y + found.value.y };
  });
  await window.clickAt(point.x, point.y);
}
