// SPEC-018 T8 (REQ-117, REQ-119), two apps: while the host's agent cooks in a shared discussion the guest sees
// "Alex's agent · Cooking · m:ss" counting up in the transcript where the answer will appear, and the host
// sees "Anna is typing…" under the transcript; neither line overlaps the transcript or the composer or clips a control at 1200 and 1000 px. See people-steps.mjs.

import {
  ACTIVITY,
  assertLayout,
  assertLayoutAtWidths,
  COMPOSER,
  HOST_ANSWER,
  layoutFacts,
  openSharedDiscussion,
  peerCookingLine,
  shots,
  transcriptShows,
  withPeopleSession,
} from "./people-steps.mjs";

export const name = "people-activity";
export const description = "two apps: the cooking line on the guest and the typing line on the host, and their layout at 1200, 1000 and 800 px";

const activityText = (window) => window.evaluate(`document.querySelector(${JSON.stringify(ACTIVITY)})?.innerText ?? ""`);

export async function run(app) {
  await withPeopleSession(app, name, async (session) => {
    const { host, guest, part } = session;
    await part("T8 the guest sees '‹Name›'s agent · Cooking · m:ss' in the transcript and the host sees '‹Name› is typing…'", async () => {
      await openSharedDiscussion(session, { held: true });
      const cooking = await peerCookingLine(guest);
      if (!/^Alex's agent · Cooking · \d+:\d{2}$/.test(cooking.text) || !cooking.afterMessages) throw new Error(`The cooking line reads ${JSON.stringify(cooking)}.`);
      if ((await activityText(guest)).includes("ooking")) throw new Error("The cooking agent is repeated under the transcript.");
      await shots(guest, "guest-t8-01-cooking");
      const seconds = (text) => { const [, m, s] = /(\d+):(\d{2})$/.exec(text) ?? []; return Number(m) * 60 + Number(s); };
      await guest.waitUntil("the cooking line to count up", async () => seconds((await peerCookingLine(guest)).text) > seconds(cooking.text), { timeout: 10_000 });
      assertLayout(await layoutFacts(guest), "with the cooking line on the guest");
      // "Anna is typing…" shows on the host for about 5 s after the last keystroke.
      await guest.click(`${COMPOSER} textarea`);
      await guest.type("I am writing a reply while the agent cooks");
      await host.waitUntil("'Anna is typing…'", async () => (await activityText(host)).includes("Anna is typing…"), { timeout: 10_000 });
      await host.screenshot("t8-02-host-typing");
      assertLayout(await layoutFacts(host), "with the typing line on the host");
    });

    await part("T8 the cooking line lays out at 1200, 1000 and 800 px", async () => {
      await assertLayoutAtWidths(guest, "with the cooking line", "guest-t8-04-cooking-layout");
    });

    await part("T8 the cooking line leaves with the answer", async () => {
      session.release(true);
      await transcriptShows(host, HOST_ANSWER, 60_000);
      await transcriptShows(guest, HOST_ANSWER, 60_000);
      await peerCookingLine(guest, false, 20_000);
      await guest.screenshot("guest-t8-03-answer-arrived");
    });
  });
}
