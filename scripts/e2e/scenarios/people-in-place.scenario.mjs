// SPEC-035 D5 in a shared specification, two apps (a host and an Editor guest; see people-steps.mjs):
// with Apply directly the host's agent edits the shared specification in place, the guest receives the
// change and then the host's Undo; the guest's agent with Apply directly works in its own copy, and its
// change reaches the host's files as the guest's edit (the host applies agent edits automatically).

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { beginEditRequest, fixtureSpecification, requestEdit } from "./agent-edit.mjs";
import { admitRequest } from "./collaboration-steps.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { FIXTURE_SPECIFICATION } from "./fixture-project.mjs";
import { must, shots, showDiscussions, withPeopleSession } from "./people-steps.mjs";

export const name = "people-in-place";
export const description =
  "two apps with Apply directly: the host's in-place change and its Undo reach an Editor guest; the guest's agent edits its copy and the change reaches the host's files";

const BULLET = "- A bullet list item.";
const HOST_LINE = "- A line the host's agent wrote in place.";
const GUEST_LINE = "- A line Anna's agent suggested.";

export async function run(app) {
  await withPeopleSession(app, name, async ({ host, guest, guestApp, specification, part, note }) => {
    await admitRequest(host, guest, "Anna", "editor");
    await guest.clickByName("Requirements", { role: "tab" });
    await guest.waitForSelector('.document-bar button[aria-label="View"]', { timeout: 20_000 });
    await showDiscussions(host);
    await showDiscussions(guest);

    const hostFile = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "requirements.md");
    const original = readFileSync(hostFile, "utf8");
    must(original.includes(BULLET), "The fixture's bullet list item is missing from requirements.md.");
    const joined = await fixtureSpecification(guest);
    const guestText = async () =>
      (await invoke(guest, "read_document", { specification_id: joined.id, relative_path: "requirements.md" })).source;

    await part("the host's in-place change and its Undo reach the guest", async () => {
      await invoke(host, "save_default_specification_changes", { specification_changes: "apply_directly" });
      await installFakeProvider(app, "Added a line.\n\nAdded a line in place.", {
        fileName: "provider-in-place",
        workspaceSteps: [{ write: { path: "requirements.md", contents: original.replace(BULLET, `${BULLET}\n${HOST_LINE}`) } }],
      });
      const { runId } = await requestEdit(host, specification.id, "Add a line to the bullet list.", "Host in place");
      must(readFileSync(hostFile, "utf8").includes(HOST_LINE), "The host's agent did not edit requirements.md in place.");
      // The turn change is recorded after the run completes (the core compares the folder first).
      let change = null;
      await host.waitUntil("the host's turn change to be recorded", async () => {
        change = await invoke(host, "agent_run_proposal", { run_id: runId });
        return change !== null;
      }, { timeout: 30_000 });
      must(change?.applied_in_place === true, `The host's turn change reads ${JSON.stringify(change)}; expected a change applied in place.`);
      await guest.waitUntil("the guest to receive the host's change", async () => (await guestText()).includes(HOST_LINE), { timeout: 60_000 });
      await shots(guest, "guest-01-received-change");

      const undo = await invoke(host, "undo_turn_change", { proposal_id: change.proposal_id, paths: [], choices: { keep_mine: [], restore: [] } });
      must(undo.kind === "Undone", `The host's Undo reads ${JSON.stringify(undo)}.`);
      must(readFileSync(hostFile, "utf8") === original, "The host's Undo did not restore requirements.md.");
      await guest.waitUntil("the guest to receive the Undo", async () => !(await guestText()).includes(HOST_LINE), { timeout: 60_000 });
      await shots(guest, "guest-02-received-undo");
    });

    await part("the guest's agent with Apply directly works in its copy and its change reaches the host", async () => {
      await installFakeProvider(guestApp, "Suggested a line.\n\nSuggested a line.", {
        fileName: "guest-provider",
        workspaceSteps: [{ write: { path: "requirements.md", contents: original.replace(BULLET, `${BULLET}\n${GUEST_LINE}`) } }],
      });
      await invoke(guest, "save_default_specification_changes", { specification_changes: "apply_directly" });
      const { runId } = await beginEditRequest(guest, joined.id, "Suggest a line for the bullet list.", "Anna in place");
      await guest.waitUntil("the guest's turn to end", async () => {
        const run = await invoke(guest, "agent_run", { run_id: runId });
        if (run.status === "Failed") throw new Error(run.error ?? "The guest's turn failed without a diagnostic.");
        return run.status === "Completed";
      }, { timeout: 60_000 });
      let sent = null;
      await guest.waitUntil("the guest's suggestion to be recorded", async () => {
        sent = await invoke(guest, "agent_run_proposal", { run_id: runId });
        return sent !== null;
      }, { timeout: 30_000 });
      must(sent.applied_in_place === false, `The guest's turn change reads ${JSON.stringify(sent)}; expected a suggestion from its copy.`);
      note(`the guest's suggestion is ${sent.status}`);
      await host.waitUntil("the host's file to take the guest's change", () => readFileSync(hostFile, "utf8").includes(GUEST_LINE), { timeout: 60_000 });
      await guest.waitUntil("the guest's replica to show its applied change", async () => (await guestText()).includes(GUEST_LINE), { timeout: 60_000 });
      await shots(host, "host-03-guest-change-applied");
    });
  }, { admit: false });
}
