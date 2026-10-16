// SPEC-018 T9 (REQ-115) and SPEC-020 D6 (REQ-130), two apps: the guest talks to the host's agent. The `@`
// list offers "Alex's agent", the question's own status line reads "Waiting for Alex to approve" for
// the guest, the host's decision card offers a split Approve and Decline (with the attention badge and the
// row status), "Alex declined" reaches the guest, an approved request reads "Alex approved" while the
// host's agent cooks, and a later message offers "Steer my agent"; Settings > Agent > "Let others talk to my agent" and the person card. The rows and the finished transcript (16 px / 20 px gaps) are checked at
// 1200 and 1000 px in light and dark. See people-steps.mjs.

import { PANEL_THREAD, showPanelList } from "./fixture-project.mjs";
import {
  ACTIVITY,
  assertGaps,
  assertLayoutAtWidths,
  choosePopupOption,
  clearComposer,
  clickButton,
  COMPOSER,
  composerFacts,
  listRows,
  MESSAGE,
  must,
  openDiscussion,
  openSharedDiscussion,
  popupOptions,
  postComment,
  REQUEST_CARD,
  REQUESTS,
  peerCookingLine,
  requestCard,
  requestStatus,
  resize,
  SHARED_MARK,
  shots,
  THREAD_FRAME,
  transcriptShows,
  transcriptText,
  waitForAnswers,
  waitForRecipientName,
  withPeopleSession,
} from "./people-steps.mjs";

export const name = "people-agent-requests";
export const description = "two apps: the @ list, Approve / Decline, Declined, an approved request, Steer my agent, Let others talk to my agent, the person card, and their layout";

