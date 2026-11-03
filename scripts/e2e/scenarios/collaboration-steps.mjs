// Steps on sharing that the collaboration scenarios share: turning Collaboration on, choosing the
// person's name, and driving the Share dialog.

import { knownConsoleError } from "../known-console-errors.mjs";
import { StepFailure } from "../window.mjs";
import { setRecipient } from "./fixture-project.mjs";

/**
 * Quits the guest app of a two-app scenario after its steps, with `failures` collected so far.
 * Removes the guest's run directory when nothing failed and the guest logged no unexpected
 * console error; otherwise keeps it and throws the first failure.
 */
export async function endGuest(guestApp, failures) {
  const unexpected = guestApp.consoleErrors.filter((candidate) => knownConsoleError(candidate) === undefined);
  try {
    await guestApp.quit();
  } catch (error) {
    failures.push(error);
  }
  if (failures.length === 0 && unexpected.length === 0) {
    try {
      guestApp.removeRunDirectory();
    } catch (error) {
      // A process of the exited app can still hold a file for a moment (as in run.mjs); the
      // leftover directory is disposable and does not fail the scenario.
      console.log(`    could not remove the guest run directory ${guestApp.runDirectory}: ${error.message}`);
    }
    return;
  }
  if (unexpected.length > 0) failures.push(new StepFailure(`Guest console errors:\n  ${unexpected.join("\n  ")}`));
  console.log(`    guest run directory kept: ${guestApp.runDirectory}`);
  throw failures[0];
}

/**
 * Turns Collaboration on in Settings and saves `personName` as "Your name" (Settings → General),
 * then closes Settings. Nothing is shared or searched by this: the switch only enables the
 * capability.
 */
export async function enableCollaboration(window, personName) {
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  // The switch is disabled until the core's state was read; a click before that is lost.
  await window.waitForSelector('[role=switch][aria-label="Enable collaboration"]:not(:disabled)');
  await window.clickByName("Enable collaboration", { role: "switch" });
  await window.waitUntil("Collaboration to be ready", () =>
    window.evaluate(`document.querySelector('[role=switch][aria-label="Enable collaboration"]')?.getAttribute("aria-checked") === "true"`),
  );
  await window.click('input[aria-label="Your name"]');
  await window.press("a", { ctrl: true });
  await window.type(personName);
  await window.press("Enter");
  await window.waitUntil("the name to be saved", () =>
    // The name's own row says Saved (the switch's row has its own status, which is not this one).
    window.evaluate(`(() => {
      const field = document.querySelector('input[aria-label="Your name"]');
      return field?.value === ${JSON.stringify(personName)} && field.closest(".settings-row").innerText.includes("Saved");
    })()`),
  );
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}

/** The Share dialog's title for a specification. */
export const shareDialogName = (title) => `Share "${title}"`;

/** Opens the Share dialog from the title bar's Share button. */
export async function openShareDialog(window, title) {
  await window.clickByName("Share", { role: "button" });
  await window.waitForName(shareDialogName(title), { role: "dialog" });
}

/**
 * The invite link the open Share dialog shows after Copy invite link. Each Copy creates a new
 * invitation, but the dialog can first show the share's earlier link (bound to whoever used it):
 * pass that link as `previous` to wait until the new one replaces it.
 */
export async function inviteLink(window, previous = null) {
  await window.clickByName("Copy invite link", { role: "button" });
  const link = await window.waitUntil("the new invite link to be shown", async () => {
    const value = await window.evaluate(`document.querySelector('input[aria-label="Invite link"]')?.value || null`);
    return value !== previous ? value : null;
  });
  if (typeof link !== "string" || link === "") throw new StepFailure("The Share dialog shows no invite link.");
  return link;
}

/** The visibility chip of the composer inside `scope` ("Everyone" or "Only me"); null when it is not offered. */
export function visibilityChip(window, scope) {
  return window.evaluate(`document.querySelector(${JSON.stringify(`${scope} .composer-visibility .composer-chip-name`)})?.textContent.trim() ?? null`);
}

