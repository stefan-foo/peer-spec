// SPEC-035 D1 in collaboration, two apps (a host and a Commenter guest; needs `fake-codex.exe`): the
// host's discussion runs at Full access, and the host's own turn there asks Codex for no approvals. A
// request of the guest that the host approves runs in Ask instead: its thread asks for
// approvals ("on-request"), so the command it wants to run shows the host an approval card (a Full
// access turn would run it without one), and Allow finishes the turn for both. See people-steps.mjs.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { FULL_ACCESS_APPROVALS, installFakeProvider, invoke } from "./fake-provider.mjs";
import { PANEL_THREAD } from "./fixture-project.mjs";
import { approvedRequest, HOST_ANSWER, must, openSharedDiscussion, shots, transcriptShows, withPeopleSession } from "./people-steps.mjs";

export const name = "people-request-full-access";
export const description =
  "two apps: in the host's Full access discussion the guest's approved request runs in Ask, so its command asks the host with an approval card";

const CARD = `${PANEL_THREAD} .agent-approval`;
const COMMAND = "glab mr view 7";
const ALLOWED = "The merge request was read for Anna.";

/** The approval policies the fake's thread starts and resumes in `log` asked for. */
const requestedPolicies = (log) =>
  readFileSync(log, "utf8").split("\n").filter((line) => line.trim() !== "").map((line) => JSON.parse(line))
    .filter((entry) => entry.method === "thread/start" || entry.method === "thread/resume")
    .map((entry) => entry.params?.approvalPolicy ?? null);

export async function run(app) {
  await withPeopleSession(app, name, async (session) => {
    const { host, guest, part, note } = session;
    const releaseFile = join(app.runDirectory, "release-host-agent");

    await part("the host's own turn in a Full access discussion asks for no approvals", async () => {
      await invoke(host, "save_provider_mode", { provider: "codex", mode: "full_access" });
      await installFakeProvider(app, HOST_ANSWER, { fileName: "provider-full", workSteps: true, releaseFile, approvals: FULL_ACCESS_APPROVALS });
      await openSharedDiscussion(session);
      const chip = await host.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} button[aria-label^="Access:"]`)})?.getAttribute("aria-label") ?? null`);
      // Full access applies a specification discussion's changes directly, which the chip names too.
      const expected = "Access: Full access · Apply directly";
      must(chip === expected, `The host's Access chip reads ${JSON.stringify(chip)}; expected ${JSON.stringify(expected)}.`);
    });

    await part("the guest's approved request runs in Ask: its command asks the host", async () => {
      const log = join(app.runDirectory, "capped-requests.jsonl");
      await installFakeProvider(app, "unused", {
        fileName: "provider-capped",
        requests: log,
        approval: { command: COMMAND, host: "gitlab.com", allowedText: ALLOWED, deniedText: "Not read: the network was refused." },
      });
      await approvedRequest(session, "Read merge request 7");
      await host.waitForSelector(`${CARD} button:enabled`, { timeout: 60_000 });
      await host.waitForText(COMMAND);
      await shots(host, "01-host-approval-for-anna");
      const policies = requestedPolicies(log);
      note(`the capped turn's thread asked for ${JSON.stringify(policies)}`);
      must(policies.length > 0 && policies.every((policy) => policy === "on-request"), `The guest's turn asked Codex for ${JSON.stringify(policies)}; expected "on-request" (Ask), not "never".`);
      await host.clickByName("Allow", { role: "button" });
      await transcriptShows(guest, ALLOWED, 60_000);
      await host.waitUntil("the approval card to go", () => host.evaluate(`document.querySelector(${JSON.stringify(CARD)}) === null`), { timeout: 30_000 });
      await shots(guest, "02-guest-answered");
    });
  });
}