export async function run(app) {
  await withPeopleSession(app, name, async (session) => {
    const { host, guest, part, note } = session;
    await openSharedDiscussion(session);

    await part("T9 the guest's @ list offers '‹Host›'s agent'; the request waits ('Waiting for ‹Host›') and the host sees Approve / Decline", async () => {
      await clearComposer(guest);
      await guest.type("@");
      const options = await guest.waitUntil("the @ list", async () => {
        const rows = await popupOptions(guest);
        return rows.length > 0 ? rows : null;
      });
      const hostAgent = options.find((entry) => entry.name === "Alex's agent");
      must(hostAgent !== undefined, `The @ list offers ${JSON.stringify(options.map((entry) => entry.name))}; expected "Alex's agent".`);
      must(!hostAgent.disabled, "Alex's agent is greyed out in the @ list although Alex is connected.");
      await guest.screenshot("guest-t9-01-at-list");
      await choosePopupOption(guest, "Alex's agent");
      await guest.type(" What is the retry policy?");
      await waitForRecipientName(guest, "Alex's agent");
      await guest.screenshot("guest-t9-02-ask-hosts-agent");
      await guest.press("Enter");
      const waiting = await requestStatus(guest, "Waiting for Alex to approve");
      must(waiting.messageText.includes("What is the retry policy?"), `The waiting line belongs to ${JSON.stringify(waiting.messageText)}.`);
      must(await guest.evaluate(`document.querySelector(".agent-request-card") === null`), "The guest is shown a request card; only the owner decides on one.");
      await shots(guest, "guest-t9-03-waiting");

      // The host: one card under the question with Decline and a split Approve, and the attention badge ("Ask me each time" is the default).
      const row = await requestCard(host, "decide");
      must(row.text.startsWith("Anna asks your agent"), `The host's card reads ${JSON.stringify(row)}.`);
      must(JSON.stringify(row.buttons.map((button) => button.text)) === JSON.stringify(["Approve", "More approval choices", "Decline"]) && row.buttons.every((button) => !button.disabled), `The card's buttons are ${JSON.stringify(row.buttons)}; expected Approve, More approval choices and Decline enabled.`);
      const badge = await host.evaluate(`({ count: document.querySelector(".titlebar-panel-count")?.textContent ?? null,
        label: document.querySelector(".titlebar-panel-toggle button")?.getAttribute("aria-label") ?? null })`);
      must(badge.count !== null && Number(badge.count) >= 1 && /need you/.test(badge.label ?? ""), `The attention badge reads ${JSON.stringify(badge)}.`);
      await host.screenshot("t9-04-host-request-card");
      await shots(host, "t9-05-host-request-card-appearance");
      const menu = await host.evaluate(`(() => { const button = document.querySelector(${JSON.stringify(`${REQUEST_CARD} button[aria-haspopup='menu']`)}); button.click(); return true; })()`);
      must(menu, "The Approve menu button is missing.");
      await host.waitForSelector('[role="menuitem"]');
      const allow = await host.evaluate(`document.querySelector('[role="menuitem"]').innerText`);
      must(allow.includes("Always allow Anna") && allow.includes("Also lets your agent read Anna's messages"), `The Approve menu reads ${JSON.stringify(allow)}.`);
      await host.screenshot("t9-05b-host-always-allow-menu");
      await host.press("Escape");
      await host.waitUntil("the Approve menu to close", () => host.evaluate(`document.querySelector('[role="menuitem"]') === null`));
      // The list row says it waits for the owner's approval.
      await showPanelList(host);
      const listed = await host.waitUntil("the row to wait for approval", async () => (await listRows(host)).find((entry) => entry.text.includes(SHARED_MARK) && entry.status === "Waiting for your approval"), { timeout: 20_000 });
      await host.screenshot("t9-06-host-list-waiting");
      note(`The host's row status reads ${JSON.stringify(listed.status)}, the badge ${JSON.stringify(badge.count)}.`);
      await openDiscussion(host, SHARED_MARK);
      await clickButton(host, REQUEST_CARD, "Decline");
      const declined = await requestStatus(guest, "Alex declined");
      must(declined.messageText.includes("What is the retry policy?"), `The declined line belongs to ${JSON.stringify(declined.messageText)}.`);
      await shots(guest, "guest-t9-07-declined");
      await requestStatus(host, "You declined");
      must(await host.evaluate(`document.querySelector(".agent-request-card") === null`), "The host's decision card stays after Decline.");
      await host.screenshot("t9-08-host-declined");
    });

    await part("T9 an approved request runs the host's agent; 'Steer my agent' is offered for a later message while it cooks", async () => {
      // To stays on the host's agent for follow-ups (SPEC-020 D1).
      await guest.click(`${COMPOSER} textarea`);
      await guest.type("Summarise the retry policy in one line");
      const facts = await composerFacts(guest);
      must(facts.to === "Alex's agent", `The follow-up's composer reads ${JSON.stringify(facts)}; expected To "Alex's agent".`);
      await guest.press("Enter");
      await requestCard(host, "decide");
      await clickButton(host, `${REQUEST_CARD}[data-kind="decide"]`, "Approve");
      const cooking = await peerCookingLine(guest);
      must(/^Alex's agent · Cooking · \d+:\d{2}$/.test(cooking.text) && cooking.afterMessages, `The cooking line reads ${JSON.stringify(cooking)}; expected "Alex's agent · Cooking · m:ss" after the messages.`);
      must(!(await guest.evaluate(`document.querySelector(${JSON.stringify(ACTIVITY)})?.innerText ?? ""`)).includes("cooking"), "The cooking agent is repeated under the transcript.");
      const approved = await requestStatus(guest, "Alex approved");
      must(approved.messageText.includes("Summarise the retry policy in one line"), `The approved line belongs to ${JSON.stringify(approved.messageText)}.`);
      await shots(guest, "guest-t9-09-approved-cooking");
      // A later plain message of the guest can steer the running turn.
      await postComment(guest, PANEL_THREAD, "Also mention the design document");
      await transcriptShows(guest, "Also mention the design document");
      await host.waitUntil("'Steer my agent'", () =>
        host.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${REQUESTS} button`)})].some((button) => button.textContent.trim() === "Steer my agent" && !button.disabled)`),
      { timeout: 30_000 });
      await assertLayoutAtWidths(host, "with Steer my agent", "t9-10-host-steer-row");
      await shots(host, "t9-11-host-steer-row-appearance");
      await clickButton(host, REQUESTS, "Steer my agent");
      const outcome = await guest.waitUntil("an outcome of the steer", async () => {
        if ((await transcriptText(guest)).includes("steered their agent with your message")) return "the guest is told the turn was steered";
        const notice = await host.evaluate(`document.querySelector(".discussion-thread-notices")?.innerText ?? ""`);
        return notice.includes("follow-ups") ? `the message was kept as a follow-up with the notice ${JSON.stringify(notice)}` : null;
      }, { timeout: 20_000 }).catch(() => "no outcome shown within 20 s");
      note(`Steer my agent: ${outcome}.`);
      await host.screenshot("t9-12-host-after-steer");
      session.release(true);
      await waitForAnswers(host, 2);
      await waitForAnswers(guest, 2);
      session.release(false);
      await guest.screenshot("guest-t9-13-answered");
    });

    await part("T9 Settings > Agent > 'Let others talk to my agent' defaults to 'Ask me each time'", async () => {
      await host.focusApplicationPage();
      await host.press(",", { ctrl: true });
      await host.waitForSelector(".settings-view");
      await host.clickByName("Agent", { role: "option" });
      const select = await host.waitUntil("the 'Let others talk to my agent' choice", () =>
        host.evaluate(`(() => {
          const element = document.querySelector('select[aria-label="Let others talk to my agent"]');
          if (element === null) return null;
          element.scrollIntoView({ block: "center" });
          return { value: element.value, options: [...element.options].map((option) => option.textContent) };
        })()`),
      { timeout: 20_000 });
      must(select.value === "ask_each_time" && select.options.join("|") === "Ask me each time|Without asking", `The setting reads ${JSON.stringify(select)}.`);
      await host.screenshot("t9-14-settings-let-others-talk");
      await host.press("Escape");
      await host.waitUntil("Settings to close", () => host.evaluate(`document.querySelector(".settings-view") === null`));
    });

    await part("T9 the person card from the guest's avatar in the thread header offers 'Talk to my agent without asking'", async () => {
      await openDiscussion(host, SHARED_MARK);
      await host.click(`${PANEL_THREAD} .thread-participants button[aria-label^="Anna"]`);
      const card = await host.waitUntil("the person card", () =>
        host.evaluate(`(() => {
          const element = document.querySelector(".person-card");
          if (element === null) return null;
          const toggle = element.querySelector('[role=switch][aria-label="Talk to my agent without asking"]');
          return toggle === null ? null : { text: element.innerText, checked: toggle.getAttribute("aria-checked") };
        })()`),
      { timeout: 20_000 });
      must(card.text.includes("Anna") && card.text.includes("Talk to my agent without asking") && card.checked === "false", `The person card reads ${JSON.stringify(card)}.`);
      await shots(host, "t9-15-person-card");
      await host.press("Escape");
      await host.waitUntil("the person card to close", () => host.evaluate(`document.querySelector(".person-card") === null`));
    });

    await part("Layout the shared transcript has 16 px between messages and 20 px around agent answers, at 1200, 1000 and 800 px", async () => {
      for (const [who, window] of [["the host", host], ["the guest", guest]]) {
        await openDiscussion(window, SHARED_MARK);
        for (const width of [1200, 1000, 800]) {
          await resize(window, width);
          await window.evaluate("new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 300))))");
          await assertGaps(window, `${who} at ${String(width)} px`);
          const clipped = await window.evaluateInFrame(THREAD_FRAME, `(() => {
            const limit = document.documentElement.clientWidth + 0.5;
            return [...document.querySelectorAll(${JSON.stringify(MESSAGE)})].filter((message) => message.getBoundingClientRect().right > limit || message.getBoundingClientRect().left < -0.5).length;
          })()`);
          must(clipped === 0, `${String(clipped)} messages of ${who}'s transcript are clipped at ${String(width)} px.`);
        }
        await resize(window, 1200);
      }
      await shots(host, "layout-01-host-transcript");
      await shots(guest, "layout-02-guest-transcript");
    });
  });
}
