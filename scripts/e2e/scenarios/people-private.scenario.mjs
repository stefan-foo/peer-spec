// SPEC-018 T7 (REQ-116), two apps: "Visible to" on a new discussion of a shared specification, the lock
// of an "Only me" discussion in its header and row, the guest's own private discussion sending to
// Your agent for an answer only (SPEC-020 D1; the core offers no edits there), and neither side's private
// discussion reaching the other (checked after a shared one synced).
// See people-steps.mjs.

import { choose } from "./collaboration-steps.mjs";
import { PANEL_THREAD, recipient, setRecipient, showPanelList } from "./fixture-project.mjs";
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
export const description = "two apps: Visible to, the lock of an Only me discussion, answer-only sending for the guest, private discussions stay on their device";

const PRIVATE_HOST = "Private notes from Alex";
const PRIVATE_GUEST = "Private notes from Anna";
const ONLY_YOU = "Only you can see this discussion";

/** Send's tooltip in the thread's composer; it names an answer-only send ("Send to your agent for an answer"). */
const sendTitle = (window) =>
  window.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} .composer button[data-variant="prominent"][aria-label="Send"]`)})?.title ?? ""`);

export async function run(app) {
  await withPeopleSession(app, name, async (session) => {
    const { host, guest, part, note } = session;
    await part("T7 'Visible to', an Only me discussion shows its lock in the header and the row (host)", async () => {
      await host.click(".discussion-start-field");
      await host.waitForSelector(`${PANEL_THREAD} .composer textarea:focus`);
      // The core offers the choice once the specification's sharing state reached the window.
      const choice = await host.waitUntil("a new discussion of a shared specification to offer 'Visible to'", () => host.evaluate(`(() => {
        const select = document.querySelector(${JSON.stringify(`${PANEL_THREAD} select[aria-label="Chat visibility"]`)});
        return select === null ? null : { value: select.value, options: [...select.options].map((option) => option.textContent) };
      })()`));
      must(choice.value === "Everyone" && choice.options.join("|") === "Everyone|Only me", `'Visible to' reads ${JSON.stringify(choice)}.`);
      await host.screenshot("t7-01-visible-to");
      await choose(host, PANEL_THREAD, "Chat visibility", "OnlyMe");
      await host.waitUntil("'Visible to' to read Only me", () =>
        host.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} select[aria-label="Chat visibility"]`)})?.value === "OnlyMe"`),
      );
      // "Only me" starts like a solo discussion: To is Your agent, and the host's agent may change the specification there.
      const to = await recipient(host, PANEL_THREAD);
      if (to !== "own_agent") note(`An 'Only me' draft starts To ${JSON.stringify(to)}; expected "own_agent".`);
      const hostSend = await sendTitle(host);
      must(!hostSend.includes("for an answer"), `The host's own Only me discussion offers answers only: ${JSON.stringify(hostSend)}.`);
      await host.screenshot("t7-02-only-me-composer");
      await setRecipient(host, PANEL_THREAD, "chat");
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

    await part("T7 the guest's own Only me discussion sends to Your agent for an answer only and stays on the guest's device", async () => {
      await showPanelList(guest);
      await guest.click(".discussion-start-field");
      await guest.waitForSelector(`${PANEL_THREAD} .composer textarea:focus`);
      await choose(guest, PANEL_THREAD, "Chat visibility", "OnlyMe");
      await guest.waitUntil("'Visible to' to read Only me", () =>
        guest.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} select[aria-label="Chat visibility"]`)})?.value === "OnlyMe"`),
      );
      await guest.waitUntil("Send to name an answer-only send", async () => (await sendTitle(guest)).includes("for an answer"), { timeout: 20_000 });
      must((await recipient(guest, PANEL_THREAD)) === "own_agent", "The guest's Only me discussion does not start To Your agent.");
      await guest.screenshot("guest-t7-05-answer-only");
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
