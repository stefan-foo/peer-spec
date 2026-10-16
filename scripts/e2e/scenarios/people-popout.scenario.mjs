// SPEC-018 T12 (REQ-122.5), two apps: the host's shared discussion in its own window ("Open in window",
// at the size the host gives it): the typing line, Approve / Decline and "Steer my agent" rows and the
// finished transcript (16 px / 20 px gaps), none of them over the transcript or the composer or clipped,
// in light and dark. See people-steps.mjs.

import { PANEL_THREAD } from "./fixture-project.mjs";
import {
  assertGaps,
  choosePopupOption,
  clearComposer,
  clickButton,
  COMPOSER,
  MESSAGE,
  must,
  openSharedDiscussion,
  POPOUT_FRAME,
  POPOUT_THREAD,
  postComment,
  REQUEST_CARD,
  waitForAnswers,
  waitForRecipientName,
  withPeopleSession,
} from "./people-steps.mjs";

export const name = "people-popout";
export const description = "two apps: the typing line, Approve / Decline, Steer my agent and the transcript gaps in the host's popped-out discussion window";

export async function run(app) {
  await withPeopleSession(app, name, async (session) => {
    const { host, guest, part } = session;
    await openSharedDiscussion(session, { held: true });
    const popout = await session.openPopout();
    const popoutHas = (selector, text) =>
      popout.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${POPOUT_THREAD} ${selector}`)})].some((element) => element.textContent.includes(${JSON.stringify(text)}))`);

    await part("Popout the typing line and layout in the popped-out window", async () => {
      await guest.click(`${COMPOSER} textarea`);
      await guest.type("I am writing a reply while the agent cooks");
      await popout.waitUntil("'Anna is typing…' in the popped-out window", () => popoutHas(".discussion-peer-activity", "Anna is typing…"), { timeout: 10_000 });
      await session.popoutLayout("with the typing line", "popout-t8-01-typing");
    });
    session.release(true);
    await waitForAnswers(host, 1);
    session.release(false);

    await part("Popout Approve / Decline in the popped-out window", async () => {
      await clearComposer(guest);
      await guest.type("@");
      await choosePopupOption(guest, "Alex's agent");
      await guest.type(" What is the retry policy?");
      await waitForRecipientName(guest, "Alex's agent");
      await guest.press("Enter");
      await popout.waitUntil("Approve in the popped-out window", () => popoutHas(".agent-request-card[data-kind='decide'] button", "Approve"), { timeout: 30_000 });
      await session.popoutLayout("with Approve / Decline", "popout-t9-02-approve");
      await session.popoutShots("popout-t9-03-approve-appearance");
    });

    await part("Popout Steer my agent in the popped-out window", async () => {
      await clickButton(host, `${REQUEST_CARD}[data-kind="decide"]`, "Approve");
      await postComment(guest, PANEL_THREAD, "Also mention the design document");
      await popout.waitUntil("'Steer my agent' in the popped-out window", () => popoutHas(".discussion-agent-requests button", "Steer my agent"), { timeout: 30_000 });
      await session.popoutLayout("with Steer my agent", "popout-t9-04-steer");
    });
    session.release(true);
    await waitForAnswers(host, 2);

    await part("Popout the transcript has 16 px / 20 px message gaps and unclipped rows, in both appearances", async () => {
      await assertGaps(popout, "the popped-out window", POPOUT_FRAME);
      const clipped = await popout.evaluateInFrame(POPOUT_FRAME, `(() => {
        const limit = document.documentElement.clientWidth + 0.5;
        return [...document.querySelectorAll(${JSON.stringify(MESSAGE)})].filter((message) => message.getBoundingClientRect().right > limit || message.getBoundingClientRect().left < -0.5).length;
      })()`);
      must(clipped === 0, `${String(clipped)} messages of the popped-out transcript are clipped.`);
      await session.popoutLayout("with the finished conversation", null);
      await session.popoutShots("popout-layout-01-transcript");
    });
  });
}
