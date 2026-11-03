// SPEC-035 D3 in collaboration, two apps (a host and a Commenter guest; needs `fake-codex.exe`, here
// scripted as OpenCode): the host allows commands for the shared discussion ("Allow for this
// discussion" on its own turn's approval card, and the Access chip then names the allowance). A request
// of the guest that the host approves never uses that allowance: its command asks the host again, with
// only Deny and Allow on the card, and Allow finishes the turn for both. See people-steps.mjs.

import { ask, installFakeOpenCode, OPENCODE_CHOICE, openCodeChunk, openCodeEnd, openCodePermission } from "./fake-provider.mjs";
import { PANEL_THREAD } from "./fixture-project.mjs";
import { approvedRequest, must, openDiscussion, shots, transcriptCount, transcriptShows, withPeopleSession } from "./people-steps.mjs";

export const name = "people-allowed-commands";
export const description =
  "two apps: commands allowed for the host's discussion do not apply to the guest's approved request, whose command asks the host with Deny and Allow only";

const CARD = `${PANEL_THREAD} .agent-approval`;
const COMMAND = "git status";
const QUESTION = "Run the status command";
const RAN = "The command ran.";

/** The agent's reply to a permission request answered with allow once: `then` runs next. */
const allowedOnce = (id, then) => ({ reply: true, id, when: [{ pointer: "/result/outcome/optionId", equals: "once" }], steps: then });

/** The labels of the buttons of the host's approval card, once it shows `COMMAND` with its answers enabled. */
async function cardButtons(host) {
  await host.waitForSelector(`${CARD} button:enabled`, { timeout: 60_000 });
  await host.waitForText(COMMAND);
  return host.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${CARD} button`)})].map((button) => button.getAttribute("aria-label") ?? button.textContent.trim())`);
}

const cardGoes = (host) =>
  host.waitUntil("the approval card to go", () => host.evaluate(`document.querySelector(${JSON.stringify(CARD)}) === null`), { timeout: 30_000 });

export async function run(app) {
  await withPeopleSession(app, name, async (session) => {
    const { host, guest, specification, part } = session;
    // Every turn asks to run the command once and answers when it is allowed.
    await installFakeOpenCode(app, {
      asDefault: true,
      prompt: [openCodeChunk("Checking the status."), openCodePermission("first", COMMAND)],
      rules: [allowedOnce("first", [openCodeChunk(RAN), openCodeEnd])],
    });

    await part("the host allows commands for the shared discussion from its own turn's approval card", async () => {
      await ask(host, specification.id, QUESTION, OPENCODE_CHOICE);
      await openDiscussion(host, QUESTION);
      await openDiscussion(guest, QUESTION, 60_000);
      const buttons = await cardButtons(host);
      must(JSON.stringify(buttons) === JSON.stringify(["Deny", "Allow", "More approval options"]), `The host's own card has ${JSON.stringify(buttons)}; expected Deny, Allow and More approval options.`);
      await host.click(`${CARD} button[aria-label='More approval options']`);
      await host.waitForSelector(".ps-menu");
      await host.clickByName("Allow for this discussion", { role: "menuitem" });
      await transcriptShows(host, RAN);
      await cardGoes(host);
      const chip = `${PANEL_THREAD} button[aria-label^="Access:"]`;
      await host.waitUntil("the Access chip to name the allowance", async () =>
        (await host.evaluate(`document.querySelector(${JSON.stringify(chip)})?.getAttribute("aria-label")`)) === "Access: Ask · Review first, commands allowed",
      );
    });

    await part("the guest's approved request asks the host for its command, with Deny and Allow only", async () => {
      await approvedRequest(session, "Run the status command for me");
      const buttons = await cardButtons(host);
      must(JSON.stringify(buttons) === JSON.stringify(["Deny", "Allow"]), `The card for Anna's request has ${JSON.stringify(buttons)}; expected Deny and Allow only.`);
      await shots(host, "01-host-approval-for-anna");
      await host.clickByName("Allow", { role: "button" });
      await cardGoes(host);
      await guest.waitUntil("the guest to see the second answer", async () => (await transcriptCount(guest, RAN)) >= 2, { timeout: 60_000 });
      await shots(guest, "02-guest-answered");
    });
  });
}
