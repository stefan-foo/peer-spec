// SPEC-035 D1 in collaboration, two apps (a host and a Commenter guest; needs `fake-codex.exe`): while
// the host's own turn cooks at Full access, "Steer my agent" with the guest's later message does not
// reach that turn: the message is added to the host's follow-ups with the reason, and no steer line
// reaches the guest. When the turn ends, the follow-up runs as the guest's request, at Edit
// automatically (its thread asks Codex for approvals, "on-request"). See people-steps.mjs.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { FULL_ACCESS_APPROVALS, installFakeProvider, invoke } from "./fake-provider.mjs";
import { PANEL_THREAD } from "./fixture-project.mjs";
import {
  clickButton,
  HOST_ANSWER,
  must,
  openSharedDiscussion,
  postComment,
  REQUESTS,
  shots,
  transcriptShows,
  transcriptText,
  withPeopleSession,
} from "./people-steps.mjs";

export const name = "people-steer-full-access";
export const description =
  "two apps: Steer my agent with the guest's message while the host's turn cooks at Full access adds it to the follow-ups instead, and it later runs at Edit automatically";

const STEER = "Also mention the design document";
const FOLLOW_UP_ANSWER = "The follow-up was answered for Anna.";

export async function run(app) {
  await withPeopleSession(app, name, async (session) => {
    const { host, guest, part, note } = session;
    const releaseFile = join(app.runDirectory, "release-host-agent");
    const log = join(app.runDirectory, "follow-up-requests.jsonl");

    await part("Steer my agent with the guest's message keeps it as a follow-up of the Full access turn", async () => {
      await invoke(host, "save_access_seed", { access: "full_access" });
      await installFakeProvider(app, HOST_ANSWER, { fileName: "provider-full", workSteps: true, releaseFile, approvals: FULL_ACCESS_APPROVALS });
      await openSharedDiscussion(session, { held: true });
      await postComment(guest, PANEL_THREAD, STEER);
      await transcriptShows(guest, STEER);
      await host.waitUntil("'Steer my agent'", () =>
        host.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${REQUESTS} button`)})].some((button) => button.textContent.trim() === "Steer my agent" && !button.disabled)`),
      { timeout: 30_000 });
      // The next turn of the discussion (the follow-up) asks for approvals: a fake that reports them.
      await installFakeProvider(app, FOLLOW_UP_ANSWER, { fileName: "provider-capped", requests: log });
      await clickButton(host, REQUESTS, "Steer my agent");
      const notice = await host.waitUntil("the follow-up notice", async () => {
        const text = await host.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} .discussion-thread-notices`)})?.innerText ?? ""`);
        return text.includes("Added to your follow-ups") ? text : null;
      }, { timeout: 20_000 });
      must(notice.includes("runs with Full access"), `The host's notice reads ${JSON.stringify(notice)}; expected the Full access reason.`);
      must(!(await transcriptText(guest)).includes("steered their agent with your message"), "The guest is told the Full access turn was steered with their message.");
      await shots(host, "01-host-follow-up-notice");
    });

    await part("the follow-up runs as the guest's request at Edit automatically once the turn ends", async () => {
      session.release(true);
      await transcriptShows(guest, FOLLOW_UP_ANSWER, 90_000);
      const policies = readFileSync(log, "utf8").split("\n").filter((line) => line.trim() !== "").map((line) => JSON.parse(line))
        .filter((entry) => entry.method === "thread/start" || entry.method === "thread/resume")
        .map((entry) => entry.params?.approvalPolicy ?? null);
      note(`the follow-up's thread asked for ${JSON.stringify(policies)}`);
      must(policies.length > 0 && policies.every((policy) => policy === "on-request"), `The follow-up's turn asked Codex for ${JSON.stringify(policies)}; expected "on-request" (Edit automatically).`);
      session.release(false);
      await shots(guest, "02-guest-follow-up-answered");
    });
  });
}
