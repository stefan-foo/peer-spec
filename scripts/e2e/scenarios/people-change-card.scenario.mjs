// SPEC-018 T10 (REQ-120), two apps: an Edit proposal of the host's agent shows the change card in the
// discussion (file · section, +n −m, an excerpt, Accept / Reject for the host) and a Commenter gets no
// decision. See people-steps.mjs.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { requestEdit } from "./agent-edit.mjs";
import { installFakeProvider } from "./fake-provider.mjs";
import { FIXTURE_SPECIFICATION, showPanelList } from "./fixture-project.mjs";
import { changeCard, listRows, must, openDiscussion, shots, withPeopleSession } from "./people-steps.mjs";

export const name = "people-change-card";
export const description = "two apps: the change card of an Edit proposal, with Accept / Reject for the host and none for a Commenter";

const EDIT_TITLE = "Reword the bullet list";
const EDIT_MARK = "Reword the";

export async function run(app) {
  await withPeopleSession(app, name, async ({ host, guest, specification, part, note }) => {
    await part("T10 an Edit proposal shows the change card (file · section, +n −m, excerpt, Accept / Reject for the host)", async () => {
      const original = readFileSync(join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "requirements.md"), "utf8");
      const revised = original.replace("- A bullet list item.", "- A reworded bullet list item.\n- A new bullet list item.");
      must(revised !== original, "The fixture's bullet list item is missing from requirements.md.");
      await installFakeProvider(app, JSON.stringify({ answer: "Reworded the bullet list.", proposal: { rationale: "Reword one bullet and add another." } }), {
        fileName: "provider-edit",
        workspaceSteps: [{ write: { path: "requirements.md", contents: revised } }],
      });
      await requestEdit(host, specification.id, "Reword the first bullet item and add a second.", EDIT_TITLE);
      await openDiscussion(host, EDIT_TITLE);
      const card = await host.waitUntil("the change card", () => changeCard(host), { timeout: 60_000 });
      must(card.header.includes("requirements.md") && card.header.includes("· REQ-002 Show common elements"), `The card's header reads ${JSON.stringify(card.header)}; expected "requirements.md · REQ-002 Show common elements".`);
      must(card.count === "+2 −1", `The card counts ${JSON.stringify(card.count)}; expected "+2 −1".`);
      must(card.excerptRows > 0, "The card shows no excerpt of the changed lines.");
      must(card.buttons.some((text) => /^Accept/.test(text)) && card.buttons.includes("Reject") && card.buttons.includes("Show in document") && card.buttons.includes("Open in review"),
        `The host's card offers ${JSON.stringify(card.buttons)}.`);
      // The mockup's density: one header line, one action row, Accept first, no Refresh for a fresh proposal.
      must(card.headerHeight !== null && card.headerHeight < 24, `The card's header is ${String(card.headerHeight)} px high; expected one line.`);
      must(card.buttonTops === 1 && card.clipped === 0, `The card's buttons sit on ${String(card.buttonTops)} lines and ${String(card.clipped)} are clipped; expected one line, none clipped.`);
      must(card.actionRows === 1, `The card has ${String(card.actionRows)} action rows; expected one.`);
      must(card.buttons[0] === "Accept" && card.buttons[1] === "Reject", `The card's actions read ${JSON.stringify(card.buttons)}; expected Accept, Reject first.`);
      must(!card.buttons.includes("Refresh"), `The fresh proposal's card offers Refresh: ${JSON.stringify(card.buttons)}.`);
      must(card.sectionTitle?.endsWith("› REQ-002 Show common elements") === true, `The section's tooltip reads ${JSON.stringify(card.sectionTitle)}; expected the heading path ending in "REQ-002 Show common elements".`);
      await shots(host, "t10-01-host-change-card");
    });

    await part("T10 a Commenter sees no Accept / Reject", async () => {
      // The proposal reaches a replica only if the host shares it; a missing card is recorded, not failed.
      // The marker is in the title and in the request, so the row is found whichever of them the guest's list shows.
      await showPanelList(guest);
      const row = await guest.waitUntil("the Edit discussion in the guest's list", async () => (await listRows(guest)).find((entry) => entry.text.includes(EDIT_MARK)), { timeout: 60_000 }).catch(() => null);
      if (row === null) await guest.screenshot("guest-t10-00-list-without-edit");
      must(row !== null, `The guest's list never shows the Edit discussion; it lists ${JSON.stringify((await listRows(guest)).map((entry) => entry.text))}.`);
      note(`The guest's row of the Edit discussion reads ${JSON.stringify(row.text)}.`);
      await openDiscussion(guest, EDIT_MARK);
      const seen = await guest.waitUntil("the guest's view of the proposal", () => changeCard(guest), { timeout: 20_000 }).catch(() => null);
      await guest.screenshot("guest-t10-02-commenter-card");
      if (seen === null) {
        note("unverified: the Commenter's thread shows no change card at all (the host's proposal does not reach a replica); no Accept / Reject either, but the card itself was not compared.");
      } else {
        must(!seen.buttons.some((text) => /^Accept|^Reject/.test(text)), `The Commenter's card offers ${JSON.stringify(seen.buttons)}.`);
      }
    });
  });
}
