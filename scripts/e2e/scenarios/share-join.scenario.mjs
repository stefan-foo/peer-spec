// Two real apps on one computer, each with its own data directory (SPEC-009 revision 2026-10-10,
// WP-D): the host shares the fixture specification, the guest joins by the invite link (the codes
// are compared on both screens, the host admits as Commenter), and both discussions show who wrote
// each message. Needs the machine to allow the host's listener on its local network address.

import { join } from "node:path";

import { REPOSITORY, launchApp } from "../app.mjs";
import { knownConsoleError } from "../known-console-errors.mjs";
import { StepFailure } from "../window.mjs";
import {
  addFixtureProject,
  FIXTURE_SPECIFICATION,
  openFixtureDocument,
  PANEL_LIST,
  PANEL_THREAD,
  POINTED_COMPOSER,
  pointAtWord,
  READER_FRAME,
  setMessageMode,
  showDiscussionsPanel,
  showPanelList,
} from "./fixture-project.mjs";
import { assertTitleBarFits, choose, enableCollaboration, inviteLink, openShareDialog, sharingGroup } from "./collaboration-steps.mjs";

export const name = "share-join";
export const description =
  "share the fixture specification, join it from a second app by the invite link, compare the codes, admit as Commenter and exchange comments with attributed authors";

const THREAD = PANEL_THREAD;

/** Types `text` into the composer inside `scope` and sends it as a comment, so posting needs no agent. */
async function postComment(window, scope, text) {
  await choose(window, scope, "Message mode", "comment");
  await window.click(`${scope} .composer textarea`);
  await window.type(text);
  await window.press("Enter");
}

/** Waits until the shown thread's transcript holds `text`. */
function transcriptShows(window, text) {
  return window.waitUntil(`the thread to show ${JSON.stringify(text)}`, () =>
    window.evaluateInFrame(`${THREAD} iframe.content-surface-frame`, `document.body.innerText.includes(${JSON.stringify(text)})`),
  );
}

/** The authors named in the shown thread, in order. */
function transcriptAuthors(window) {
  return window.evaluateInFrame(
    `${THREAD} iframe.content-surface-frame`,
    `[...document.querySelectorAll(".discussion-message header strong")].map((element) => element.textContent)`,
  );
}

/** What the reader's discussion pins show: their text (initials) and whether they draw the glyph. */
function readerPins(window) {
  return window.evaluateInFrame(
    READER_FRAME,
    `[...document.querySelectorAll("button.discussion-pin")].map((pin) => ({ text: pin.textContent, glyph: pin.querySelector("svg") !== null }))`,
  );
}

/** Waits for the reader to pin the posted passage with Anna's initial instead of the glyph. */
async function assertPinnedByAnna(window, who, screenshot) {
  const pinned = async () => (await readerPins(window)).some((pin) => pin.text === "A" && !pin.glyph);
  try {
    await window.waitUntil(`the ${who}'s reader to pin the passage with Anna's initial`, pinned, { timeout: 30_000 });
  } finally {
    await window.screenshot(screenshot);
  }
}

/** Shows the specification's Discussions panel at its list. */
async function showDiscussions(window) {
  await showDiscussionsPanel(window);
  await showPanelList(window);
}