const VISIBILITY_NAMES = { Everyone: "Everyone", OnlyMe: "Only me" };

/** Sets the pop-up (native select) named `label` inside `scope` to `value`. */
export async function choose(window, scope, label, value) {
  // Who a message goes to is the composer's To chip (chat or own_agent), not a native select.
  if (label === "Send to") return setRecipient(window, scope, value);
  // The chat visibility is a chip with a menu like the To chip.
  if (label === "Chat visibility") {
    await window.waitUntil(`the visibility chip in ${scope}`, async () => (await visibilityChip(window, scope)) !== null);
    await window.click(`${scope} .composer-visibility button`);
    await window.waitForSelector('[role="menu"][aria-label="Chat visibility"]');
    await window.clickByName(VISIBILITY_NAMES[value], { role: "menuitemradio" });
    return;
  }
  // A composer offers some pop-ups (Chat visibility) only once the core's state reached the window.
  await window.waitUntil(`the pop-up named ${JSON.stringify(label)} in ${scope}`, () =>
    window.evaluate(`document.querySelector(${JSON.stringify(`${scope} select[aria-label=${JSON.stringify(label)}]`)}) !== null`));
  await window.evaluate(`(() => {
    const select = document.querySelector(${JSON.stringify(`${scope} select[aria-label=${JSON.stringify(label)}]`)});
    select.value = ${JSON.stringify(value)};
    select.dispatchEvent(new Event("change", { bubbles: true }));
  })()`);
}

/** The title bar's sharing group as the user sees it: the avatars (tooltips) and the button labels. */
export function sharingGroup(window) {
  return window.evaluate(`(() => {
    const group = document.querySelector(".toolbar-group-sharing");
    if (group === null) return null;
    return {
      avatars: [...group.querySelectorAll(".avatar")].map((avatar) => avatar.getAttribute("title")),
      buttons: [...group.querySelectorAll("button")].map((button) => button.getAttribute("aria-label") ?? button.textContent),
      triggerLabel: group.querySelector("[data-guest-trigger]")?.getAttribute("aria-label") ?? null,
      link: group.querySelector("[data-guest-trigger]")?.dataset.link ?? null,
      text: group.innerText,
    };
  })()`);
}

/** Fails when the title bar's content overflows its box, so the sharing group crowds out another tool. */
export async function assertTitleBarFits(window, where) {
  const overflow = await window.evaluate(`(() => {
    const bar = document.querySelector(".toolbar");
    const edge = bar.getBoundingClientRect().right;
    const tools = [...bar.querySelectorAll("button, [role=img]")].filter((element) => element.checkVisibility());
    return { scrolls: bar.scrollWidth > bar.clientWidth, past: tools.filter((tool) => tool.getBoundingClientRect().right > edge + 0.5).length };
  })()`);
  if (overflow.scrolls || overflow.past > 0) throw new StepFailure(`The title bar overflows ${where}: ${JSON.stringify(overflow)}.`);
}

/** The host's people popover (opened from the Share button while someone asks to join). */
export const PEOPLE_POPOVER = ".people-popover";

/** The Share button as the host sees it: its state and badge. */
export const shareButton = (window) =>
  window.evaluate(`(() => {
    const button = document.querySelector('.toolbar-group-sharing > button[aria-label^="Share"]');
    return button === null ? null : { state: button.dataset.state ?? null, badge: button.querySelector(".share-badge")?.textContent ?? null };
  })()`);

/** Starts sharing `title` from the Share dialog and returns its first invite link (the dialog closed again). */
export async function startSharing(host, title) {
  await openShareDialog(host, title);
  await host.clickByName("Start sharing", { role: "button" });
  await host.waitForText("People with access", { timeout: 30_000 });
  const link = await inviteLink(host);
  await host.clickByName("Done", { role: "button" });
  return link;
}

