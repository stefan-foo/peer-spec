// Two real apps: private trace DOM belongs to its agent's owner, even when disclosures are closed.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { installFakeProvider } from "./fake-provider.mjs";
import { PANEL_THREAD, setRecipient } from "./fixture-project.mjs";
import {
  COMPOSER,
  HOST_ANSWER,
  THREAD_FRAME,
  must,
  openSharedDiscussion,
  peerCookingLine,
  transcriptShows,
  withPeopleSession,
} from "./people-steps.mjs";

export const name = "people-trace-privacy";
export const description = "two apps: host and guest each see their own grouped reasoning and commands, with independent keyboard disclosures; foreign private traces never enter visible or hidden transcript DOM, while presence and final answers synchronize";

const HOST_COMMAND = "echo HOST_PRIVATE_COMMAND_7b4e";
const HOST_THOUGHT = "HOST_PRIVATE_REASONING_7b4e";
const GUEST_COMMAND = "echo GUEST_PRIVATE_COMMAND_c9a2";
const GUEST_THOUGHT = "GUEST_PRIVATE_REASONING_c9a2";
const GUEST_ANSWER = "Anna's agent completed the shared fixture check.";

const itemEvent = (method, item) => ({ emit: { method, params: {
  threadId: "${/params/threadId}", turnId: "fixture-turn", item,
} } });

function privateSteps(command, thought, releaseFile) {
  return [
    itemEvent("item/started", { id: "privacy-thought", type: "reasoning", summary: [], content: [] }),
    { emit: { method: "item/reasoning/summaryTextDelta", params: {
      threadId: "${/params/threadId}", turnId: "fixture-turn", itemId: "privacy-thought", summaryIndex: 0, delta: thought,
    } } },
    itemEvent("item/completed", { id: "privacy-thought", type: "reasoning", summary: [thought], content: [] }),
    itemEvent("item/started", { id: "privacy-command", type: "commandExecution", command, status: "inProgress" }),
    { wait_file: releaseFile },
    itemEvent("item/completed", { id: "privacy-command", type: "commandExecution", command, status: "completed", exitCode: 0 }),
  ];
}

// The expression locates only this side's own agent; the other side's trace must never be a match.
const ownCommand = (command) => `[...document.querySelectorAll('article.is-agent.is-own .work-tool')].find((details) => details.querySelector('pre')?.textContent.includes(${JSON.stringify(command)}))`;

async function ownTrace(window, command, thought) {
  return window.waitUntil("the owner's grouped command and reasoning", () => window.evaluateInFrame(THREAD_FRAME, `(() => {
    const command = ${ownCommand(command)};
    const group = command?.closest('details.work-group-details');
    const work = command?.closest('.discussion-work');
    if (!command || !group || !work?.textContent.includes(${JSON.stringify(thought)})) return null;
    return { groupOpen: group.open, commandOpen: command.open, groupContainsThought: group.textContent.includes(${JSON.stringify(thought)}),
      groupSummary: group.querySelector(':scope > summary')?.textContent,
      own: work.closest('article').classList.contains('is-own') };
  })()`).catch(() => null), { timeout: 60_000 });
}

async function assertPeerPrivacy(window, forbidden, phase) {
  const facts = await window.evaluateInFrame(THREAD_FRAME, `(() => {
    const forbidden = ${JSON.stringify(forbidden)};
    return {
      textLeaks: forbidden.filter((text) => document.body.textContent.includes(text)),
      htmlLeaks: forbidden.filter((text) => document.body.innerHTML.includes(text)),
      foreignTraceNodes: [...document.querySelectorAll('article.is-agent:not(.is-own)')]
        .reduce((count, article) => count + article.querySelectorAll('.work-group, .work-tool, .work-thought').length, 0),
    };
  })()`);
  must(facts.textLeaks.length === 0 && facts.htmlLeaks.length === 0 && facts.foreignTraceNodes === 0,
    `Foreign traces reached ${phase}: ${JSON.stringify(facts)}.`);
}

async function toggleDisclosure(window, command, which, open) {
  await window.evaluateInFrame(THREAD_FRAME, `(() => {
    const command = ${ownCommand(command)};
    const details = ${which === "group" ? "command.closest('details.work-group-details')" : "command"};
    details.querySelector(':scope > summary').focus();
  })()`);
  await window.press("Enter");
  await window.waitUntil(`the owner's ${which} disclosure ${open ? "open" : "closed"}`, () => window.evaluateInFrame(THREAD_FRAME, `(() => {
    const command = ${ownCommand(command)};
    return ${which === "group" ? "command?.closest('details.work-group-details')" : "command"}?.open === ${String(open)};
  })()`), { timeout: 10_000 });
}