export async function run(app) {
  const host = app.window;
  await addFixtureProject(app);
  await openFixtureDocument(host, "requirements.md", "E2E-001 Reading fixture");
  await enableCollaboration(host, "Alex");

  // Host: share, with the default Secured join mode, and copy the invite link.
  await openShareDialog(host, FIXTURE_SPECIFICATION);
  await host.clickByName("Start sharing", { role: "button" });
  await host.waitForText("People with access", { timeout: 30_000 });
  const link = await inviteLink(host);
  await host.clickByName("Done", { role: "button" });

  const guestOutput = join(REPOSITORY, ".build", "e2e", name, "guest");
  const guestApp = await launchApp(`${name}-guest`, guestOutput);
  const failures = [];
  try {
    const guest = guestApp.window;
    await guest.waitForText("No projects", { timeout: 20_000 });
    await enableCollaboration(guest, "Anna");

    // Guest: Join… (Ctrl+Shift+J) with the pasted link.
    await guest.press("j", { ctrl: true, shift: true });
    await guest.waitForName("Join a shared specification", { role: "dialog" });
    await guest.click("#join-link-field");
    await guest.type(link);
    await guest.screenshot("01-guest-join-dialog");
    await guest.click("dialog.join-dialog form button[type=submit]");
    await guest.waitForSelector(".join-code", { timeout: 30_000 });
    const guestCode = await guest.evaluate(`document.querySelector(".join-code").textContent`);
    await guest.screenshot("02-guest-compare-code");

    // Host: the request waits with its key and the code; Show code, compare, admit as Commenter.
    await openShareDialog(host, FIXTURE_SPECIFICATION);
    await host.waitForText("Asking to join", { timeout: 30_000 });
    await host.clickByName("Show code", { role: "button" });
    await host.waitForSelector("dialog.share-dialog .share-code-digits");
    const hostCode = await host.evaluate(`document.querySelector("dialog.share-dialog .share-code-digits").textContent`);
    if (hostCode !== guestCode) throw new StepFailure(`The codes differ: host ${hostCode}, guest ${guestCode}.`);
    await host.waitForText("Do these codes match?");
    await host.screenshot("03-host-request");
    await choose(host, "dialog.share-dialog", "Role for Anna", "commenter");
    await host.clickByName("Admit", { role: "button" });

    // Guest: joined, the specification opens with "Shared by Alex" and the avatar row.
    await guest.waitUntil("the guest to be joined and connected", async () => {
      const group = await sharingGroup(guest);
      return group?.link === "Connected" && group.sharedBy?.includes("Shared by Alex");
    }, { timeout: 60_000 });
    await guest.screenshot("04-guest-joined");
    // A document shown adds the presentation tools: the sharing group must still fit the bar.
    await guest.clickByName("Requirements", { role: "tab" });
    await guest.waitForSelector(".document-bar [role=radiogroup]", { timeout: 20_000 });
    await guest.screenshot("04b-guest-document");
    await assertTitleBarFits(guest, "in the guest's window with a document");
    const guestGroup = await sharingGroup(guest);
    if (!guestGroup.buttons.includes("Leave")) throw new StepFailure(`The guest's title bar offers ${JSON.stringify(guestGroup.buttons)}; expected Leave.`);

    // Host: Anna is a person with access, connected.
    await host.waitForName("Done", { role: "button" });
    await host.waitUntil("Anna to be connected", () =>
      host.evaluate(`document.querySelector("dialog.share-dialog")?.innerText.includes("Anna") ?? false`),
    );
    await host.screenshot("05-host-people");
    await host.clickByName("Done", { role: "button" });
    await host.waitUntil("Anna's avatar next to Share", async () => (await sharingGroup(host))?.avatars.some((title) => title.startsWith("Anna")));
    await assertTitleBarFits(host, "in the host's window with a guest");
    await host.screenshot("06-host-avatars");

    // Clicking Anna's avatar names her in a popover; Escape closes it.
    await host.click(".toolbar-group-sharing button.avatar");
    await host.waitUntil("the avatar popover to name Anna", () =>
      host.evaluate(`document.querySelector(".avatar-popover")?.innerText.includes("Anna") ?? false`),
    );
    await host.screenshot("06b-host-avatar-popover");
    await host.press("Escape");
    await host.waitUntil("the avatar popover to close", () => host.evaluate(`document.querySelector(".avatar-popover") === null`));

    // Discussions: the host starts one; the guest sees it, and each sees who wrote what.
    await showDiscussions(host);
    await host.click(".discussion-start-field");
    await host.waitForSelector(`${THREAD} .composer textarea:focus`);
    await postComment(host, THREAD, "Host question about the fixture");
    await transcriptShows(host, "Host question about the fixture");

    await showDiscussions(guest);
    await guest.waitForSelector(`${PANEL_LIST} .discussion-row[data-scope="Global"]`, { timeout: 30_000 });
    await guest.click(`${PANEL_LIST} .discussion-row[data-scope="Global"]`);
    await transcriptShows(guest, "Host question about the fixture");
    await postComment(guest, THREAD, "Guest answer from Anna");
    await transcriptShows(guest, "Guest answer from Anna");
    await guest.screenshot("07-guest-discussion");

    await transcriptShows(host, "Guest answer from Anna");
    const hostAuthors = await transcriptAuthors(host);
    if (hostAuthors.join("|") !== "You|Anna") throw new StepFailure(`The host sees the authors ${JSON.stringify(hostAuthors)}; expected You, Anna.`);
    await host.screenshot("08-host-discussion");
    const guestAuthors = await transcriptAuthors(guest);
    if (guestAuthors.join("|") !== "Alex|You") throw new StepFailure(`The guest sees the authors ${JSON.stringify(guestAuthors)}; expected Alex, You.`);

    // Anna comments on a passage: both readers pin it with her initial, not the discussion glyph.
    await pointAtWord(guest, "c", "small");
    await setMessageMode(guest, POINTED_COMPOSER, "comment");
    await guest.click(`${POINTED_COMPOSER} .composer textarea`);
    await guest.type("Anna on a passage");
    await guest.press("Enter");
    await guest.waitUntil("the pointed composer to close", () =>
      guest.evaluate(`document.querySelector(${JSON.stringify(POINTED_COMPOSER)}) === null`),
    { timeout: 30_000 });
    await assertPinnedByAnna(guest, "guest", "09-guest-pin-initials");
    await assertPinnedByAnna(host, "host", "10-host-pin-initials");
  } catch (error) {
    failures.push(error);
  }
  const unexpected = guestApp.consoleErrors.filter((candidate) => knownConsoleError(candidate) === undefined);
  try {
    await guestApp.quit();
  } catch (error) {
    failures.push(error);
  }
  if (failures.length === 0 && unexpected.length === 0) {
    guestApp.removeRunDirectory();
  } else {
    if (unexpected.length > 0) failures.push(new StepFailure(`Guest console errors:\n  ${unexpected.join("\n  ")}`));
    console.log(`    guest run directory kept: ${guestApp.runDirectory}`);
    throw failures[0];
  }
}
