// Two real apps on one computer, each with its own data directory (SPEC-009 revision 2026-10-10,
// WP-D; SPEC-018 REQ-111, REQ-112, REQ-118.6): the host shares the fixture specification and goes
// Home; the guest joins by the invite link and closes the Join dialog, leaving the waiting chip with
// the code (SCN-339). The host sees the request once as a toast, as a sidebar dot and as a Home row
// (SCN-335), reviews it in the people popover with the code inline and admits as Commenter (SCN-336);
// the host's avatar tooltip follows the file the guest opens (SCN-356); a known person who reconnects
// raises no request (SCN-338); and both discussions show who wrote each message. The guest's
// popover row of the host has the code menu, which offers Add your checkout… and the Copy entries
// while the guest's own fixture is another repository, in light and dark. Needs the
// machine to allow the host's listener on its local network address.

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
  "share the fixture specification, join it from a second app by the invite link, see the request as toast, sidebar dot, Home row and Share badge, compare the codes in the people popover, admit as Commenter, follow the guest's open file and exchange comments with attributed authors";

const HOME_ROW = "button.sidebar-home-row";
const HOME_JOIN_ROW = 'main.home li.home-row:has(.home-row-kind[data-attention="Join"])';
const POPOVER = ".people-popover";

/** The Share button as the host sees it: its state, badge and tooltip. */
function shareButton(window) {
  return window.evaluate(`(() => {
    const button = document.querySelector(".share-split > button");
    if (button === null) return null;
    return {
      state: button.dataset.state ?? null,
      badge: button.querySelector(".share-badge")?.textContent ?? null,
      title: button.getAttribute("title"),
    };
  })()`);
}

/** The join toasts on screen, as their text. */
function joinToasts(window) {
  return window.evaluate(`[...document.querySelectorAll(".join-toast")].map((toast) => toast.innerText)`);
}

/** Whether the fixture specification's sidebar row carries the join request dot. */
function sidebarDot(window) {
  return window.evaluate(
    `[...document.querySelectorAll(".tree-label")].some((label) => label.textContent === ${JSON.stringify(FIXTURE_SPECIFICATION)} && label.parentElement.querySelector(".join-request-dot") !== null)`,
  );
}

const THREAD = PANEL_THREAD;

/**
 * Runs the guest title bar's Reconnect (the button beside the trigger while the link is paused or
 * left) or Leave (a button of the guest popover that the trigger opens).
 */
async function guestAction(window, label) {
  if (label === "Reconnect") return window.clickByName(label, { role: "button" });
  await window.click("[data-guest-trigger]");
  return window.clickByName(label, { role: "button" });
}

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

/** Chooses the Light or Dark appearance in Settings > General. */
async function setAppearance(window, appearance) {
  await window.focusApplicationPage();
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("General", { role: "option" });
  await window.clickByName(appearance, { role: "radio" });
  const theme = appearance.toLowerCase();
  await window.waitUntil(`the window theme to be ${theme}`, () =>
    window.evaluate(`document.documentElement.dataset.theme === ${JSON.stringify(theme)}`),
  );
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}

const HOST_CODE_MENU = ".guest-popover button[aria-label='Actions for Alex']";

/**
 * Opens the guest popover's code menu on the host's row, checks its entries (a guest with no
 * checkout of the host's repository: Add your checkout… and the Copy entries, nothing clipped), screenshots it, then closes the menu
 * and the popover with Escape, the focus back on the trigger.
 */