async function exerciseDisclosures(owner, peer, command, thought, forbidden, prefix) {
  const initial = await ownTrace(owner, command, thought);
  must(initial.own && initial.groupContainsThought && !initial.groupOpen && !initial.commandOpen,
    `The owner's trace did not start with independent closed disclosures: ${JSON.stringify(initial)}.`);
  await peerCookingLine(peer);
  await assertPeerPrivacy(peer, forbidden, `${prefix} while the owner's group is closed`);
  await owner.screenshot(`${prefix}-01-group-closed`);

  await toggleDisclosure(owner, command, "group", true);
  must(!(await ownTrace(owner, command, thought)).commandOpen, "Opening the group also opened the command.");
  await assertPeerPrivacy(peer, forbidden, `${prefix} with the owner's group open`);
  await toggleDisclosure(owner, command, "command", true);
  await assertPeerPrivacy(peer, forbidden, `${prefix} with the owner's command open`);
  await owner.screenshot(`${prefix}-02-command-open`);

  await toggleDisclosure(owner, command, "group", false);
  must((await ownTrace(owner, command, thought)).commandOpen, "Collapsing the group discarded the command disclosure state.");
  await assertPeerPrivacy(peer, forbidden, `${prefix} with the owner's command hidden inside its collapsed group`);
  await toggleDisclosure(owner, command, "group", true);
  must((await ownTrace(owner, command, thought)).commandOpen, "Reopening the group lost the chosen command details.");
  await toggleDisclosure(owner, command, "command", false);
  must((await ownTrace(owner, command, thought)).groupOpen, "Closing the command also collapsed its group.");
  await toggleDisclosure(owner, command, "group", false);
}

export async function run(app) {
  await withPeopleSession(app, name, async (session) => {
    const { host, guest, guestApp, part } = session;
    const hostRelease = join(app.runDirectory, "release-host-agent");
    const guestRelease = join(guestApp.runDirectory, "release-guest-trace");

    await part("host private traces stay on the host through grouping and settlement", async () => {
      await installFakeProvider(app, HOST_ANSWER, {
        fileName: "host-private-trace-provider",
        workspaceSteps: privateSteps(HOST_COMMAND, HOST_THOUGHT, hostRelease),
      });
      await openSharedDiscussion(session, { held: true });
      await exerciseDisclosures(host, guest, HOST_COMMAND, HOST_THOUGHT, [HOST_COMMAND, HOST_THOUGHT], "host");
      session.release(true);
      await transcriptShows(host, HOST_ANSWER, 60_000);
      await transcriptShows(guest, HOST_ANSWER, 60_000);
      await peerCookingLine(guest, false, 20_000);
      must(!(await ownTrace(host, HOST_COMMAND, HOST_THOUGHT)).groupOpen, "The host's collapsed group reopened on settlement.");
      await assertPeerPrivacy(guest, [HOST_COMMAND, HOST_THOUGHT], "guest after the shared host answer arrived");
      await guest.screenshot("guest-03-host-answer-without-host-traces");
    });

    await part("guest private traces stay on the guest while public presence and answer reach the host", async () => {
      await installFakeProvider(guestApp, GUEST_ANSWER, {
        fileName: "guest-private-trace-provider",
        workspaceSteps: privateSteps(GUEST_COMMAND, GUEST_THOUGHT, guestRelease),
      });
      await setRecipient(guest, PANEL_THREAD, "own_agent");
      await guest.click(`${COMPOSER} textarea`);
      await guest.type("/ask Check this shared discussion with your own agent.");
      await guest.waitUntil("the guest's own Ask can send", () => guest.evaluate(`document.querySelector(${JSON.stringify(`${COMPOSER} button[aria-label="Send"]`)})?.disabled === false`));
      await guest.press("Enter");
      await exerciseDisclosures(guest, host, GUEST_COMMAND, GUEST_THOUGHT, [GUEST_COMMAND, GUEST_THOUGHT], "guest");
      await assertPeerPrivacy(guest, [HOST_COMMAND, HOST_THOUGHT], "guest during its own turn");
      writeFileSync(guestRelease, "release");
      await transcriptShows(guest, GUEST_ANSWER, 60_000);
      await transcriptShows(host, GUEST_ANSWER, 60_000);
      await peerCookingLine(host, false, 20_000);
      await ownTrace(host, HOST_COMMAND, HOST_THOUGHT);
      must(!(await ownTrace(guest, GUEST_COMMAND, GUEST_THOUGHT)).groupOpen, "The guest's collapsed group reopened on settlement.");
      await assertPeerPrivacy(host, [GUEST_COMMAND, GUEST_THOUGHT], "host after the shared guest answer arrived");
      await assertPeerPrivacy(guest, [HOST_COMMAND, HOST_THOUGHT], "guest after both public answers arrived");
      await host.screenshot("host-04-both-answers-only-own-traces");
      await guest.screenshot("guest-04-both-answers-only-own-traces");
    });
  });
}
