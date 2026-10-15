// SPEC-018 T8 (REQ-117, REQ-119), two apps: while the host's agent cooks in a shared discussion the guest sees
// "Alex's agent is cooking… N s" counting up and the host sees "Anna is typing…"; neither line
// overlaps the transcript or the composer or clips a control at 1200 and 1000 px. See people-steps.mjs.

import {
  ACTIVITY,
  assertLayout,
  assertLayoutAtWidths,
  COMPOSER,
  HOST_ANSWER,
  layoutFacts,
  openSharedDiscussion,
  transcriptShows,
  withPeopleSession,
} from "./people-steps.mjs";

export const name = "people-activity";
export const description = "two apps: the cooking line on the guest and the typing line on the host, and their layout at 1200, 1000 and 800 px";

const activityText = (window) => window.evaluate(`document.querySelector(${JSON.stringify(ACTIVITY)})?.innerText ?? ""`);

export async function run(app) {
  await withPeopleSession(app, name, async (session) => {
    const { host, guest, part } = session;
    await part("T8 the guest sees '‹Name›'s agent is cooking… N s' and the host sees '‹Name› is typing…'", async () => {
      await openSharedDiscussion(session, { held: true });
      const cooking = await guest.waitUntil("the cooking line", async () => {
        const text = await activityText(guest);
        return /^Alex's agent is cooking… /.test(text) ? text : null;
      }, { timeout: 60_000 });
      await guest.screenshot("guest-t8-01-cooking");
      const seconds = (text) => Number(/cooking… (\d+) s/.exec(text)?.[1] ?? Number.NaN);
      await guest.waitUntil("the cooking line to count up", async () => Number.isNaN(seconds(cooking)) || seconds(await activityText(guest)) > seconds(cooking), { timeout: 10_000 });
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
      await guest.waitUntil("the cooking line to leave with the answer", async () => !(await activityText(guest)).includes("cooking"), { timeout: 20_000 });
      await guest.screenshot("guest-t8-03-answer-arrived");
    });
  });
}