async function checkHostCodeMenu(window, screenshot) {
  await window.click("[data-guest-trigger]");
  await window.waitForSelector(HOST_CODE_MENU, { timeout: 20_000 });
  await window.click(HOST_CODE_MENU);
  await window.waitForSelector("[role='menu']");
  const entries = await window.evaluate(
    `[...document.querySelectorAll("[role='menu'] [role='menuitem']")].map((entry) => ({ label: entry.textContent, disabled: entry.disabled }))`,
  );
  await window.screenshot(screenshot);
  const labels = entries.map((entry) => entry.label).join("|");
  if (labels !== "Add your checkout…|Copy branch name|Copy commit hash" || entries.some((entry) => entry.disabled)) {
    throw new StepFailure(`The host's code menu offers ${JSON.stringify(entries)}; expected Add your checkout…, Copy branch name and Copy commit hash, all enabled.`);
  }
  const clipped = await window.truncatedTexts("[role='menu'] [role='menuitem']");
  if (clipped.length > 0) throw new StepFailure(`The code menu cuts off ${JSON.stringify(clipped)}.`);
  await window.press("Escape");
  await window.waitUntil("the code menu to close", () => window.evaluate(`document.querySelector("[role='menu']") === null`));
  // The focus back on the menu button shows its tooltip, and an Escape dismisses that first.
  const popoverOpen = () => window.evaluate(`document.querySelector(".guest-popover") !== null`);
  for (let press = 0; press < 2 && (await popoverOpen()); press += 1) await window.press("Escape");
  await window.waitUntil("the guest popover to close", async () => !(await popoverOpen()));
  const focused = await window.evaluate(`document.activeElement?.hasAttribute("data-guest-trigger") ?? false`);
  if (!focused) throw new StepFailure("The focus did not return to the guest trigger after the code menu and popover closed.");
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
  // The host reads elsewhere: the request must reach them away from the shared specification.
  await host.click(HOME_ROW);
  await host.waitForSelector("main.home");

  const guestOutput = join(REPOSITORY, ".build", "e2e", name, "guest");
  const guestApp = await launchApp(`${name}-guest`, guestOutput);
  const failures = [];
  try {
    const guest = guestApp.window;
    await guest.waitForText("No projects", { timeout: 20_000 });
    await enableCollaboration(guest, "Anna");

    // Guest: Join… (Ctrl+Shift+J) with the pasted link; nearby shares come first, the link below.
    await guest.press("j", { ctrl: true, shift: true });
    await guest.waitForName("Join a shared specification", { role: "dialog" });
    await guest.click("#join-link-field");
    await guest.type(link);
    await guest.screenshot("01-guest-join-dialog");
    await guest.click("dialog.join-dialog form button[type=submit]");
    await guest.waitForSelector(".join-code", { timeout: 30_000 });
    const guestCode = await guest.evaluate(`document.querySelector(".join-code").textContent`);
    await guest.screenshot("02-guest-compare-code");

    // SCN-339: the dialog closes and the title bar keeps the join with the code and Cancel.
    await guest.clickByName("Close", { role: "button" });
    await guest.waitUntil("the Join dialog to close", () => guest.evaluate(`document.querySelector("dialog.join-dialog") === null`));
    const chip = await guest.waitUntil("the waiting chip with the code", () =>
      guest.evaluate(`(() => {
        const chip = document.querySelector(".join-waiting-chip");
        return chip === null ? null : { text: chip.querySelector(".join-waiting-text")?.textContent, code: chip.querySelector(".join-waiting-code")?.textContent, title: chip.title };
      })()`),
    { timeout: 20_000 });
    if (chip.text !== "Waiting for the host" || chip.code !== guestCode || chip.title !== `Waiting for the host to admit you · ${guestCode}`) {
      throw new StepFailure(`The waiting chip says ${JSON.stringify(chip)}.`);
    }
    await guest.screenshot("02b-guest-waiting-chip");

    // SCN-335: the host, on Home, sees the request once as a toast, a sidebar dot and a Needs you row.
    await host.waitUntil("the join toast", async () => (await joinToasts(host)).some((text) => text.includes("Anna wants to join")), { timeout: 30_000 });
    await host.waitUntil("the sidebar dot on the shared specification", () => sidebarDot(host));
    await host.waitUntil("the Needs you row", () =>
      host.evaluate(`document.querySelector(${JSON.stringify(HOME_JOIN_ROW)})?.innerText.includes("Anna is asking to join") ?? false`),
    );
    await host.screenshot("03-host-request-home");
    const toasts = await joinToasts(host);
    if (toasts.length !== 1) throw new StepFailure(`The host shows ${String(toasts.length)} join toasts; expected one.`);
    const focusedInToast = await host.evaluate(`Boolean(document.activeElement?.closest(".join-toast"))`);
    if (focusedInToast) throw new StepFailure("The join toast took the focus.");

    // SCN-336: Review opens the specification and its people popover with the code in the request.
    await host.click(`${HOME_JOIN_ROW} button.ps-button`);
    await host.waitForSelector(`${POPOVER} .share-code-digits`, { timeout: 20_000 });
    const button = await shareButton(host);
    if (button?.state !== "asking" || button.badge !== "1" || button.title !== "Anna is asking to join") {
      throw new StepFailure(`The Share button is ${JSON.stringify(button)}; expected the tint, "1" and "Anna is asking to join".`);
    }
    const hostCode = await host.evaluate(`document.querySelector("${POPOVER} .share-code-digits").textContent`);
    if (hostCode !== guestCode) throw new StepFailure(`The codes differ: host ${hostCode}, guest ${guestCode}.`);
    if (await sidebarDot(host)) throw new StepFailure("The open specification's row keeps the join dot; the Share button carries it.");
    await host.screenshot("03b-host-people-popover");
    await choose(host, POPOVER, "Role for Anna", "commenter");
    await host.click(`${POPOVER} .share-request-actions button[data-variant="prominent"]`);

    // Guest: joined, the specification opens with the trigger "Shared by Alex".
    await guest.waitUntil("the guest to be joined and connected", async () => {
      const group = await sharingGroup(guest);
      return group?.link === "Connected" && group.triggerLabel?.includes("Shared by Alex");
    }, { timeout: 60_000 });
    await guest.screenshot("04-guest-joined");
    // A document shown adds the presentation tools: the sharing group must still fit the bar.
    await guest.clickByName("Requirements", { role: "tab" });
    await guest.waitForSelector(".document-bar [role=radiogroup]", { timeout: 20_000 });
    await guest.screenshot("04b-guest-document");
    await assertTitleBarFits(guest, "in the guest's window with a document");
    const guestGroup = await sharingGroup(guest);
    if (!guestGroup.triggerLabel?.includes("Shared by Alex")) throw new StepFailure(`The guest's trigger says ${JSON.stringify(guestGroup.triggerLabel)}; expected Shared by Alex.`);
    await guest.click("[data-guest-trigger]");
    await guest.waitForSelector(".guest-popover");
    await guest.screenshot("04c-guest-popover");
    const offered = await guest.evaluate(`[...document.querySelectorAll(".guest-popover button")].map((button) => button.textContent)`);
    if (!offered.includes("Leave")) throw new StepFailure(`The guest popover offers ${JSON.stringify(offered)}; expected Leave.`);
    await guest.press("Escape");
    await guest.waitUntil("the guest popover to close", () => guest.evaluate(`document.querySelector(".guest-popover") === null`));
    // The host's row has the code menu once their checkout arrives with presence.
    await checkHostCodeMenu(guest, "04e-guest-host-code-menu");

    // Host: the badge, the dot and the request leave; Anna is a person with access, connected.
    await host.waitUntil("the Share button to lose its badge", async () => (await shareButton(host))?.badge === null, { timeout: 30_000 });
    if (await sidebarDot(host)) throw new StepFailure("The sidebar keeps the join dot after Admit.");
    await host.press("Escape");
    await host.waitUntil("the people popover to close", () => host.evaluate(`document.querySelector(${JSON.stringify(POPOVER)}) === null`));
    if ((await guest.evaluate(`document.querySelector(".join-waiting-chip") !== null`))) {
      throw new StepFailure("The guest's waiting chip stays after the host admitted.");
    }
    await openShareDialog(host, FIXTURE_SPECIFICATION);
    await host.waitUntil("Anna to be connected", () =>
      host.evaluate(`(() => {
        const row = [...document.querySelectorAll("dialog.share-dialog .share-person")].find((person) => person.innerText.includes("Anna"));
        return row?.innerText.includes("Connected") ?? false;
      })()`),
    );
    await host.screenshot("05-host-people");
    await host.clickByName("Done", { role: "button" });
    await host.waitUntil("Anna's avatar next to Share", async () => (await sharingGroup(host))?.avatars.some((title) => title.startsWith("Anna")));
    await assertTitleBarFits(host, "in the host's window with a guest");
    await host.screenshot("06-host-avatars");

    // SCN-356: the guest shows Requirements (above); the host's tooltip follows from presence alone.
    await host.waitUntil("Anna's avatar to say she views requirements.md", async () =>
      (await sharingGroup(host))?.avatars.includes("Anna · viewing requirements.md"),
    { timeout: 20_000 });
    await guest.clickByName("Design", { role: "tab" });
    await host.waitUntil("Anna's avatar to follow her to design.md", async () =>
      (await sharingGroup(host))?.avatars.includes("Anna · viewing design.md"),
    { timeout: 20_000 });
    await host.screenshot("06a-host-avatar-viewing");
    await guest.clickByName("Requirements", { role: "tab" });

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

    // SCN-338: a known person who comes back raises no request, toast or badge.
    await guestAction(guest, "Leave");
    await guest.waitUntil("the guest to have left", async () => (await sharingGroup(guest))?.link === "Left", { timeout: 30_000 });
    // The unhealthy link adds the state chip and the Reconnect button: the guest group must still fit.
    await guest.screenshot("04d-guest-left");
    await assertTitleBarFits(guest, "in the guest's window after leaving");
    await guestAction(guest, "Reconnect");
    await guest.waitUntil("the guest to be connected again", async () => (await sharingGroup(guest))?.link === "Connected", { timeout: 60_000 });
    await host.waitUntil("Anna's avatar to be connected again", async () =>
      (await sharingGroup(host))?.avatars.some((title) => title.startsWith("Anna ·") || title === "Anna"),
    { timeout: 30_000 });
    const rejoined = await shareButton(host);
    if (rejoined?.badge !== null || (await joinToasts(host)).length > 0) {
      throw new StepFailure(`A known person's return raised a request: ${JSON.stringify(rejoined)}.`);
    }
    await host.screenshot("11-host-known-rejoin");

    // The code menu in both appearances.
    await setAppearance(guest, "Light");
    await checkHostCodeMenu(guest, "12-guest-host-code-menu-light");
    await setAppearance(guest, "Dark");
    await checkHostCodeMenu(guest, "13-guest-host-code-menu-dark");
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
