// SPEC-018 T4 (REQ-111, REQ-112), two apps: the host's join request reads "· N s ago" with Admit enabled and,
// unanswered for the pairing lifetime (fixed at 120 s, so this waits about two minutes), "· Expired"
// with its actions disabled, while the guest's waiting chip fails. See people-steps.mjs.

import { openPeoplePopover, requestRow, shareButton } from "./collaboration-steps.mjs";
import { must, withPeopleSession } from "./people-steps.mjs";

export const name = "people-join-expiry";
export const description = "two apps: a join request's age, then '· Expired' with its actions disabled after the 120 s pairing lifetime";

export async function run(app) {
  await withPeopleSession(app, name, async ({ host, guest, part }) => {
    await part("T4 the join request reads '· N s ago' with Admit enabled", async () => {
      await host.waitUntil("the Share button to show the request", async () => (await shareButton(host))?.state === "asking", { timeout: 30_000 });
      await openPeoplePopover(host);
      const row = await host.waitUntil("the request to read its age", async () => {
        const facts = await requestRow(host);
        return facts !== null && /· \d+ s ago/.test(facts.detail) ? facts : null;
      }, { timeout: 20_000 });
      must(/^New device · invite link · \d+ s ago$/.test(row.detail), `The request reads ${JSON.stringify(row.detail)}; expected "New device · invite link · N s ago".`);
      await host.waitUntil("Admit to be enabled once the code is shown", async () => (await requestRow(host)).admit.disabled === false);
      await host.screenshot("t4-01-request-age");
    });

    await part("T4 an unanswered request reads '· Expired' with its actions disabled", async () => {
      await openPeoplePopover(host);
      // The core keeps an expired request listed for 5 s; poll for it and capture at once.
      const expired = await host.waitUntil("the request to read Expired (the pairing lifetime is 120 s)", async () => {
        const facts = await requestRow(host);
        return facts !== null && facts.detail.endsWith("· Expired") ? facts : null;
      }, { timeout: 170_000 });
      await host.screenshot("t4-02-request-expired");
      must(expired.admit.disabled && expired.decline.disabled && expired.role === true,
        `The expired request keeps controls enabled: ${JSON.stringify({ admit: expired.admit, decline: expired.decline, roleDisabled: expired.role })}.`);
      const button = await shareButton(host);
      must(button?.badge === null && button.state !== "asking", `The Share button still asks once the request expired: ${JSON.stringify(button)}.`);
      await guest.waitForSelector(".join-waiting-chip[data-failed]", { timeout: 30_000 });
      await guest.screenshot("guest-t4-03-join-expired");
    });
  }, { admit: false });
}
