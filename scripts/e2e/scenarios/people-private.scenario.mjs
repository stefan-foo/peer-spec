// SPEC-018 T7 (REQ-116), two apps: "Visible to" on a new discussion of a shared specification, the lock
// of an "Only me" discussion in its header and row, Edit greyed in the guest's own private discussion,
// and neither side's private discussion reaching the other (checked after a shared one synced).
// See people-steps.mjs.

import { choose } from "./collaboration-steps.mjs";
import { PANEL_THREAD, setMessageMode, showPanelList } from "./fixture-project.mjs";
import {
  COMPOSER,
  listRows,
  must,
  openSharedDiscussion,
  postComment,
  SHARED_MARK,
  transcriptShows,
  withPeopleSession,
} from "./people-steps.mjs";

export const name = "people-private";
export const description = "two apps: Visible to, the lock of an Only me discussion, Edit greyed for the guest, private discussions stay on their device";

const PRIVATE_HOST = "Private notes from Alex";
const PRIVATE_GUEST = "Private notes from Anna";
const ONLY_YOU = "Only you can see this discussion";

export async function run(app) {
  await withPeopleSession(app, name, async (session) => {
    const { host, guest, part, note } = session;
    await part("T7 'Visible to', an Only me discussion shows its lock in the header and the row (host)", async () => {
      await host.click(".discussion-start-field");
      await host.waitForSelector(`${PANEL_THREAD} .composer textarea:focus`);
      const choice = await host.evaluate(`(() => {
        const select = document.querySelector(${JSON.stringify(`${PANEL_THREAD} select[aria-label="Visible to"]`)});
        return select === null ? null : { value: select.value, options: [...select.options].map((option) => option.textContent) };
      })()`);
      must(choice !== null, "A new discussion of a shared specification offers no 'Visible to' choice.");
      must(choice.value === "Everyone" && choice.options.join("|") === "Everyone|Only me", `'Visible to' reads ${JSON.stringify(choice)}.`);
      await host.screenshot("t7-01-visible-to");
      await choose(host, PANEL_THREAD, "Visible to", "OnlyMe");
      await host.waitUntil("'Visible to' to read Only me", () =>
        host.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} select[aria-label="Visible to"]`)})?.value === "OnlyMe"`),
      );
      // "Only me" starts like a solo discussion: your agent tagged with Ask; the host may also Edit there.
      const mode = await host.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} .composer-tag-name`)})?.textContent ?? null`);
      if (mode !== "Agent") note(`An 'Only me' draft starts with the agent tag ${JSON.stringify(mode)}; expected "Agent" (tagged, Ask).`);
      const edit = await host.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${PANEL_THREAD} [role=radiogroup][aria-label="Agent action"] [role=radio]`)})].map((radio) => ({ text: radio.textContent, disabled: radio.disabled }))`);
      must(edit.some((radio) => radio.text === "Edit" && !radio.disabled), `The host's own Only me discussion greys Edit: ${JSON.stringify(edit)}.`);
      await host.screenshot("t7-02-only-me-composer");
      await setMessageMode(host, PANEL_THREAD, "comment");
      await host.click(`${COMPOSER} textarea`);
      await host.type(PRIVATE_HOST);
      await host.press("Enter");
      await transcriptShows(host, PRIVATE_HOST);
      const header = await host.evaluate(`(() => {
        const lock = document.querySelector(${JSON.stringify(`${PANEL_THREAD} .thread-bar .discussion-lock, ${PANEL_THREAD} .discussion-lock`)});
        return lock === null ? null : { label: lock.getAttribute("aria-label"), title: lock.title };
      })()`);
      must(header?.label === ONLY_YOU && header.title === ONLY_YOU, `The thread header's lock reads ${JSON.stringify(header)}.`);
      await host.screenshot("t7-03-private-thread");
      await showPanelList(host);
      const row = await host.waitUntil("the private discussion's row", async () => (await listRows(host)).find((entry) => entry.text.includes(PRIVATE_HOST)));
      must(row.lock, "The private discussion's row shows no lock.");
      await host.screenshot("t7-04-private-row");
    });

    await part("T7 the guest's own Only me discussion greys Edit with its reason and stays on the guest's device", async () => {
      await showPanelList(guest);
      await guest.click(".discussion-start-field");
      await guest.waitForSelector(`${PANEL_THREAD} .composer textarea:focus`);
      await choose(guest, PANEL_THREAD, "Visible to", "OnlyMe");
      await guest.waitUntil("'Visible to' to read Only me", () =>
        guest.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} select[aria-label="Visible to"]`)})?.value === "OnlyMe"`),
      );
      await guest.waitUntil("the Ask / Edit control to explain Edit", () =>
        guest.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} [role=radiogroup][aria-label="Agent action"]`)})?.parentElement.title === "Edits need a shared discussion"`),
      { timeout: 20_000 });
      const edit = await guest.evaluate(`(() => {
        const group = document.querySelector(${JSON.stringify(`${PANEL_THREAD} [role=radiogroup][aria-label="Agent action"]`)});
        const radio = [...group.querySelectorAll("[role=radio]")].find((entry) => entry.textContent === "Edit");
        return { disabled: radio.disabled, title: group.parentElement.title };
      })()`);
      must(edit.disabled, `Edit is not greyed in the guest's Only me discussion: ${JSON.stringify(edit)}.`);
      await guest.screenshot("guest-t7-05-edit-greyed");
      await postComment(guest, PANEL_THREAD, PRIVATE_GUEST);
      await transcriptShows(guest, PRIVATE_GUEST);
      await showPanelList(guest);
      const row = await guest.waitUntil("the guest's private row", async () => (await listRows(guest)).find((entry) => entry.text.includes(PRIVATE_GUEST)));
      must(row.lock, "The guest's private discussion shows no lock.");
      await guest.screenshot("guest-t7-06-private-row");
    });

    await part("T7 nothing private reached the other side (checked after a shared discussion synced)", async () => {
      await openSharedDiscussion(session);
      await showPanelList(host);
      await showPanelList(guest);
      const hostRows = await listRows(host);
      const guestRows = await listRows(guest);
      must(hostRows.some((entry) => entry.text.includes(PRIVATE_HOST) && entry.lock), "The host's own private discussion is missing from its list.");
      must(guestRows.some((entry) => entry.text.includes(SHARED_MARK)), "The guest's list lacks the shared discussion; the check proves nothing.");
      must(!guestRows.some((entry) => entry.text.includes(PRIVATE_HOST)), "The guest's list shows the host's Only me discussion.");
      must(!hostRows.some((entry) => entry.text.includes(PRIVATE_GUEST)), "The host's list shows the guest's Only me discussion.");
      await guest.screenshot("guest-t7-07-list-without-host-private");
      await host.screenshot("t7-08-list-without-guest-private");
    });
  });
}