/** Opens the guest's Join dialog with `link`, submits it and closes the dialog, leaving the waiting chip. */
export async function requestJoin(guest, link) {
  await guest.focusApplicationPage();
  await guest.press("j", { ctrl: true, shift: true });
  await guest.waitForName("Join a shared specification", { role: "dialog" });
  await guest.click("#join-link-field");
  await guest.type(link);
  // Join stays disabled until the dialog has read the saved display name; a click before is lost.
  await guest.waitUntil("Join to be enabled", () =>
    guest.evaluate(`document.querySelector("dialog.join-dialog form button[type=submit]")?.disabled === false`));
  await guest.click("dialog.join-dialog form button[type=submit]");
  try {
    await guest.waitForSelector(".join-code", { timeout: 30_000 });
  } catch (error) {
    await guest.screenshot("join-without-code");
    const dialog = await guest.evaluate(`document.querySelector("dialog.join-dialog")?.innerText ?? "(no Join dialog)"`);
    throw new StepFailure(`${error.message} The Join dialog reads ${JSON.stringify(dialog)}.`);
  }
  await guest.clickByName("Close", { role: "button" });
  await guest.waitUntil("the Join dialog to close", () => guest.evaluate(`document.querySelector("dialog.join-dialog") === null`));
  await guest.waitForSelector(".join-waiting-chip", { timeout: 20_000 });
}

/** Opens the host's people popover from its Share button (which asks while someone waits). */
export async function openPeoplePopover(host) {
  if (await host.evaluate(`document.querySelector(${JSON.stringify(PEOPLE_POPOVER)}) !== null`)) return;
  await host.click('.toolbar-group-sharing > button[aria-label^="Share"]');
  await host.waitForSelector(`${PEOPLE_POPOVER} .share-request`, { timeout: 20_000 });
}

/** The popover's first request row as the host sees it. */
export const requestRow = (host) =>
  host.evaluate(`(() => {
    const row = document.querySelector(${JSON.stringify(`${PEOPLE_POPOVER} .share-request`)});
    if (row === null) return null;
    const control = (element) => ({ label: element.textContent.trim() || element.getAttribute("aria-label"), disabled: element.disabled });
    return {
      text: row.innerText,
      detail: row.querySelector(".share-person-detail")?.textContent ?? "",
      admit: control(row.querySelector('.share-request-actions button[data-variant="prominent"]')),
      decline: control([...row.querySelectorAll(".share-request-actions button")].find((button) => button.textContent.trim() === "Decline")),
      role: row.querySelector(".share-request-actions select")?.disabled ?? null,
    };
  })()`);

/**
 * Admits the one waiting request in the host's people popover as `role` ("commenter", …) for the
 * guest named `guestName`, and waits until the guest is connected and the popover closed.
 */
export async function admitRequest(host, guest, guestName, role) {
  await host.waitUntil("the Share button to show the request", async () => (await shareButton(host))?.state === "asking", { timeout: 30_000 });
  await openPeoplePopover(host);
  await host.waitUntil("the popover to list one request", () =>
    host.evaluate(`document.querySelectorAll(${JSON.stringify(`${PEOPLE_POPOVER} .share-request`)}).length === 1`),
  { timeout: 20_000 });
  await host.waitForSelector(`${PEOPLE_POPOVER} .share-code-digits`, { timeout: 20_000 });
  await choose(host, PEOPLE_POPOVER, `Role for ${guestName}`, role);
  await host.waitUntil("Admit to be enabled", async () => (await requestRow(host)).admit.disabled === false);
  await host.click(`${PEOPLE_POPOVER} .share-request-actions button[data-variant="prominent"]`);
  await guest.waitUntil("the guest to be joined and connected", async () => (await sharingGroup(guest))?.link === "Connected", { timeout: 60_000 });
  await host.waitUntil("the people popover to leave with the request", async () => (await shareButton(host))?.badge === null, { timeout: 30_000 });
  await host.press("Escape");
  await host.waitUntil("the people popover to close", () => host.evaluate(`document.querySelector(${JSON.stringify(PEOPLE_POPOVER)}) === null`));
  await host.waitUntil(`${guestName}'s avatar`, async () => (await sharingGroup(host))?.avatars.some((title) => title.startsWith(guestName)));
}
